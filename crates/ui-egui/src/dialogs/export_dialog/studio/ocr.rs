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

}
#[derive(Default)]
pub(super) struct Ocr {
    pending: Option<Receiver<Result<Vec<Line>, String>>>,
    target: (u64, u64),
    area: Option<photocraft_geom::Rect>,
    scheduled: Option<(u64, u64, std::time::Instant)>,
    live: std::sync::Arc<()>,
    lines: Vec<Line>,
    status: String,
    editing: Option<usize>,
    group: Option<photocraft_doc::LayerId>,
    mode: u8,
    drag: Option<egui::Pos2>,
    burst_at: Option<f64>,
    copied: Option<String>,
    copy_dirty: bool,
}
pub(super) fn suggest(file: &Path) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("recognize");
    let out = Command::new(exe).arg(file).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("无法读取预览".into());
    }
    let positions: Vec<Line> = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    suggest_lines(positions)
}
pub(super) fn suggest_preview(pic:&image::RgbaImage)->Result<String,String>{
    suggest_lines(recognize(pixels::png(pic)?)?)
}
fn suggest_lines(positions:Vec<Line>)->Result<String,String>{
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
    run_vision(bytes, false, None)
}
fn run_vision(bytes: Vec<u8>, need_style: bool, original: Option<&Path>) -> Result<Vec<Line>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("recognize");
    let mut command = Command::new(exe);
    command.env_remove("PCS_OCR_ORIGINAL");
    if let Some(path) = original { command.env("PCS_OCR_ORIGINAL", path); }
    let mut job = command.env("PCS_MATCH_FONTS", if need_style { "1" } else { "0" }).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let written = job.stdin.take().ok_or("无法启动识别")?.write_all(&bytes);
    let out = job.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() || written.is_err() {
        return Err("本地识别失败".into());
    }
    serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())
}
pub(crate) fn start(app: &mut PhotocraftApp) -> Result<(), String> {
    app.delivery.ocr = scan_mode(app, false)?;
    Ok(())
}
// Keep one local result, including an in-flight job, for the current document.
pub(super) fn warm(app: &mut PhotocraftApp, ctx: &egui::Context, immediate: bool) {
    let Some(st) = app.session.active() else {
        app.delivery.ocr = Ocr::default();
        return;
    };
    let key = (st.doc.id.0, st.revision);
    let Ok(area) = pixels::bounds(&st.doc) else { return; };
    let cache = &mut app.delivery.ocr;
    if cache.target == key && cache.area == Some(area) {
        cache.scheduled = None;
        return;
    }
    if !immediate {
        // Defer rapid tab switches and edits. Avoid speculative copies of oversized canvases.
        if u64::from(area.width() as u32) * u64::from(area.height() as u32) > 32_000_000 { return; }
        let now = std::time::Instant::now();
        if cache.scheduled.map(|(id, rev, _)| (id, rev)) != Some(key) {
            cache.scheduled = Some((key.0, key.1, now));
        }
        let delay = std::time::Duration::from_millis(550);
        if let Some((_, _, start)) = cache.scheduled && start.elapsed() < delay {
            ctx.request_repaint_after(delay.saturating_sub(start.elapsed()));
            return;
        }
    }
    if let Err(error) = start(app) {
        app.delivery.ocr = Ocr { target: key, area: Some(area), status: error, ..Default::default() };
    }
}
pub(super) fn scan(app: &PhotocraftApp) -> Result<Ocr, String> {
    scan_mode(app, true)
}
fn scan_mode(app: &PhotocraftApp, need_style: bool) -> Result<Ocr, String> {
    let st = app.session.active().ok_or("请先打开文档")?;
    let area = pixels::bounds(&st.doc)?;
    let canvas = st.doc.bounds();
    let original = if need_style && area == canvas { st.path.clone() } else { None };
    let doc = st.doc.clone();
    let (tx, rx) = channel();
    let scan = Ocr { mode: 1, area: Some(area), pending: Some(rx), target: (st.doc.id.0, st.revision), ..Default::default() };
    let alive = std::sync::Arc::downgrade(&scan.live);
    std::thread::spawn(move || {
        // Limit concurrent Vision jobs while switching documents.
        static WORKER: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = WORKER.lock().unwrap_or_else(|e| e.into_inner());
        if alive.strong_count() == 0 { return; }
        let result = pixels::snapshot(&doc, None, area).and_then(|img| pixels::png(&img)).and_then(|bytes| {
            if alive.strong_count() == 0 { return Err("已取消".into()); }
            run_vision(bytes, need_style, original.as_deref().map(Path::new))
        }).map(|mut lines| {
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
        ui.spacing_mut().item_spacing = egui::vec2(4., 4.);
        ui.spacing_mut().button_padding = egui::vec2(5., 2.);
        ui.spacing_mut().interact_size.y = 22.;
        if !self.poll(ui) { return None; }
        let mut action = 0;
        egui::Frame::new().fill(ui.visuals().faint_bg_color).inner_margin(6.).corner_radius(6.).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                if ui.button("重新识别").on_hover_text(if doc.selection.is_some() { "本地识别选区" } else { "本地识别当前画布" }).clicked() {
                    action = 6;
                }
                for (mode, name) in [(1, "分词"), (2, "逐字"), (0, "整行")] {
                    if ui.selectable_value(&mut self.mode, mode, name).changed() {
                        self.drag = None;
                        for line in &mut self.lines {line.picked.clear();}
                    }
                }
                ui.separator();
                for (i, name) in ["全选", "反选", "清空", "复制选中", "复制全部"].iter().enumerate() {
                    if ui.selectable_label(false, *name).clicked() { action = i+1; }
                }
            });
        });
        ui.add_space(9.);
        if action == 6 { return Some(Value::Null); }
        if self.target != (doc.id.0, rev) || self.area != pixels::bounds(doc).ok() {
            ui.weak("正在更新识别范围…");
            return None;
        }
        if self.lines.is_empty() { ui.weak(&self.status); return None; }
        ui.horizontal(|ui| {
            ui.weak("识别结果");
            ui.separator();
            ui.weak("点按或划选复制 · 右键拆字");
        });
        ui.add_space(5.);
        let now = ui.input(|i| i.time);
        let t = ((now - *self.burst_at.get_or_insert(now)) / 0.25).clamp(0.,1.) as f32;
        let (down,press,release,pos,origin) = ui.input(|i| (i.pointer.primary_down(),i.pointer.primary_pressed(),i.pointer.primary_released(),i.pointer.interact_pos(),i.pointer.press_origin()));
        let mut cells = Vec::new();
        let mut direct = None;
        let mut tapped = None;
        // One wrapping flow for all blocks. Keep line indices for clipboard formatting.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing=egui::vec2(4.,4.);
            ui.spacing_mut().button_padding=egui::vec2(6.,3.);
            ui.spacing_mut().interact_size.y=24.;
        for (i,line) in self.lines.iter_mut().enumerate() {
            let tokens: Vec<_> = match self.mode {
                0 => vec![line.text.clone()],
                1 if !line.words.is_empty() => line.words.clone(),
                _ => line.text.chars().map(|c|c.to_string()).collect(),
            };
            line.picked.resize(tokens.len(),false);
                for (j,token) in tokens.into_iter().enumerate(){
                    let picked=&mut line.picked[j];
                    if !token.trim().is_empty(){
                        match action {1=>*picked=true,2=>*picked=!*picked,3=>*picked=false,_=>{}}
                        let button=egui::Button::new(egui::RichText::new(&token).size(14.)).selected(*picked).sense(egui::Sense::click_and_drag());
                        let r=ui.add(button).on_hover_cursor(egui::CursorIcon::PointingHand);
                        if t<1. && !down {
                            // Fade the initial burst over fixed hit boxes, keeping the first click live.
                            let delay=(cells.len()%7) as f32 * 0.04;
                            let opacity=((1.-t)/(1.-delay)).min(1.);
                            ui.painter().rect_filled(r.rect,4.,ui.visuals().panel_fill.gamma_multiply(opacity*opacity));
                            ui.ctx().request_repaint();
                        }
                        if (r.is_pointer_button_down_on() && press) || r.clicked() || r.drag_started() && self.drag.is_none() {
                            tapped=Some((i,j));
                        }
                        if token.chars().count()>1 {
                            r.context_menu(|ui|{
                                ui.weak("拆字复制");
                                ui.horizontal_wrapped(|ui|{
                                    for ch in token.chars().filter(|c|!c.is_whitespace()){
                                        if ui.button(ch.to_string()).clicked(){direct=Some(ch.to_string());ui.close();}
                                    }
                                });
                            });
                        }
                        cells.push((i,j,token,Some(r.rect.intersect(ui.clip_rect()))));
                    } else {cells.push((i,j,token,None));}
                }
        }
        });
        if let Some((i,j))=tapped {
            let add=ui.input(|i|i.modifiers.command || i.modifiers.shift);
            if !add {for line in &mut self.lines {line.picked.fill(false);}}
            self.lines[i].picked[j]=true;
            self.drag=origin.or(pos);
        }
        let mut auto=tapped.is_some() && !down;
        if let Some(last)=self.drag {
            if let Some(p)=pos {
                let delta=p-last;
                let steps=((delta.length()/3.).ceil() as usize).clamp(1,2048);
                for (i,j,_,rect) in &cells {
                    if let Some(rect)=rect && rect.is_positive() && rect.intersects(egui::Rect::from_two_pos(last,p))
                        && (0..=steps).any(|k|rect.contains(last+delta*(k as f32/steps as f32))) {
                        self.lines[*i].picked[*j]=true;
                    }
                }
                self.drag=Some(p);
            }
            auto |= release;
            if !down {self.drag=None;}
            ui.ctx().request_repaint();
        }
        let mut result=String::new();
        let mut sep=String::new();
        let mut previous=None;
        for (i,j,token,rect) in &cells {
            if rect.is_none() {sep.push_str(token);continue;}
            if self.lines[*i].picked[*j] {
                if let Some(prev)=previous {
                    if prev!=*i { result.push('\n'); }
                    else { result.push_str(&sep); }
                }
                result.push_str(token);
                previous=Some(*i);
            }
            sep.clear();
        }
        if action==5 {direct=Some(self.lines.iter().map(|l|l.text.as_str()).collect::<Vec<_>>().join("\n"));}
        if let Some(text)=direct.or_else(||((auto || action==4) && !result.is_empty()).then_some(result)) {
            ui.ctx().copy_text(text.clone());
            self.status=format!("已复制 {} 字",text.chars().count());
            self.copied=Some(text);
            self.copy_dirty=false;
        }
        ui.separator();
        ui.weak(&self.status);
        if let Some(text) = &mut self.copied {
            ui.label("复制结果 · 校对后移开焦点或按 ⌘ / Ctrl + 回车更新");
            let id=ui.make_persistent_id("ocr-review");
            let submit=ui.memory(|m|m.has_focus(id)) && ui.input_mut(|i|i.consume_key(egui::Modifiers::COMMAND,egui::Key::Enter));
            let edit=ui.add(egui::TextEdit::multiline(text).id(id).desired_rows(3).desired_width(f32::INFINITY));
            self.copy_dirty|=edit.changed();
            if submit || (edit.lost_focus() && self.copy_dirty && self.drag.is_none() && !auto) {
                ui.ctx().copy_text(text.clone());
                self.copy_dirty=false;
                self.status="已更新剪贴板".into();
            }
        }
        None
    }
    fn poll(&mut self, ui: &mut egui::Ui) -> bool {
        if let Some(rx) = &self.pending {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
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
                    "weight":m.weight,"align":"left","horizontalScale":100.0,"verticalScale":100.0,"size":(m.px*72./doc.resolution_dpi).clamp(0.1,1296.)});
            }
                json!({"text":line.text,"horizontalScale":100.0,"verticalScale":100.0,"x":line.x*doc.size.width as f32,"y":line.y*doc.size.height as f32,"size":(line.height*doc.size.height as f32*72./doc.resolution_dpi).clamp(1.,1000.)})
    }
}

