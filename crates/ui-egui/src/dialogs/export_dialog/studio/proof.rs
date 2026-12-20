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
    pattern: u8,
    spacing: f32,
}
impl Default for Style {
    fn default() -> Self {
        Self { design: 0, label: "仅供审稿".into(), size: 4.5, tilt: 28., strength: 36., black: false, pattern: 0, spacing: 16. }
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
#[derive(Default)]
pub(super) struct Proof {
    enabled: bool,
    ready: bool,
    style: Style,
    templates: Vec<Style>,
    preview: Option<(Key, TextureHandle)>,
    pending: Option<(Key, Receiver<Result<RgbaImage, String>>)>,
    error: String,
    recent: Option<std::process::Child>,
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
            return Err("请输入水印文字".into());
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
impl Proof {
    pub(super) fn floating(&mut self, p: &Path) -> Result<(), String> {
        if let Some(mut prior) = self.recent.take() {
            if matches!(prior.try_wait(), Ok(None)) {
                let _ = prior.kill();
                let _ = prior.wait();
            }
        }
        self.recent = Some(exe()?.arg("--drag").arg(p).spawn().map_err(|e| e.to_string())?);
        Ok(())
    }
    pub(super) fn tick(&mut self, ctx: &egui::Context) {
        if let Some(child) = self.recent.as_mut()
            && child.try_wait().ok().flatten().is_some()
        {
            self.recent = None;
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
        ui.checkbox(&mut self.enabled, "审稿水印");
        ui.weak("显示在画布及 F10、F12 成品中。PSD 和单层导出保持原样。");
        ui.separator();
        ui.strong("内置样式");
        ui.horizontal_wrapped(|ui| {
            for (i, name) in ["极简文字", "审稿条", "月亮与星星", "水波线条", "交付票据", "裁切标记", "轨道印记", "教学样本"].iter().enumerate() {
                if ui.selectable_value(&mut self.style.design, i as u8, *name).changed() {
                    self.enabled = true;
                }
            }
        });
        ui.add(egui::TextEdit::singleline(&mut self.style.label).hint_text("水印文字").char_limit(90).desired_width(f32::INFINITY));
        ui.horizontal_wrapped(|ui| {
            for (i, t) in ["平铺", "居中", "右下角"].into_iter().enumerate() {
                ui.selectable_value(&mut self.style.pattern, i as u8, t);
            }
        });
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.style.black, false, "白字");
            ui.selectable_value(&mut self.style.black, true, "黑字");
        });
        ui.spacing_mut().slider_width = (ui.available_width() - 130.).clamp(68., 280.);
        ui.add(egui::Slider::new(&mut self.style.size, 1.0..=16.).suffix("%").text("字号"));
        ui.add(egui::Slider::new(&mut self.style.strength, 1.0..=100.).suffix("%").text("不透明度"));
        ui.add_enabled(self.style.pattern != 2, egui::Slider::new(&mut self.style.tilt, -75.0..=75.).suffix("°").text("旋转"));
        ui.add_enabled(self.style.pattern == 0, egui::Slider::new(&mut self.style.spacing, 4.0..=60.).text("间距"));
        ui.separator();
        if ui.add_enabled(!self.style.label.trim().is_empty(), egui::Button::new("保存当前样式")).clicked() {
            self.templates.retain(|s| s != &self.style);
            self.templates.insert(0, self.style.clone());
            self.templates.truncate(30);
            self.save();
        }
        let mut remove = None;
        for (i, p) in self.templates.iter().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    if ui.small_button("×").on_hover_text("删除样式").clicked() {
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
            return Err("审稿水印暂支持一亿像素以内，请缩小图片或关闭水印".into());
        }
        let spec = Key { dimensions: (w, h), style: self.style.clone() };
        let image = spec.render(8192)?;
        let image = if image.dimensions() != (w, h) { image::imageops::resize(&image, w, h, image::imageops::FilterType::Triangle) } else { image };
        let layer = pixels::raster(&source, source.bounds(), &image, "审稿水印")?;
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
