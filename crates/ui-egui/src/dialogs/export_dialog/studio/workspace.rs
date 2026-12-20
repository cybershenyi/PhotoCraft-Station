use super::*;
use egui::{Button, ColorImage, TextureHandle, Ui, vec2};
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
    pub(super) rail: bool,
    icons_only: bool,
    current: usize,
    compare: Compare,
    bottom: bool,
    columns: bool,
    width: f32,
    drag: Option<usize>,
    ai: bool,
    ai_width: f32,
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
    pub(super) fn persist(&self) {
        let _ = std::fs::create_dir_all(config()).and_then(|_| {
            std::fs::write(
                config().join("workspace.json"),
                json!([self.rail, self.large, self.bottom, self.columns, self.width, self.ai, self.ai_width, self.icons_only]).to_string(),
            )
        });
    }
    pub(super) fn load(&mut self) {
        let p = std::fs::read(config().join("workspace.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).unwrap_or(Value::Null);
        self.icons_only = p[7].as_bool().unwrap_or(false);
        self.rail = p[0].as_bool().unwrap_or(false);
        self.large = p[1].as_bool().unwrap_or(false);
        self.bottom = p[2].as_bool().unwrap_or(false);
        self.columns = p[3].as_bool().unwrap_or(false);
        self.width = (p[4].as_f64().unwrap_or(if self.large { 183. } else { 128. }) as f32).clamp(106., 380.);
        self.ai = p[5].as_bool().unwrap_or(false);
        self.ai_width = (p[6].as_f64().unwrap_or(286.) as f32).clamp(248., 446.);
    }
    pub(super) fn dealer_icon(&mut self, ui: &mut Ui) {
        self.icons(ui);
        ui.image((self.icons[3].id(), vec2(22., 22.)));
    }
    fn icons(&mut self, ui: &Ui) {
        if !self.icons.is_empty() {
            return;
        }
        // The enabled stamp and gear are alternative states, not extra commands.
        for bytes in [
            include_bytes!("icons/onestep.png").as_slice(),
            include_bytes!("icons/red-pin.png"),
            include_bytes!("icons/ai-studio.png"),
            include_bytes!("icons/poker-dealer.png"),
            include_bytes!("icons/ai-image-generation.png"),
            include_bytes!("icons/ultimate-bigbang.png"),
            include_bytes!("icons/channel-cutout.png"),
            include_bytes!("icons/stamp-off.png"),
            include_bytes!("icons/stamp-on.png"),
            include_bytes!("icons/jpeg-region-compress.png"),
        ] {
            {
                let pic = image::load_from_memory(bytes).expect("bundled toolbar PNG");
                let pic = pic.thumbnail(56, 56).to_rgba8();
                self.icons.push(ui.ctx().load_texture(
                    "workspace",
                    ColorImage::from_rgba_unmultiplied([pic.width() as usize, pic.height() as usize], &pic),
                    Default::default(),
                ));
            }
        }
        let gear = egui_extras::image::load_svg_bytes_with_size(
            include_bytes!("icons/stamp-settings.svg"),
            egui::load::SizeHint::Size { width: 48, height: 48, maintain_aspect_ratio: true },
            &Default::default(),
        ).expect("bundled settings icon");
        self.icons.push(ui.ctx().load_texture("watermark-settings", gear, Default::default()));
        let bang = image::load_from_memory(include_bytes!("icons/bigbang.png")).expect("Big Bang icon").thumbnail(56,56).to_rgba8();
        self.icons.push(pixels::texture(ui.ctx(), "bigbang", &bang));
    }
    pub(super) fn pins(&mut self, ctx: &egui::Context) {
        if let Some((name, rx)) = &self.waiting {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            match rx.try_recv() {
                Ok(img) => {
                    self.serial += 1;
                    self.pins.push(Pin { key: self.serial, name: name.clone(), image: ctx.load_texture("reference", img, Default::default()), zoom: 1. });
                    self.current = self.pins.len() - 1;
                    self.waiting = None;
                }
                Err(TryRecvError::Disconnected) => self.waiting = None,
                _ => {}
            }
        }
    }
}
pub(super) fn toggle(app: &mut PhotocraftApp, id: &str) {
    if let Err(e) = crate::panel_docking::show_panel(app, id, None) {
        app.delivery.message = e;
    }
}
pub(crate) fn create_mix(app: &mut PhotocraftApp) {
    app.delivery.mix = true;
}

pub(crate) fn cut_layer(app: &mut PhotocraftApp, ctx: &egui::Context) {
    app.delivery.message = cutout::start(app, ctx).err().unwrap_or_default();
}

pub(crate) fn export_layers(app: &mut PhotocraftApp) {
    app.delivery.message = quick_layers(app).err().unwrap_or_default();
}

pub(crate) fn quick_png_button(ui: &mut Ui) -> bool {
    chrome::toolbar(ui);
    let r = ui.add(Button::new("").min_size(vec2(24., 22.)));
    let label = "快速导出为 PNG";
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, r.enabled(), label));
    let p = ui.painter();
    let at = |x, y| r.rect.center() + vec2(x, y) * 0.68;
    let stroke = egui::Stroke::new(1.15, ui.style().interact(&r).text_color());
    p.line_segment([at(0., -7.), at(0., 2.)], stroke);
    p.line_segment([at(-4., -3.), at(0., -7.)], stroke);
    p.line_segment([at(0., -7.), at(4., -3.)], stroke);
    p.line_segment([at(-7., 0.), at(-7., 6.)], stroke);
    p.line_segment([at(7., 0.), at(7., 6.)], stroke);
    p.line_segment([at(-7., 6.), at(7., 6.)], stroke);
    r.on_hover_text(label).clicked()
}