fn create_recognized(app: &mut PhotocraftApp, scan: &mut Ocr, params: Value) -> Result<(), String> {
    app.run("type.create", params)?;
    let state = app.session.active().ok_or("请先打开文档")?;
    let layer = state.active_layer.ok_or("未创建文字层")?;
    if let Some(group) = scan.group.filter(|id| state.doc.layer(*id).is_some()) {
        if state.doc.layers.index().parent(layer) != Some(group) {
            app.run("layer.moveTo", json!({"layer":layer.0,"target":group.0,"position":"into"}))?;
        }
    } else {
        app.run("layer.groupLayers", json!({"name":"究极大爆炸 · 识别文字"}))?;
        let group = app.session.active().and_then(|st| st.active_layer).ok_or("无法建立文字组")?;
        scan.group = Some(group);
        app.run("layer.layerStyle.colorOverlay", json!({"layer":group.0,"color":"#ff0000","opacity":100,"blend":"normal"}))?;
    }
    Ok(())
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
        match create_recognized(app, &mut scan, p) {
            Ok(_) => { if let Some(st)=app.session.active(){scan.accept_revision(st.doc.id.0,st.revision);} scan.editing=None; }
            Err(e) => app.delivery.message=e,
        }
    }
    app.delivery.ultimate=Some(scan);
}
