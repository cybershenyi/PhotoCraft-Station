//! Channel extraction. The preview works from a bounded proxy, the output from
//! the original layer. Repair strokes are stored in source pixel coordinates.
use super::*;
use egui::{Button, Color32, Rect, Stroke, Ui, pos2, vec2};
use image::{Rgba, RgbaImage};
use photocraft_geom::Rect as Area;
use photocraft_raster::Surface;
use std::sync::mpsc::{self, Receiver};

pub(super) struct Cutout {
    stamp: (u64, u64, LayerId),
    rect: Area,
    selection: Option<Surface>,
    source: Option<RgbaImage>,
    rx: Receiver<Result<RgbaImage, String>>,
    channels: Vec<egui::TextureHandle>,
    texture: Option<egui::TextureHandle>,
    options: Options,
    histogram: [u32; 256],
    auto: [u8; 2],
    handle: Option<usize>,
    view: usize,
    output: usize,
    zoom: f32,
    pan: egui::Vec2,
    repair: bool,
    restore: bool,
    size: f32,
    hardness: f32,
    strokes: Vec<Repair>,
    dirty: bool,
    message: String,
}
#[derive(Clone, Copy, PartialEq)]
struct Options {
    channel: usize,
    light: bool,
    black: u8,
    white: u8,
    gamma: f32,
    ink: u8,
    paper: u8,
    bold: f32,
    fill: bool,
    tint: [u8; 3],
}
struct Repair {
    restore: bool,
    radius: f32,
    hardness: f32,
    points: Vec<egui::Pos2>,
}
impl Default for Options {
    fn default() -> Self {
        Self { channel: 0, light: false, black: 0, white: 255, gamma: 1., ink: 0, paper: 0, bold: 0., fill: false, tint: [0; 3] }
    }
}
fn gray(c: usize, p: [u8; 4]) -> u8 {
    match c {
        1..=3 => p[c - 1],
        _ => ((u32::from(p[0]) * 54 + u32::from(p[1]) * 183 + u32::from(p[2]) * 19 + 128) >> 8) as u8,
    }
}
impl Options {
    fn lut(&self) -> [u8; 256] {
        let range = (self.white - self.black).max(1) as f32;
        std::array::from_fn(|i| {
            let value = (((i as f32 - self.black as f32) / range).clamp(0., 1.)).powf(1. / self.gamma);
            let v = if self.light { value } else { 1. - value };
            let floor = f32::from(self.paper) / 240.;
            let ceiling = 1. - f32::from(self.ink) / 240.;
            (((v - floor) / (ceiling - floor)).clamp(0., 1.) * 255.).round() as u8
        })
    }
}
fn stroke(pic: &mut [u8], width: u32, height: u32, s: &Repair, ratio: f32) {
    let rad = (s.radius * ratio).max(0.8);
    let mut prev = None;
    for point in &s.points {
        let b = point.to_vec2() * ratio;
        let a = prev.unwrap_or(b);
        prev = Some(b);
        let n = ((b - a).length() / (rad * 0.4).max(1.)).ceil().max(1.) as i32;
        for i in 1..=n {
            let p = a + (b - a) * (i as f32 / n as f32);
            for y in ((p.y - rad) as i32).max(0)..((p.y + rad).ceil() as i32).min(height as i32) {
                for x in ((p.x - rad) as i32).max(0)..((p.x + rad).ceil() as i32).min(width as i32) {
                    let d = (p - vec2(x as f32 + 0.5, y as f32 + 0.5)).length() / rad;
                    let k = ((1. - d) / (1. - s.hardness).max(0.001)).clamp(0., 1.);
                    let m = &mut pic[y as usize * width as usize + x as usize];
                    *m = egui::lerp(f32::from(*m)..=if s.restore { 255. } else { 0. }, k).round() as u8;
                }
            }
        }
    }
}
// One pass adds the four immediate neighbours. Always sample the previous pass
// so a stroke cannot bleed along the scan direction. Carry the winning ink colour.
fn thicken(pic: &mut RgbaImage, radius: f32, coverage: &[u8]) {
    let w = pic.width() as usize;
    let h = pic.height() as usize;
    // A partial pass interpolates the two adjacent integer dilations.
    let tenths = (radius.clamp(0., 2.) * 10.).round() as usize;
    for step in (0..tenths).step_by(10) {
        let amount = (tenths - step).min(10) as u32;
        let before = pic.clone();
        let src = before.as_raw();
        for (i, p) in pic.pixels_mut().enumerate() {
            let cap = coverage.get(i).copied().unwrap_or(255);
            if p[3] >= cap {
                continue;
            }
            let x = i % w;
            let y = i / w;
            let mut best = i;
            for j in [if x > 0 { i - 1 } else { i }, if x + 1 < w { i + 1 } else { i }, if y > 0 { i - w } else { i }, if y + 1 < h { i + w } else { i }] {
                if src[j * 4 + 3] > src[best * 4 + 3] {
                    best = j;
                }
            }
            if best != i {
                let old = u32::from(p[3]) * (10 - amount);
                let new = u32::from(src[best * 4 + 3].min(cap)) * amount;
                let alpha = old + new;
                for k in 0..3 {
                    p[k] = ((u32::from(p[k]) * old + u32::from(src[best * 4 + k]) * new + alpha / 2) / alpha) as u8;
                }
                p[3] = ((alpha + 5) / 10) as u8;
            }
        }
    }
}

