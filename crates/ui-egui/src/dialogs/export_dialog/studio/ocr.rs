//! Offline recognition of a snapshot. Never insert a result into a different revision.
use super::*;
use std::{
    io::Write,
    process::{Command, Stdio},
    sync::mpsc::{Receiver, TryRecvError, channel},
};
#[derive(serde::Deserialize)]
struct Match {
    font: String,
    weight: u16,
    rgb: [u8; 3],
    px: f32,
    scale: f32,
    x: f32,
    baseline: f32,
}
#[derive(serde::Deserialize)]
struct Line {
    #[serde(default)]
    style: Option<Match>,
    text: String,
    #[serde(default)]
    words: Vec<String>,
    #[serde(default)]
    picked: Vec<bool>,
    confidence: f32,
    x: f32,
    y: f32,
    #[serde(default)]
    width: f32,
    height: f32,
    #[serde(default)]
    selected: bool,
}
#[derive(Default)]
pub(super) struct Ocr {
    pending: Option<Receiver<Result<Vec<Line>, String>>>,
    target: (u64, u64),
    lines: Vec<Line>,
    status: String,
    editing: Option<usize>,
    mode: u8,
    drag: Option<bool>,
}
pub(super) fn suggest(file: &Path) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("recognize");
    let out = Command::new(exe).arg(file).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("无法读取预览".into());
    }
    let positions: Vec<Line> = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    let mut lines = positions.into_iter().filter(|l| l.confidence >= 0.45 && l.text.chars().count() > 1).collect::<Vec<_>>();
    let score = |l: &Line| l.height * (1.25 - l.y * 0.5) * l.confidence;
    lines.sort_by(|a, b| score(b).total_cmp(&score(a)));
    let title = lines.first().ok_or("没有识别到标题")?.text.clone();
    let words = lines
        .iter()
        .take(5)
        .skip(1)
        .flat_map(|l| l.words.iter())
        .filter(|w| (2..=10).contains(&w.chars().count()) && !title.contains(w.as_str()) && w.chars().any(char::is_alphabetic))
        .take(2)
        .cloned()
        .collect::<Vec<_>>();
    let label = std::iter::once(title).chain(words).collect::<Vec<_>>().join(" ");
    Ok(label.chars().filter(|c| !c.is_control() && !"/:?!*<>|".contains(*c)).take(42).collect::<String>().trim_matches(['.', ' ']).to_owned())
}
fn recognize(bytes: Vec<u8>) -> Result<Vec<Line>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("recognize");
    let mut job = Command::new(exe).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let written = job.stdin.take().ok_or("无法启动识别")?.write_all(&bytes);
    let out = job.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() || written.is_err() {
        return Err("本地识别失败".into());
    }
    serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())
}
pub(crate) fn start(app: &mut PhotocraftApp) -> Result<(), String> {
    app.delivery.ocr = scan(app)?;
    Ok(())
}
pub(super) fn scan(app: &PhotocraftApp) -> Result<Ocr, String> {
    let st = app.session.active().ok_or("请先打开文档")?;
    let area = pixels::bounds(&st.doc)?;
    let canvas = st.doc.bounds();
    let doc = st.doc.clone();
    let (tx, rx) = channel();
    let scan = Ocr { pending: Some(rx), target: (st.doc.id.0, st.revision), ..Default::default() };
    std::thread::spawn(move || {
        let result = pixels::snapshot(&doc, None, area).and_then(|img| pixels::png(&img)).and_then(recognize).map(|mut lines| {
            for line in &mut lines {
                if let Some(fit) = &mut line.style {
                    fit.x += area.x0 as f32;
                    fit.baseline += area.y0 as f32;
                }
                line.x = (area.x0 as f32 + line.x * area.width() as f32) / canvas.width() as f32;
                line.y = (area.y0 as f32 + line.y * area.height() as f32) / canvas.height() as f32;
                line.width *= area.width() as f32 / canvas.width() as f32;
                line.height *= area.height() as f32 / canvas.height() as f32;
            }
            lines
        });
        let _ = tx.send(result);
    });
    Ok(scan)
}
impl Ocr {
    pub(super) fn accept_revision(&mut self, id: u64, rev: u64) {
        if self.target.0 == id {
            self.target.1 = rev;
            self.status = "已原位生成可编辑文字层，原图仍保留".into();
        }
    }
    pub(super) fn show(&mut self, ui: &mut egui::Ui, doc: Option<(&Document, u64)>) -> Option<Value> {
        let Some((doc, rev)) = doc else {
            ui.label("请先打开文档");
            return None;
        };
        if !self.poll(ui) { return None; }
        if ui.button(if doc.selection.is_some() { "本地识别选区" } else { "本地识别当前画布" }).clicked() {
            return Some(Value::Null);
        }
        ui.label(&self.status);
        if !self.lines.is_empty() && self.target != (doc.id.0, rev) {
            ui.label("画布已变更，请重新识别");
            return None;
        }
        if self.lines.is_empty() {
            return None;
        }
        ui.horizontal_wrapped(|ui| {
            for (i, title) in ["整行", "分词", "逐字"].into_iter().enumerate() {
                if ui.selectable_value(&mut self.mode, i as u8, title).changed() {
                    for line in &mut self.lines {
                        line.picked.clear();
                    }
                }
            }
        });
        if !ui.input(|i| i.pointer.primary_down()) {
            self.drag = None;
        }
        let mut action = 0;
        let mut copy = false;
        ui.horizontal_wrapped(|ui| {
            for (i, name) in ["全选", "反选", "清空"].into_iter().enumerate() {
                if ui.button(name).clicked() {
                    action = i + 1;
                }
            }
            if ui.button("复制选中").clicked() {
                copy = true;
            }
            if ui.button("复制全部").clicked() {
                ui.ctx().copy_text(self.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n"));
                self.status = "已复制全部文字".into();
            }
        });
        let mut results = Vec::new();

        let change = |b: &mut bool| match action {
            1 => *b = true,
            2 => *b = !*b,
            3 => *b = false,
            _ => {}
        };
        for (i, line) in self.lines.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.separator();
                let mut match_text = String::new();
                if self.mode == 0 {
                    change(&mut line.selected);
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut line.selected, format!("{:.0}%", line.confidence * 100.));
                        if ui.add(egui::TextEdit::singleline(&mut line.text).desired_width((ui.available_width() - 91.).max(70.))).changed() {
                            line.words.clear();
                            line.picked.clear();
                        }
                    });
                    if line.selected {
                        match_text = line.text.clone()
                    }
                } else {
                    let tokens: Vec<_> =
                        if self.mode == 1 && !line.words.is_empty() { line.words.clone() } else { line.text.chars().map(|c| c.to_string()).collect() };
                    line.picked.resize(tokens.len(), line.selected);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(3., 3.);
                        for (j, token) in tokens.iter().enumerate() {
                            let b = &mut line.picked[j];
                            change(b);
                            let r =
                                ui.add(egui::Button::new(if token.trim().is_empty() { "␣" } else { token }).selected(*b).sense(egui::Sense::click_and_drag()));
                            if r.clicked() {
                                *b = !*b
                            }
                            if r.drag_started() {
                                *b = !*b;
                                self.drag = Some(*b);
                            }
                            if r.contains_pointer()
                                && let Some(on) = self.drag
                            {
                                *b = on;
                            }
                            if *b {
                                match_text.push_str(token)
                            }
                        }
                    });
                }
                if !match_text.is_empty() {
                    results.push(match_text)
                }
            });
        }
        if copy && !results.is_empty() {
            ui.ctx().copy_text(results.join("\n"));
            self.status = "已复制选中文字".into();
        }
        None
    }
    fn poll(&mut self, ui: &mut egui::Ui) -> bool {
        if let Some(rx) = &self.pending {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
            match rx.try_recv() {
                Ok(Ok(lines)) => {
                    self.status = format!("识别到 {} 行", lines.len());
                    self.lines = lines;
                }
                Ok(Err(e)) => self.status = e,
                Err(TryRecvError::Disconnected) => self.status = "识别中断".into(),
                _ => {
                    ui.spinner();
                    ui.label("正在本机识别…");
                    return false;
                }
            }
            self.pending = None;
        }
        true
    }
    fn params(&self, i: usize, doc: &Document) -> Value {
            let line = &self.lines[i];
            if let Some(m) = &line.style {
                let [r, g, b] = m.rgb;
                return json!({"text":line.text,"font":m.font,"color":format!("#{r:02x}{g:02x}{b:02x}"),"x":m.x,"y":m.baseline,
                    "weight":m.weight,"align":"left","horizontalScale":m.scale,"size":(m.px*72./doc.resolution_dpi).clamp(0.1,1296.)});
            }
                json!({"text":line.text,"x":line.x*doc.size.width as f32,"y":line.y*doc.size.height as f32,"size":(line.height*doc.size.height as f32*72./doc.resolution_dpi).clamp(1.,1000.)})
    }
}

