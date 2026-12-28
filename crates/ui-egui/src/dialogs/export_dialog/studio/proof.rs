//! A screen-space view of a document-space proof overlay. Apply it only to an export copy.
use super::*;
use egui::{TextureHandle, Ui};
use image::RgbaImage;
use std::{
    io::Write,
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver},
};
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Style {
    #[serde(default)]
    design: u8,
    label: String,
    size: f32,
    tilt: f32,
    strength: f32,
    black: bool,
    #[serde(default)]
    ink: Option<[u8; 3]>,
    pattern: u8,
    spacing: f32,
}
impl Default for Style {
    fn default() -> Self {
        Self { design: 4, label: default_label().into(), size: 5., tilt: 30., strength: 20., black: true, ink: None, pattern: 0, spacing: 4. }
    }
}
impl Style {
    fn validate(&mut self) {
        self.size = self.size.clamp(1., 16.);
        self.strength = self.strength.clamp(1., 100.);
        self.spacing = self.spacing.clamp(4., 60.);
        self.tilt = self.tilt.clamp(-75., 75.);
        self.design = self.design.min(7);
        self.pattern = self.pattern.min(2);
        self.label = self.label.chars().take(90).collect();
    }
}
fn exe() -> Result<Command, String> {
    Ok(Command::new(std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("proof")))
}
const ZH_MARK:&str="仅供审稿  盗图死全家";
const EN_MARK:&str="For review only. May image thieves and their entire families drop dead!";
fn default_label()->&'static str { if crate::i18n::current().code().starts_with("zh"){ZH_MARK}else{EN_MARK} }
#[derive(Default)]
pub(super) struct Proof {
    pub(super) open:bool,
    enabled: bool,
    ready: bool,
    style: Style,
    templates: Vec<Style>,
    preview: Option<(Key, TextureHandle)>,
    pending: Option<(Key, Receiver<Result<RgbaImage, String>>)>,
    error: String,
    receipt_paths:Vec<std::path::PathBuf>,
    recent: Option<std::process::Child>,
    pub(super) detail:String,
    #[cfg(target_os = "macos")]
    pub(super) motion: Option<serde_json::Value>,
    pub(super) rename_requested:bool,
    receipt_theme:String,
    template_message: String,
    pub(super) generation: u64,
}
#[derive(PartialEq, Clone)]
struct Key {
    dimensions: (u32, u32),
    style: Style,
}
impl Key {
    fn render(&self, limit: u32) -> Result<RgbaImage, String> {
        if self.style.label.trim().is_empty() {
            return Err(crate::i18n::station("请输入水印文字").into());
        }
        let (w, h) = self.dimensions;
        let scale = (limit as f64 / w.max(h).max(1) as f64).min(1.);
        let size = [w, h].map(|v| (v as f64 * scale).round().max(1.) as u32);
        let mut cmd = exe()?.args(size.map(|n| n.to_string())).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
        let bytes = serde_json::to_vec(&self.style).map_err(|e| e.to_string())?;
        let ok = cmd.stdin.take().ok_or("水印服务不可用")?.write_all(&bytes);
        let out = cmd.wait_with_output().map_err(|e| e.to_string())?;
        if !out.status.success() || ok.is_err() {
            return Err("水印渲染失败".into());
        }
        image::load_from_memory(&out.stdout).map(|img| img.to_rgba8()).map_err(|e| e.to_string())
    }
}
#[cfg(target_os = "macos")]
pub(super) fn motion(app: &PhotocraftApp, archive: bool) -> Value {
    let ctx = app.ctx();
    let window = ctx.content_rect();
    let canvas = app.last_canvas_rect.intersect(window);
    let page = crate::canvas::active_view(app).zip(app.session.active()).map(|(view, st)| {
        use craft::behavior::kurbo::Point;
        let size = st.doc.size;
        egui::Rect::from_two_pos(view.to_screen(Point::new(0., 0.)),
            view.to_screen(Point::new(f64::from(size.width), f64::from(size.height)))).intersect(canvas)
    }).filter(|r| r.is_positive()).unwrap_or(canvas);
    let relative = |r: egui::Rect| {
        let p = r.min - window.min;
        [p.x/window.width(), p.y/window.height(), r.width()/window.width(), r.height()/window.height()]
    };
    let slot = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique("pcs-archive-slot")));
    json!({"page": page.is_positive().then(||relative(page)), "archive":archive, "slot":slot.map(relative)})
}

