//! Match Patchy Super's selection-only geometry. The request and the returned
//! layer share the same padded canvas, even for off-centre selections.
use super::pixels;
use image::{
    GrayImage, Luma, Rgba, RgbaImage,
    imageops::{self, FilterType},
};

const MIN: u64 = 1024 * 1024;
const MAX: u64 = 3840 * 2160;

fn request(w: u32, h: u32, exact: bool) -> (u32, u32) {
    let pixels = u64::from(w) * u64::from(h);
    if exact {
        let k = (MIN as f64 / pixels as f64).sqrt().ceil() as u32;
        if pixels * u64::from(k).pow(2) <= MAX && w.max(h) * k <= 3840 {
            return (w * k, h * k);
        }
    }
    let ratio = (w as f64 / h as f64).clamp(1. / 3., 3.);
    let y = (pixels.clamp(MIN, MAX) as f64 / ratio).sqrt().min(3840. / ratio.max(1.));
    let snap = |x: f64| (x / 16.).round() as u32 * 16;
    let (mut a, mut b) = (snap(y * ratio), snap(y));
    while u64::from(a) * u64::from(b) > MAX {
        if a as f64 / b as f64 >= ratio {
            a -= 16;
        } else {
            b -= 16;
        }
    }
    (a.min(3 * b), b.min(3 * a))
}

#[derive(Debug)]
pub(super) struct Frame {
    padded: (u32, u32),
    origin: (u32, u32),
    content: (u32, u32),
    pub size: (u32, u32),
}

impl Frame {
    pub fn restore(&self, image: &RgbaImage) -> Result<RgbaImage, String> {
        let (pw, ph) = self.padded;
        let (w, h) = self.content;
        let (x, y) = self.origin;
        let (rw, rh) = image.dimensions();
        let ratio = |a: u32, b: u32| (rw as f64 * b as f64 / (rh as f64 * a as f64) - 1.).abs();
        // Some endpoints return the unpadded input dimensions. A near-match
        // in aspect ratio must not cause the margins to be removed twice.
        if (rw, rh) == (w, h) && (rw, rh) != self.size {
            return Ok(image.clone());
        }
        if ratio(self.size.0, self.size.1) > 0.03 {
            return Err("返图比例与请求不符，未覆盖原图。请扩大参考区域后重试".into());
        }
        // Integer replication inverses exactly without bleeding padding into edge pixels.
        let full = resize(image, pw, ph);
        Ok(imageops::crop_imm(&full, x, y, w, h).to_image())
    }
}

