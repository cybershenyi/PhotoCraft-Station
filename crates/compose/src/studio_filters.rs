//! Live filters for editable layers. PcFx is a private, versioned additional
//! layer block. No cache or copy of a layer's original pixels is serialized.
use crate::{Buffer, BufferAlloc, Layer, Rect};
use std::sync::Arc;
const KEY: [u8; 4] = *b"PcFx";
// Persisted indices. Append only. Kind 2 keeps the original wave for older documents.
pub const KINDS: [&str; 25] = [
    "gaussian",
    "motion",
    "ripple",
    "sharpen",
    "mosaic",
    "grain",
    "thicken",
    "median",
    "rippleV2",
    "sharpenEdges",
    "sharpenMore",
    "smartSharpen",
    "unsharpMask",
    "highPass",
    "blur",
    "blurMore",
    "boxBlur",
    "surfaceBlur",
    "despeckle",
    "dustAndScratches",
    "emboss",
    "findEdges",
    "solarize",
    "minimum",
    "maximum",
];
pub const COMMANDS: [&str; KINDS.len()] = [
    "filter.blur.gaussianBlur",
    "filter.blur.motionBlur",
    "",
    "filter.sharpen.sharpen",
    "filter.pixelate.mosaic",
    "filter.noise.addNoise",
    "",
    "filter.noise.median",
    "filter.distort.ripple",
    "filter.sharpen.sharpenEdges",
    "filter.sharpen.sharpenMore",
    "filter.sharpen.smartSharpen",
    "filter.sharpen.unsharpMask",
    "filter.other.highPass",
    "filter.blur.blur",
    "filter.blur.blurMore",
    "filter.blur.boxBlur",
    "filter.blur.surfaceBlur",
    "filter.noise.despeckle",
    "filter.noise.dustAndScratches",
    "filter.stylize.emboss",
    "filter.stylize.findEdges",
    "filter.stylize.solarize",
    "filter.other.minimum",
    "filter.other.maximum",
];
pub const RIPPLE: u8 = 8;
pub const EDGES: u8 = 9;
pub const MORE: u8 = 10;
pub const SMART: u8 = 11;
pub const USM: u8 = 12;
pub const HIGH_PASS: u8 = 13;
pub const BLUR: u8 = 14;
pub const BLUR_MORE: u8 = 15;
pub const BOX_BLUR: u8 = 16;
pub const SURFACE: u8 = 17;
pub const DESPECKLE: u8 = 18;
pub const DUST: u8 = 19;
pub const EMBOSS: u8 = 20;
pub const FIND_EDGES: u8 = 21;
pub const SOLARIZE: u8 = 22;
pub const MINIMUM: u8 = 23;
pub const MAXIMUM: u8 = 24;
pub const MEDIAN: u8 = 7;
pub const THICKEN: u8 = 6;
pub const MAX: usize = 8;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Filter {
    pub kind: u8,
    pub radius: u8,
    pub angle: i16,
    pub amount: i16,
    pub threshold: u8,
    pub mix: u8,
    pub enabled: bool,
}
impl Filter {
    pub fn new(kind: u8) -> Self {
        let radius = match kind {
            1 => 12, MEDIAN | BOX_BLUR | DUST | MINIMUM | MAXIMUM => 1,
            RIPPLE => 2, SMART | USM => 10, HIGH_PASS => 100, SURFACE => 5, EMBOSS => 3, _ => 4,
        };
        let amount = match kind { USM => 50, RIPPLE | SMART | EMBOSS => 100, _ => 0 };
        let threshold = match kind { SMART => 10, SURFACE => 15, _ => 0 };
        Self { kind, radius, angle: if kind == EMBOSS { 135 } else { 0 }, amount, threshold, mix: 100, enabled: true }
    }
    pub fn valid(self) -> bool {
        let radius_max = match self.kind { RIPPLE => 3, SMART | USM | HIGH_PASS => 255, _ => 32 };
        let params = match self.kind {
            RIPPLE => (-999..=999).contains(&self.amount),
            SMART | USM | EMBOSS => (1..=500).contains(&self.amount) && (self.kind != SMART || self.threshold <= 100),
            SURFACE => self.threshold >= 2,
            MINIMUM | MAXIMUM => self.threshold <= 1,
            _ => true,
        };
        params && (self.kind as usize) < KINDS.len() && (1..=radius_max).contains(&self.radius) && (-180..=180).contains(&self.angle) && self.mix <= 100
    }
    // The sharpen and high-pass radii are in tenths of a pixel.
    fn params(self) -> Option<photocraft_algo::FilterParams> {
        use photocraft_algo::{FilterParams as P, Preserve, RippleSize};
        let radius = f32::from(self.radius);
        let amount = f32::from(self.amount);
        let threshold = f32::from(self.threshold);
        let preserve = if self.threshold == 1 { Preserve::Roundness } else { Preserve::Squareness };
        Some(match self.kind {
            RIPPLE => P::Ripple { amount, size: match self.radius { 1 => RippleSize::Small, 3 => RippleSize::Large, _ => RippleSize::Medium } },
            EDGES => P::UnsharpMask { amount: 100., radius: 0.8, threshold: 6. },
            MORE => P::UnsharpMask { amount: 150., radius: 0.6, threshold: 0. },
            SMART => P::SmartSharpen { amount, radius: radius/10., reduce_noise: threshold },
            USM => P::UnsharpMask { amount, radius: radius/10., threshold },
            HIGH_PASS => P::HighPass { radius: radius/10. },
            BLUR => P::Blur { transparency_locked: false },
            BLUR_MORE => P::Custom {
                kernel: vec![0.,0.,0.,0.,0., 0.,0.5,1.,0.5,0., 0.,1.,1.,1.,0., 0.,0.5,1.,0.5,0., 0.,0.,0.,0.,0.],
                scale: 7., offset: 0.,
            },
            BOX_BLUR => P::BoxBlur { radius },
            SURFACE => P::SurfaceBlur { radius, threshold },
            DESPECKLE => P::SurfaceBlur { radius: 2., threshold: 12. },
            DUST => P::DustAndScratches { radius, threshold },
            EMBOSS => P::Emboss { angle: f32::from(self.angle), height: radius, amount },
            FIND_EDGES => P::FindEdges,
            SOLARIZE => P::Solarize,
            MINIMUM => P::Minimum { radius, preserve },
            MAXIMUM => P::Maximum { radius, preserve },
            _ => return None,
        })
    }
    fn reach(self) -> i32 {
        match self.kind {
            5 => 0,
            THICKEN => i32::from(self.radius.div_ceil(10)),
            RIPPLE => {
                let spread = match self.radius { 1 => 0.57, 3 => 2.46, _ => 0.83 };
                (f64::from(self.amount).abs() * spread / 43.).ceil() as i32 + 1
            }
            BLUR_MORE => 2,
            _ => match self.params().map(|p| p.halo()) {
                Some(photocraft_algo::Halo::Radius(n)) => n,
                _ => i32::from(self.radius),
            },
        }
    }
    fn live(self) -> bool {
        self.enabled && self.mix > 0
    }
}
pub fn read(l: &Layer) -> Vec<Filter> {
    let Some((_, data)) = l.psd_blocks.iter().find(|(k, _)| k == &KEY) else { return vec![] };
    let stride = match data.first() { Some(1) => 6, Some(2) => 9, _ => return vec![] };
    if data.len() < 2 + stride || data.len() > 2 + stride * MAX || data.len() != 2 + stride * data[1] as usize {
        return vec![];
    }
    let mut filters = Vec::with_capacity(data[1] as usize);
    for a in data[2..].chunks_exact(stride) {
        if stride == 6 && a[0] >= RIPPLE { return vec![]; }
        let f = Filter { amount: if stride == 9 { i16::from_le_bytes([a[6], a[7]]) } else { 0 }, threshold: if stride == 9 { a[8] } else { 0 }, kind: a[0], radius: a[1], angle: i16::from_le_bytes([a[2], a[3]]), mix: a[4], enabled: a[5] == 1 };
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
        let extended = stack.iter().any(|f| f.kind >= RIPPLE);
        let mut data = vec![if extended { 2 } else { 1 }, stack.len() as u8];
        for f in stack {
            let [lo, hi] = f.angle.to_le_bytes();
            data.extend_from_slice(&[f.kind, f.radius, lo, hi, f.mix, u8::from(f.enabled)]);
            if extended {
                data.extend_from_slice(&f.amount.to_le_bytes());
                data.push(f.threshold);
            }
        }
        l.psd_blocks.push((KEY, Arc::new(data)));
    }
    true
}
fn padding(stack: &[Filter]) -> i32 {
    stack.iter().filter(|f| f.live()).map(|f| f.reach()).sum()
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
    if let Some(params) = f.params() {
        use photocraft_algo::{Ctx, Image, kernel};
        let image = Image { rect: r, ch: 4, data: src.px.iter().flat_map(|&p| straight(p)).collect() };
        let ctx = Ctx { bounds: r, mode: photocraft_color::ColorMode::Rgb, alpha: true };
        let pixels = kernel(&params, &image, r, &ctx);
        for (p, v) in result.px.iter_mut().zip(pixels.chunks_exact(4)) {
            *p = premul([v[0],v[1],v[2],v[3]]);
        }
    } else { match f.kind {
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

/// Prepare just the unmasked pixels. The GPU still applies masks, opacity and blending.
/// Use the compositor's halo for every block so displacements cross block boundaries.
pub fn filtered_source(layer: &Layer, source: &photocraft_raster::Surface, bounds: Rect) -> photocraft_raster::Surface {
    let mut out = photocraft_raster::Surface::new(photocraft_color::PixelFormat::RGBA32F);
    for y in (bounds.y0..bounds.y1).step_by(512) {
        for x in (bounds.x0..bounds.x1).step_by(512) {
            let rect = Rect::new(x, y, x.saturating_add(512).min(bounds.x1), y.saturating_add(512).min(bounds.y1));
            let input = crate::surface_to_buffer(source, padded(rect, layer));
            let block = apply(input, layer, rect, &crate::InfallibleBufferAlloc).unwrap();
            out.write_region_par(rect, block.px.as_flattened());
        }
    }
    out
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
            let mut f = Filter::new(kind);
            assert!(write(&mut d.layers[0], &[f]));
            assert_eq!(read(&d.layers[0]), vec![f]);
            let result = render(&d, d.bounds());
            if kind < RIPPLE { assert_ne!(result, raw); }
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

    #[test]
    fn group_with_gaussian_accepts_extended_filters_without_flattening() {
        let mut d = Document::new("group", Size::new(68, 45), ColorMode::Rgb, SampleType::U8);
        let mut s = Surface::new(PixelFormat::RGBA8);
        let pixels: Vec<u8> = (0..51*28).flat_map(|i| [((i * 73) % 255) as u8, (i % 191) as u8, 80, 255]).collect();
        s.write_interleaved(Rect::new(7, 8, 58, 36), &pixels);
        d.layers.push(Layer::group("g", vec![Layer::new("sample", LayerContent::Raster(s))]));
        let raw = render(&d, d.bounds());
        let gaussian = Filter { radius: 1, ..Filter::new(0) };
        assert!(write(&mut d.layers[0], &[gaussian]));
        let blurred = render(&d, d.bounds());
        assert_ne!(raw, blurred);
        for kind in RIPPLE..KINDS.len() as u8 {
            let filter = Filter::new(kind);
            let stack = [gaussian, filter];
            assert!(write(&mut d.layers[0], &stack));
            assert_eq!(read(&d.layers[0]), stack);
            let result = render(&d, d.bounds());
            assert_ne!(result, blurred, "no effect for kind {kind}");
            let tiled = render_tiled(&d, d.bounds(), 17);
            assert!(result.to_rgba8().pixels == tiled.to_rgba8().pixels, "seams for kind {kind}");
            assert_eq!(d.layers[0].children().unwrap().len(), 1);
        }
        assert!(write(&mut d.layers[0], &[]));
        assert_eq!(render(&d, d.bounds()), raw);
    }
}
