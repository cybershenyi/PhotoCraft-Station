use super::*;
use egui::{Button, ColorImage, TextureHandle, Ui, vec2};
use std::sync::mpsc::{Receiver, TryRecvError};

type Stamp = (u64, u64);
struct Preview {
    stamp: Stamp,
    texture: TextureHandle,
}
struct Pin {
    turns: usize,
    key: u64,
    name: String,
    image: TextureHandle,
    zoom: f32,
    source: image::RgbaImage,
    closing:Option<f64>,
}
#[derive(Default)]
pub(super) struct Workspace {
    pub(super) redact_style: redaction::Style,
    pub(super) redact_open: bool,
    pub(super) redact_error: Option<String>,
    pub(super) redact_anchor: Option<egui::Rect>,
    pub(super) rail: bool,
    icons_only: bool,
    current: usize,
    compare: Compare,
    bottom: bool,
    right: bool,
    height: f32,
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
                json!([self.rail, self.large, self.bottom, self.columns, self.width, self.ai, self.ai_width, self.icons_only, self.right,self.height]).to_string(),
            )
        });
    }
    pub(super) fn load(&mut self) {
        self.redact_style = redaction::Style::read();
        let p = std::fs::read(config().join("workspace.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).unwrap_or(Value::Null);
        self.right = p[8].as_bool().unwrap_or(false);
        self.height = (p[9].as_f64().unwrap_or(178.) as f32).clamp(140.,360.);
        self.icons_only = p[7].as_bool().unwrap_or(false);
        self.rail = p[0].as_bool().unwrap_or(false);
        self.large = p[1].as_bool().unwrap_or(false);
        self.bottom = p[2].as_bool().unwrap_or(false);
        self.columns = p[3].as_bool().unwrap_or(false);
        self.width = (p[4].as_f64().unwrap_or(if self.large { 183. } else { 128. }) as f32).clamp(106., 380.);
        self.ai = p[5].as_bool().unwrap_or(false);
        self.ai_width = (p[6].as_f64().unwrap_or(286.) as f32).clamp(248., 446.);
    }
    pub(super) fn creator_icon(&mut self,ui:&mut Ui){
        self.icons(ui);
        ui.image((self.icons[2].id(),vec2(24.,24.)));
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
            include_bytes!("icons/bigbang.png"),
            include_bytes!("icons/channel-cutout.png"),
            include_bytes!("icons/stamp-off.png"),
            include_bytes!("icons/stamp-on.png"),
            include_bytes!("icons/jpeg-region-compress.png"),
        ] {
            {
                let pic = image::load_from_memory(bytes).expect("bundled toolbar PNG");
                let pic = if matches!(self.icons.len(), 0 | 2 | 3 | 4 | 5 | 6 | 9) {
                    disc_texture(pic.to_rgba8())
                } else { pic.thumbnail(56, 56).to_rgba8() };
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
        let mosaic = disc_texture(image::load_from_memory(include_bytes!("icons/redact.png")).expect("Redaction icon").to_rgba8());
        self.icons.push(pixels::texture(ui.ctx(), "redact", &mosaic));
    }
    pub(super) fn pins(&mut self, ctx: &egui::Context) {
        if let Some((name, rx)) = &self.waiting {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            match rx.try_recv() {
                Ok(img) => {
                    self.serial += 1;
                    let bytes:Vec<u8>=img.pixels.iter().flat_map(|c|c.to_srgba_unmultiplied()).collect();
                    if let Some(source)=image::RgbaImage::from_raw(img.size[0] as u32,img.size[1] as u32,bytes){
                        self.pins.push(Pin { turns:0,key:self.serial,name:name.clone(),image:ctx.load_texture("reference",img,Default::default()),zoom:0.,source,closing:None });
                    }
                    self.current = self.pins.len().saturating_sub(1);
                    self.waiting = None;
                }
                Err(TryRecvError::Disconnected) => self.waiting = None,
                _ => {}
            }
        }
    }
}
pub(super) fn button_rect(ctx:&egui::Context,id:&str)->Option<egui::Rect>{
    // The options bar reuses its previous paint while idle. Its anchors remain
    // valid until the main viewport changes size or the bar lays them out again.
    let screen = ctx.content_rect();
    ctx.data(|d| d.get_temp::<(egui::Rect, egui::Vec2)>(egui::Id::unique(("pcs-tool-anchor",id))))
        .filter(|(rect,size)| *size == screen.size() && screen.intersects(*rect))
        .map(|(rect,_)| rect)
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
pub(super) fn hint(id: &str) -> &'static str {
    let lang=crate::i18n::current().code();
    if !lang.starts_with("zh"){return match id{"studioStrip"=>if lang=="ja"{"サムネールでドキュメントを切り替えたり、並べて比較します。"}else{"Switch documents or compare them side by side."},
"studioNotes"=>if lang=="ja"{"編集中の参照用に画像を固定します。"}else{"Pin a reference image while editing."},
"studioCreate"=>if lang=="ja"{"プロンプトと参照画像から画像を生成します。"}else{"Generate and preview images from prompts and references."},
"studioDeal"=>if lang=="ja"{"複数のモデルで同じ画像を編集して結果を比較します。"}else{"Compare edits from multiple AI models using the same prompt."},
"studioImage"=>if lang=="ja"{"AI で選択範囲を編集し、不要な部分を削除したり画像を拡張します。"}else{"Edit a selection, remove objects or extend the image with AI."},
"studioWords"=>if lang=="ja"{"画像内の文字を認識してコピー、またはキャンバス上で編集します。"}else{"Copy recognized text or edit it directly on the canvas."},

"proof"=>if lang=="ja"{"プレビューとクイック書き出しの透かしを切り替えます。"}else{"Toggle the review watermark for the canvas and quick export."},
"studioProof"=>if lang=="ja"{"透かしの位置、文字、不透明度を調整します。"}else{"Set watermark style, position and opacity."},
"cut"=>if lang=="ja"{"チャンネルの明暗差で被写体を選択します。"}else{"Select a subject using channel contrast."},
"studioLocal"=>if lang=="ja"{"選択範囲内だけ JPEG 画質を変更します。"}else{"Adjust JPEG quality in the selection only."},
"redact"=>if lang=="ja"{"選択範囲を隠します。右クリックで設定します。"}else{"Redact the selection. Right-click for settings."},
"archive"=>if lang=="ja"{"編集用ファイルを保存し、書き出して閉じます。"}else{"Save the project, export and close."},
"export"=>if lang=="ja"{"形式、画質、保存先を選択します。"}else{"Choose format, quality and destination."},
"quick"=>if lang=="ja"{"指定済みのフォルダーに直接書き出します。"}else{"Export directly to the delivery folder."},
_=>""};}
    match id {
        "studioStrip" => "通过缩略图切换已打开的文档，或平铺多张图片进行对比。",
        "studioNotes" => "把当前画面固定为参考图，编辑时随时对照。",
        "studioCreate" => "输入提示词或添加参考图，用 AI 生成图片并预览结果。",
        "studioDeal" => DEALER_HINT,
        "studioImage" => "用 AI 编辑选区、移除内容、扩图或生成新图。",
        "studioWords" => "识别选区或整张图中的文字，按行、词或单字复制，或在画布上原位快改。",

        "proof" => "显示或隐藏画布和快速导出成品上的审稿水印。",
        "studioProof" => "选择审稿水印样式，调整文字、位置和透明度。",
        "cut" => "利用通道明暗差异提取主体，生成选区。",
        "studioLocal" => "单独调整选区内的 JPEG 画质，保留其他区域的细节。",
        "redact" => "点按给选区打码，右键设置样式与参数。生成可撤销的独立图层。",
        "archive" => "保存可编辑工程，导出成品并关闭当前文档。",
        "export" => "选择文件格式、画质和保存位置。",
        "quick" => "按交付设置直接导出到默认成品目录。",
        _ => "",
    }
}
const TOOLS: [(&str, &str); 10] = [
    ("studioNotes", "图钉"),
    ("studioStrip", "OneStep"),
    ("studioCreate", "AI 创作台"),
    ("studioDeal", "AI发牌手"),
    ("studioWords", "大爆炸"),
    ("cut", "通道抠图"),
    ("studioLocal", "区域画质压缩"),
    ("redact","一键打码"),
    ("proof", "水印"),
    ("studioProof", "审稿水印设置"),
];
pub(crate) fn icon_mode(app: &PhotocraftApp) -> bool { app.delivery.workspace.icons_only }
pub(crate) fn states(app: &PhotocraftApp) -> [bool; TOOLS.len()] {
    TOOLS.map(|(id, _)| if id.starts_with("studio") { crate::panel_docking::is_front(app, id) } else { id == "proof" && app.delivery.proof.active() })
}
pub(crate) struct Shortcuts {
    icons: Vec<TextureHandle>,
    selected: [bool; TOOLS.len()],
    action: Option<&'static str>,
    enabled: bool,
    document: bool,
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
            document: app.session.active().is_some(),
            enabled: !app.dialog_open() && app.ui.text_edit.is_none(),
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
                let label = if id == "studioStrip" { strip_name() } else { crate::i18n::station(label) };
                let icon = match id {
                    "studioNotes" => self.icons.get(1),
                    "studioStrip" => self.icons.get(0),
                    "studioWords" => self.icons.get(5),
                    "proof" => self.icons.get(if self.selected[i] { 8 } else { 7 }),
                    "studioProof" => self.icons.get(10),
                    "cut" => self.icons.get(6),
                    "studioLocal" => self.icons.get(9),
                    "redact" => self.icons.get(11),
                    _ => self.icons.get(i),
                };
                // Explicit icon-only mode still wins over the default creator label.
                let show_label = !self.icons_only && match id {
                    "studioCreate" => true,
                    "studioStrip" | "studioDeal" => self.level >= 2,
                    "studioNotes" | "studioProof" | "studioLocal" | "cut" | "redact" => false,
                    _ => self.level == 3,
                };
                let text = show_label.then(|| label.into());
                let image = icon.map(|t| {
                    let img = egui::Image::new((t.id(), vec2(18., 18.)));
                    if matches!(id, "proof" | "studioProof") { img.tint(ui.visuals().text_color()) } else { img }
                });
                let mut button = Button::opt_image_and_text(image, text).selected(self.selected[i]);
                if id == "studioNotes" {
                    let width = [34., 40., 56., 72.][self.level as usize];
                    button = button.min_size(vec2(width, 24.));
                }
                let response = ui.add_enabled(self.document || id == "studioCreate",button);
                if response.clicked() || (!ui.is_sizing_pass() && ui.is_rect_visible(response.rect)) {
                    let ctx = ui.ctx();
                    let mut rect = ctx.layer_transform_to_global(ui.layer_id()).map_or(response.rect, |tr| tr * response.rect);
                    if response.clicked() && let Some(pos) = ctx.pointer_interact_pos() && !rect.contains(pos) {
                        rect = egui::Rect::from_center_size(pos, response.rect.size());
                    }
                    let size = ctx.content_rect().size();
                    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(("pcs-tool-anchor",id)), (rect, size)));
                }
                if id == "redact" {
                    if response.secondary_clicked() { self.action = Some("redact-settings"); }
                } else {
                    response.context_menu(|ui| {
                        if id=="studioNotes" && ui.button("固定当前画面").clicked(){self.action=Some("capture-pin");ui.close();}
                        if id=="studioNotes" && ui.button(crate::i18n::station("粘贴参考图")).clicked(){self.action=Some("paste-pin");ui.close();}
                        if crate::export_dialog::studio::station_check(ui, &mut self.icons_only, crate::i18n::station("仅显示图标")).changed() {
                            self.changed = true;
                            ui.close();
                        }
                    });
                }
                let shortcut = if id == "studioLocal" { "  Shift+F11" } else { "" };
                let response = response.on_hover_text(format!("{label}{shortcut}\n{}", hint(id)));
                if id == "studioNotes" {
                    pin_border(ui, &response, self.selected[i]);
                }
                if !show_label {
                    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, response.enabled(), self.selected[i], label));
                }
                if response.clicked() {
                    self.action = Some(id)
                }
            }
            if !self.document {
                if count<=2 && ui.button(crate::i18n::station("AI 创作台")).clicked(){self.action=Some("studioCreate");}
                return;
            }
            let en = crate::i18n::current().code() == "en";
            if self.level >= 1 {
                if delivery_button(ui, if en { "Save Export Close  F10" } else { crate::i18n::station("保存导出关闭  F10") }, false).on_hover_text(hint("archive")).clicked() {
                    self.action = Some("archive");
                }
                if delivery_button(ui, if en { "Export As" } else { crate::i18n::station("导出为") }, false).on_hover_text(hint("export")).clicked() {
                    self.action = Some("export");
                }
            }
            let quick = if self.level >= 2 { if en { "Quick Export  F12" } else { crate::i18n::station("快速导出  F12") } } else { "F12" };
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
                    if ui.button(crate::i18n::station("一键打码设置…")).clicked() {
                        self.action=Some("redact-settings");
                        ui.close();
                    }
                    for (id, label) in [("archive", crate::i18n::station("保存导出关闭  F10")), ("export", crate::i18n::station("导出为"))] {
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
            Some("redact-settings") => {
                let ctx = ui.ctx();
                let anchor = button_rect(ctx, "redact");
                let workspace = &mut app.delivery.workspace;
                workspace.redact_anchor = ctx.pointer_interact_pos().map(|pos| {
                    anchor.filter(|rect| rect.contains(pos))
                        .unwrap_or_else(|| egui::Rect::from_center_size(pos, vec2(26., 24.)))
                }).or(anchor);
                workspace.redact_open = true;
                ctx.request_repaint();
            }
            Some("redact") => {
                let style = app.delivery.workspace.redact_style.clone();
                app.delivery.workspace.redact_error = redaction::apply(app, &style).err();
            }
            Some("paste-pin") => {
                let result=super::clipboard(&mut app.services.clipboard_get_image);
                pin_result(app,ui.ctx(),result);
            }
            Some("proof") => app.delivery.proof.switch(),
            Some("cut") => app.delivery.message = cutout::start(app, ui.ctx()).err().unwrap_or_default(),
            Some("archive" | "quick") => app.delivery.message = deliver(app, self.action == Some("archive")).err().unwrap_or_default(),
            Some("export") => app.delivery.message = super::super::open(app).err().unwrap_or_default(),
            Some("studioProof") => app.delivery.proof.open = !app.delivery.proof.open,
            Some("studioNotes") => pin_result(app,ui.ctx(),super::open_image()),
            Some("capture-pin") => {
                let w=&mut app.delivery.workspace;
                if w.waiting.is_none() && w.pins.len()<8 && let Some(st)=app.session.active(){
                    w.waiting=Some((st.doc.name.clone(),snapshot(st.doc.clone(),1600,ui.ctx())));
                }
            }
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
    for (side,label) in ["左侧","右侧","底部"].iter().enumerate() {
        if ui.selectable_label(if bottom {side==2} else {side==usize::from(w.right)}, crate::i18n::station(label)).clicked() {
            w.bottom=side==2;
            w.right=side==1;
            if w.bottom { w.columns=false; }
            changed=true;
        }
    }
    ui.separator();
    for (label, large, cols, width) in [("小图", false, false, 152.), ("大图", true, false, 212.), ("双列", false, true, 270.)] {
        if ui.add_enabled(!cols || !bottom, Button::new(crate::i18n::station(label)).selected(w.columns == cols && (cols || w.large == large))).clicked() {
            w.large = large;
            w.columns = cols;
            if !bottom { w.width = width; } else { w.height=if large {228.} else {155.}; }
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
        if ui.button(crate::i18n::station(label)).clicked() {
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
pub(super) fn ellipsize(ui:&Ui,name:&str,width:f32)->String {
    let fits=|s:&str|ui.painter().layout_no_wrap(s.to_owned(),egui::TextStyle::Small.resolve(ui.style()),ui.visuals().text_color()).size().x<=width;
    if fits(name){return name.into();}
    let chars:Vec<_>=name.chars().collect();
    for n in (2..chars.len().min(80)).rev() {
        let head=(n*2/5).max(1);
        let label=format!("{}…{}",chars[..head].iter().collect::<String>(),chars[chars.len()-n+head..].iter().collect::<String>());
        if fits(&label){return label;}
    }
    "…".into()
}
pub(crate) fn author_strip(app: &mut PhotocraftApp) {
    initialize(app);
    let w = &mut app.delivery.workspace;
    w.rail = true;
    w.bottom = false;
    w.right = false;
    w.large = false;
    w.columns = false;
    w.width = 152.;
    w.persist();
}

pub(crate) fn fixed_canvas(app:&mut PhotocraftApp, ui:&mut Ui) {
    initialize(app);
    let mut canvas = ui.available_rect_before_wrap();
    if !app.delivery.workspace.rail || app.session.active().is_none() || canvas.width()<260. {
        crate::canvas::document_area(app,ui);
        return;
    }
    let mut strip=canvas;
    let w=&mut app.delivery.workspace;
    let bottom=w.bottom;
    let edge = if bottom {
        strip.min.y=strip.max.y-w.height.max(140.).min(canvas.height()*0.55);
        canvas.max.y=strip.min.y-1.;
        egui::Rect::from_center_size(strip.center_top(),vec2(strip.width(),7.))
    } else {
        let width=w.width.max(132.).min(canvas.width()*0.45);
        if w.right {strip.min.x=strip.max.x-width;canvas.max.x=strip.min.x;}
        else {strip.set_width(width);canvas.min.x=strip.max.x+1.;}
        egui::Rect::from_center_size(if w.right {strip.left_center()} else {strip.right_center()},vec2(7.,strip.height()))
    };
    let grip=ui.interact(edge,ui.scope_id().with("rail-grip"),egui::Sense::drag())
        .on_hover_cursor(if bottom {egui::CursorIcon::ResizeVertical} else {egui::CursorIcon::ResizeHorizontal});
    if bottom || !w.right {
        ui.painter().rect_filled(edge.shrink(2.5),1.,ui.style().interact(&grip).bg_stroke.color);
    }
    if grip.dragged() {
        let delta=ui.input(|i|i.pointer.delta());
        if bottom { w.height=(strip.height()-delta.y).clamp(140.,360.); }
        else { w.width=(strip.width()+if w.right {-delta.x} else {delta.x}).clamp(132.,380.); }
    }
    if grip.drag_stopped(){ w.persist(); }
    ui.scope_builder(egui::UiBuilder::new().id_salt("fixed-onestep").max_rect(strip.shrink(4.)).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
        ui.shrink_clip_rect(strip);
        chrome::toolbar(ui);
        let mut body=ui.available_rect_before_wrap();
        if !bottom {body.max.y-=31.;}
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| rail(app,ui));
        let close=egui::Rect::from_min_size(body.left_bottom()+vec2(0.,4.),vec2(body.width(),24.));
        if !bottom && ui.put(close, Button::new("×  关闭")).clicked() { set_special(app,"studioStrip",false); }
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

    let mut switch = None;
    let mut close_id = None;
    let mut to = None;
    let mut over = None;
    let mut copy = None;
    let mut arrange = None;
    let bottom = w.bottom;
    let mut placement = None;
    let mut resize = false;
    let mut header = |w: &mut Workspace, ui: &mut Ui, arrange: &mut Option<&'static str>| {
        ui.spacing_mut().item_spacing.x = 3.;
        ui.menu_button(
            if ui.available_width() < 95. {
                crate::i18n::station("视图").to_owned()
            } else {
                let label = if bottom { "底部单行" } else if w.columns { "双列" } else if w.large { "大图" } else { "小图" };
                format!("{}  ···", crate::i18n::station(label))
            },
            |ui| {
                rail_menu(w, ui, bottom, &mut placement, arrange, &mut resize);
            },
        )
        .response
        .on_hover_text(crate::i18n::station("缩略图与文档排列"));
    };
    ui.horizontal(|ui| {
        ui.strong(strip_name());
        let (icon, response) = ui.allocate_exact_size(vec2(24., 22.), egui::Sense::click());
        let visuals = ui.style().interact(&response);
        if response.hovered() || response.is_pointer_button_down_on() {
            ui.painter().rect_filled(icon.shrink(2.), 3., visuals.weak_bg_fill.gamma_multiply(0.55));
        }
        let (nx, ny) = if bottom { (3, 1) } else if w.columns { (2, 2) } else if w.large { (1, 2) } else { (1, 3) };
        let cell = vec2(13. / nx as f32, 13. / ny as f32);
        for y in 0..ny {
            for x in 0..nx {
                let pos = icon.center() - vec2(6.5, 6.5) + vec2(x as f32 * cell.x, y as f32 * cell.y);
                let rect = egui::Rect::from_min_size(pos, cell).shrink(1.);
                ui.painter().rect_stroke(rect, 1., visuals.fg_stroke, egui::StrokeKind::Inside);
            }
        }
        if response.on_hover_text("切换缩略图布局").clicked() {
            if bottom { w.large=!w.large; w.height=if w.large {228.}else{155.}; }
            else {
                (w.large,w.columns,w.width)=if w.columns {(true,false,212.)}else if w.large {(false,false,152.)}else{(false,true,270.)};
            }
            w.persist();
        }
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
            if r.clicked_by(egui::PointerButton::Middle) {
                close_id = Some(st.doc.id);
            }
            if r.drag_started_by(egui::PointerButton::Primary) {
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
            if !ui.is_rect_visible(rect) {continue;}
            let text = egui::Rect::from_min_size(rect.left_bottom() + vec2(5., -23.), vec2(width - 10., 20.));
            ui.painter().with_clip_rect(text.intersect(ui.clip_rect())).text(
                text.left_center(),
                egui::Align2::LEFT_CENTER,
                ellipsize(ui,&st.doc.name,text.width()),
                egui::TextStyle::Small.resolve(ui.style()),
                visuals.text_color(),
            );
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &st.doc.name));
            r.context_menu(|ui| {
                ui.menu_button(format!("{} {}", strip_name(), crate::i18n::station("视图")), |ui| rail_menu(w, ui, bottom, &mut placement, &mut arrange, &mut resize));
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
            if r.on_hover_text(&st.doc.name).clicked() {
                switch = Some(idx)
            }
        }
    });
    if let Some(id) = close_id {
        w.drag = None;
        crate::canvas::tabs::close_document(app, ui.ctx(), id);
        return;
    }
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

    if let Some(zone) = placement {
        super::position(app, "studioStrip", "canvas", zone);
    } else if resize && let Err(e) = fit_strip(app) {
        app.delivery.message = e;
    }
    if let Some(idx) = over {
        if let Some(st)=app.session.documents().get(idx){crate::panels::layer_transfer::over_tab(app,ui.ctx(),crate::state::ViewKey::first(st.doc.id));}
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
        if active != Some(idx) {
            if let Err(error) = app.run("document.activate", json!({"document":idx})) {
                app.delivery.message = error;
                return;
            }
        }
        app.ui.chrome.home = None;
        ui.ctx().request_repaint();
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
            paste = ui.button(crate::i18n::station("粘贴")).clicked();
        });
    });
    if paste || pick {
        let result = if paste { super::clipboard(&mut app.services.clipboard_get_image) } else { super::open_image() };
        match result {
            Ok(Some((name, img))) => {
                w.serial += 1;
                w.pins.push(Pin { turns: 0, key: w.serial, name, image: pixels::texture(ui.ctx(), "Pin", &img), source:img, zoom: 0.,closing:None });
                w.current = w.pins.len() - 1;
            }
            Ok(None) => {}
            Err(e) => app.delivery.message = e,
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq)]
enum PinTool {
    Rotate,
    Open,
    Close,
    Resize,
}

fn pin_tool(ui: &mut Ui, center: egui::Pos2, tool: PinTool) -> egui::Response {
    use egui::{Color32, CursorIcon, Rect, Sense, Shape, Stroke};
    let hit = Rect::from_center_size(center, vec2(26., 26.));
    let resize = tool == PinTool::Resize;
    let response = ui.interact(hit, ui.scope_id().with(tool), if resize { Sense::drag() } else { Sense::click() }).on_hover_cursor(if resize {
        CursorIcon::ResizeNwSe
    } else {
        CursorIcon::PointingHand
    });
    let active = response.hovered() || response.is_pointer_button_down_on() || response.has_focus();
    let dark = ui.visuals().dark_mode;
    let bg = if active {
        if tool == PinTool::Close { Color32::from_rgb(211, 55, 65) } else { Color32::from_rgb(0, 109, 209) }
    } else if dark {
        Color32::from_rgba_unmultiplied(33, 36, 42, 232)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 237)
    };
    let ink = if dark || active { Color32::WHITE } else { Color32::from_rgb(39, 47, 58) };
    let p = ui.painter();
    let disk = hit.shrink(2.);
    p.add(egui::Shadow { offset: [0, 1], blur: 6, spread: 0, color: Color32::from_black_alpha(44) }.as_shape(disk, 11));
    p.circle(center, 11., bg, Stroke::new(0.6, ink.gamma_multiply(0.19)));
    let pen = Stroke::new(1.5, ink);
    let line = |points: &[(f32, f32)]| {
        p.add(Shape::line(points.iter().map(|&(x, y)| center + vec2(x, y)).collect(), pen));
    };
    let labels = match tool {
        PinTool::Rotate => {
            p.add(Shape::line(
                (0..=28)
                    .map(|i| {
                        let t = 0.22 + i as f32 * 5.23 / 28.;
                        center + vec2(t.cos(), t.sin()) * 5.
                    })
                    .collect(),
                pen,
            ));
            line(&[(3.2, -6.8), (3.4, -3.6), (-0.1, -3.4)]);
            ("顺时针旋转", "Rotate clockwise")
        }
        PinTool::Open => {
            line(&[(-1., -5.), (-5., -5.), (-5., 5.), (5., 5.), (5., 1.)]);
            line(&[(0., -5.), (5., -5.), (5., 0.)]);
            line(&[(5., -5.), (-0.8, 0.8)]);
            ("在编辑器中打开", "Open in editor")
        }
        PinTool::Close => {
            line(&[(-4., -4.), (4., 4.)]);
            line(&[(-4., 4.), (4., -4.)]);
            ("关闭", "Close")
        }
        PinTool::Resize => {
            line(&[(-4.6, -0.6), (-4.6, -4.6), (-0.6, -4.6)]);
            line(&[(0.6, 4.6), (4.6, 4.6), (4.6, 0.6)]);
            line(&[(-4.5, -4.5), (4.5, 4.5)]);
            ("拖动缩放", "Drag to resize")
        }
    };
    response.on_hover_text(if crate::i18n::current().code().starts_with("zh") { labels.0 } else { labels.1 })
}

