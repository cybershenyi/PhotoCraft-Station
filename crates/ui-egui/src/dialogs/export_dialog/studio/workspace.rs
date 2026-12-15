use super::*;
use egui::{Button, ColorImage, TextureHandle, Ui, UiBuilder, vec2};
use std::sync::mpsc::{Receiver, TryRecvError};

type Stamp = (u64, u64);
struct Preview {
    stamp: Stamp,
    texture: TextureHandle,
}
struct Pin {
    key: u64,
    name: String,
    image: TextureHandle,
    zoom: f32,
}
#[derive(Default)]
pub(super) struct Workspace {
    rail: bool,
    large: bool,
    icons: Vec<TextureHandle>,
    thumbs: HashMap<u64, Preview>,
    pending: Option<(Stamp, Receiver<ColorImage>)>,
    pins: Vec<Pin>,
    serial: u64,
    waiting: Option<(String, Receiver<ColorImage>)>,
}
fn snapshot(doc: Arc<Document>, size: u32, ctx: &egui::Context) -> Receiver<ColorImage> {
    let (tx, rx) = std::sync::mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let img = photocraft_compose::thumbnail(&doc, size);
        let _ = tx.send(ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.pixels));
        ctx.request_repaint();
    });
    rx
}
impl Workspace {
    fn persist(&self) {
        let _ = std::fs::create_dir_all(config()).and_then(|_| std::fs::write(config().join("workspace.json"), json!([self.rail, self.large]).to_string()));
    }
    pub(super) fn load(&mut self) {
        if let Some([rail, large]) = std::fs::read(config().join("workspace.json")).ok().and_then(|b| serde_json::from_slice::<[bool; 2]>(&b).ok()) {
            self.rail = rail;
            self.large = large;
        }
    }
    fn icons(&mut self, ui: &Ui) {
        if !self.icons.is_empty() {
            return;
        }
        for bytes in [include_bytes!("icons/onestep.png").as_slice(), include_bytes!("icons/poker-dealer.png"), include_bytes!("icons/bigbang.png")] {
            if let Ok(pic) = image::load_from_memory(bytes) {
                let pic = pic.thumbnail(56, 56).to_rgba8();
                self.icons.push(ui.ctx().load_texture(
                    "workspace",
                    ColorImage::from_rgba_unmultiplied([pic.width() as usize, pic.height() as usize], &pic),
                    Default::default(),
                ));
            }
        }
    }
    fn button(&self, ui: &mut Ui, n: usize, text: &str, selected: bool) -> bool {
        let image = self.icons.get(n).map(|t| egui::Image::new((t.id(), vec2(19., 19.))));
        ui.add(Button::opt_image_and_text(image, Some(text.into())).selected(selected)).clicked()
    }
    pub(super) fn pins(&mut self, ctx: &egui::Context) {
        if let Some((name, rx)) = &self.waiting {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            match rx.try_recv() {
                Ok(img) => {
                    self.serial += 1;
                    self.pins.push(Pin { key: self.serial, name: name.clone(), image: ctx.load_texture("reference", img, Default::default()), zoom: 1. });
                    self.waiting = None;
                }
                Err(TryRecvError::Disconnected) => self.waiting = None,
                _ => {}
            }
        }
        self.pins.retain_mut(|pin| {
            let mut keep = true;
            egui::Window::new(format!("图钉 · {}", pin.name))
                .id(egui::Id::unique(("reference", pin.key)))
                .open(&mut keep)
                .default_width(300.)
                .default_height(250.)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        if ui.button("−").clicked() {
                            pin.zoom = (pin.zoom / 1.25).max(0.25)
                        }
                        if ui.button("适合").clicked() {
                            pin.zoom = 1.
                        }
                        if ui.button("+").clicked() {
                            pin.zoom = (pin.zoom * 1.25).min(8.)
                        }
                        ui.weak("固定快照");
                    });
                    let size = pin.image.size_vec2();
                    let rect = ui.available_size().max(vec2(160., 100.));
                    let scale = (rect.x / size.x).min(rect.y / size.y) * pin.zoom;
                    egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                        ui.image((pin.image.id(), size * scale));
                    });
                });
            keep
        });
    }
}
fn show_tool(app: &mut PhotocraftApp, screen: usize) {
    app.delivery.visible = !app.delivery.visible || app.delivery.screen != screen;
    app.delivery.screen = screen;
}
pub(crate) fn layers(app: &mut PhotocraftApp, ui: &mut Ui) {
    if app.session.active().is_none() || ui.available_height() < 155. || ui.available_width() < 185. {
        return;
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        if ui.button("自动布局").on_hover_text("Shift + A").clicked() {
            app.delivery.message = app.run("layer.flow", json!({})).err().unwrap_or_default();
        }
        if ui.button("调色").on_hover_text("创建调色大师").clicked() {
            app.delivery.mix = true;
        }
        if ui.button("整理").on_hover_text("预览并批量修改图层名称").clicked() {
            show_tool(app, 4)
        }
    });
}
fn toolbar(app: &mut PhotocraftApp, ui: &mut Ui) {
    let mut page = None;
    let mut send = None;
    let mut manual = false;
    let d = &mut app.delivery;
    let w = &mut d.workspace;
    w.icons(ui);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 5.;
        ui.spacing_mut().button_padding = vec2(7., 4.);
        if w.button(ui, 0, "OneStep", w.rail) {
            w.rail = !w.rail;
            w.persist()
        }
        if ui
            .add_enabled(w.waiting.is_none() && w.pins.len() < 8, Button::new(if w.waiting.is_some() { "固定中…" } else { "图钉" }))
            .on_hover_text("固定当前画面，可跨文档查看，最多八张")
            .clicked()
            && let Some(st) = app.session.active()
        {
            w.waiting = Some((st.doc.name.clone(), snapshot(st.doc.clone(), 1280, ui.ctx())));
        }
        if w.button(ui, 1, "发牌手", d.visible && d.screen == 2) {
            page = Some(2)
        }
        if w.button(ui, 2, "大爆炸", d.visible && d.screen == 5) {
            page = Some(5)
        }
        let timer = d
            .expiry
            .map(|end| {
                let t = end.saturating_duration_since(std::time::Instant::now()).as_secs();
                format!("{:02}:{:02}", t / 60, t % 60)
            })
            .unwrap_or_else(|| "计时".to_owned());
        if ui.button(timer).on_hover_text("番茄钟、记账与环境声").clicked() {
            page = Some(3)
        }
        ui.separator();
        if ui.button("保存导出关闭  F10").clicked() {
            send = Some(true)
        }
        if ui.button("导出…").on_hover_text("打开 PhotoCraft 导出预览").clicked() {
            manual = true
        }
        if ui.button("快速导出  F12").clicked() {
            send = Some(false)
        }
        if ui.button("交付设置").clicked() {
            page = Some(1)
        }
        if ui.button("工作台").on_hover_text("F8").clicked() {
            page = Some(0)
        }
    });
    if let Some(p) = page {
        show_tool(app, p)
    }
    if let Some(close) = send {
        app.delivery.message = deliver(app, close).err().unwrap_or_default()
    }
    if manual {
        app.delivery.message = super::super::open(app).err().unwrap_or_default()
    }
}
fn rail(app: &mut PhotocraftApp, ui: &mut Ui) {
    let docs = app.session.documents();
    let active = app.session.active_index();
    let w = &mut app.delivery.workspace;
    let mut switch = None;
    ui.horizontal(|ui| {
        ui.strong("OneStep");
        if ui.small_button(if w.large { "小图" } else { "大图" }).clicked() {
            w.large = !w.large;
            w.persist()
        }
    });
    ui.separator();
    w.thumbs.retain(|id, _| docs.iter().any(|st| st.doc.id.0 == *id));
    if let Some((stamp, rx)) = &w.pending {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
        match rx.try_recv() {
            Ok(img) => {
                w.thumbs.insert(stamp.0, Preview { stamp: *stamp, texture: ui.ctx().load_texture("document", img, Default::default()) });
                w.pending = None;
            }
            Err(TryRecvError::Disconnected) => w.pending = None,
            _ => {}
        }
    }
    egui::ScrollArea::vertical().id_salt("studio-docs").show(ui, |ui| {
        let width = ui.available_width().max(40.);
        for (idx, st) in docs.iter().enumerate() {
            let stamp = (st.doc.id.0, st.revision);
            let preview = w.thumbs.get(&stamp.0);
            let side = if w.large { width * 0.68 } else { width * 0.75 };
            let (rect, r) = ui.allocate_exact_size(vec2(width, side + 27.), egui::Sense::click());
            let selected = Some(idx) == active;
            let visuals = ui.style().interact_selectable(&r, selected);
            ui.painter().rect_filled(rect, 5., visuals.weak_bg_fill);
            if ui.is_rect_visible(rect) && w.pending.is_none() && preview.is_none_or(|p| p.stamp != stamp) && !ui.ctx().input(|i| i.pointer.any_down()) {
                w.pending = Some((stamp, snapshot(st.doc.clone(), 320, ui.ctx())));
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
            }
            if let Some(p) = preview {
                let size = p.texture.size_vec2();
                let scale = ((width - 10.) / size.x).min((side - 6.) / size.y);
                ui.painter().image(
                    p.texture.id(),
                    egui::Rect::from_center_size(rect.center_top() + vec2(0., side / 2. + 2.), size * scale),
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                    egui::Color32::WHITE,
                );
            }
            let text = egui::Rect::from_min_size(rect.left_bottom() + vec2(5., -23.), vec2(width - 10., 20.));
            ui.painter().with_clip_rect(text.intersect(ui.clip_rect())).text(
                text.left_center(),
                egui::Align2::LEFT_CENTER,
                &st.doc.name,
                egui::TextStyle::Small.resolve(ui.style()),
                visuals.text_color(),
            );
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &st.doc.name));
            r.context_menu(|ui| {
                if ui.add_enabled(w.waiting.is_none() && w.pins.len() < 8, Button::new("固定为参考图")).clicked() {
                    w.waiting = Some((st.doc.name.clone(), snapshot(st.doc.clone(), 1280, ui.ctx())));
                    ui.close();
                }
                if let Some(path) = st.path.as_deref()
                    && let Some(parent) = Path::new(path).parent()
                    && parent.is_absolute()
                    && ui.button("打开所在文件夹").clicked()
                {
                    open(parent);
                    ui.close();
                }
            });
            if r.on_hover_text(&st.doc.name).clicked() && !selected {
                switch = Some(idx)
            }
        }
    });
    if let Some(idx) = switch {
        app.delivery.message = app.run("document.activate", json!({"document":idx})).err().unwrap_or_default()
    }
}
pub(crate) fn dock(app: &mut PhotocraftApp, ui: &mut Ui, hidden: bool) {
    if hidden
        || !app.ui.panels.options_bar
        || app.session.active().is_none()
        || ui.available_height() < 230.
        || app.ui.view.screen_mode != craft::ui::shell::ScreenMode::Standard
    {
        crate::panel_docking::show(app, ui, hidden);
        return;
    }
    initialize(app);
    let mut bounds = ui.available_rect_before_wrap();
    let mut bar = ui.new_child(UiBuilder::new().id_salt("studio-bar").max_rect(bounds.shrink2(vec2(6., 3.))).layout(egui::Layout::top_down(egui::Align::Min)));
    bar.add_enabled_ui(!app.dialog_open() && app.ui.text_edit.is_none(), |ui| toolbar(app, ui));
    bounds.min.y = bar.min_rect().bottom() + 4.;
    ui.painter().hline(bounds.x_range(), bounds.top() - 1., ui.visuals().widgets.noninteractive.bg_stroke);
    if app.delivery.workspace.rail && bounds.width() > 680. {
        let mut strip = bounds;
        strip.max.x = strip.left() + if app.delivery.workspace.large { 175. } else { 124. };
        let mut column = ui.new_child(UiBuilder::new().id_salt("studio-strip").max_rect(strip.shrink(5.)).layout(egui::Layout::top_down(egui::Align::Min)));
        if app.dialog_open() || app.ui.text_edit.is_some() {
            column.disable();
        }
        rail(app, &mut column);
        bounds.min.x = strip.right();
        ui.painter().vline(strip.right() - 1., strip.y_range(), ui.visuals().widgets.noninteractive.bg_stroke);
    }
    let mut body = ui.new_child(UiBuilder::new().max_rect(bounds).layout(*ui.layout()));
    crate::panel_docking::show(app, &mut body, hidden);
}
