//! Separate editors for type projection, shape paints and local quality.
use super::*;
use base64::Engine as _;
use egui::{Color32, TextureHandle, Ui, pos2, vec2};
use image::RgbaImage;
use photocraft_compose::studio_surface as fx;
use photocraft_doc::LayerContent;
#[derive(Default)]
pub(super) struct Editor {
    text: Option<Text>,
    paint: Option<Paint>,
    stroke: bool,
    quality: u8,
    status: [String; 3],
}
struct Text {
    key: (u64, u64, u64),
    q: fx::Quad,
    icon: TextureHandle,
    drag: Option<usize>,
    padding: f32,
}
struct Paint {
    key: (u64, u64, u64, bool),
    options: [f32; 5],
    tint: [u8; 3],
    texture: Option<TextureHandle>,
    pic: Option<RgbaImage>,
}
fn preview(ui: &mut Ui, t: &TextureHandle, height: f32) {
    let d = t.size_vec2();
    let k = ((ui.available_width().max(48.) - 6.) / d.x).min(height / d.y);
    ui.image((t.id(), d * k));
}
impl Editor {
    pub(super) fn panel(&mut self, app: &mut PhotocraftApp, ui: &mut Ui, id: &str) {
        let (index, value) = match id {
            "studioPhoto" => (0, self.picture(app, ui)),
            "studioPerspective" => (1, self.quad(app, ui)),
            _ => return,
        };
        if let Err(e) = value {
            self.status[index] = e
        }
        if !self.status[index].is_empty() {
            ui.label(&self.status[index]);
        }
    }
    fn quad(&mut self, app: &mut PhotocraftApp, ui: &mut Ui) -> Result<(), String> {
        let st = app.session.active().ok_or("请打开文档")?;
        let doc = &st.doc;
        let id = st.active_layer.ok_or("请选择文字层")?;
        let layer = doc.layer(id).ok_or("找不到图层")?;
        if !matches!(layer.content, LayerContent::Text(_)) {
            return Err("请选择文字层，可多选文字同步调整".into());
        }
        let b = layer.surface().map(|s| s.content_bounds()).filter(|r| !r.is_empty()).ok_or("文字没有像素内容")?;
        let key = (doc.id.0, st.revision, id.0);
        if self.text.as_ref().is_none_or(|t| t.key != key) {
            let mut tmp = doc.as_ref().clone();
            if let Some(l) = tmp.layer_mut(id) {
                fx::set_quad(l, fx::UNIT);
            }
            let sample = pixels::snapshot(&tmp, Some(id), b)?;
            self.text = Some(Text {
                key,
                q: fx::quad(layer).unwrap_or(fx::UNIT),
                icon: pixels::texture(ui.ctx(), "Type surface", &bounded(&sample)),
                drag: None,
                padding: 0.68,
            });
            self.status[1].clear();
        }
        let t = self.text.as_mut().ok_or("文字预览失败")?;
        ui.label(&layer.name);
        ui.weak("拖动橙色四角，按回车应用。增大留白可向外拉伸。");
        let width = ui.available_width().max(80.);
        let (rect, r) = ui.allocate_exact_size(vec2(width, (width * 0.68).clamp(152., 312.)), egui::Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 5., Color32::from_gray(79));
        let scale = (width / b.width() as f32).min(rect.height() / b.height() as f32) / (1. + t.padding);
        let dims = vec2(b.width() as f32, b.height() as f32) * scale;
        let origin = rect.center() - dims * 0.5;
        if let Some(p) = r.interact_pointer_pos() {
            if r.drag_started() {
                let start = p - r.drag_delta();
                t.drag = t.q.iter().position(|[x, y]| (origin + vec2(x * dims.x, y * dims.y)).distance(start) < 21.);
            }
            if r.dragged()
                && let Some(k) = t.drag
            {
                let mut next = t.q;
                next[k] = [((p.x - origin.x) / dims.x).clamp(-2., 3.), ((p.y - origin.y) / dims.y).clamp(-2., 3.)];
                if fx::valid(next) {
                    t.q = next;
                }
            }
        }
        if r.drag_stopped() {
            t.drag = None;
        }
        let p = t.q.map(|[x, y]| origin + vec2(x * dims.x, y * dims.y));
        let mut mesh = egui::Mesh::with_texture(t.icon.id());
        let [a, b1, c, d] = p;
        let (e, f, k) = (b1 - c, d - c, (a - b1) + (c - d));
        let det = e.x * f.y - e.y * f.x;
        if det.abs() > 1e-5 {
            let g = (k.x * f.y - k.y * f.x) / det;
            let h = (e.x * k.y - e.y * k.x) / det;
            for y in 0..=16 {
                for x in 0..=16 {
                    let (u, v) = (x as f32 / 16., y as f32 / 16.);
                    let pos = a + ((b1 - a) * ((1. + g) * u) + (d - a) * ((1. + h) * v)) / (1. + g * u + h * v);
                    mesh.vertices.push(egui::epaint::Vertex { pos, uv: pos2(u, v), color: Color32::WHITE });
                    if x > 0 && y > 0 {
                        let last = y * 17 + x;
                        mesh.add_triangle(last - 18, last - 17, last);
                        mesh.add_triangle(last, last - 1, last - 18);
                    }
                }
            }
            painter.add(egui::Shape::mesh(mesh));
        }
        let orange = Color32::from_rgb(255, 171, 72);
        for i in 0..4 {
            painter.line_segment([p[i], p[(i + 1) % 4]], (1.2, orange));
            painter.circle_filled(p[i], 5., orange);
        }
        ui.add(egui::Slider::new(&mut t.padding, 0.25..=4.).text("留白"));
        ui.horizontal_wrapped(|ui| {
            if ui.button("向右收窄").clicked() {
                t.q = [[0., 0.], [1., 0.22], [1., 0.78], [0., 1.]];
            }
            if ui.button("向左收窄").clicked() {
                t.q = [[0., 0.22], [1., 0.], [1., 1.], [0., 0.78]];
            }
            if ui.button("还原四角").clicked() {
                t.q = fx::UNIT;
            }
        });
        let ids = st
            .selected_layers()
            .iter()
            .filter(|id| doc.layer(**id).is_some_and(|l| matches!(l.content, LayerContent::Text(_))))
            .map(|id| id.0)
            .collect::<Vec<_>>();
        if ui.button(format!("应用至 {} 个文字层", ids.len())).clicked()
            || ui.input(|i| i.key_pressed(egui::Key::Enter)) && ui.ui_contains_pointer() && !ui.ctx().egui_wants_keyboard_input()
        {
            app.run("layer.studioPerspective", json!({"layers":ids,"quad":t.q}))?;
        }
        Ok(())
    }
    fn picture(&mut self, app: &mut PhotocraftApp, ui: &mut Ui) -> Result<(), String> {
        let st = app.session.active().ok_or("请先打开文档")?;
        let id = st.active_layer.ok_or("请选择形状")?;
        let layer = st.doc.layer(id).ok_or("没有图层")?;
        if !matches!(layer.content, LayerContent::Shape(_)) {
            return Err("选择矩形、椭圆或自定义形状后添加图片".into());
        }
        ui.strong(&layer.name);
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.stroke, false, "图片填充");
            ui.selectable_value(&mut self.stroke, true, "图片描边");
        });
        let key = (st.doc.id.0, st.revision, id.0, self.stroke);
        if self.paint.as_ref().is_none_or(|a| a.key != key) {
            let current = fx::photo(layer, self.stroke);
            let texture = current
                .and_then(|p| RgbaImage::from_raw(p.width, p.height, p.data.to_vec()))
                .map(|pic| pixels::texture(ui.ctx(), "Shape image", &bounded(&pic)));
            self.paint = Some(Paint {
                key,
                tint: current.map_or([47, 105, 205], |p| p.tint),
                options: current.map_or([1., 0., 0., 0., 0.], |p| p.options),
                texture,
                pic: None,
            });
            self.status[0].clear();
        }
        let paint = self.paint.as_mut().ok_or("无法读取形状")?;
        let mut load = None;
        ui.horizontal_wrapped(|ui| {
            if ui.button("选取图片…").clicked() {
                load = Some(open_image());
            }
            if ui.button("从剪贴板").clicked() {
                load = Some(clipboard(&mut app.services.clipboard_get_image));
            }
        });
        if let Some(input) = load
            && let Some((_, pic)) = input?
        {
            paint.texture = Some(pixels::texture(ui.ctx(), "Picture paint", &pic));
            paint.pic = Some(pic);
        }
        if let Some(t) = &paint.texture {
            preview(ui, t, 142.);
        }
        ui.spacing_mut().slider_width = (ui.available_width() - 120.).clamp(60., 240.);
        let [scale, x, y, amount, blend] = &mut paint.options;
        ui.add(egui::Slider::new(scale, 1.0..=6.).text("缩放"));
        ui.add(egui::Slider::new(x, -1.0..=1.).text("水平"));
        ui.add(egui::Slider::new(y, -1.0..=1.).text("垂直"));
        ui.horizontal(|ui| {
            ui.color_edit_button_srgb(&mut paint.tint);
            ui.weak("叠加纯色");
        });
        ui.add(egui::Slider::new(amount, 0.0..=1.).text("色调"));
        ui.add(egui::Slider::new(blend, 0.0..=1.).text("渐变"));
        ui.weak("渐变向下过渡到形状原有的填充或描边颜色。");
        ui.separator();
        let mut remove = false;
        let mut apply = false;
        ui.horizontal_wrapped(|ui| {
            apply = ui.add_enabled(paint.texture.is_some(), egui::Button::new("应用图片")).clicked();
            remove = ui.add_enabled(fx::photo(layer, self.stroke).is_some(), egui::Button::new("移除图片")).clicked();
        });
        if apply || remove {
            let mut p = json!({"layer":id.0,"stroke":self.stroke,"options":paint.options,"tint":paint.tint,"remove":remove});
            if !remove && let Some(pic) = &paint.pic {
                p["width"] = json!(pic.width());
                p["height"] = json!(pic.height());
                p["rgba"] = json!(base64::engine::general_purpose::STANDARD.encode(pic.as_raw()));
            }
            app.run("layer.studioPhoto", p)?;
        }
        Ok(())
    }
    pub(super) fn quality_key(&mut self, event: &egui::Event) -> bool {
        use egui::Key::*;
        match event {
            egui::Event::Key { key, modifiers, pressed, .. } if modifiers.is_none() => {
                let Some(i) = [Num1,Num2,Num3,Num4,Num5,Num6,Num7,Num8,Num9].iter().position(|k| k == key) else { return false };
                if *pressed { self.quality = (i as u8 + 1) * 10; }
                true
            }
            egui::Event::Text(text) => matches!(text.as_bytes(), [b'1'..=b'9']),
            _ => false,
        }
    }
    pub(super) fn reset_quality(&mut self) {
        self.quality = 50;
        self.status[2].clear();
    }
}