fn pin_zone(ctx: &egui::Context) -> Option<egui::Rect> {
    let button = button_rect(ctx, "studioNotes")?;
    Some(egui::Rect::from_min_max(button.min - vec2(112., 44.), button.max + vec2(112., 100.)).intersect(ctx.content_rect()))
}

pub(crate) fn pin_drag_preview(app: &mut PhotocraftApp, ctx: &egui::Context) {
    if !ctx.input(|i| !i.raw.hovered_files.is_empty() && i.raw.hovered_files.iter().all(|file| file.path.as_ref().is_none_or(|path| image::ImageFormat::from_path(path).is_ok()))) || app.dialog_open() {
        return;
    }
    let Some(zone) = pin_zone(ctx) else { return };
    let Some(pos) = app.cursor_pos(ctx) else { return };
    if !zone.expand(42.).contains(pos) {
        return;
    }
    let active = zone.contains(pos);
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("pcs-pin-preview")));
    let color = if ctx.global_style().visuals.dark_mode { egui::Color32::from_rgb(92, 189, 255) } else { egui::Color32::from_rgb(0, 106, 202) };
    let r = zone.shrink(2.);
    p.rect_filled(r, 6., color.gamma_multiply(if active { 0.16 } else { 0.06 }));
    let path = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    p.extend(egui::Shape::dashed_line(&path, egui::Stroke::new(if active { 2.5 } else { 1.5 }, color), 8., 5.));
    let label = match (active, crate::i18n::current().code().starts_with("zh")) {
        (true, true) => "松开固定参考图",
        (false, true) => "拖到框内固定参考图",
        (true, false) => "Drop to pin",
        (false, false) => "Drag here to pin",
    };
    let badge = egui::Rect::from_center_size(r.center(), vec2(146., 30.));
    p.rect_filled(badge, 15., egui::Color32::from_rgb(0, 96, 178));
    p.text(r.center(), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(13.), egui::Color32::WHITE);
}