pub(crate) fn compare_button(app: &mut PhotocraftApp, ui: &mut Ui) {
    let Some(canvas) = app.drop_canvas_rect else { return };
    if canvas.width() < 96. || canvas.height() < 80. { return; }
    // Leave the document scroll bars and tab strip clear, without reserving a row.
    let rect = egui::Rect::from_min_size(canvas.right_top() + vec2(-52., 12.), vec2(30., 26.));
    let active = crate::panel_docking::is_front(app, "studioLook");
    let mut corner = ui.new_child(egui::UiBuilder::new().id_salt("canvas-compare").max_rect(rect));
    if app.dialog_open() || app.ui.text_edit.is_some() { corner.disable(); }
    let r = corner.place(rect, Button::new("").selected(active).min_size(rect.size()));
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, r.enabled(), active, "对比视图"));
    let ink = corner.style().interact_selectable(&r, active).text_color();
    let p = corner.painter();
    let at = |x, y| r.rect.center() + vec2(x, y);
    let stroke = egui::Stroke::new(1.5, ink);
    p.rect_stroke(egui::Rect::from_min_max(at(-8., -6.), at(8., 6.)), 2., stroke, egui::StrokeKind::Inside);
    p.line_segment([at(0., -8.), at(0., 8.)], stroke);
    p.rect_filled(egui::Rect::from_min_max(at(0., -5.), at(7., 5.)), 1., ink);
    if r.on_hover_text("对比视图").clicked() { toggle(app, "studioLook"); }
}

fn delivery_button(ui: &mut Ui, label: &str, primary: bool) -> egui::Response {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let width = ui.painter().layout_no_wrap(label.to_owned(), font.clone(), ui.visuals().text_color()).size().x;
    let size = vec2(width + 2. * ui.spacing().button_padding.x, 24.);
    let border = egui::Stroke::new(1., ui.visuals().text_color().gamma_multiply(0.46));
    let button = Button::new("").min_size(size).stroke(border);
    let r = ui.add(if primary { button.fill(egui::Color32::from_rgb(0, 99, 181)) } else { button });
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, r.enabled(), label));
    let ink = if primary { egui::Color32::WHITE } else { ui.style().interact(&r).text_color() };
    ui.painter().text(r.rect.center(), egui::Align2::CENTER_CENTER, label, font, ink);
    r
}