// Commands may arrive after raw_input_hook (e.g. via the control surface).
// Read one digit at a time so fast presses cannot form a two-digit opacity.
pub(crate) fn quality_shortcut(app: &mut PhotocraftApp, f: &craft::ui::runtime::commands::Fired) -> bool {
    if !app.delivery.local_open { return false; }
    let Some(entry) = craft::ui::canvas::OpacityDigit::entry(&mut Default::default(), f) else { return false };
    if entry.second || !(10.0..=90.0).contains(&entry.percent) { return false; }
    app.opacity_keys = Default::default();
    app.delivery.surfaces.quality = entry.percent as u8;
    app.ctx().request_repaint();
    true
}

fn apply_quality(app: &mut PhotocraftApp, quality: u8) -> Result<(), String> {
    let st = app.session.active().ok_or("请先打开文档")?;
    let mask = st.doc.selection.clone().ok_or("请先框选需要压缩的区域")?;
    let rect = pixels::bounds(&st.doc)?;
    let original = pixels::snapshot(&st.doc, None, rect)?;
    let pic = compress(&original, quality)?;
    pixels::place_quality(app, rect, &pic, mask)
}

pub(super) fn quality_window(app: &mut PhotocraftApp, ctx: &egui::Context) {
    let screen = ctx.content_rect().shrink(6.);
    let anchor=workspace::button_rect(ctx,"studioLocal")
        .map_or(egui::pos2(screen.right()-166.,screen.top()+60.),|r|r.center_bottom());
    let mut open = true;
    let mut cancel = false;
    let mut apply = false;
    let state = &mut app.delivery.surfaces;
    egui::Window::new("区域压缩")
        .id(egui::Id::new("studio-local-quality"))
        .open(&mut open)
        .fixed_pos(anchor + vec2(-153., 6.))
        .default_size(vec2(292., 215.))
        .constrain_to(screen)
        .collapsible(false).resizable(false)
        .show(ctx, |ui| {
            crate::export_dialog::studio::utility_escape(ui);
            let width = 292_f32.min((screen.width() - 24.).max(160.));
            ui.set_width(width);
            ui.spacing_mut().item_spacing = vec2(10., 10.);
            ui.label("为选区添加类似图片经网络转发后的压缩质感，减少清晰度差异，让选区与周围画面更自然地融合。");
            ui.strong("JPEG 品质    1–9");
            for row in 0..3 {
                ui.horizontal(|ui| {
                    for col in 1..=3 {
                        let q = (row * 3 + col) * 10;
                        let text = format!("{q}%");
                        let button = if state.quality == q {
                            chrome::primary(&text, crate::theme::Tokens::get(ctx).dark)
                        } else { egui::Button::new(&text) };
                        if ui.add_sized([(width - 20.) / 3., 26.], button).clicked() {
                            state.quality = q;
                        }
                    }
                });
            }
            let selected = app.session.active().is_some_and(|st| st.doc.selection.is_some());
            if !selected {
                ui.weak("请先框选需要压缩的区域");
            } else if !state.status[2].is_empty() {
                ui.label(&state.status[2]);
            }
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    apply = ui.add_enabled(selected, chrome::primary("确定", crate::theme::Tokens::get(ctx).dark)).clicked();
                    cancel = ui.button("取消").clicked();
                });
            });
        });
    let quality = state.quality;
    if !open || cancel {
        app.delivery.local_open = false;
    } else if apply {
        match apply_quality(app, quality) {
            Ok(()) => app.delivery.local_open = false,
            Err(e) => app.delivery.surfaces.status[2] = e,
        }
    }
}
fn compress(src: &RgbaImage, q: u8) -> Result<RgbaImage, String> {
    let mut bytes = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, q)
        .encode_image(&image::DynamicImage::ImageRgba8(src.clone()).to_rgb8())
        .map_err(|e| e.to_string())?;
    let mut out = image::load_from_memory(&bytes).map_err(|e| e.to_string())?.to_rgba8();
    for (a, b) in out.pixels_mut().zip(src.pixels()) {
        a[3] = b[3];
    }
    Ok(out)
}