#[cfg(target_os = "macos")]
pub(super) fn archive_flight(app: &PhotocraftApp, path: &str) {
    let Ok(mut command) = exe() else { return };
    command.env("PCS_MOTION", motion(app, true).to_string()).arg("--archive").arg(path);
    let _ = std::thread::Builder::new().name("archive-flight".into()).spawn(move || { let _ = command.status(); });
}

impl Proof {
    pub(super) fn floating(&mut self, p: &Path) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        let motion = self.motion.take();
        let mut stacking=false;
        if let Some(mut prior) = self.recent.take() {
            if matches!(prior.try_wait(), Ok(None)) {
                stacking=true;
                #[cfg(target_os="macos")]
                {
                    self.receipt_paths.retain(|old|old!=p && old.is_file());
                    self.receipt_paths.push(p.to_owned());
                    let msg=serde_json::to_string(&serde_json::json!({
                        "paths": &self.receipt_paths,
                        "motion": &motion,
                        "detail": &self.detail
                    })).map_err(|e|e.to_string())?;
                    if prior.stdin.as_mut().is_some_and(|pipe|writeln!(pipe,"{msg}").is_ok()){
                        self.recent=Some(prior);
                        self.detail.clear();
                        return Ok(());
                    }
                }
                let _ = prior.kill();
                let _ = prior.wait();
            }
        }
        self.receipt_theme.clear();
        if !stacking {self.receipt_paths.clear();}
        self.receipt_paths.retain(|old|old!=p && old.is_file());
        self.receipt_paths.push(p.to_owned());
        let mut command = exe()?;
        command.env("PCS_FILES",serde_json::to_string(&self.receipt_paths).map_err(|e| e.to_string())?);
        command.env("PCS_ZH",if crate::i18n::current().code().starts_with("zh") {"1"}else{"0"});
        #[cfg(target_os = "macos")]
        if let Some(value) = motion {
            command.env("PCS_MOTION", value.to_string());
        }
        self.recent = Some(command.env("PCS_DETAIL",std::mem::take(&mut self.detail)).arg("--drag").arg(p).stdin(Stdio::piped()).spawn().map_err(|e| e.to_string())?);
        Ok(())
    }
    pub(super) fn tick(&mut self, ctx: &egui::Context) {
        self.init();
        if matches!(self.style.label.as_str(),ZH_MARK|EN_MARK) && self.style.label!=default_label(){
            self.style.label=default_label().to_owned();
            self.generation=self.generation.wrapping_add(1);
            self.error.clear();
        }
        if self.open {
            let mut open=true;
            let mut window = egui::Window::new(crate::i18n::station("审稿水印")).id(egui::Id::new("proof-settings"));
            if let Some(button) = workspace::button_rect(ctx, "studioProof") {
                let size = egui::vec2(382., 440.);
                window = window.default_pos(crate::panel_docking::near_button(button, ctx.content_rect(), size).min);
            }
            window
                .open(&mut open).default_width(366.).vscroll(true).collapsible(false).show(ctx,|ui|self.edit(ui));
            self.open=open;
        }
        if let Some(child)=self.recent.as_mut(){
            if let Ok(Some(status))=child.try_wait(){
                self.rename_requested=status.code()==Some(42);
                self.recent=None;
            }else{
                let theme=ctx.global_style().visuals.window_fill();
                let line=format!("{} {} {}\n",theme.r(),theme.g(),theme.b());
                if line!=self.receipt_theme && let Some(pipe)=child.stdin.as_mut(){
                    let _=pipe.write_all(line.as_bytes());
                    self.receipt_theme=line;
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(130));
            }
        }
        if let Some((key, rx)) = &self.pending {
            match rx.try_recv() {
                Ok(Ok(im)) => {
                    self.preview = Some((key.clone(), pixels::texture(ctx, "proof", &im)));
                    self.error.clear();
                }
                Ok(Err(e)) => self.error = e,
                Err(mpsc::TryRecvError::Disconnected) => self.error = "预览已中断".into(),
                Err(_) => return,
            }
            self.pending = None;
            self.generation = self.generation.wrapping_add(1);
        }
    }
    fn init(&mut self) {
        if self.ready {
            return;
        }
        self.ready = true;
        self.enabled = false;
        self.templates = std::fs::read(config().join("proof.json")).ok().and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default();
        self.templates.truncate(30);
        for s in &mut self.templates {
            s.validate();
        }
        if let Some(t) = self.templates.first() {
            self.style = t.clone();
        }
    }
    fn save(&mut self) {
        if let Err(e) = std::fs::create_dir_all(config()).and_then(|()| std::fs::write(config().join("proof.json"), json!(self.templates).to_string())) {
            self.error = e.to_string();
        }
    }
    pub(super) fn switch(&mut self) {
        self.init();
        self.enabled = !self.enabled;
        self.error.clear();
        self.generation = self.generation.wrapping_add(1);
    }
    pub(super) fn active(&self) -> bool {
        self.enabled
    }
    pub(super) fn edit(&mut self, ui: &mut Ui) {
        self.init();
        let old = (self.enabled, self.style.clone());
        crate::export_dialog::studio::station_check(ui, &mut self.enabled, crate::i18n::station("审稿水印"));
        ui.weak(crate::i18n::station("显示在画布及 F10、F12 成品中。PSD 和单层导出保持原样。"));
        ui.separator();
        ui.strong(crate::i18n::station("内置样式"));
        ui.horizontal_wrapped(|ui| {
            for (i, name) in [crate::i18n::station("极简文字"), crate::i18n::station("审稿条"), crate::i18n::station("月亮与星星"), crate::i18n::station("水波线条"), crate::i18n::station("交付票据"), crate::i18n::station("裁切标记"), crate::i18n::station("轨道印记"), crate::i18n::station("教学样本")].iter().enumerate() {
                if ui.selectable_value(&mut self.style.design, i as u8, *name).changed() {
                    self.enabled = true;
                }
            }
        });
        ui.add(egui::TextEdit::singleline(&mut self.style.label).hint_text(crate::i18n::station("水印文字")).char_limit(90).desired_width(f32::INFINITY));
        ui.horizontal_wrapped(|ui| {
            for (i, t) in [crate::i18n::station("平铺"), crate::i18n::station("居中"), crate::i18n::station("右下角")].into_iter().enumerate() {
                ui.selectable_value(&mut self.style.pattern, i as u8, t);
            }
        });
        ui.horizontal(|ui| {
            for (black, name) in [(false, crate::i18n::station("白字")), (true, crate::i18n::station("黑字"))] {
                if ui.selectable_label(self.style.ink.is_none() && self.style.black == black, name).clicked() {
                    self.style.black = black;
                    self.style.ink = None;
                }
            }
            let mut ink = self.style.ink.unwrap_or(if self.style.black { [0; 3] } else { [255; 3] });
            if ui.color_edit_button_srgb(&mut ink).on_hover_text(crate::i18n::station("自定义水印颜色")).changed() {
                self.style.ink = Some(ink);
            }
        });
        ui.spacing_mut().slider_width = (ui.available_width() - 130.).clamp(68., 280.);
        ui.add(egui::Slider::new(&mut self.style.size, 1.0..=16.).suffix("%").text(crate::i18n::station("字号")));
        ui.add(egui::Slider::new(&mut self.style.strength, 1.0..=100.).suffix("%").text(crate::i18n::station("不透明度")));
        ui.add_enabled(self.style.pattern != 2, egui::Slider::new(&mut self.style.tilt, -75.0..=75.).suffix("°").text(crate::i18n::station("旋转")));
        ui.add_enabled(self.style.pattern == 0, egui::Slider::new(&mut self.style.spacing, 4.0..=60.).text(crate::i18n::station("间距")));
        ui.separator();
        if ui.add_enabled(!self.style.label.trim().is_empty(), egui::Button::new(crate::i18n::station("保存当前样式"))).clicked() {
            self.templates.retain(|s| s != &self.style);
            self.templates.insert(0, self.style.clone());
            self.templates.truncate(30);
            self.save();
        }
        ui.horizontal_wrapped(|ui| {
            let dialog = || rfd::FileDialog::new().add_filter(crate::i18n::station("审稿水印样式"), &["json"]);
            if ui.button(crate::i18n::station("导入样式")).clicked() && let Some(path) = dialog().pick_file() {
                let parsed = std::fs::metadata(&path).ok().filter(|v| v.is_file() && v.len() <= 65536)
                    .and_then(|_| std::fs::read(path).ok())
                    .and_then(|data| serde_json::from_slice::<Style>(&data).ok());
                if let Some(mut style) = parsed.filter(|s| !s.label.trim().is_empty()) {
                    style.validate();
                    self.style = style;
                    self.enabled = true;
                    self.template_message = crate::i18n::station("已载入，点击保存当前样式可留在本机").into();
                } else {
                    self.template_message = crate::i18n::station("无法读取，请选择从这里导出的 JSON 水印样式").into();
                }
            }
            if ui.add_enabled(!self.style.label.trim().is_empty(), egui::Button::new(crate::i18n::station("导出样式"))).clicked()
                && let Some(path) = dialog().set_file_name("审稿水印.json").save_file() {
                self.template_message = if std::fs::write(path, json!(self.style).to_string()).is_ok() {
                    crate::i18n::station("已导出当前样式")
                } else { crate::i18n::station("保存失败，请选择可写入的目录") }.into();
            }
        });
        if !self.template_message.is_empty() { ui.weak(&self.template_message); }
        let mut remove = None;
        for (i, p) in self.templates.iter().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    if ui.small_button("×").on_hover_text(crate::i18n::station("删除样式")).clicked() {
                        remove = Some(i);
                    }
                    if ui.selectable_label(self.style == *p, format!("{}   ·   {:.0}%   /   {:.1}", p.label, p.strength, p.size)).clicked() {
                        self.style = p.clone();
                        self.enabled = true;
                    }
                })
            });
        }
        if let Some(i) = remove {
            self.templates.remove(i);
            self.save();
        }
        if old.0 != self.enabled || old.1 != self.style {
            self.error.clear();
            self.generation = self.generation.wrapping_add(1);
            ui.ctx().request_repaint();
        }
        if !self.error.is_empty() {
            ui.label(&self.error);
        }
    }
    pub(super) fn apply(&self, source: Arc<Document>) -> Result<Arc<Document>, String> {
        if !self.enabled {
            return Ok(source);
        }
        let (w, h) = (source.size.width, source.size.height);
        if u64::from(w) * u64::from(h) > 100_000_000 {
            return Err(crate::i18n::station("审稿水印暂支持一亿像素以内，请缩小图片或关闭水印").into());
        }
        let spec = Key { dimensions: (w, h), style: self.style.clone() };
        let image = spec.render(8192)?;
        let image = if image.dimensions() != (w, h) { image::imageops::resize(&image, w, h, image::imageops::FilterType::Triangle) } else { image };
        let layer = pixels::raster(&source, source.bounds(), &image, crate::i18n::station("审稿水印"))?;
        let mut doc = source.as_ref().clone();
        doc.layers.push(layer);
        Ok(Arc::new(doc))
    }
}
pub(crate) fn key(app: &PhotocraftApp) -> u64 {
    app.delivery.proof.generation
}
pub(crate) fn shapes(app: &mut PhotocraftApp, ctx: &egui::Context, view: &craft::behavior::CanvasView, idx: usize) -> Option<egui::Shape> {
    let proof = &mut app.delivery.proof;
    if !proof.enabled || proof.style.label.trim().is_empty() {
        return None;
    }
    let size = app.session.documents().get(idx)?.doc.size;
    let key = Key { dimensions: (size.width, size.height), style: proof.style.clone() };
    let Some((_, texture)) = proof.preview.as_ref().filter(|(k, _)| k == &key) else {
        if proof.pending.is_none() && proof.error.is_empty() {
            let ctx = ctx.clone();
            let (tx, rx) = mpsc::channel();
            proof.pending = Some((key.clone(), rx));
            std::thread::spawn(move || {
                let _ = tx.send(key.render(2048));
                ctx.request_repaint();
            });
        }
        return None;
    };
    let mut mesh = egui::Mesh::with_texture(texture.id());
    for (x, y) in [(0., 0.), (1., 0.), (1., 1.), (0., 1.)] {
        let p = craft::behavior::kurbo::Point::new(x * f64::from(size.width), y * f64::from(size.height));
        mesh.vertices.push(egui::epaint::Vertex { pos: view.to_screen(p), uv: egui::pos2(x as f32, y as f32), color: egui::Color32::WHITE });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    Some(egui::Shape::mesh(mesh))
}