fn resize(src: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    let (a, b) = src.dimensions();
    if (a, b) == (w, h) {
        return src.clone();
    }
    if (a % w == 0 && b % h == 0 && a / w == b / h) || (w % a == 0 && h % b == 0 && w / a == h / b) {
        return imageops::resize(src, w, h, FilterType::Nearest);
    }
    let mut img = src.clone();
    for p in img.pixels_mut() {
        let alpha = p[3] as u16;
        for c in &mut p.0[..3] {
            *c = ((u16::from(*c) * alpha + 127) / 255) as u8;
        }
    }
    // Fractional crops are sampled both on upload and on restore. Two
    // triangle passes smooth away fine texture. Keep coverage masks separate.
    let mut out = imageops::resize(&img, w, h, FilterType::Lanczos3);
    for p in out.pixels_mut() {
        let alpha = p[3] as u16;
        if alpha == 0 {
            // Negative filter lobes can leave colour under zero alpha.
            *p = Rgba([0; 4]);
        } else {
            for c in &mut p.0[..3] {
                *c = ((u16::from(*c) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    out
}

// Distance from the selected pixels, using two linear passes. Leave a gap
// between the artwork and the annotation, including around holes.
fn ring(mut cover: GrayImage) -> RgbaImage {
    let (w, h) = cover.dimensions();
    let width = (w.max(h) / 250).max(4) as u8;
    let gap = width / 2;
    for v in cover.as_mut() {
        *v = if *v > 0 { 0 } else { 255 };
    }
    let a: &mut [u8] = cover.as_mut();
    let n = w as usize;
    for i in 0..a.len() {
        if i % n != 0 {
            a[i] = a[i].min(a[i - 1].saturating_add(1));
        }
        if i >= n {
            a[i] = a[i].min(a[i - n].saturating_add(1));
        }
    }
    for i in (0..a.len()).rev() {
        if (i + 1) % n != 0 {
            a[i] = a[i].min(a[i + 1].saturating_add(1));
        }
        if i + n < a.len() {
            a[i] = a[i].min(a[i + n].saturating_add(1));
        }
    }
    RgbaImage::from_fn(w, h, |x, y| {
        let d = cover.get_pixel(x, y)[0];
        if d > gap && d <= gap + width { Rgba([255, 0, 0, 255]) } else { Rgba([0; 4]) }
    })
}

pub(super) fn prepare(src: &RgbaImage, mask: Option<&[u8]>, remove: bool, exact: bool) -> Result<(Frame, Vec<u8>, Option<(&'static str, Vec<u8>)>), String> {
    let (w, h) = src.dimensions();
    let coverage = if let Some(bytes) = mask {
        let m = image::load_from_memory(bytes).map_err(|_| "无法读取编辑范围")?.to_rgba8();
        if m.dimensions() != (w, h) {
            return Err("底图与选区尺寸不一致，请刷新选区".into());
        }
        Some(GrayImage::from_fn(w, h, |x, y| Luma([255 - m.get_pixel(x, y)[3]])))
    } else {
        None
    };
    let mut sides = [0; 4];
    if let Some(c) = &coverage
        && !remove
    {
        let margin = ((w.max(h) as f64 * 0.02).round() as u32).max(8);
        for (i, x) in [0, w - 1].into_iter().enumerate() {
            if (0..h).any(|y| c.get_pixel(x, y)[0] > 0) {
                sides[i] = margin
            }
        }
        for (i, y) in [0, h - 1].into_iter().enumerate() {
            if (0..w).any(|x| c.get_pixel(x, y)[0] > 0) {
                sides[2 + i] = margin
            }
        }
    }
    let [left, right, top, bottom] = sides;
    let (iw, ih) = (w + left + right, h + top + bottom);
    let align = |v: u32| if exact { v.div_ceil(16) * 16 } else { v };
    let (pw, ph) = (align(iw.max(ih.div_ceil(3))), align(ih.max(iw.div_ceil(3))));
    if u64::from(pw) * u64::from(ph) > 32_000_000 {
        return Err("编辑区域过大，请缩小选区后重试".into());
    }
    let (x, y) = (left + (pw - iw) / 2, top + (ph - ih) / 2);
    let (rw, rh) = request(pw, ph, exact);
    let frame = Frame { padded: (pw, ph), origin: (x, y), content: (w, h), size: (rw, rh) };
    let mut canvas = RgbaImage::new(pw, ph);
    imageops::replace(&mut canvas, src, x.into(), y.into());
    let data = pixels::png(&resize(&canvas, rw, rh))?;
    drop(canvas);
    let guide = if let Some(c) = coverage {
        let mut padded = GrayImage::new(pw, ph);
        imageops::replace(&mut padded, &c, x.into(), y.into());
        let scaled = imageops::resize(&padded, rw, rh, FilterType::Triangle);
        if remove {
            let cut = RgbaImage::from_fn(rw, rh, |x, y| Rgba([0, 0, 0, if scaled.get_pixel(x, y)[0] > 0 { 0 } else { 255 }]));
            Some(("mask", pixels::png(&cut)?))
        } else {
            Some(("markup", pixels::png(&ring(scaled))?))
        }
    } else {
        None
    };
    Ok((frame, data, guide))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fractional_roundtrip_preserves_fine_texture() {
        // Two-pixel bands with non-integer scaling in both directions.
        let src = RgbaImage::from_fn(261, 111, |x, _| {
            let v = if x % 4 < 2 { 48 } else { 208 };
            Rgba([v, v, v, 255])
        });
        let sent = resize(&src, 1568, 672);
        let restored = resize(&sent, 261, 111);
        let error: u32 = (12..248).map(|x| {
            u32::from(restored.get_pixel(x, 55)[0].abs_diff(src.get_pixel(x, 55)[0]))
        }).sum();
        // Triangle in both directions loses about 27 levels on these bands.
        assert!(error < 236 * 16, "total error: {error}");
    }

    #[test]
    fn unpadded_response_keeps_edges() {
        let src = RgbaImage::from_fn(330, 186, |x,y| Rgba([x as u8,y as u8,0,255]));
        let frame = Frame { padded: (346,196), origin: (8,5), content: (330,186), size: (1384,784) };
        assert_eq!(frame.restore(&src).unwrap(), src);
    }

    #[test]
    fn context_crop_geometry() {
        // A wide local crop with context uses fractional resampling.
        let src = RgbaImage::from_pixel(503, 146, Rgba([50, 120, 180, 255]));
        let mask = RgbaImage::from_fn(503, 146, |x, y| {
            let inside = (46..457).contains(&x) && (13..133).contains(&y);
            Rgba([0, 0, 0, if inside { 0 } else { 255 }])
        });
        let mask = pixels::png(&mask).unwrap();
        let (frame, bytes, guide) = prepare(&src, Some(&mask), false, false).unwrap();
        assert_eq!(frame.padded, (503, 168));
        assert_eq!(frame.size, (1776, 592));
        let sent = image::load_from_memory(&bytes).unwrap().to_rgba8();
        let (field, markup) = guide.unwrap();
        assert_eq!(field, "markup");
        assert_eq!(image::load_from_memory(&markup).unwrap().to_rgba8().dimensions(), sent.dimensions());
        assert_eq!(frame.restore(&sent).unwrap().dimensions(), src.dimensions());
    }

    #[test]
    fn station_gpt_geometry() {
        for (w, h) in [(2045, 414), (414, 2045), (300, 92), (371, 92), (2055, 974), (1024, 1024)] {
            let src = RgbaImage::from_fn(w, h, |x, y| Rgba([x as u8, y as u8, 131, 255]));
            let mask = pixels::png(&RgbaImage::new(w, h)).unwrap();
            let (frame, data, guide) = prepare(&src, Some(&mask), false, true).unwrap();
            let (a, b) = frame.size;
            if w == 2045 {
                assert_eq!((a, b), (2128, 720));
            }
            assert!(a % 16 == 0 && b % 16 == 0 && a <= 3 * b && b <= 3 * a);
            let sent = image::load_from_memory(&data).unwrap().to_rgba8();
            let (name, guide) = guide.unwrap();
            assert_eq!(name, "markup");
            let mark = image::load_from_memory(&guide).unwrap().to_rgba8();
            assert_eq!(mark.dimensions(), sent.dimensions());
            assert!(mark.pixels().any(|p| p[0] == 255 && p[3] == 255));
            assert_eq!(mark.get_pixel(a / 2, b / 2)[3], 0);
            let restored = frame.restore(&sent).unwrap();
            assert_eq!(src.as_raw() == restored.as_raw(), true, "{w}x{h}");
        }
    }
}
