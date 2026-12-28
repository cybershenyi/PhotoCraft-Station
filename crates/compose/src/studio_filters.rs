//! Live filters for editable layers. PcFx is a private, versioned additional
//! layer block. No cache or copy of a layer's original pixels is serialized.
use crate::{Buffer, BufferAlloc, Layer, Rect};
use std::sync::Arc;
const KEY: [u8; 4] = *b"PcFx";
pub const KINDS: [&str; 8] = ["gaussian", "motion", "ripple", "sharpen", "mosaic", "grain", "thicken", "median"];
pub const MEDIAN: u8 = 7;
pub const THICKEN: u8 = 6;
pub const MAX: usize = 8;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Filter {
    pub kind: u8,
    pub radius: u8,
    pub angle: i16,
    pub mix: u8,
    pub enabled: bool,
}
impl Filter {
    pub fn valid(self) -> bool {
        (self.kind as usize) < KINDS.len() && (1..=32).contains(&self.radius) && (-180..=180).contains(&self.angle) && self.mix <= 100
    }
    fn live(self) -> bool {
        self.enabled && self.mix > 0
    }
}
pub fn read(l: &Layer) -> Vec<Filter> {
    let Some((_, data)) = l.psd_blocks.iter().find(|(k, _)| k == &KEY) else { return vec![] };
    if data.len() < 8 || data.len() > 2 + 6 * MAX || data[0] != 1 || data.len() != 2 + 6 * data[1] as usize {
        return vec![];
    }
    let mut filters = Vec::with_capacity(data[1] as usize);
    for a in data[2..].chunks_exact(6) {
        let f = Filter { kind: a[0], radius: a[1], angle: i16::from_le_bytes([a[2], a[3]]), mix: a[4], enabled: a[5] == 1 };
        if !f.valid() || a[5] > 1 {
            return vec![];
        }
        filters.push(f);
    }
    filters
}
pub fn enabled(l: &Layer) -> bool {
    !l.psd_blocks.iter().any(|(key, _)| key == b"PcFd")
}
pub fn set_enabled(l: &mut Layer, enabled: bool) {
    l.psd_blocks.retain(|(key, _)| key != b"PcFd");
    if !enabled {
        l.psd_blocks.push((*b"PcFd", Arc::new(vec![1, 0])));
    }
}
pub fn active(l: &Layer) -> bool {
    crate::studio_surface::active(l) || (enabled(l) && l.psd_blocks.iter().any(|(k, _)| *k == KEY) && read(l).iter().any(|f| f.live()))
}
pub fn write(l: &mut Layer, stack: &[Filter]) -> bool {
    if stack.len() > MAX || stack.iter().any(|f| !f.valid()) || padding(stack) > 96 {
        return false;
    }
    l.psd_blocks.retain(|(k, _)| *k != KEY);
    if stack.is_empty() { set_enabled(l, true); } else {
        let mut data = vec![1, stack.len() as u8];
        for f in stack {
            let [lo, hi] = f.angle.to_le_bytes();
            data.extend_from_slice(&[f.kind, f.radius, lo, hi, f.mix, u8::from(f.enabled)]);
        }
        l.psd_blocks.push((KEY, Arc::new(data)));
    }
    true
}
fn padding(stack: &[Filter]) -> i32 {
    stack.iter().filter(|f| f.live() && f.kind != 5).map(|f| i32::from(if f.kind == THICKEN { f.radius.div_ceil(10) } else { f.radius })).sum()
}
pub(crate) fn padded(r: Rect, l: &Layer) -> Rect {
    if r.is_empty() || l.psd_blocks.is_empty() {
        return r;
    }
    let n = padding(&read(l)).min(96);
    Rect::new(r.x0.saturating_sub(n), r.y0.saturating_sub(n), r.x1.saturating_add(n), r.y1.saturating_add(n))
}
fn premul([r, g, b, a]: [f32; 4]) -> [f32; 4] {
    [r * a, g * a, b * a, a]
}
fn straight([r, g, b, a]: [f32; 4]) -> [f32; 4] {
    if a < 1e-7 { [0.; 4] } else { [(r / a).clamp(0., 1.), (g / a).clamp(0., 1.), (b / a).clamp(0., 1.), a.clamp(0., 1.)] }
}
fn sample(buf: &Buffer, x: i32, y: i32) -> [f32; 4] {
    buf.get(x.clamp(buf.rect.x0, buf.rect.x1 - 1), y.clamp(buf.rect.y0, buf.rect.y1 - 1))
}
fn kernel(src: &Buffer, out: &mut Buffer, deltas: &[(i32, i32, f32)]) {
    let r = src.rect;
    let w = r.width() as usize;
    for (y, row) in out.px.chunks_exact_mut(w).enumerate() {
        let y = y as i32 + r.y0;
        for (i, v) in row.iter_mut().enumerate() {
            let x = i as i32 + r.x0;
            let mut sum = [0.; 4];
            for &(dx, dy, k) in deltas {
                let p = sample(src, x.saturating_add(dx), y.saturating_add(dy));
                for j in 0..4 {
                    sum[j] += p[j] * k
                }
            }
            *v = sum;
        }
    }
}
fn process<A: BufferAlloc>(src: &Buffer, f: Filter, alloc: &A) -> Result<Buffer, A::Error> {
    let r = src.rect;
    let radius = i32::from(f.radius);
    let mut result = alloc.filled(r, [0.; 4])?;
    match f.kind {
        MEDIAN => {
            use photocraft_algo::{Ctx, FilterParams, Image, kernel};
            let image = Image { rect: r, ch: 4, data: src.px.iter().flatten().copied().collect() };
            let ctx = Ctx { bounds: r, mode: photocraft_color::ColorMode::Rgb, alpha: true };
            let pixels = kernel(&FilterParams::Median { radius: radius as f32 }, &image, r, &ctx);
            for (p, sample) in result.px.iter_mut().zip(pixels.chunks_exact(4)) {
                p.copy_from_slice(sample);
            }
        }
        THICKEN => {
            // Tenths of a pixel let small type gain weight without rounding
            // the fringe out to a whole pixel. Preserve solid interiors and
            // the colour of each run by taking alpha and RGB together.
            let spread = f32::from(f.radius) / 10.;
            let limit = spread.ceil() as i32;
            let mut offsets = Vec::new();
            for dy in -limit..=limit {
                for dx in -limit..=limit {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let k = (1. + spread - ((dx * dx + dy * dy) as f32).sqrt()).min(1.);
                    if k > 0. {
                        offsets.push((dx, dy, k));
                    }
                }
            }
            for (i, p) in result.px.iter_mut().enumerate() {
                let base = src.px[i];
                *p = base;
                if base[3] >= 1. {
                    continue;
                }
                let x = (i % r.width() as usize) as i32 + r.x0;
                let y = (i / r.width() as usize) as i32 + r.y0;
                for &(dx, dy, k) in &offsets {
                    let src_pixel = sample(src, x.saturating_add(dx), y.saturating_add(dy));
                    if base[3] + (src_pixel[3] - base[3]) * k > p[3] {
                        *p = std::array::from_fn(|j| base[j] + (src_pixel[j] - base[j]) * k);
                    }
                }
            }
        }
        0 | 3 => {
            let sigma = (radius as f32 / 2.4).max(0.6);
            let mut weights: Vec<_> = (-radius..=radius).map(|x| (x, 0, (-(x * x) as f32 / (2. * sigma * sigma)).exp())).collect();
            let total = weights.iter().map(|v| v.2).sum::<f32>();
            for v in &mut weights {
                v.2 /= total;
            }
            let mut first = alloc.filled(r, [0.; 4])?;
            kernel(src, &mut first, &weights);
            for v in &mut weights {
                v.1 = v.0;
                v.0 = 0;
            }
            kernel(&first, &mut result, &weights);
            if f.kind == 3 {
                for (v, p) in result.px.iter_mut().zip(&src.px) {
                    let q = straight(*v);
                    let mut a = straight(*p);
                    for j in 0..3 {
                        a[j] = (2. * a[j] - q[j]).clamp(0., 1.);
                    }
                    *v = premul(a);
                }
            }
        }
        1 => {
            let (s, c) = (f.angle as f32).to_radians().sin_cos();
            let v: Vec<_> = (-radius..=radius).map(|k| ((k as f32 * c).round() as i32, (k as f32 * s).round() as i32, 1. / (radius * 2 + 1) as f32)).collect();
            kernel(src, &mut result, &v);
        }
        _ => {
            for (i, p) in result.px.iter_mut().enumerate() {
                let x = (i % r.width() as usize) as i32 + r.x0;
                let y = (i / r.width() as usize) as i32 + r.y0;
                *p = match f.kind {
                    2 => {
                        let offset = |v: i32| ((v as f32 * 0.12).sin() * radius as f32).round() as i32;
                        sample(src, x.saturating_add(offset(y)), y.saturating_add(offset(x)))
                    }
                    4 => {
                        let center = |t: i32| t.saturating_add(radius / 2 - t.rem_euclid(radius));
                        sample(src, center(x), center(y))
                    }
                    _ => {
                        let mut a = src.px[i];
                        let seed = (x as u32).wrapping_mul(312_067) ^ (y as u32).wrapping_mul(2_693_131);
                        let n = (seed ^ (seed >> 13)).wrapping_mul(0x85ebca6b);
                        let k = ((n >> 16) as f32 / 65535. - 0.5) * radius as f32 / 48. * a[3];
                        for j in 0..3 {
                            a[j] = (a[j] + k).clamp(0., a[3].max(0.));
                        }
                        a
                    }
                }
            }
        }
    }
    if f.mix < 100 {
        let k = f.mix as f32 / 100.;
        for (v, p) in result.px.iter_mut().zip(&src.px) {
            for j in 0..4 {
                v[j] = p[j] + (v[j] - p[j]) * k;
            }
        }
    }
    Ok(result)
}
pub(crate) fn apply<A: BufferAlloc>(mut buf: Buffer, layer: &Layer, r: Rect, alloc: &A) -> Result<Buffer, A::Error> {
    if r.is_empty() || !enabled(layer) || !read(layer).iter().any(|f| f.live()) {
        return Ok(buf);
    }
    for p in &mut buf.px {
        *p = premul(*p)
    }
    for f in read(layer).into_iter().filter(|f| f.live()) {
        buf = process(&buf, f, alloc)?;
    }
    let mut result = alloc.filled(r, [0.; 4])?;
    for (k, p) in result.px.iter_mut().enumerate() {
        *p = straight(buf.get((k % r.width() as usize) as i32 + r.x0, (k / r.width() as usize) as i32 + r.y0));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{render, render_tiled};
    use photocraft_color::{ColorMode, PixelFormat, SampleType};
    use photocraft_doc::{Document, LayerContent, Size};
    use photocraft_raster::Surface;
    #[test]
    fn live_stack_preserves_source_and_agrees_at_tile_edges() {
        let mut d = Document::new("filters", Size::new(68, 45), ColorMode::Rgb, SampleType::U8);
        let mut s = Surface::new(PixelFormat::RGBA8);
        s.write_interleaved(Rect::new(30, 16, 35, 32), &[255, 22, 0, 255].repeat(80));
        d.layers.push(Layer::new("sample", LayerContent::Raster(s)));
        let raw = render(&d, d.bounds());
        for kind in 0..KINDS.len() as u8 {
            let mut f = Filter { kind, radius: 5, angle: 45, mix: 100, enabled: true };
            assert!(write(&mut d.layers[0], &[f]));
            assert_eq!(read(&d.layers[0]), vec![f]);
            let result = render(&d, d.bounds());
            assert_ne!(result, raw);
            assert_eq!(result.to_rgba8().pixels, render_tiled(&d, d.bounds(), 17).to_rgba8().pixels);
            if kind == THICKEN {
                let edge = result.get(29, 21)[3];
                assert!(edge > raw.get(29, 21)[3] && edge < result.get(30, 21)[3]);
                assert_eq!(result.get(30, 21), raw.get(30, 21));
            }
            if kind == 0 {
                assert!(result.get(29, 21)[3] > 0.0);
            }
            f.enabled = false;
            assert!(write(&mut d.layers[0], &[f]));
            assert_eq!(render(&d, d.bounds()), raw);
        }
    }
}
