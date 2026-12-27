use crate::i18n::station;
use super::*;
use image::{Rgba, RgbaImage, imageops};

const STYLES: [&str; 9] = ["高斯模糊", "马赛克", "磨砂玻璃", "笑脸贴纸", "蜡笔涂鸦", "墨镜贴纸", "猫咪贴纸", "波点", "纯色遮挡"];

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Style {
    mode: usize,
    size: u32,
    grain: u32,
    scale: u32,
    color: [u8; 3],
    ink: [u8; 3],
}
impl Default for Style {
    fn default() -> Self {
        Self { mode: 0, size: 16, grain: 22, scale: 85, color: [255, 203, 82], ink: [45, 32, 58] }
    }
}
impl Style {
    pub(super) fn read() -> Self {
        let mut s: Self = std::fs::read(config().join("redaction.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        s.mode = s.mode.min(STYLES.len() - 1);
        s.size = s.size.clamp(2, 128);
        s.scale = s.scale.clamp(25, 100);
        s.grain = s.grain.min(80);
        s
    }
    fn render(&self, pic: &RgbaImage) -> RgbaImage {
        let (w, h) = pic.dimensions();
        let block = self.size;
        if self.mode == 1 {
            let small = imageops::resize(pic, (w / block).max(1), (h / block).max(1), imageops::FilterType::Triangle);
            return imageops::resize(&small, w, h, imageops::FilterType::Nearest);
        }
        if self.mode == 0 || self.mode == 2 {
            let mut out = imageops::blur(pic, block as f32 * 0.65);
            if self.mode == 2 {
                for (x, y, p) in out.enumerate_pixels_mut() {
                    let noise = ((x.wrapping_mul(73856093) ^ y.wrapping_mul(19349663)) % (2 * self.grain + 1)) as i16 - self.grain as i16;
                    for c in &mut p.0[..3] {
                        *c = (i16::from(*c) + noise).clamp(0, 255) as u8;
                    }
                }
            }
            return out;
        }
        let paper = self.color;
        let ink = self.ink;
        let unit = w.min(h) as f32 * self.scale as f32 / 200.;
        let b = block as f32;
        // The decorative modes are opaque, including between individual strokes.
        RgbaImage::from_fn(w, h, |x, y| {
            let u = x as f32 + 0.5;
            let v = y as f32 + 0.5;
            let a = ((u - w as f32 * 0.5) / unit).abs();
            let t = (v - h as f32 * 0.5) / unit;
            let dot = |cx: f32, cy: f32, r: f32| (a - cx).powi(2) + (t - cy).powi(2) < r * r;
            let rgb = match self.mode {
                8 => paper,
                7 => {
                    if ((u / b + 0.5 * (v / b).floor()).fract() - 0.5).hypot((v / b).fract() - 0.5) < 0.27 {
                        ink
                    } else {
                        paper
                    }
                }
                4 => {
                    let wobble = 0.16 * (u / b * 0.73).sin() + 0.045 * (u / b * 2.3).cos();
                    let grain = ((x.wrapping_mul(73856093) ^ y.wrapping_mul(19349663)) % 97) as f32 / 97.;
                    if (v / b + u / b * 0.38 + wobble).rem_euclid(1.) < 0.63 + 0.16 * grain && grain > 0.04 { ink } else { paper }
                }
                _ => {
                    let radius = a.hypot(t);
                    let ear = self.mode == 6 && t < -0.35 && (a - 0.64).abs() < 0.36 * (t + 1.12);
                    let smile = (t - 0.40 + 0.82 * a * a).abs() < 0.055 && a < 0.44;
                    let shades = self.mode == 5 && ((t + 0.24).abs() < 0.055 && a < 0.82 || (a - 0.40).abs() < 0.32 && t > -0.24 && dot(0.40, -0.24, 0.34));
                    if radius > 1.0 && !ear {
                        ink
                    } else if radius > 0.91 && !ear {
                        [255, 252, 241]
                    } else if shades || smile || (self.mode != 5 && ((a - 0.35) * 1.55).hypot(t + 0.16) < 0.125) {
                        ink
                    } else if dot(0.58, 0.13, 0.105) {
                        [255, 119, 117]
                    } else if self.mode == 6 && t > 0. && t < 0.14 && a < 0.14 - t {
                        ink
                    } else {
                        paper
                    }
                }
            };
            Rgba([rgb[0], rgb[1], rgb[2], 255])
        })
    }
}

pub(super) fn apply(app: &mut PhotocraftApp, s: &Style) -> Result<(), String> {
    let st = app.session.active().ok_or("请先打开文档")?;
    let mask = st.doc.selection.clone().ok_or("先框选要打码的区域")?;
    let r = pixels::bounds(&st.doc)?;
    let pic = s.render(&pixels::snapshot(&st.doc, None, r)?);
    pixels::place(app, r, &pic, station(STYLES[s.mode]), Some(mask))?;
    Ok(())
}

pub(super) fn show(app: &mut PhotocraftApp, ctx: &egui::Context) {
    if app.delivery.workspace.redact_open { settings(app, ctx, &config()); }
    if let Some(error) = &app.delivery.workspace.redact_error {
        let mut open = true;
        let mut window = egui::Window::new(station("一键打码")).id(egui::Id::new("redaction-notice"));
        if let Some(button) = workspace::button_rect(ctx, "redact") {
            let rect = crate::panel_docking::near_button(button, ctx.content_rect(), egui::vec2(300., 104.));
            window = window.default_pos(rect.min);
        }
        let response = window.open(&mut open).default_width(284.).resizable(false).collapsible(false).show(ctx, |ui| {
            super::utility_escape(ui);
            ui.label(station(error));
        });
        if !open || response.is_some_and(|r| r.response.should_close()) {
            app.delivery.workspace.redact_error = None;
        }
    }
}

fn settings(app: &mut PhotocraftApp, ctx: &egui::Context, dir: &Path) {
    let mut s = app.delivery.workspace.redact_style.clone();
    let mut open = true;
    let mut run = false;
    let mut window = egui::Window::new(station("一键打码设置")).id(egui::Id::unique("station-redact-settings"));
    if let Some(button) = app.delivery.workspace.redact_anchor.or_else(|| workspace::button_rect(ctx, "redact")) {
        let rect = crate::panel_docking::near_button(button, ctx.content_rect(), egui::vec2(298., 334.));
        window = window.default_pos(rect.min);
    }
    window.open(&mut open).resizable(false).collapsible(false).show(ctx, |ui| {
        super::utility_escape(ui);
        egui::Grid::new("privacy-styles").num_columns(3).show(ui, |ui| {
            for (i, label) in STYLES.iter().enumerate() {
                ui.selectable_value(&mut s.mode, i, station(label));
                if i % 3 == 2 {
                    ui.end_row();
                }
            }
        });
        ui.separator();
        if matches!(s.mode, 0 | 1 | 2 | 4 | 7) {
            let label = match s.mode {
                1 => "色块大小",
                4 => "笔触间距",
                7 => "波点间距",
                _ => "模糊强度",
            };
            ui.add(egui::Slider::new(&mut s.size, 2..=128).text(station(label)).suffix(" px"));
        }
        if s.mode == 2 {
            ui.add(egui::Slider::new(&mut s.grain, 0..=80).text(station("颗粒强度")));
        }
        if matches!(s.mode, 3 | 5 | 6) {
            ui.add(egui::Slider::new(&mut s.scale, 25..=100).text(station("贴纸大小")).suffix("%"));
        }
        if s.mode >= 3 {
            ui.horizontal(|ui| {
                ui.label(station("底色"));
                ui.color_edit_button_srgb(&mut s.color);
                if s.mode != 8 {
                    ui.label(station("图案"));
                    ui.color_edit_button_srgb(&mut s.ink);
                }
            });
        }
        let key = egui::Id::unique("station.redact.sample");
        let prev = ctx.data(|d| d.get_temp::<(Style, egui::TextureHandle)>(key));
        let texture = if let Some((old, tex)) = prev
            && old == s
        {
            tex
        } else {
            let base = RgbaImage::from_fn(252, 92, |x, y| if (x + y) / 18 % 2 == 0 { Rgba([43, 78, 152, 255]) } else { Rgba([242, 167, 100, 255]) });
            let tex = pixels::texture(ctx, "打码示例", &s.render(&base));
            ctx.data_mut(|d| d.insert_temp(key, (s.clone(), tex.clone())));
            tex
        };
        ui.image((texture.id(), egui::vec2(252., 92.)));
        ui.weak(station("效果示例 · 敏感信息建议使用纯色遮挡"));
        ui.horizontal(|ui| {
            if ui.button(station("重置")).clicked() {
                s = Style::default();
            }
            run = ui.button(station("应用到选区")).clicked();
        });
    });
    app.delivery.workspace.redact_open = open;
    if s != app.delivery.workspace.redact_style {
        let write = std::fs::create_dir_all(dir)
            .and_then(|_| std::fs::write(dir.join("redaction.json"), serde_json::to_vec(&s)?));
        if let Err(error) = write {
            app.delivery.workspace.redact_error = Some(format!("{} · {error}", station("打码设置保存失败")));
            return;
        }
        app.delivery.workspace.redact_style = s.clone();
    }
    if run {
        match apply(app, &s) {
            Ok(()) => {
                app.delivery.workspace.redact_error = None;
                app.delivery.workspace.redact_open = false;
            }
            Err(error) => app.delivery.workspace.redact_error = Some(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn redaction_styles_cover_private_content() {
        let blank = RgbaImage::new(47, 21);
        for mode in 0..STYLES.len() {
            let s = Style { mode, ..Default::default() };
            let rendered = s.render(&blank);
            assert_eq!(rendered.dimensions(), blank.dimensions());
            if mode >= 3 {
                assert!(rendered.pixels().all(|p| p[3] == 255));
            }
        }
    }
}

#[test]
fn right_click_opens_and_persists_without_applying() {
    use egui_kittest::kittest::Queryable;
    let dir = std::env::temp_dir().join(format!("pcs-redact-{}", std::process::id()));
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width": 120, "height": 120})).unwrap();
    let revision = app.session.active().unwrap().revision;
    let ctx = app.ctx().clone();
    let mut h = egui_kittest::Harness::builder().allow_missing_glyphs().with_context(ctx.clone())
        .with_size(egui::vec2(1500.,680.)).build_ui_state(|ui, app: &mut Box<PhotocraftApp>| {
            let mut bar = workspace::Shortcuts::new(app,ui);
            ui.horizontal(|ui| bar.draw(ui));
            bar.finish(app,ui);
            if app.delivery.workspace.redact_open { settings(app, ui.ctx(), &dir); }
        },app);
    h.run_steps(3);
    h.get_by_label(crate::i18n::station("一键打码")).click_button(egui::PointerButton::Secondary);
    h.run_steps(5);
    assert!(h.state().delivery.workspace.redact_open);
    for visuals in [egui::Visuals::light(), egui::Visuals::dark()] {
        ctx.set_visuals(visuals);
        h.run_steps(3);
        h.get_by_label(station("波点")).click();
        h.run_steps(3);
        let saved: Style = serde_json::from_slice(&std::fs::read(dir.join("redaction.json")).unwrap()).unwrap();
        assert_eq!(STYLES[saved.mode], "波点");
        h.get_by_label(station("重置")).click();
        h.run_steps(3);
        let saved: Style = serde_json::from_slice(&std::fs::read(dir.join("redaction.json")).unwrap()).unwrap();
        assert_eq!(STYLES[saved.mode], "高斯模糊");
        assert_eq!(h.state().session.active().unwrap().revision, revision);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn station_toolbar_popups_follow_buttons_and_allow_dragging() {
    use egui::{Event, Id, Modifiers, PointerButton, vec2};
    use egui_kittest::kittest::Queryable;
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width": 120, "height": 120})).unwrap();
    let ctx = app.ctx().clone();
    let mut h = egui_kittest::Harness::builder().allow_missing_glyphs().with_context(ctx.clone())
        .with_size(vec2(1560., 840.)).build_ui_state(|ui, app: &mut Box<PhotocraftApp>| {
            let mut bar = workspace::Shortcuts::new(app, ui);
            ui.horizontal(|ui| { ui.add_space(320.); bar.draw(ui); });
            bar.finish(app, ui);
            show(app, ui.ctx());
            app.delivery.proof.tick(ui.ctx());
        }, app);
    for (button, label, id) in [("redact", "一键打码", "redaction-notice"), ("studioProof", "审稿水印设置", "proof-settings")] {
        h.run_steps(4);
        let anchor = workspace::button_rect(&ctx, button).unwrap();
        h.get_by_label(station(label)).click();
        h.run_steps(5);
        let bounds = || ctx.memory(|m| m.area_rect(Id::new(id))).unwrap();
        let rect = bounds();
        assert!((rect.top() - anchor.bottom()).abs() < 12. && rect.x_range().contains(anchor.center().x), "{rect:?} vs {anchor:?}");
        for (theme, name) in [(egui::Visuals::light(), "light"), (egui::Visuals::dark(), "dark")] {
            ctx.set_visuals(theme);
            h.run_steps(3);
            if let Ok(dir) = std::env::var("PCS_SCREENSHOTS") {
                h.render().unwrap().save(format!("{dir}/{id}-{name}.png")).unwrap();
            }
        }
        let start = rect.center_top() + vec2(0., 16.);
        h.event(Event::PointerMoved(start));
        h.run_steps(1);
        h.event(Event::PointerButton { pos: start, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        h.run_steps(1);
        for i in 1..=8 {
            h.event(Event::PointerMoved(start + vec2(0., 10. * i as f32)));
            h.run_steps(1);
        }
        h.event(Event::PointerButton { pos: start + vec2(0., 80.), button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        h.run_steps(2);
        assert!(bounds().top() > rect.top() + 40.);
        h.state_mut().delivery.workspace.redact_error = None;
    }
}