// Each pin owns its viewport. Closing a pin never changes a document.
pub(super) fn float_pins(app:&mut PhotocraftApp,ctx:&egui::Context){
    let w=&mut app.delivery.workspace;
    if w.pins.is_empty(){return;}
    let icon=w.icons.get(1).map(|t|t.id());
    let mut open=None;
    let screen=ctx.input(|i|i.viewport().monitor_size).unwrap_or(ctx.content_rect().size());
    w.pins.retain_mut(|pin|{
        let original=pin.image.size_vec2();
        let size=if pin.turns%2==0{original}else{vec2(original.y,original.x)};
        let fit=|area:egui::Vec2|(area.x/size.x).min(area.y/size.y);
        let max=fit(screen-vec2(32.,82.)).max(0.01);
        let min=(86./size.x.max(size.y)).min(max);
        if pin.zoom==0.{pin.zoom=fit((screen*0.5).min(vec2(400.,440.)));}
        pin.zoom=pin.zoom.clamp(min,max);
        let bounds=(size*pin.zoom).max(vec2(94.,44.))+vec2(32.,40.);
        let mut remove=false;
        let builder=egui::ViewportBuilder::default().with_title(&pin.name)
            .with_decorations(false).with_transparent(true).with_has_shadow(false).with_resizable(false)
            .with_inner_size(bounds).with_window_level(egui::WindowLevel::AlwaysOnTop);
        let id=egui::ViewportId::from_hash_of(("pcs-floating-pin",pin.key));
        let _=ctx.try_show_viewport_immediate(id,builder,|ui,class|{
            if class==egui::ViewportClass::EmbeddedWindow{return;}
            remove=ui.input(|i|i.viewport().close_requested());
            let origin=ui.ctx().content_rect().min+vec2(16.,22.)+((bounds-vec2(32.,40.))-size*pin.zoom)*0.5;
            let now=ui.input(|i|i.time);
            let mut rect=egui::Rect::from_min_size(origin,size*pin.zoom);
            if let Some(t)=pin.closing{
                let k=(1.-(now-t) as f32/0.14).clamp(0.,1.);
                if k<=0.{remove=true;return;}
                rect=egui::Rect::from_center_size(rect.center(),rect.size()*k);
                ui.ctx().request_repaint();
            }
            ui.painter().add(egui::Shadow {
                offset: [0, 3], blur: 24, spread: 0, color: egui::Color32::from_black_alpha(40),
            }.as_shape(rect, 3));
        let mut mesh = egui::Mesh::with_texture(pin.image.id());
        let corners = [egui::pos2(0.,0.),egui::pos2(1.,0.),egui::pos2(1.,1.),egui::pos2(0.,1.)];
        for (i, point) in [rect.left_top(),rect.right_top(),rect.right_bottom(),rect.left_bottom()].into_iter().enumerate() {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: point, uv: corners[(i+4-pin.turns)%4], color: egui::Color32::WHITE,
            });
        }
        mesh.indices.extend_from_slice(&[0,1,2,0,2,3]);
        ui.painter().add(mesh);

            let tag=egui::Rect::from_center_size(rect.center_top(),vec2(34.,34.));
            if let Some(icon)=icon{ui.painter().image(icon,tag,egui::Rect::from_min_max(egui::Pos2::ZERO,egui::pos2(1.,1.)),egui::Color32::WHITE);}
            else{ui.painter().circle_filled(tag.center(),9.,egui::Color32::RED);}
            if pin.closing.is_some(){return;}
            let body=ui.interact(rect,ui.scope_id().with("move"),egui::Sense::drag()).on_hover_cursor(egui::CursorIcon::Grab);
            let head=ui.interact(tag,ui.scope_id().with("pin"),egui::Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
            if head.clicked(){pin.closing=Some(now);ui.ctx().request_repaint();}
            if body.drag_started()||head.drag_started(){ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);}
            if ui.input(|i|i.pointer.hover_pos().is_some()){
                let top = rect.top()+18.;
                let left = rect.left().min(rect.center().x-47.)+18.;
                let right = rect.right().max(rect.center().x+47.)-18.;
                let stacked = rect.width()<116. && rect.height()>105.;
                let open_at = if stacked { egui::pos2(right,top+28.) } else { egui::pos2(right-28.,top) };
                let rotate_at = egui::pos2(left,top);
                if pin_tool(ui,rotate_at,PinTool::Rotate).clicked(){pin.turns=(pin.turns+1)%4;ctx.request_repaint_of(egui::ViewportId::ROOT);}
                if pin_tool(ui,open_at,PinTool::Open).clicked(){open=Some((pin.name.clone(),pin.source.clone(),pin.turns));}
                if pin_tool(ui,egui::pos2(right,top),PinTool::Close).clicked(){pin.closing=Some(now);ui.ctx().request_repaint();}
                let grip=pin_tool(ui,rect.max-vec2(6.,6.),PinTool::Resize);
                let delta=ui.input(|i|i.events.iter().map(|e|match e{
                    egui::Event::MouseWheel{unit,delta,..}=>delta.y/if *unit==egui::MouseWheelUnit::Point{60.}else{1.},_=>0.
                }).sum::<f32>());
                let mut z=pin.zoom*1.12_f32.powf(delta)*ui.input(|i|i.zoom_delta());
                if grip.dragged()&&let Some(p)=grip.interact_pointer_pos(){z=(p+vec2(6.,6.)-origin).dot(size)/size.length_sq();}
                z=z.clamp(min,max);
                if (z-pin.zoom).abs()>0.00001{
                    pin.zoom=z;
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize((size*z).max(vec2(94.,44.))+vec2(32.,40.)));
                    ctx.request_repaint_of(egui::ViewportId::ROOT);
                }
            }
        });
        if remove{ctx.request_repaint_of(egui::ViewportId::ROOT);}
        !remove
    });
    if let Some((name,mut img,turns))=open{
        for _ in 0..turns{img=image::imageops::rotate90(&img);}
        let stem=Path::new(&name).file_stem().unwrap_or_default().to_string_lossy();
        app.delivery.message=pixels::png(&img).and_then(|b|app.open_bytes(&format!("{stem}.png"),&b).map(|_|())).err().unwrap_or_default();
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

fn pin_result(app:&mut PhotocraftApp,ctx:&egui::Context,result:super::ImageInput){
    let w=&mut app.delivery.workspace;
    match result {
        Ok(Some((name,img))) if w.pins.len()<8 && w.waiting.is_none()=>{
            w.serial+=1;
            w.pins.push(Pin{turns:0,key:w.serial,name,image:pixels::texture(ctx,"Pin",&img),source:img,zoom:0.,closing:None});
            w.current=w.pins.len()-1;
            ctx.request_repaint();
        }
        Err(e)=>app.delivery.message=e,
        _=>app.delivery.message="请检查参考图，最多固定 8 张".into(),
    }
}
pub(crate) fn pin_drop(app:&mut PhotocraftApp,ctx:&egui::Context,at:Option<egui::Pos2>,files:&[craft::ui::runtime::drag::OsFile])->bool {
    if app.dialog_open() || !pin_zone(ctx).zip(at).is_some_and(|(r,p)|r.contains(p))
        || files.is_empty() || !files.iter().all(|file|file.path.as_ref().is_some_and(|path|image::ImageFormat::from_path(path).is_ok())) {return false;}
    for file in files{
        if let Some(path)=file.path.as_deref(){pin_result(app,ctx,super::open_pin(path.to_owned()));}
    }
    true
}

// Normalise the visible disc, ignoring soft shadows and transparent PNG margins.
fn disc_texture(image: image::RgbaImage) -> image::RgbaImage {
    let (w,h)=image.dimensions();
    let (mut left,mut top,mut right,mut bottom)=(w,h,0,0);
    for (x,y,p) in image.enumerate_pixels() {
        if p[3]>=128 {
            left=left.min(x); top=top.min(y); right=right.max(x); bottom=bottom.max(y);
        }
    }
    if left>=right || top>=bottom {return image;}
    let crop=image::imageops::crop_imm(&image,left,top,right-left+1,bottom-top+1).to_image();
    image::imageops::resize(&crop,56,56,image::imageops::FilterType::Lanczos3)
}
