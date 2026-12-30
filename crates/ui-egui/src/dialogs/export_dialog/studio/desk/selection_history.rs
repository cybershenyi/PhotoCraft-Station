use super::*;
use photocraft_geom::Size;
use photocraft_raster::Surface;
#[derive(Default)]
pub(super) struct History {
    size: Size,
    masks: Vec<Surface>,
    cursor: usize,
    selected: Option<u64>,
}

impl History {
    fn record(&mut self, size: Size, mask: Option<&Surface>) {
        if self.size != size {
            *self = Self { size, ..Self::default() };
        }
        let generation = mask.map(Surface::generation);
        if generation == self.selected {
            return;
        }
        self.selected = generation;
        let Some(mask) = mask else {
            return;
        };
        if let Some(i) = self.masks.iter().position(|m| m.generation() == mask.generation()) {
            self.cursor = i;
        } else {
            if self.masks.len() == 12 {
                self.masks.remove(0);
            }
            self.cursor = self.masks.len();
            self.masks.push(mask.clone());
        }
    }
    fn next(&self, direction: isize) -> usize {
        (self.cursor as isize + direction).rem_euclid(self.masks.len() as isize) as usize
    }
}

impl Desk {
    pub(super) fn remember_selection(&mut self, app: &PhotocraftApp) {
        self.history.retain(|id, _| app.session.documents().iter().any(|st| st.doc.id.0 == *id));
        if let Some(st) = app.session.active() {
            self.history.entry(st.doc.id.0).or_default().record(st.doc.size, st.doc.selection.as_ref());
        }
    }

    pub(super) fn history_buttons(&mut self, app: &mut PhotocraftApp, ui: &mut Ui) {
        let Some(st) = app.session.active() else { return };
        let Some(h) = self.history.get_mut(&st.doc.id.0) else { return };
        if h.masks.is_empty() || h.size != st.doc.size {
            return;
        }
        let zh = crate::i18n::current().code().starts_with("zh");
        let mut direction = 0;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(h.masks.len() > 1 || h.selected.is_none(), |ui| {
                if ui.small_button("‹").on_hover_text(if zh { "上一个选区" } else { "Previous selection" }).clicked() {
                    direction = -1
                }
                ui.label(format!("{} / {}", h.cursor + 1, h.masks.len()));
                if ui.small_button("›").on_hover_text(if zh { "下一个选区" } else { "Next selection" }).clicked() {
                    direction = 1
                }
            });
        });
        if direction != 0 {
            let index = h.next(direction);
            match pixels::select(app, h.masks[index].clone(), false) {
                Ok(()) => {
                    h.cursor = index;
                    self.preview = Default::default();
                    ui.ctx().request_repaint();
                }
                Err(e) => self.message = e,
            }
        }
    }
}
