//! Editable surface decorators. The source text and vector path remain native.
use crate::{Buffer, Layer, LayerContent, Rect, ctx::Ctx, shape_split};
use std::sync::Arc;
const PROJ: [u8; 4] = *b"PcPj";
const FILL: [u8; 4] = *b"PcIf";
const STROKE: [u8; 4] = *b"PcIs";
pub const UNIT: [[f32; 2]; 4] = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
pub type Quad = [[f32; 2]; 4];
pub fn valid(q: Quad) -> bool {
    q.into_iter().flatten().all(|v| v.is_finite() && (-2.0..=3.0).contains(&v))
        && (0..4).all(|i| {
            let [a, b, c] = [0, 1, 2].map(|j| q[(i + j) % 4]);
            (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]) > 0.002
        })
}
pub fn quad(layer: &Layer) -> Option<Quad> {
    if !matches!(layer.content, LayerContent::Text(_)) {
        return None;
    }
    let data = &layer.psd_blocks.iter().find(|(key, d)| *key == PROJ && (d.len() == 33 || (d.len() == 34 && d[33] == 0)) && d[0] == 1)?.1;
    let mut q = UNIT;
    for (p, b) in q.iter_mut().flatten().zip(data[1..].chunks_exact(4)) {
        *p = f32::from_le_bytes(b.try_into().ok()?);
    }
    valid(q).then_some(q)
}
pub fn set_quad(layer: &mut Layer, q: Quad) -> bool {
    if !matches!(layer.content, LayerContent::Text(_)) || !valid(q) {
        return false;
    }
    layer.psd_blocks.retain(|(k, _)| *k != PROJ);
    if q != UNIT {
        let mut b = vec![1];
        b.extend(q.iter().flatten().flat_map(|v| v.to_le_bytes()));
        // PSD stores additional layer information on an even boundary.
        b.push(0);
        layer.psd_blocks.push((PROJ, Arc::new(b)));
    }
    true
}
pub fn corners(q: Quad, b: Rect) -> Quad {
    q.map(|[x, y]| [b.x0 as f32 + x * b.width() as f32, b.y0 as f32 + y * b.height() as f32])
}
pub fn bounds(l: &Layer, original: Rect) -> Rect {
    let Some(q) = quad(l) else { return original };
    let Some(src) = l.surface().map(|s| s.content_bounds()).filter(|b| !b.is_empty()) else { return original };
    let points = corners(q, src);
    let [x0, y0] = [0, 1].map(|i| points.iter().map(|p| p[i]).fold(f32::INFINITY, f32::min).floor() as i32);
    let [x1, y1] = [0, 1].map(|i| points.iter().map(|p| p[i]).fold(f32::NEG_INFINITY, f32::max).ceil() as i32);
    Rect::new(x0, y0, x1, y1)
}
struct Projector {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    tx: f32,
    ty: f32,
    g: f32,
    h: f32,
}
impl Projector {
    fn new([[x, y], [u, v], [s, t], [p, q]]: Quad) -> Self {
        let (dx, dy) = (x - u + s - p, y - v + t - q);
        let den = (u - s) * (q - t) - (p - s) * (v - t);
        let (g, h) = ((dx * (q - t) - dy * (p - s)) / den, ((u - s) * dy - (v - t) * dx) / den);
        Self { a: u - x + g * u, b: p - x + h * p, c: v - y + g * v, d: q - y + h * q, tx: x, ty: y, g, h }
    }
    fn unmap(&self, x: f32, y: f32) -> Option<[f32; 2]> {
        let (a, b, c, d) = (self.a - self.g * x, self.b - self.h * x, self.c - self.g * y, self.d - self.h * y);
        let (x, y) = (x - self.tx, y - self.ty);
        let z = a * d - b * c;
        let (u, v) = ((x * d - b * y) / z, (a * y - x * c) / z);
        ((0.0..=1.).contains(&u) && (0.0..=1.).contains(&v)).then_some([u, v])
    }
}
fn linear(x: f32, y: f32, read: impl Fn(i32, i32) -> [f32; 4]) -> [f32; 4] {
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let (u, v) = (x - i as f32, y - j as f32);
    let mut out = [0.; 4];
    for (a, b, w) in [(0, 0, (1. - u) * (1. - v)), (1, 0, u * (1. - v)), (0, 1, (1. - u) * v), (1, 1, u * v)] {
        let p = read(i.saturating_add(a), j.saturating_add(b));
        for c in 0..3 {
            out[c] += p[c] * p[3] * w;
        }
        out[3] += p[3] * w;
    }
    if out[3] > 1e-6 {
        for c in 0..3 {
            out[c] /= out[3];
        }
    }
    out
}
fn project(buf: &mut Buffer, l: &Layer, q: Quad) {
    let Some(s) = l.surface() else { return };
    let r = s.content_bounds();
    if r.is_empty() {
        return;
    }
    let (w, h) = (r.width() as f32, r.height() as f32);
    let transform = Projector::new(q);
    let rect = buf.rect;
    for (j, row) in buf.px.chunks_mut(rect.width() as usize).enumerate() {
        let y = (rect.y0 as f32 + j as f32 + 0.5 - r.y0 as f32) / h;
        for (i, p) in row.iter_mut().enumerate() {
            let x = (rect.x0 as f32 + i as f32 + 0.5 - r.x0 as f32) / w;
            *p = transform.unmap(x, y).map_or([0.; 4], |[u, v]| linear(r.x0 as f32 + u * w - 0.5, r.y0 as f32 + v * h - 0.5, |a, b| s.rgba(a, b)));
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Photo<'a> {
    pub width: u32,
    pub height: u32,
    pub data: &'a [u8],
    /// scale, pan x/y, tint amount, original paint mixed back at the bottom edge
    pub options: [f32; 5],
    pub tint: [u8; 3],
}
impl Photo<'_> {
    fn valid(&self) -> bool {
        (1..=4096).contains(&self.width)
            && (1..=4096).contains(&self.height)
            && self.data.len() == self.width as usize * self.height as usize * 4
            && (1.0..=6.).contains(&self.options[0])
            && self.options[1..3].iter().all(|p| (-1.0..=1.).contains(p))
            && self.options[3..].iter().all(|p| (0.0..=1.).contains(p))
    }
    fn color(&self, x: i32, y: i32, r: Rect, mut base: [f32; 4]) -> [f32; 4] {
        let (w, h) = (self.width as f32, self.height as f32);
        let (rw, rh) = (r.width() as f32, r.height() as f32);
        let [scale, px, py, tint, blend] = self.options;
        let factor = (rw / w).max(rh / h) * scale;
        let dx = x as f32 + 0.5 - r.x0 as f32;
        let dy = y as f32 + 0.5 - r.y0 as f32;
        let sx = (dx + (w * factor - rw) * (1. - px) * 0.5) / factor - 0.5;
        let sy = (dy + (h * factor - rh) * (1. - py) * 0.5) / factor - 0.5;
        let pic = linear(sx, sy, |a, b| {
            let i = 4 * (b.clamp(0, self.height as i32 - 1) as usize * self.width as usize + a.clamp(0, self.width as i32 - 1) as usize);
            std::array::from_fn(|n| self.data[i + n] as f32 / 255.)
        });
        let amount = pic[3] * (1. - blend * (dy / rh).clamp(0., 1.));
        for k in 0..3 {
            let v = pic[k] * (1. - tint) + tint * self.tint[k] as f32 / 255.;
            base[k] += (v - base[k]) * amount;
        }
        base
    }
}
pub fn photo(l: &Layer, stroke: bool) -> Option<Photo<'_>> {
    if !matches!(l.content, LayerContent::Shape(_)) {
        return None;
    }
    let id = if stroke { STROKE } else { FILL };
    let data = &l.psd_blocks.iter().find(|(k, b)| *k == id && b.len() >= 32 && b[0] == 1)?.1;
    let width = u32::from_le_bytes(data[4..8].try_into().ok()?);
    let height = u32::from_le_bytes(data[8..12].try_into().ok()?);
    let mut options = [0.; 5];
    for (value, bytes) in options.iter_mut().zip(data[12..32].chunks_exact(4)) {
        *value = f32::from_le_bytes(bytes.try_into().ok()?);
    }
    let value = Photo { width, height, options, tint: data[1..4].try_into().ok()?, data: &data[32..] };
    value.valid().then_some(value)
}
pub fn set_photo(l: &mut Layer, stroke: bool, value: Option<Photo<'_>>) -> bool {
    if !matches!(l.content, LayerContent::Shape(_)) || value.is_some_and(|p| !p.valid()) {
        return false;
    }
    let id = if stroke { STROKE } else { FILL };
    l.psd_blocks.retain(|(k, _)| *k != id);
    if let Some(value) = value {
        let mut bytes = vec![1];
        bytes.extend(value.tint);
        bytes.extend(value.width.to_le_bytes());
        bytes.extend(value.height.to_le_bytes());
        bytes.extend(value.options.iter().flat_map(|v| v.to_le_bytes()));
        bytes.extend(value.data);
        l.psd_blocks.push((id, Arc::new(bytes)));
    }
    true
}
pub fn active(l: &Layer) -> bool {
    !l.psd_blocks.is_empty() && (quad(l).is_some() || photo(l, false).is_some() || photo(l, true).is_some())
}
pub(crate) fn paint(buf: &mut Buffer, layer: &Layer, cx: &Ctx) {
    if layer.psd_blocks.is_empty() || buf.rect.is_empty() {
        return;
    }
    if let Some(q) = quad(layer) {
        project(buf, layer, q);
        return;
    }
    let LayerContent::Shape(sh) = &layer.content else { return };
    let (f, s) = (photo(layer, false), photo(layer, true));
    if f.is_none() && s.is_none() {
        return;
    }
    let Some(r) = layer.surface().map(|s| s.content_bounds()).filter(|r| !r.is_empty()) else { return };
    let parts = shape_split::split(sh, cx.canvas, cx.depth);
    let rect = buf.rect;
    for (j, row) in buf.px.chunks_mut(rect.width() as usize).enumerate() {
        for (i, p) in row.iter_mut().enumerate() {
            if p[3] <= 0. {
                continue;
            }
            let (x, y) = (rect.x0 + i as i32, rect.y0 + j as i32);
            if let Some((base, outline)) = &parts {
                let (mut a, mut b) = (base.rgba(x, y), outline.rgba(x, y));
                if let Some(pic) = f {
                    a = pic.color(x, y, r, a);
                }
                if let Some(pic) = s {
                    b = pic.color(x, y, r, b);
                }
                let alpha = b[3] + a[3] * (1. - b[3]);
                if alpha > 1e-6 {
                    for c in 0..3 {
                        p[c] = (b[c] * b[3] + a[c] * a[3] * (1. - b[3])) / alpha;
                    }
                }
            } else if let Some(pic) = f {
                *p = pic.color(x, y, r, *p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quad_round_trip_and_edges() {
        let q = [[0.1, 0.1], [0.8, -0.1], [1., 1.], [0.2, 0.94]];
        assert!(valid(q));
        let mut layer = Layer::new("type", LayerContent::Text(Default::default()));
        assert!(set_quad(&mut layer, q));
        assert_eq!(quad(&layer), Some(q));
        let d = Arc::make_mut(&mut layer.psd_blocks[0].1);
        assert_eq!(d.len(), 34);
        d.pop();
        assert_eq!(quad(&layer), Some(q));
        Arc::make_mut(&mut layer.psd_blocks[0].1).pop();
        assert_eq!(quad(&layer), None);
        assert!(!valid([[0., 0.]; 4]));
        let map = Projector::new(q);
        for [x, y] in [[0.1, 0.6], [0.5, 0.5], [0.92, 0.04]] {
            let d = map.g * x + map.h * y + 1.;
            let undo = map.unmap((map.a * x + map.b * y + map.tx) / d, (map.c * x + map.d * y + map.ty) / d);
            assert!(undo.is_some_and(|[a, b]| (x - a).abs() < 0.0001 && (y - b).abs() < 0.0001));
        }
    }
}