#[test]
fn region_quality_top_and_undo() {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width": 96, "height": 64})).unwrap();
    let lower = app.run("layer.new.layer", json!({"name":"Lower"})).unwrap()["layer"].clone();
    app.run("layer.new.layer", json!({"name":"Upper"})).unwrap();
    app.run("layer.select", json!({"layer":lower})).unwrap();
    app.run("select.rect", json!({"x": 8,"y": 8,"width": 16,"height": 16})).unwrap();
    let before = app.session.active().unwrap().doc.layers.len();
    apply_quality(&mut app, 50).unwrap();
    let st = app.session.active().unwrap();
    let top = st.doc.layers.last().unwrap();
    assert_eq!(st.doc.layers.len(), before + 1);
    assert_eq!(Some(top.id), st.active_layer);
    assert_eq!(top.name, "区域画质");
    assert!(top.mask.is_some());
    app.run("edit.undo", json!({})).unwrap();
    assert_eq!(app.session.active().unwrap().doc.layers.len(), before);
}

#[test]
fn region_quality_top_inside_board() {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width": 96, "height": 64})).unwrap();
    app.run("layer.new.artboard", json!({"rect":[0,0,64,64],"name":"Page"})).unwrap();
    let board = app.session.active().unwrap().doc.layers.iter().find(|l| l.artboard().is_some()).unwrap().id;
    app.run("layer.new.layer", json!({"name":"Upper"})).unwrap();
    app.run("select.rect", json!({"x": 8,"y": 8,"width": 16,"height": 16})).unwrap();
    apply_quality(&mut app, 50).unwrap();
    let st = app.session.active().unwrap();
    let top = st.doc.layer(board).unwrap().children().unwrap().last().unwrap();
    assert_eq!(Some(top.id), st.active_layer);
    assert_eq!(top.name, "区域画质");
}

