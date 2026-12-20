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
    local: Option<Local>,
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
struct Local {
    key: (u64, u64),
    rect: photocraft_geom::Rect,
    quality: u8,
    original: RgbaImage,
    texture: TextureHandle,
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
            _ => (2, self.quality(app, ui)),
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
    fn quality(&mut self, app: &mut PhotocraftApp, ui: &mut Ui) -> Result<(), String> {
        let st = app.session.active().ok_or("请先打开文档")?;
        let sel = st.doc.selection.as_ref().ok_or("先框选需要降低画质的区域")?;
        let key = (st.doc.id.0, st.revision);
        if self.local.as_ref().is_none_or(|t| t.key != key) {
            let rect = pixels::bounds(&st.doc)?;
            let original = pixels::snapshot(&st.doc, None, rect)?;
            let texture = pixels::texture(ui.ctx(), "Local quality", &bounded(&compress(&bounded(&original), 52)?));
            self.local = Some(Local { key, rect, original, texture, quality: 52 });
            self.status[2].clear();
        }
        let local = self.local.as_mut().ok_or("读取选区失败")?;
        ui.label(format!("选区    {} × {} px", local.rect.width(), local.rect.height()));
        preview(ui, &local.texture, 210.);
        if ui.add(egui::Slider::new(&mut local.quality, 1..=100).text("JPEG 品质")).changed() {
            local.texture = pixels::texture(ui.ctx(), "Local quality", &compress(&bounded(&local.original), local.quality)?);
        }
        ui.weak("使用可见画面。只在选区添加压缩效果，保留原图层和选区边缘。");
        if ui.button("生成独立图层").clicked() {
            let pic = compress(&local.original, local.quality)?;
            let mask = sel.clone();
            pixels::place(app, local.rect, &pic, "区域画质", Some(mask))?;
        }
        Ok(())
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