fn pin_border(ui: &Ui, response: &egui::Response, selected: bool) {
    let rect = response.rect.shrink(0.75);
    let radius = 4.;
    let color = ui.style().interact_selectable(response, selected).text_color();
    let emphasis = selected || response.hovered() || response.has_focus();
    let stroke = egui::Stroke::new(0.85, color.gamma_multiply(if emphasis { 0.88 } else { 0.56 }));
    let inner = rect.shrink(radius);
    let mut path = Vec::with_capacity(21);
    for (i, center) in [inner.right_top(), inner.right_bottom(), inner.left_bottom(), inner.left_top()].into_iter().enumerate() {
        for step in 0..=4 {
            let angle = (i as f32 - 1. + step as f32 / 4.) * std::f32::consts::FRAC_PI_2;
            path.push(center + vec2(angle.cos(), angle.sin()) * radius);
        }
    }
    path.push(path[0]);
    ui.painter().extend(egui::Shape::dashed_line(&path, stroke, 2.25, 1.75));
}

pub(crate) fn strip_name() -> &'static str {
    if crate::i18n::current().code().starts_with("zh") { "一步" } else { "OneStep" }
}
pub(super) const DEALER_HINT: &str = "把选区或整张图交给多个 AI 模型，用同一条提示词编辑，结果分别放入独立图层。";
fn hint(id: &str) -> &'static str {
    match id {
        "studioStrip" => "通过缩略图切换已打开的文档，或平铺多张图片进行对比。",
        "studioNotes" => "把当前画面固定为参考图，编辑时随时对照。",
        "studioCreate" => "输入提示词或添加参考图，用 AI 生成图片并预览结果。",
        "studioDeal" => DEALER_HINT,
        "studioImage" => "用 AI 编辑选区、移除内容、扩图或生成新图。",
        "studioWords" => "识别选区或整张图中的文字，按行、词或单字选取并复制。",
        "studioUltimate" => "识别画面中的文字，点击画布上的文字框，在原位置创建可编辑文字层。",
        "proof" => "显示或隐藏画布和快速导出成品上的审稿水印。",
        "studioProof" => "选择审稿水印样式，调整文字、位置和透明度。",
        "cut" => "利用通道明暗差异提取主体，生成选区。",
        "studioLocal" => "单独调整选区内的 JPEG 画质，保留其他区域的细节。",
        "archive" => "保存可编辑工程，导出成品并关闭当前文档。",
        "export" => "选择文件格式、画质和保存位置。",
        "quick" => "按交付设置直接导出到默认成品目录。",
        _ => "",
    }
}
const TOOLS: [(&str, &str); 11] = [
    ("studioStrip", "OneStep"),
    ("studioNotes", "图钉"),
    ("studioCreate", "AI 创作台"),
    ("studioDeal", "AI发牌手"),
    ("studioImage", "AI 图像工具"),
    ("studioUltimate", "究极大爆炸"),
    ("studioWords", "大爆炸"),
    ("proof", "水印"),
    ("studioProof", "审稿水印设置"),
    ("cut", "通道抠图"),
    ("studioLocal", "区域画质压缩"),
];
pub(crate) fn icon_mode(app: &PhotocraftApp) -> bool { app.delivery.workspace.icons_only }
pub(crate) fn states(app: &PhotocraftApp) -> [bool; 11] {
    TOOLS.map(|(id, _)| if id.starts_with("studio") { crate::panel_docking::is_front(app, id) } else { id == "proof" && app.delivery.proof.active() })
}
pub(crate) struct Shortcuts {
    icons: Vec<TextureHandle>,
    selected: [bool; 11],
    action: Option<&'static str>,
    enabled: bool,
    level: u8,
    compact_count: usize,
    icons_only: bool,
    changed: bool,
}
impl Shortcuts {
    pub(crate) fn new(app: &mut PhotocraftApp, ui: &Ui) -> Self {
        app.delivery.workspace.icons(ui);
        let width = ui.available_width();
        let level = if width >= 1810. {
            3
        } else if width >= 1380. {
            2
        } else if width >= 1120. {
            1
        } else {
            0
        };
        Self {
            icons: app.delivery.workspace.icons.clone(),
            selected: states(app),
            icons_only: app.delivery.workspace.icons_only,
            changed: false,
            action: None,
            enabled: app.session.active().is_some() && !app.dialog_open() && app.ui.text_edit.is_none(),
            level,
            compact_count: if width >= 922. {
                6
            } else if width >= 735. {
                1
            } else {
                0
            },
        }
    }
    pub(crate) fn draw(&mut self, ui: &mut Ui) {
        // The native options bar measures its end twice. Defer side effects to finish.
        ui.scope(|ui| {
            if !self.enabled {
                ui.disable();
            }
            chrome::toolbar(ui);
            ui.spacing_mut().item_spacing.x = if self.level == 3 { 5. } else { 3. };
            ui.spacing_mut().button_padding = vec2(if self.level > 1 { 6. } else { 4. }, 3.);
            ui.spacing_mut().interact_size.y = 24.;
            let count = match self.level {
                0 => self.compact_count,
                _ => TOOLS.len(),
            };
            for (i, &(id, label)) in TOOLS.iter().take(count).enumerate() {
                let label = if id == "studioStrip" { strip_name() } else { label };
                let icon = match id {
                    "studioWords" => self.icons.get(11),
                    "proof" => self.icons.get(if self.selected[i] { 8 } else { 7 }),
                    "studioProof" => self.icons.get(10),
                    "cut" => self.icons.get(6),
                    "studioLocal" => self.icons.get(9),
                    _ => self.icons.get(i),
                };
                let short = match i {
                    2 => "创作台",
                    4 => "AI",
                    9 => "抠图",
                    _ => label,
                };
                let icons_only = self.icons_only || id == "studioNotes" || self.level <= 1 || (self.level == 2 && !matches!(i, 0 | 3)) || matches!(id, "studioProof" | "studioLocal");
                let text = if icons_only { None } else { Some(if self.level < 3 { short } else { label }.into()) };
                let image = icon.map(|t| {
                    let img = egui::Image::new((t.id(), vec2(18., 18.)));
                    if matches!(id, "proof" | "studioProof") { img.tint(ui.visuals().text_color()) } else { img }
                });
                let mut button = Button::opt_image_and_text(image, text).selected(self.selected[i]);
                if id == "studioNotes" {
                    let width = [34., 40., 56., 72.][self.level as usize];
                    button = button.min_size(vec2(width, 24.));
                }
                let response = ui.add(button);
                response.context_menu(|ui| {
                    if ui.checkbox(&mut self.icons_only, "仅显示图标").changed() {
                        self.changed = true;
                        ui.close();
                    }
                });
                let response = response.on_hover_text(format!("{label}\n{}", hint(id)));
                if id == "studioNotes" {
                    pin_border(ui, &response, self.selected[i]);
                }
                if icons_only {
                    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, response.enabled(), self.selected[i], label));
                }
                if response.clicked() {
                    self.action = Some(id)
                }
            }
            if self.level >= 1 {
                if delivery_button(ui, "保存导出关闭  F10", false).on_hover_text(hint("archive")).clicked() {
                    self.action = Some("archive");
                }
                if delivery_button(ui, "导出…", false).on_hover_text(hint("export")).clicked() {
                    self.action = Some("export");
                }
            }
            let quick = if self.level >= 2 { "快速导出  F12" } else { "F12" };
            if delivery_button(ui, quick, true).on_hover_text(hint("quick")).clicked() {
                self.action = Some("quick");
            }
            if count < TOOLS.len() {
                ui.menu_button("···", |ui| {
                    for &(id, label) in &TOOLS[count..] {
                        if ui.button(if id == "studioStrip" { strip_name() } else { label }).on_hover_text(hint(id)).clicked() {
                            self.action = Some(id);
                            ui.close();
                        }
                    }
                    for (id, label) in [("archive", "保存导出关闭  F10"), ("export", "导出…")] {
                        if ui.button(if id == "studioStrip" { strip_name() } else { label }).on_hover_text(hint(id)).clicked() {
                            self.action = Some(id);
                            ui.close();
                        }
                    }
                });
            }
        });
    }
    pub(crate) fn finish(self, app: &mut PhotocraftApp, ui: &Ui) {
        if self.changed {
            app.delivery.workspace.icons_only = self.icons_only;
            app.delivery.workspace.persist();
            ui.ctx().request_repaint();
        }
        match self.action {
            Some("proof") => app.delivery.proof.switch(),
            Some("cut") => app.delivery.message = cutout::start(app, ui.ctx()).err().unwrap_or_default(),
            Some("archive" | "quick") => app.delivery.message = deliver(app, self.action == Some("archive")).err().unwrap_or_default(),
            Some("export") => app.delivery.message = super::super::open(app).err().unwrap_or_default(),
            Some(id) => toggle(app, id),
            None => {}
        }
    }
}
// Explicit view changes get a sensible starting size. Manual divider drags
// always win afterwards, and a tab in a shared dock never resizes its peers.
pub(super) fn fit_strip(app: &mut PhotocraftApp) -> Result<(), String> {
    use craft::behavior::{
        Axis,
        dock::{Action, Node, PanelPlace, SplitSize, node_at},
    };
    let layout = app.ui.docking.layout();
    let Some(PanelPlace::Node(mut path)) = layout.place(&"studioStrip".to_owned()) else {
        return Ok(());
    };
    let Some(root) = layout.root.as_ref() else { return Ok(()) };
    if !matches!(node_at(root,&path),Some(Node::Tabs{panels,..}) if panels.len()==1) {
        return Ok(());
    }
    let Some(second) = path.pop() else { return Ok(()) };
    let Some(Node::Split { axis, .. }) = node_at(root, &path) else { return Ok(()) };
    let w = &app.delivery.workspace;
    let size = if *axis == Axis::X {
        if w.columns {
            270.
        } else if w.large {
            212.
        } else {
            152.
        }
    } else if w.large {
        221.
    } else {
        176.
    };
    let size = if second { SplitSize::FixedSecond(size) } else { SplitSize::FixedFirst(size) };
    crate::panel_docking::apply(app, vec![Action::resize_split(path, size)])?;
    Ok(())
}
fn rail_menu(w: &mut Workspace, ui: &mut Ui, bottom: bool, _placement: &mut Option<&'static str>, arrange: &mut Option<&'static str>, resize: &mut bool) {
    let mut changed = false;
    for (label, large, cols, width) in [("小图", false, false, 152.), ("大图", true, false, 212.), ("双列", false, true, 270.)] {
        if ui.add_enabled(!cols || !bottom, Button::new(label).selected(w.columns == cols && (cols || w.large == large))).clicked() {
            w.large = large;
            w.columns = cols;
            w.width = width;
            changed = true;
        }
    }
    ui.separator();
    for (label, cmd) in [
        ("左右并排", "window.arrange.twoUpVertical"),
        ("上下并排", "window.arrange.twoUpHorizontal"),
        ("平铺所有", "window.arrange.tileAllVertically"),
        ("合并标签", "window.arrange.consolidateAllToTabs"),
    ] {
        if ui.button(label).clicked() {
            *arrange = Some(cmd);
            ui.close();
        }
    }
    if changed {
        w.persist();
        *resize = true;
        ui.close();
    }
}
pub(crate) fn fixed_canvas(app:&mut PhotocraftApp, ui:&mut Ui) {
    initialize(app);
    let mut canvas = ui.available_rect_before_wrap();
    if !app.delivery.workspace.rail || app.session.active().is_none() || canvas.width()<260. {
        crate::canvas::document_area(app,ui);
        return;
    }
    let mut strip=canvas;
    strip.set_width(app.delivery.workspace.width.max(132.).min(canvas.width()*0.45));
    canvas.min.x=strip.max.x+1.;
    ui.painter().vline(strip.right(),strip.y_range(),ui.visuals().widgets.noninteractive.bg_stroke);
    ui.scope_builder(egui::UiBuilder::new().id_salt("fixed-onestep").max_rect(strip.shrink(4.)).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
        ui.shrink_clip_rect(strip);
        chrome::toolbar(ui);
        let mut body=ui.available_rect_before_wrap();
        body.max.y-=31.;
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| rail(app,ui));
        let close=egui::Rect::from_min_size(body.left_bottom()+vec2(0.,4.),vec2(body.width(),24.));
        if ui.put(close, Button::new("×  关闭")).clicked() { set_special(app,"studioStrip",false); }
    });
    ui.scope_builder(egui::UiBuilder::new().max_rect(canvas),|ui| {
        ui.shrink_clip_rect(canvas);
        crate::canvas::document_area(app,ui);
    });
}
pub(super) fn rail(app: &mut PhotocraftApp, ui: &mut Ui) {
    let docs = app.session.documents();
    let active = app.session.active_index();
    let pointer = crate::panels::layer_transfer::pointer_if_armed(app, ui.ctx());
    let w = &mut app.delivery.workspace;
    let mut pin = false;
    let mut switch = None;
    let mut to = None;
    let mut over = None;
    let mut copy = None;
    let mut arrange = None;
    let bottom = false;
    let mut placement = None;
    let mut resize = false;
    let mut header = |w: &mut Workspace, ui: &mut Ui, arrange: &mut Option<&'static str>| {
        ui.spacing_mut().item_spacing.x = 3.;
        ui.menu_button(
            if ui.available_width() < 95. {
                "视图"
            } else if bottom {
                "底部单行  ···"
            } else if w.columns {
                "双列  ···"
            } else if w.large {
                "大图  ···"
            } else {
                "小图  ···"
            },
            |ui| {
                rail_menu(w, ui, bottom, &mut placement, arrange, &mut resize);
            },
        )
        .response
        .on_hover_text("缩略图与文档排列");
    };
    ui.horizontal(|ui| {
        ui.strong(strip_name());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|header(w,ui,&mut arrange));
    });
    if !bottom {
        ui.separator();
    }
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
    let cols = if bottom {
        docs.len().max(1)
    } else if w.columns {
        2
    } else {
        1
    };
    let rows = docs.len().div_ceil(cols);
    let avail = ui.available_size();
    let width = if bottom { if w.large { 164. } else { 115. } } else { ((avail.x - 9. - 4. * (cols - 1) as f32) / cols as f32).max(38.) };
    let side = if bottom { (avail.y - 39.).max(34.) } else { width * 0.77 };
    let pitch = vec2(width + 4., side + 31.);
    let mut scroll = if bottom { egui::ScrollArea::horizontal() } else { egui::ScrollArea::vertical() };
    scroll = scroll.id_salt("studio-docs").auto_shrink([false, false]);
    scroll.show(ui, |ui| {
        let origin = ui.cursor().min;
        ui.set_min_size(vec2(cols as f32 * pitch.x - 4., rows as f32 * pitch.y));
        for (idx, st) in docs.iter().enumerate() {
            let stamp = (st.doc.id.0, st.revision);
            let preview = w.thumbs.get(&stamp.0);
            let rect = egui::Rect::from_min_size(origin + vec2((idx % cols) as f32 * pitch.x, (idx / cols) as f32 * pitch.y), vec2(width, side + 27.));
            let r = ui.interact(rect, ui.scope_id().with(("doc", stamp.0)), egui::Sense::click_and_drag());
            if pointer.is_some_and(|p| rect.intersect(ui.clip_rect()).contains(p)) {
                over = Some(idx);
            }
            if r.drag_started() {
                w.drag = Some(idx);
            }
            if let Some(from) = w.drag
                && r.contains_pointer()
                && ui.input(|i| i.pointer.any_released())
                && from != idx
            {
                to = Some((from, idx));
            }

            let selected = Some(idx) == active;
            let visuals = ui.style().interact_selectable(&r, selected);
            ui.painter().rect_filled(rect, 5., visuals.weak_bg_fill);
            if selected || over == Some(idx) || w.drag.is_some() && r.contains_pointer() {
                let outline = if ui.visuals().dark_mode { egui::Color32::from_rgb(115, 196, 255) } else { egui::Color32::from_rgb(0, 99, 181) };
                ui.painter().rect_stroke(rect, 5., egui::Stroke::new(1.6, outline), egui::StrokeKind::Inside);
            }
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
                ui.menu_button(format!("{} 视图", strip_name()), |ui| rail_menu(w, ui, bottom, &mut placement, &mut arrange, &mut resize));
                ui.separator();
                if !selected && ui.button("复制当前图层到此文档").clicked() {
                    copy = Some(idx);
                    ui.close();
                }
                if ui.button("移至首位").clicked() {
                    to = Some((idx, 0));
                    ui.close();
                }
                if ui.button("移至末尾").clicked() {
                    to = Some((idx, docs.len() - 1));
                    ui.close();
                }
                if ui.add_enabled(w.waiting.is_none() && w.pins.len() < 8, Button::new("固定为参考图")).clicked() {
                    w.waiting = Some((st.doc.name.clone(), snapshot(st.doc.clone(), 1280, ui.ctx())));
                    pin = true;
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
    if let Some(from) = w.drag {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if ui.input(|i| i.pointer.any_released()) {
            w.drag = None;
            if to.is_none()
                && let Some(p) = ui.input(|i| i.pointer.latest_pos())
                && let Some(view) = crate::canvas::active_view(app)
                && view.rect.contains(p)
            {
                let left = p.x < view.rect.center().x;
                to = Some((from, if left { 0 } else { docs.len().saturating_sub(1) }));
                arrange = Some("window.arrange.tileAllVertically");
            }
        } else if !ui.input(|i| i.pointer.any_down()) {
            w.drag = None;
        }
    }
    if pin {
        let _ = crate::panel_docking::show_panel(app, "studioNotes", Some(true));
    }
    if let Some(zone) = placement {
        super::position(app, "studioStrip", "canvas", zone);
    } else if resize && let Err(e) = fit_strip(app) {
        app.delivery.message = e;
    }
    if let Some(idx) = over {
        crate::panels::layer_transfer::over_tab(app, ui.ctx(), idx);
    }
    if let Some(idx) = copy {
        app.delivery.message = app.run("layer.copyToDocument", json!({"document":idx,"centerOutside":true})).err().unwrap_or_default();
    }
    if let Some((from, dest)) = to
        && from != dest
    {
        app.delivery.message = app.run("document.move", json!({"document":from,"to":dest})).err().unwrap_or_default();
    }
    if let Some(cmd) = arrange
        && let Err(e) = crate::menus::invoke(app, ui.ctx(), cmd, json!({}))
    {
        app.delivery.message = e;
    }
    if let Some(idx) = switch {
        app.delivery.message = app.run("document.activate", json!({"document":idx})).err().unwrap_or_default()
    }
}
pub(super) fn reference(app: &mut PhotocraftApp, ui: &mut Ui) {
    let mut pick = false;
    let mut paste = false;
    let w = &mut app.delivery.workspace;
    ui.add_enabled_ui(w.pins.len() < 8 && w.waiting.is_none(), |ui| {
        ui.horizontal_wrapped(|ui| {
            if ui.button("固定当前画面").clicked()
                && let Some(st) = app.session.active()
            {
                w.waiting = Some((st.doc.name.clone(), snapshot(st.doc.clone(), 1600, ui.ctx())));
            }
            pick = ui.button("从文件…").clicked();
            paste = ui.button("粘贴").clicked();
        });
    });
    if paste || pick {
        let result = if paste { super::clipboard(&mut app.services.clipboard_get_image) } else { super::open_image() };
        match result {
            Ok(Some((name, img))) => {
                w.serial += 1;
                w.pins.push(Pin { key: w.serial, name, image: pixels::texture(ui.ctx(), "Pin", &img), zoom: 1. });
                w.current = w.pins.len() - 1;
            }
            Ok(None) => {}
            Err(e) => app.delivery.message = e,
        }
    }
    if w.pins.is_empty() {
        ui.separator();
        ui.weak("固定一张快照后可切换文档对照。拖动面板标签即可浮动。");
        if w.waiting.is_some() {
            ui.spinner();
        }
        return;
    }
    w.current = w.current.min(w.pins.len() - 1);
    ui.horizontal_wrapped(|ui| {
        for (i, p) in w.pins.iter().enumerate() {
            let size = p.image.size_vec2();
            let image = egui::Image::new((p.image.id(), size * (36. / size.max_elem()))).alt_text(p.name.clone());
            if ui.add(Button::image(image).selected(i == w.current)).on_hover_text(&p.name).clicked() {
                w.current = i;
            }
        }
    });
    let pin = &mut w.pins[w.current];
    let mut remove = false;
    ui.horizontal_wrapped(|ui| {
        if ui.button("−").clicked() {
            pin.zoom = (pin.zoom / 1.25).max(0.1);
        }
        if ui.button("适应").clicked() {
            pin.zoom = 1.;
        }
        if ui.button("＋").clicked() {
            pin.zoom = (pin.zoom * 1.25).min(32.);
        }
        remove = ui.button("移除").clicked();
        ui.add(egui::Label::new(&pin.name).truncate());
    });
    let size = pin.image.size_vec2();
    let avail = ui.available_size().max(vec2(58., 58.));
    let scale = (avail.x / size.x).min(avail.y / size.y) * pin.zoom;
    egui::ScrollArea::both().id_salt(pin.key).auto_shrink([false, false]).show(ui, |ui| {
        ui.image((pin.image.id(), size * scale));
    });
    if remove {
        w.pins.remove(w.current);
    }
}
#[derive(Default)]
struct Compare {
    before: Option<(u64, TextureHandle)>,
    after: Option<Preview>,
    pending: Option<(Stamp, Receiver<ColorImage>, Receiver<ColorImage>)>,
    split: Option<f32>,
    double: bool,
    reference: Option<(u64, Arc<Document>)>,
}
pub(super) fn compare(app: &mut PhotocraftApp, ui: &mut Ui) {
    let Some(st) = app.session.active() else { return };
    let c = &mut app.delivery.workspace.compare;
    let stamp = (st.doc.id.0, st.revision);
    if c.reference.as_ref().is_some_and(|v| v.0 != stamp.0) {
        c.reference = None;
    }
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut c.double, false, "滑动对比");
        ui.selectable_value(&mut c.double, true, "并排");
        if ui.button("以当前画面为基准").clicked() {
            c.reference = Some((stamp.0, st.doc.clone()));
            c.pending = None;
            c.after = None;
            c.before = None;
        }
        if ui.button("恢复初始基准").clicked() {
            c.reference = None;
            c.pending = None;
            c.after = None;
            c.before = None;
        }
    });
    let Some(base) = c.reference.as_ref().map(|v| v.1.clone()).or_else(|| st.snapshots().iter().find(|v| v.id == 0).map(|v| v.doc.clone())) else {
        ui.weak("此文档没有初始快照，请先设置基准。");
        return;
    };
    if c.after.as_ref().is_none_or(|p| p.stamp != stamp) && c.pending.as_ref().is_none_or(|p| p.0.0 != stamp.0) {
        c.pending = Some((stamp, snapshot(base, 1440, ui.ctx()), snapshot(st.doc.clone(), 1440, ui.ctx())));
    }
    if let Some((key, a, b)) = &c.pending {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
        if let Ok(img) = a.try_recv() {
            c.before = Some((key.0, ui.ctx().load_texture("Before", img, Default::default())))
        }
        if let Ok(img) = b.try_recv() {
            c.after = Some(Preview { stamp: *key, texture: ui.ctx().load_texture("Current", img, Default::default()) });
        }
        if c.before.as_ref().is_some_and(|v| v.0 == key.0) && c.after.as_ref().is_some_and(|v| v.stamp == *key) {
            c.pending = None;
        }
    }
    let (Some((id, before)), Some(now)) = (&c.before, &c.after) else {
        ui.spinner();
        return;
    };
    if *id != stamp.0 || now.stamp.0 != stamp.0 {
        ui.spinner();
        return;
    }
    let split = c.split.get_or_insert(0.5);
    if !c.double {
        ui.add(egui::Slider::new(split, 0.0..=1.).text("基准图占比").show_value(false));
    }
    let (rect, r) = ui.allocate_exact_size(ui.available_size().max(vec2(44., 44.)), egui::Sense::click_and_drag());
    if (r.clicked() || r.dragged())
        && let Some(p) = r.interact_pointer_pos()
    {
        *split = ((p.x - rect.left()) / rect.width()).clamp(0., 1.);
    }
    let x = if c.double { rect.center().x } else { rect.left() + rect.width() * (*split) };
    let mut left = rect;
    left.max.x = x;
    let mut right = rect;
    right.min.x = x;
    for (clip, tex) in [(left, before), (right, &now.texture)] {
        let box_ = if c.double { clip } else { rect };
        let size = tex.size_vec2();
        let scale = (box_.width() / size.x).min(box_.height() / size.y);
        ui.painter_at(clip).image(
            tex.id(),
            egui::Rect::from_center_size(box_.center(), size * scale),
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            egui::Color32::WHITE,
        );
    }
    ui.painter().vline(x, rect.y_range(), egui::Stroke::new(2., ui.visuals().selection.stroke.color));
}