pub(super) fn start(app: &mut PhotocraftApp, ctx: &egui::Context) -> Result<(), String> {
    let st = app.session.active().ok_or("请先打开图片")?;
    let id = st.active_layer.ok_or("请选择图层")?;
    let stamp = (st.doc.id.0, st.revision, id);
    let rect = pixels::bounds(&st.doc)?;
    let doc = st.doc.clone();
    let selection = doc.selection.clone();
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(pixels::snapshot(&doc, Some(id), rect));
        ctx.request_repaint();
    });
    app.delivery.cutout = Some(Cutout {
        stamp,
        rect,
        selection,
        source: None,
        rx,
        channels: vec![],
        texture: None,
        options: Options::default(),
        histogram: [0; 256],
        auto: [0, 255],
        handle: None,
        view: std::fs::read_to_string(super::config().join("cutout-view")).ok().and_then(|v| v.trim().parse::<usize>().ok()).filter(|v| *v < 3).unwrap_or(1),
        output: 0,
        zoom: 0.,
        pan: egui::Vec2::ZERO,
        repair: false,
        restore: false,
        size: 24.,
        hardness: 0.85,
        strokes: vec![],
        dirty: true,
        message: String::new(),
    });
    Ok(())
}
impl Cutout {
    fn measure(&mut self) {
        let Some(pic) = &self.source else { return };
        let mut h = [0u32; 256];
        for p in pic.pixels() {
            if p[3] != 0 {
                h[usize::from(gray(self.options.channel, p.0))] += 1;
            }
        }
        let trim = h.iter().sum::<u32>() / 300;
        let mut sum = 0;
        let low = h
            .iter()
            .position(|v| {
                sum += v;
                sum > trim
            })
            .unwrap_or(0);
        sum = 0;
        let high = h
            .iter()
            .rposition(|v| {
                sum += v;
                sum > trim
            })
            .unwrap_or(255);
        self.auto = if high > low + 12 { [low as u8, high as u8] } else { [0, 255] };
        self.histogram = h;
        self.reset();
    }
    fn reset(&mut self) {
        self.options = Options {
            channel: self.options.channel,
            light: self.options.light,
            black: self.auto[0],
            white: self.auto[1],
            fill: self.options.fill,
            tint: self.options.tint,
            ..Options::default()
        };
        self.dirty = true;
    }
    fn render(&self, proxy: bool) -> Option<(RgbaImage, Vec<u8>)> {
        let src = self.source.as_ref()?;
        let bold = self.options.bold > 0. && !(proxy && self.view == 0);
        let mut pic = if proxy && !bold && src.width().max(src.height()) > 1600 {
            image::imageops::resize(
                src,
                ((src.width() as f64 * 1600.) / src.width().max(src.height()) as f64).round().max(1.) as u32,
                ((src.height() as f64 * 1600.) / src.width().max(src.height()) as f64).round().max(1.) as u32,
                image::imageops::FilterType::Triangle,
            )
        } else {
            src.clone()
        };
        let w = pic.width();
        let h = pic.height();
        let ratio = w as f32 / src.width() as f32;
        let opt = self.options;
        let lut = opt.lut();
        let mut mask: Vec<_> = pic.pixels().map(|p| lut[usize::from(gray(opt.channel, p.0))]).collect();
        for s in &self.strokes {
            stroke(&mut mask, w, h, s, ratio)
        }
        let mut coverage = Vec::new();
        if bold && self.selection.is_some() {
            coverage.reserve(mask.len());
        }
        for ((x, y, p), m) in pic.enumerate_pixels_mut().zip(mask.iter_mut()) {
            if let Some(sel) = &self.selection {
                let v = sel.sample_channel(self.rect.x0 + (x as f32 / ratio) as i32, self.rect.y0 + (y as f32 / ratio) as i32, 0);
                if bold {
                    coverage.push((v * 255.).round() as u8);
                }
                *m = (v * f32::from(*m)).round() as u8
            }
            let alpha = ((u32::from(*m) * u32::from(p[3]) + 127) / 255) as u8;
            if proxy && self.view == 0 {
                continue;
            }
            if !bold && proxy && self.view == 2 {
                *p = Rgba([alpha, alpha, alpha, 255]);
                continue;
            }
            if opt.fill {
                p.0[..3].copy_from_slice(&opt.tint)
            }
            p[3] = alpha;
        }
        if bold {
            thicken(&mut pic, opt.bold, &coverage);
            for (p, m) in pic.pixels_mut().zip(&mut mask) {
                *m = p[3];
                if proxy && self.view == 2 {
                    *p = Rgba([*m, *m, *m, 255]);
                }
            }
            if proxy && w.max(h) > 1600 {
                pic = image::DynamicImage::ImageRgba8(pic).thumbnail(1600, 1600).into_rgba8();
            }
        }
        Some((pic, mask))
    }
    fn commit(&self, app: &mut PhotocraftApp) -> Result<(), String> {
        let st = app.session.active().ok_or("没有文档")?;
        if (st.doc.id.0, st.revision, st.active_layer.ok_or("未选择图层")?) != self.stamp {
            return Err("图层或文档已变化，请重新取样".into());
        }
        let (pic, mut mask) = self.render(false).ok_or("没有可用的预览")?;
        if !pic.pixels().any(|p| p[3] > 0) {
            return Err("结果完全透明，请调整色阶".into());
        }
        match self.output {
            0 => pixels::place(app, self.rect, &pic, "通道抠图", None),
            n => {
                if n == 1 {
                    for (m, p) in mask.iter_mut().zip(pic.pixels()) {
                        *m = p[3]
                    }
                }
                pixels::select(app, pixels::coverage(self.rect, &mask)?, n == 2)
            }
        }
    }
    fn levels(&mut self, ui: &mut Ui) {
        let o = &mut self.options;
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 86.), egui::Sense::click_and_drag());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "输入色阶直方图，下方可精确设置黑场、中间调和白场"));
        let b = rect.shrink2(vec2(6., 0.));
        let bottom = b.bottom() - 25.;
        let painter = ui.painter();
        painter.rect_filled(b, 3., ui.visuals().extreme_bg_color);
        let max = (*self.histogram.iter().max().unwrap_or(&1)).max(1) as f32;
        for (i, &v) in self.histogram.iter().enumerate() {
            let left = b.left() + b.width() * i as f32 / 256.;
            let right = left + b.width() / 256. + 0.25;
            painter.rect_filled(Rect::from_min_max(pos2(left, bottom - 57. * (v as f32 / max).sqrt()), pos2(right, bottom)), 0., ui.visuals().text_color());
            painter.rect_filled(Rect::from_min_max(pos2(left, bottom), pos2(right, bottom + 9.)), 0., Color32::from_gray(i as u8));
        }
        let pos = [f32::from(o.black), f32::from(o.black) + f32::from(o.white - o.black) * 0.5f32.powf(o.gamma), f32::from(o.white)];
        let xx = pos.map(|v| b.left() + v * b.width() / 255.);
        for (i, &x) in xx.iter().enumerate() {
            let p = pos2(x, bottom + 10.);
            painter.add(egui::Shape::convex_polygon(
                vec![p, p + vec2(6., 7.), p + vec2(6., 13.), p + vec2(-6., 13.), p + vec2(-6., 7.)],
                Color32::from_gray([6, 132, 253][i]),
                Stroke::new(1., if i == 0 { Color32::LIGHT_GRAY } else { Color32::BLACK }),
            ));
        }
        if (r.dragged() || r.clicked())
            && let Some(p) = r.interact_pointer_pos()
        {
            let idx = *self.handle.get_or_insert_with(|| (0..3).min_by(|a, b| (p.x - xx[*a]).abs().total_cmp(&(p.x - xx[*b]).abs())).unwrap_or(1));
            let v = ((p.x - b.left()) * 255. / b.width()).round().clamp(0., 255.) as u8;
            match idx {
                0 => o.black = v.min(o.white - 1),
                2 => o.white = v.max(o.black + 1),
                _ => o.gamma = ((f32::from(v) - f32::from(o.black)) / f32::from(o.white - o.black)).clamp(0.001, 0.999).log(0.5).clamp(0.1, 9.99),
            }
        }
        if !r.dragged() {
            self.handle = None
        }
        ui.horizontal(|ui| {
            ui.label("黑场");
            ui.add(egui::DragValue::new(&mut o.black).range(0..=o.white - 1));
            ui.label("中间调");
            ui.add(egui::DragValue::new(&mut o.gamma).range(0.1..=9.99).speed(0.01).fixed_decimals(2));
            ui.label("白场");
            ui.add(egui::DragValue::new(&mut o.white).range(o.black + 1..=255));
        });
    }
    fn tools(&mut self, ui: &mut Ui) {
        let old = self.options;
        ui.strong("01    选择通道");
        ui.horizontal(|ui| {
            let w = ((ui.available_width() - ui.spacing().item_spacing.x * 3.) / 4.).floor().max(32.);
            for (i, t) in self.channels.iter().enumerate() {
                ui.vertical(|ui| {
                    ui.set_width(w);
                    if ui
                        .add_sized(
                            [w, 42.],
                            Button::image(egui::Image::new((t.id(), vec2(w - 12., 34.))).alt_text(["灰度", "红", "绿", "蓝"][i]))
                                .selected(i == self.options.channel),
                        )
                        .clicked()
                    {
                        self.options.channel = i
                    }
                });
            }
        });
        ui.horizontal(|ui| {
            let width = ((ui.available_width() - ui.spacing().item_spacing.x * 3.) / 4.).max(33.);
            for (i, name) in ["灰度", "红", "绿", "蓝"].into_iter().enumerate() {
                if ui.add_sized([width, 23.], Button::new(name).selected(self.options.channel == i)).clicked() {
                    self.options.channel = i;
                }
            }
        });
        if old.channel != self.options.channel {
            self.measure()
        }
        ui.separator();
        ui.strong("02    调整色阶");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.options.light, false, "深色笔迹");
            ui.selectable_value(&mut self.options.light, true, "浅色笔迹");
            if ui.button("恢复自动").clicked() {
                self.reset()
            }
        });
        self.levels(ui);
        ui.spacing_mut().slider_width = (ui.available_width() - 138.).max(80.);
        ui.add(egui::Slider::new(&mut self.options.ink, 0..=100).text("增强笔迹"));
        ui.add(egui::Slider::new(&mut self.options.paper, 0..=100).text("去除底色"));
        ui.horizontal(|ui| {
            ui.label("加粗").on_hover_text("向上下左右扩展笔迹，按原图像素计算");
            ui.add(egui::Slider::new(&mut self.options.bold, 0.0..=2.0)
                .step_by(0.1).fixed_decimals(1).suffix(" px"));
        });
        ui.separator();
        ui.strong("03    输出");
        ui.horizontal_wrapped(|ui| {
            for (i, l) in ["新建图层", "载入选区", "添加蒙版"].iter().enumerate() {
                ui.selectable_value(&mut self.output, i, *l);
            }
        });
        ui.add_enabled_ui(self.output == 0, |ui| {
            ui.horizontal(|ui| {
                crate::export_dialog::studio::station_check(ui, &mut self.options.fill, "填充颜色");
                if ui.button("纯黑").clicked() {
                    self.options.tint = [0; 3];
                    self.options.fill = true
                }
                if ui.button("红色").clicked() {
                    self.options.tint = [214, 30, 40];
                    self.options.fill = true
                }
                if ui.color_edit_button_srgb(&mut self.options.tint).changed() {
                    self.options.fill = true
                }
            });
        });
        self.dirty |= self.options != old;
    }
    fn preview(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let width = ((ui.available_width() - ui.spacing().item_spacing.x * 2.) / 3.).max(42.);
            for (i, name) in ["原图", "透明结果", "蒙版"].into_iter().enumerate() {
                if ui.add_sized([width, 26.], Button::new(name).selected(self.view == i)).clicked() {
                    self.view = i;
                    let root = super::config();
                    let _ = std::fs::create_dir_all(&root).and_then(|_| std::fs::write(root.join("cutout-view"), i.to_string()));
                    self.dirty = true;
                }
            }
        });
        if self.dirty {
            if let Some((pic, _)) = self.render(true) {
                self.texture = Some(pixels::texture(ui.ctx(), "Channel preview", &pic));
            }
            self.dirty = false;
        }
        let size = vec2(ui.available_width().max(48.), (ui.available_height() - 106.).max(120.));
        let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        let src = vec2(self.rect.width() as f32, self.rect.height() as f32);
        let fit = ((size.x - 12.) / src.x).min((size.y - 12.) / src.y).max(0.0001);
        let old = if self.zoom <= 0. { fit } else { self.zoom };
        if r.hovered() {
            let delta = ui.input(|i| i.smooth_scroll_delta().y);
            if delta.abs() > 0.01
                && let Some(p) = ui.input(|i| i.pointer.hover_pos())
            {
                self.zoom = (old * (delta * 0.006).exp()).clamp(0.0001, 256.);
                self.pan -= (p - rect.center() - self.pan) * (self.zoom / old - 1.);
            }
        }
        if r.double_clicked() && !self.repair {
            self.zoom = 0.;
            self.pan = egui::Vec2::ZERO
        }
        let zoom = if self.zoom <= 0. { fit } else { self.zoom };
        if r.dragged() && !self.repair {
            self.pan += r.drag_delta()
        }
        let limit = ((src * zoom + size) * 0.5 - vec2(28., 28.)).max(egui::Vec2::ZERO);
        self.pan = self.pan.clamp(-limit, limit);
        let target = Rect::from_center_size(rect.center() + self.pan, src * zoom);
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 3., ui.visuals().extreme_bg_color);
        if self.view == 1 {
            let clip = target.intersect(rect);
            let grid = p.with_clip_rect(clip);
            if clip.is_positive() {
                grid.rect_filled(clip, 0., Color32::from_gray(184));
                for y in 0..(clip.height() / 9.).ceil() as i32 {
                    for x in (y % 2..(clip.width() / 9.).ceil() as i32).step_by(2) {
                        grid.rect_filled(Rect::from_min_size(clip.min + vec2(x as f32 * 9., y as f32 * 9.), vec2(9., 9.)), 0., Color32::from_gray(224));
                    }
                }
            }
        }
        if let Some(t) = &self.texture {
            p.image(t.id(), target, Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), Color32::WHITE);
        }
        if self.repair
            && let Some(pos) = ui.input(|i| i.pointer.hover_pos())
            && rect.contains(pos)
            && target.contains(pos)
        {
            p.circle_stroke(pos, self.size * zoom * 0.5, Stroke::new(1., Color32::WHITE));
            p.circle_stroke(pos, self.size * zoom * 0.5 + 1., Stroke::new(1., Color32::BLACK));
            if r.clicked() || r.drag_started() {
                self.strokes.push(Repair { restore: self.restore, radius: self.size * 0.5, hardness: self.hardness, points: Vec::new() });
            }
            if (r.clicked() || r.dragged())
                && let Some(s) = self.strokes.last_mut()
            {
                let v = (pos - target.min) / zoom;
                if s.points.last().is_none_or(|p| p.distance(v.to_pos2()) > 0.25) {
                    s.points.push(v.to_pos2());
                    self.dirty = true;
                    ui.ctx().request_repaint();
                }
            }
        }
        ui.horizontal(|ui| {
            ui.label("缩放");
            let mut percent = zoom * 100.;
            ui.spacing_mut().slider_width = (ui.available_width() - 200.).max(60.);
            if ui.add(egui::Slider::new(&mut percent, 0.01..=25600.).logarithmic(true).suffix("%")).changed() {
                self.zoom = percent / 100.
            }
            if ui.button("适应窗口").clicked() {
                self.zoom = 0.;
                self.pan = egui::Vec2::ZERO
            }
        });
        ui.horizontal_wrapped(|ui| {
            crate::export_dialog::studio::station_check(ui, &mut self.repair, "修补");
            ui.add_enabled_ui(self.repair, |ui| {
                ui.selectable_value(&mut self.restore, false, "擦除");
                ui.selectable_value(&mut self.restore, true, "恢复");
                ui.add(egui::DragValue::new(&mut self.size).range(1.0..=1000.).suffix(" px"));
                ui.label("硬度");
                ui.add(egui::DragValue::new(&mut self.hardness).range(0.0..=1.).speed(0.01));
            });
            if ui.add_enabled(!self.strokes.is_empty(), Button::new("撤销笔画")).clicked() {
                self.strokes.pop();
                self.dirty = true;
            }
        });
    }
}
pub(super) fn show(app: &mut PhotocraftApp, ctx: &egui::Context) {
    let Some(mut state) = app.delivery.cutout.take() else { return };
    let mut keep = true;
    let mut commit = false;
    let mut cancel = false;
    let size = ctx.content_rect().size();
    egui::Window::new("一键通道抠图")
        .open(&mut keep)
        .collapsible(false)
        .default_pos(ctx.content_rect().center() - vec2(500., 350.).min(size * 0.46))
        .default_size(vec2(1000., 625.).min(size * 0.85))
        .max_size((size - vec2(44., 110.)).max(vec2(560., 410.)))
        .show(ctx, |ui| {
            crate::export_dialog::studio::utility_escape(ui);
            if state.source.is_none() && state.message.is_empty() {
                match state.rx.try_recv() {
                    Ok(Ok(pic)) => {
                        for c in 0..4 {
                            let mut p = image::imageops::thumbnail(&pic, 64, 44);
                            for px in p.pixels_mut() {
                                let v = gray(c, px.0);
                                *px = Rgba([v, v, v, px[3]])
                            }
                            state.channels.push(pixels::texture(ui.ctx(), "Channel", &p));
                        }
                        state.source = Some(pic);
                        state.measure();
                    }
                    Ok(Err(e)) => state.message = e,
                    Err(mpsc::TryRecvError::Disconnected) => state.message = "取样失败".into(),
                    _ => {
                        ui.spinner();
                        return;
                    }
                }
            }
            if state.source.is_none() {
                ui.label(&state.message);
                return;
            }
            ui.weak(format!(
                "当前图层    /    {}    ·    {} × {} px",
                if state.selection.is_some() { "仅选区" } else { "整幅图像" },
                state.rect.width(),
                state.rect.height()
            ));
            let total = ui.available_size().min(size - vec2(44., 110.));
            let h = (total.y - 68.).max(245.);
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2((total.x - 355.).max(206.), h), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width((total.x - 355.).max(206.));
                    ui.set_height(h);
                    state.preview(ui);
                });
                ui.add_space(6.);
                ui.allocate_ui_with_layout(vec2(310., h), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(310.);
                    egui::ScrollArea::vertical().max_height(h).show(ui, |ui| {
                        ui.set_width(301.);
                        state.tools(ui);
                    });
                });
            });
            ui.separator();
            ui.allocate_ui_with_layout(vec2((total.x - 14.).max(220.), 30.), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                commit = ui.add_sized([132., 26.], Button::new(["抠出新图层", "载入选区", "创建蒙版"][state.output]).selected(true)).clicked();
                cancel = ui.button("取消").clicked();
                ui.label(&state.message);
            });
        });
    if commit {
        match state.commit(app) {
            Ok(()) => return,
            Err(e) => state.message = e,
        }
    }
    if keep && !cancel {
        app.delivery.cutout = Some(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bold_keeps_ink_center_color_and_selection() {
        let mut pic = RgbaImage::from_pixel(7, 7, Rgba([255, 255, 255, 0]));
        let ink = Rgba([12, 34, 56, 222]);
        pic.put_pixel(3, 3, ink);
        let mut cap = [255; 49];
        cap[23] = 0;
        cap[25] = 100;
        thicken(&mut pic, 1., &cap);
        assert_eq!(*pic.get_pixel(3, 2), ink);
        assert_eq!(pic.get_pixel(2, 3)[3], 0);
        assert_eq!(pic.get_pixel(4, 3)[3], 100);
        assert_eq!(pic.get_pixel(3, 5)[3], 0);
        thicken(&mut pic, 1., &cap);
        assert_eq!(*pic.get_pixel(3, 5), ink);
        assert_eq!(*pic.get_pixel(3, 1), ink);
        assert_eq!(*pic.get_pixel(3, 3), ink);
    }
    #[test]
    fn fractional_ink_expansion() {
        for n in 0..=20 {
            let mut pic = RgbaImage::from_pixel(7, 7, Rgba([255, 255, 255, 0]));
            pic.put_pixel(3, 3, Rgba([12, 34, 56, 240]));
            thicken(&mut pic, n as f32 / 10., &[]);
            assert_eq!(pic[(3, 2)][3], 24 * n.min(10));
            assert_eq!(pic[(3, 1)][3], 24 * n.saturating_sub(10));
            if n > 0 { assert_eq!(pic[(3, 2)][0], 12); }
        }
    }
    #[test]
    fn endpoints_and_inversion() {
        for light in [true, false] {
            let a = Options { light, black: 46, white: 212, ..Options::default() }.lut();
            assert_eq!([a[46], a[212]], if light { [0, 255] } else { [255, 0] });
            assert!(a.windows(2).all(|w| if light { w[0] <= w[1] } else { w[0] >= w[1] }))
        }
    }
    #[test]
    fn erase_stays_inside_mask() {
        let mut m = [255; 100];
        stroke(&mut m, 10, 10, &Repair { restore: false, radius: 2., hardness: 1., points: vec![pos2(0., 0.), pos2(5., 5.)] }, 1.);
        assert_eq!((m[0], m[44], m[99]), (0, 0, 255));
    }
}