#[test]
fn quality_digits_win_only_inside_the_popup() {
    let mut app=PhotocraftApp::new(photocraft_engine::Session::new(),crate::Services::default());
    let ctx=app.ctx().clone();
    let mut raw=egui::RawInput{focused:true,..Default::default()};
    use egui::Key::*;
    app.delivery.local_open = true;
    for (i,key) in [Num1,Num2,Num3,Num4,Num5,Num6,Num7,Num8,Num9].into_iter().enumerate() {
        raw.events.push(egui::Event::Key{key,physical_key:None,modifiers:egui::Modifiers::NONE,pressed:true,repeat:false});
        raw.events.push(egui::Event::Text((i+1).to_string()));
        super::keys(&mut app,&ctx,&mut raw);
        assert!(raw.events.is_empty());
        assert_eq!(app.delivery.surfaces.quality, (i as u8+1)*10);
    }
    app.delivery.local_open=false;
    raw.events.push(egui::Event::Key{key:Num2,physical_key:None,modifiers:egui::Modifiers::NONE,pressed:true,repeat:false});
    super::keys(&mut app,&ctx,&mut raw);
    assert_eq!(raw.events.len(),1);
    assert_eq!(app.delivery.surfaces.quality,90);
    app.delivery.local_open = true;
    use craft::ui::canvas::OpacityDigit::{OpacityTwo, OpacityEight};
    for (digit, quality) in [(OpacityTwo, 20), (OpacityEight, 80)] {
        let fired = crate::blend_keys::test_fired(digit.into());
        assert!(crate::opacity_keys::fired(&mut app, &fired));
        assert_eq!(app.delivery.surfaces.quality, quality);
    }
}
