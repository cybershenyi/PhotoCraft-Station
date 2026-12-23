use super::*;
use photocraft_doc::LayerId;
use photocraft_engine::layer_label_cmds::{CHATGPT_GREEN, parse_rgb};

#[derive(Default)]
pub(crate) struct Labels {
    pub(crate) palette: Vec<[u8; 3]>,
    pending: Option<Picker>,
}

struct Picker {
    doc: u64,
    rows: Vec<LayerId>,
    color: egui::Color32,
    hex: String,
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

impl Labels {
    pub(super) fn load(&mut self) {
        self.palette = vec![CHATGPT_GREEN];
        if let Some(saved) = std::fs::read(config().join("layer-labels.json")).ok().and_then(|data| serde_json::from_slice::<Vec<[u8; 3]>>(&data).ok()) {
            for rgb in saved {
                if !self.palette.contains(&rgb) {
                    self.palette.push(rgb);
                }
            }
        }
    }
    pub(crate) fn open(&mut self, doc: u64, rows: Vec<LayerId>) {
        let [r, g, b] = CHATGPT_GREEN;
        self.pending = Some(Picker { doc, rows, color: egui::Color32::from_rgb(r, g, b), hex: hex(CHATGPT_GREEN) });
    }
    fn remember(&mut self, rgb: [u8; 3]) -> std::io::Result<()> {
        if self.palette.contains(&rgb) {
            return Ok(());
        }
        self.palette.push(rgb);
        let temp = config().join(format!("layer-labels.{}.tmp", std::process::id()));
        std::fs::create_dir_all(config())?;
        std::fs::write(&temp, json!(self.palette).to_string())?;
        std::fs::rename(temp, config().join("layer-labels.json"))
    }
}
pub(super) fn show(app: &mut PhotocraftApp, ctx: &egui::Context) {
    use egui::widgets::color_picker::{Alpha, color_picker_color32};
    let Some(mut p) = app.delivery.labels.pending.take() else { return };
    let Some(st) = app.session.active() else { return };
    if st.doc.id.0 != p.doc || (p.rows.len() > 1 && st.selected_layers() != p.rows) {
        return;
    }
    let zh = crate::i18n::current().code().starts_with("zh");
    let mut confirm = None;
    let response = egui::Modal::new(egui::Id::unique("station-label-picker")).show(ctx, |ui| {
        ui.set_width(260.);
        ui.heading(if zh { "添加自定义颜色" } else { "Add custom color" });
        if color_picker_color32(ui, &mut p.color, Alpha::Opaque) {
            p.hex = hex([p.color.r(), p.color.g(), p.color.b()]);
        }
        ui.horizontal(|ui| {
            ui.label("HEX");
            ui.text_edit_singleline(&mut p.hex);
        });
        let rgb = parse_rgb(&format!("#{}", p.hex.trim().strip_prefix('#').unwrap_or(p.hex.trim())));
        if let Some([r, g, b]) = rgb {
            p.color = egui::Color32::from_rgb(r, g, b);
        }
        ui.horizontal(|ui| {
            if ui.button(if zh { "取消" } else { "Cancel" }).clicked() {
                ui.close();
            }
            if ui.add_enabled(rgb.is_some(), egui::Button::new(if zh { "添加并应用" } else { "Add and apply" })).clicked() {
                confirm = rgb;
            }
        });
    });
    if let Some(rgb) = confirm {
        let params = if p.rows.len() == 1 { json!({"color":hex(rgb),"layer":p.rows[0].0}) } else { json!({"color":hex(rgb)}) };
        if let Err(e) = app.run("layer.setLabelColor", params).and_then(|_| app.delivery.labels.remember(rgb).map_err(|e| e.to_string())) {
            app.ui.status = e;
            app.ui.status_error = true;
        }
    } else if !response.should_close() {
        app.delivery.labels.pending = Some(p);
    }
}
