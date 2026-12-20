//! One coordinate system for sampling, overlays, the request, and the returned layer.
use super::*;
use egui::{Color32, Stroke, Ui, pos2, vec2};
use image::RgbaImage;
use photocraft_geom::Rect;
use photocraft_raster::Surface;
#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(super) struct Range {
    pub expand: u8,
    pub context: u8,
    pub edge: u8,
    pub deep: u8,
    pub candidate: bool,
}
impl Range {
    pub(super) fn sanitize(mut self) -> Self {
        self.expand = self.expand.min(2);
        self.context = self.context.min(3);
        self.edge = self.edge.min(100);
        self.deep = self.deep.min(100);
        self
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Area {
    pub selected: Rect,
    pub edit: Rect,
    pub input: Rect,
    pub canvas: Rect,
}
fn enlarge(r: Rect, ratio: f64, canvas: Rect) -> Rect {
    let dx = ((ratio.sqrt() - 1.) * f64::from(r.width()) / 2.).round() as i32;
    let dy = ((ratio.sqrt() - 1.) * f64::from(r.height()) / 2.).round() as i32;
    Rect::new(r.x0.saturating_sub(dx), r.y0.saturating_sub(dy), r.x1.saturating_add(dx), r.y1.saturating_add(dy)).intersect(&canvas)
}
impl Area {
    fn new(selected: Rect, canvas: Rect, range: Range) -> Self {
        let edit = enlarge(
            selected,
            match range.expand {
                1 => 1.2,
                2 => 1.5,
                _ => 1.,
            },
            canvas,
        );
        let input = match range.context {
            3 => canvas,
            2 => enlarge(edit, 2., canvas),
            1 => enlarge(edit, 1.5, canvas),
            _ => edit,
        };
        Self { selected, edit, input, canvas }
    }
    pub(super) fn from_doc(doc: &Document, range: Range) -> Result<Self, String> {
        Ok(Self::new(pixels::bounds(doc)?, doc.bounds(), range))
    }
    fn padded(self) -> Rect {
        enlarge(self.input, 1.44, self.canvas)
    }
    pub(super) fn fit(self, pic: &RgbaImage) -> RgbaImage {
        let scale = |n: i32, dim: u32, full: u32| (n as f64 * dim as f64 / full as f64).round() as u32;
        let x = |v: i32| scale(v - self.input.x0, pic.width(), self.input.width());
        let y = |v: i32| scale(v - self.input.y0, pic.height(), self.input.height());
        let left = x(self.edit.x0).min(pic.width() - 1);
        let top = y(self.edit.y0).min(pic.height() - 1);
        let tile = image::imageops::crop_imm(pic, left, top, (x(self.edit.x1) - left).max(1), (y(self.edit.y1) - top).max(1)).to_image();
        if tile.dimensions() == (self.edit.width(), self.edit.height()) {
            tile
        } else {
            image::imageops::resize(&tile, self.edit.width(), self.edit.height(), image::imageops::FilterType::Lanczos3)
        }
    }
    pub(super) fn mask(self, sel: Option<&Surface>, range: Range) -> Result<Option<Surface>, String> {
        let r = self.edit;
        let min = r.width().min(r.height()) as f32;
        let edge = f32::from(range.edge) * min * 0.0009;
        let deep = f32::from(range.deep) * min * 0.0028;
        let mut m = vec![255u8; r.width() as usize * r.height() as usize];
        let coverage = |x: i32, y: i32| sel.map_or(1., |s| s.sample_channel(x, y, 0));
        for y in r.y0..r.y1 {
            for x in r.x0..r.x1 {
                let dx = (x - r.x0).min(r.x1 - x - 1) as f32 + 0.5;
                let dy = (y - r.y0).min(r.y1 - y - 1) as f32 + 0.5;
                let d = dx.min(dy);
                let ramp = |width: f32| {
                    let v = (d / width.max(0.01)).clamp(0., 1.);
                    v * v * (3. - 2. * v)
                };
                // Scale the actual selection shape into the expanded box, including
                // fractional pixels and holes in a non-rectangular selection.
                let sx = self.selected.x0 + (((x - r.x0) as f64 + 0.5) * f64::from(self.selected.width()) / f64::from(r.width())) as i32;
                let sy = self.selected.y0 + (((y - r.y0) as f64 + 0.5) * f64::from(self.selected.height()) / f64::from(r.height())) as i32;
                let a = coverage(sx, sy) * ramp(edge) * (0.34 + 0.66 * ramp(deep));
                m[(y - r.y0) as usize * r.width() as usize + (x - r.x0) as usize] = (a * 255.).round() as u8;
            }
        }
        if m.iter().all(|n| *n == 255) { Ok(None) } else { pixels::coverage(r, &m).map(Some) }
    }
}
#[derive(Default)]
pub(super) struct Preview {
    ready: Option<((u64, u64, Area), egui::TextureHandle)>,
    pending: Option<((u64, u64, Area), std::sync::mpsc::Receiver<RgbaImage>)>,
}
impl Preview {
    pub(super) fn ensure(&mut self, ctx: &egui::Context, doc: Arc<Document>, rev: u64, area: Area) {
        let key = (doc.id.0, rev, area);
        if self.ready.as_ref().is_some_and(|r| r.0 != key) {
            self.ready = None;
        }
        if let Some((stamp, rx)) = &self.pending {
            match rx.try_recv() {
                Ok(pic) => {
                    if *stamp == key {
                        self.ready = Some((key, pixels::texture(ctx, "Selection", &pic)));
                    }
                    self.pending = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.pending = None,
                _ => return,
            }
        }
        if self.ready.as_ref().is_some_and(|r| r.0 == key) {
            return;
        }
        self.ready = None;
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending = Some((key, rx));
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let b = area.padded();
            let ratio = (1024. / (b.width().max(b.height()) as f64)).min(1.);
            let dims = [b.width(), b.height()].map(|n| (n as f64 * ratio).round().max(1.) as u32);
            let pic = photocraft_compose::render_reduced_rect(&doc, b, dims[0], dims[1]).to_rgba8();
            if let Some(img) = RgbaImage::from_raw(pic.width, pic.height, pic.pixels) {
                let _ = tx.send(img);
            }
            ctx.request_repaint();
        });
    }
    pub(super) fn draw(&self, ui: &mut Ui, size: egui::Vec2, a: Area) -> bool {
        let (r, resp) = ui.allocate_exact_size(size, egui::Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "查看选区与参考范围"));
        let painter = ui.painter_at(r);
        painter.rect_filled(r, 4., ui.visuals().extreme_bg_color);
        if let Some(((_, _, key), tex)) = &self.ready
            && *key == a
        {
            let box_ = a.padded();
            let factor = ((size.x - 8.) / box_.width() as f32).min((size.y - 8.) / box_.height() as f32);
            let target = egui::Rect::from_center_size(r.center(), vec2(box_.width() as f32, box_.height() as f32) * factor);
            painter.image(tex.id(), target, egui::Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), Color32::WHITE);
            for (idx, rect) in [a.input, a.edit, a.selected].into_iter().enumerate() {
                if idx == 0 && a.input == a.edit || idx == 1 && a.edit == a.selected {
                    continue;
                }
                let tl = target.min + vec2((rect.x0 - box_.x0) as f32, (rect.y0 - box_.y0) as f32) * factor;
                let b = egui::Rect::from_min_size(tl, vec2(rect.width() as f32, rect.height() as f32) * factor);
                let c = [Color32::from_rgb(0, 193, 255), Color32::from_rgb(255, 211, 33), Color32::WHITE][idx];
                let pts = [b.left_top(), b.right_top(), b.right_bottom(), b.left_bottom(), b.left_top()];
                for pair in pts.windows(2) {
                    let d = pair[1] - pair[0];
                    let length = d.length();
                    let dash = [7., 2., length + 1.][idx];
                    let mut offset = 0.;
                    while offset < length {
                        let points = [pair[0] + d.normalized() * offset, pair[0] + d.normalized() * (offset + dash).min(length)];
                        painter.line_segment(points, Stroke::new(2.8, Color32::from_black_alpha(130)));
                        painter.line_segment(points, Stroke::new(1.4, c));
                        offset += dash + 3.;
                    }
                }
            }
        } else {
            painter.text(r.center(), egui::Align2::CENTER_CENTER, "取样中…", egui::TextStyle::Small.resolve(ui.style()), ui.visuals().text_color());
        }
        resp.on_hover_text("放大预览").clicked()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_never_enlarges_output() {
        let c = Rect::new(0, 0, 100, 80);
        let s = Rect::new(0, 20, 20, 40);
        let area = Area::new(s, c, Range { context: 3, ..Range::default() });
        assert_eq!(area.input, c);
        assert_eq!(area.edit, s);
        let img = RgbaImage::from_fn(100, 80, |x, y| image::Rgba([x as u8, y as u8, 12, 255]));
        assert_eq!(area.fit(&img).get_pixel(19, 19).0, [19, 39, 12, 255]);
    }
    #[test]
    fn none_is_exact_and_blending_preserves_center() -> Result<(), String> {
        let c = Rect::new(0, 0, 48, 48);
        let s = Rect::new(9, 6, 39, 36);
        let a = Area::new(s, c, Range::default());
        assert_eq!(a.input, s);
        assert_eq!(a.edit, s);
        let m = a.mask(None, Range { edge: 100, deep: 100, ..Range::default() })?.ok_or("missing mask")?;
        assert!(m.sample_channel(9, 6, 0) < 0.2);
        assert!(m.sample_channel(24, 21, 0) > 0.99);
        Ok(())
    }
}
