use super::{PhotocraftApp, config};
use egui::{ColorImage, TextureHandle, vec2};
use std::{
    path::Path,
    sync::mpsc::{self, Receiver},
};

#[derive(Default)]
pub(crate) struct LastSaved {
    path: Option<String>,
    texture: Option<TextureHandle>,
    pending: Option<Receiver<Option<ColorImage>>>,
    version: u64,
    loaded: bool,
}

impl LastSaved {
    pub(crate) fn version(&self) -> u64 {
        self.version
    }

    pub(crate) fn matches(&self, path: &str) -> bool {
        self.path.as_deref() == Some(path)
    }

    pub(crate) fn remember(&mut self, path: &str) {
        if !project(path) {
            return;
        }
        if !cfg!(test) && std::fs::create_dir_all(config()).is_ok() {
            let _ = std::fs::write(config().join("last-saved-psd"), path);
        }
        self.load(Some(path.to_owned()));
    }

    pub(crate) fn clear(&mut self) {
        if !cfg!(test) {
            let _ = std::fs::remove_file(config().join("last-saved-psd"));
        }
        self.load(None);
    }

    fn load(&mut self, path: Option<String>) {
        self.loaded = true;
        self.version = self.version.wrapping_add(1);
        self.texture = None;
        self.pending = None;
        self.path = path.clone();
        if let Some(path) = path {
            // A new receiver on every save discards late results even for the same filename.
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            let _ = std::thread::Builder::new().name("saved-psd-preview".into()).spawn(move || {
                let image = std::fs::metadata(&path).ok().and_then(|m| crate::home_recent_ui::load_thumbnail_image_bounded(&path, m.len()));
                let _ = tx.send(image);
            });
        }
    }

    pub(super) fn tick(&mut self, ctx: &egui::Context, enabled: bool) {
        if !enabled {
            if !self.loaded || self.path.is_some() {
                self.clear();
            }
            return;
        }
        if !self.loaded {
            let stored = (!cfg!(test)).then(|| std::fs::read_to_string(config().join("last-saved-psd")).ok()).flatten();
            self.load(stored.filter(|path| project(path)));
            ctx.request_repaint();
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
                result => {
                    self.pending = None;
                    self.texture = result.ok().flatten().map(|image| ctx.load_texture("last-saved-psd", image, egui::TextureOptions::LINEAR));
                    self.version = self.version.wrapping_add(1);
                    ctx.request_repaint();
                }
            }
        }
    }

    pub(crate) fn rail_height(&self, width: f32) -> f32 {
        if self.path.is_none() { return 0.; }
        (width - 8.).clamp(22., 68.) + if width >= 62. { 46. } else { 12. }
    }

    pub(crate) fn rail_button(&self, ui: &mut egui::Ui, area: egui::Rect, enabled: bool) -> bool {
        let Some(path) = &self.path else { return false };
        let rect = area.shrink(2.);
        let response = ui.interact(rect, ui.scope_id().with("recent-psd"), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
        let style = ui.style().interact(&response);
        let painter = ui.painter_at(rect);
        if enabled && response.hovered() {
            painter.rect_filled(rect, 4., style.weak_bg_fill);
        }
        let wide = area.width() >= 62.;
        let side = (area.width() - 8.).clamp(1., 68.).min(rect.height());
        let center = rect.center_top() + vec2(0., side * 0.5 + 3.);
        #[cfg(target_os = "macos")]
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("pcs-archive-slot"), egui::Rect::from_center_size(center, vec2(side, side))));
        if let Some(tex) = &self.texture {
            let size = tex.size_vec2();
            let fit = egui::Rect::from_center_size(center, size * (side / size.max_elem()));
            painter.image(tex.id(), fit, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)), egui::Color32::WHITE);
        } else {
            painter.text(center, egui::Align2::CENTER_CENTER, "PSD", egui::FontId::proportional(10.), style.text_color());
        }
        if wide {
            painter.text(rect.center_bottom() - vec2(0., 3.), egui::Align2::CENTER_BOTTOM, "最近保存的\nPSD", egui::FontId::proportional(10.), style.text_color());
        }
        if !enabled { return false; }
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        response
            .on_hover_ui(|ui| {
                if let Some(tex) = &self.texture {
                    let size = tex.size_vec2();
                    ui.image((tex.id(), size * (144. / size.max_elem())));
                }
                ui.label("最近保存的 PSD · 点击打开");
                ui.label(path.as_str());
            })
            .clicked()
    }
}

pub(super) fn project(path: &str) -> bool {
    Path::new(path).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("psd") || ext.eq_ignore_ascii_case("psb"))
}

pub(crate) fn reopen(app: &mut PhotocraftApp) {
    if let Some(path) = app.delivery.last_saved.path.clone() {
        match app.open_path(&path) {
            Ok(warnings) => app.ui.status = warnings.join(" / "),
            Err(error) => {
                app.ui.status = error;
                app.ui.status_error = true;
            }
        }
    }
}

#[cfg(test)]
#[test]
fn project_formats_only() {
    assert!(project("sample.PSD") && project("test.psb"));
    assert!(!project("sample.psd.jpg") && !project("test.png"));
}