pub(crate) fn overlay(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    if app.delivery.ultimate.is_none() || app.dialog_open() || app.ui.text_edit.is_some() { return; }
    let (Some(view), Some(canvas), Some(st)) = (crate::canvas::active_view(app), app.drop_canvas_rect, app.session.active()) else {return};
    let Some(mut scan) = app.delivery.ultimate.take() else {return};
    let mut close = false;
    let mut retry = false;
    let mut apply = None;
    let current = scan.target == (st.doc.id.0, st.revision);
    let ctx = ui.ctx().clone();
    let doc = &st.doc;
    if current && scan.pending.is_none() {
        let point = |x:f32,y:f32| view.to_screen(craft::behavior::kurbo::Point::new(
            f64::from(x)*f64::from(doc.size.width), f64::from(y)*f64::from(doc.size.height)));
        for (i,line) in scan.lines.iter().enumerate() {
            let rect = egui::Rect::from_two_pos(point(line.x,line.y-line.height),point(line.x+line.width,line.y)).expand(2.).intersect(canvas);
            if !rect.is_positive() {continue}
            egui::Area::new(egui::Id::unique("ultimate-line").with(i)).fixed_pos(rect.min).movable(false).constrain(false).show(&ctx, |ui| {
                let (r,response) = ui.allocate_exact_size(rect.size(), egui::Sense::click());
                let active = response.hovered() || scan.editing==Some(i);
                let color = egui::Color32::from_rgb(25,160,255);
                if active {ui.painter().rect_filled(r,2.,color.gamma_multiply(0.18));}
                ui.painter().rect_stroke(r,2.,egui::Stroke::new(if active {2.} else {1.},color),egui::StrokeKind::Inside);
                if response.on_hover_text(&line.text).clicked() { scan.editing=Some(i); }
            });
        }
    }
    egui::Area::new(egui::Id::unique("ultimate-controls")).order(egui::Order::Foreground)
        .default_pos(canvas.left_top()+egui::vec2(14.,14.)).show(&ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_max_width(300.);
            ui.horizontal(|ui| {
                ui.strong("究极大爆炸");
                retry = ui.button("重新识别").clicked();
                close = ui.button("关闭").clicked();
            });
            if !current { ui.label("文档已变化，请重新识别"); return; }
            if !scan.poll(ui) {return;}
            if let Some(i)=scan.editing {
                let line=&mut scan.lines[i];
                ui.text_edit_singleline(&mut line.text);
                if let Some(m)=&mut line.style {
                    ui.horizontal(|ui| {
                        ui.color_edit_button_srgb(&mut m.rgb);
                        ui.add(egui::TextEdit::singleline(&mut m.font).desired_width(110.));
                        ui.add(egui::DragValue::new(&mut m.px).range(1.0..=3000.).suffix(" px"));
                    });
                }
                if ui.add_enabled(!line.text.is_empty(),egui::Button::new("原位新建文字层")).clicked() {apply=Some(scan.params(i,doc));}
            } else if scan.lines.is_empty() {ui.label(&scan.status);}
            else {ui.label("点击画布上的文字框开始编辑");}
        });
    });
    if close {return;}
    if retry {super::set_special(app,"studioUltimate",true);return;}
    if let Some(p)=apply {
        match app.run("type.create",p) {
            Ok(_) => { if let Some(st)=app.session.active(){scan.accept_revision(st.doc.id.0,st.revision);} scan.editing=None; }
            Err(e) => app.delivery.message=e,
        }
    }
    app.delivery.ultimate=Some(scan);
}
