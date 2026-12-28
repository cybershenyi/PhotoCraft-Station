// Wide edits can have different offsets at the two ends. Require matching
// features on both sides of the edited band before moving any pixels.
use image::RgbaImage;

fn luma(img: &RgbaImage, x: i32, y: i32) -> i32 {
    let [r, g, b, _] = img.get_pixel(x as u32, y as u32).0;
    (i32::from(r) + 2 * i32::from(g) + i32::from(b)) / 4
}

fn anchor(base: &RgbaImage, probe: &RgbaImage, x0: i32, x1: i32, y0: i32, y1: i32, span: i32) -> Option<(i32, i32, i32)> {
    let mut points = Vec::new();
    let step = ((x1 - x0) / 100).max(1) as usize;
    for y in (y0..y1).step_by(step) {
        for x in (x0..x1).step_by(step) {
            let v = luma(base, x, y);
            if base.get_pixel(x as u32, y as u32)[3] > 192 && (v - luma(base, x + 1, y)).abs() + (v - luma(base, x, y + 1)).abs() > 9 {
                points.push((x, y, v));
            }
        }
    }
    if points.len() < 16 {
        return None;
    }
    let skip = points.len().div_ceil(96);
    let mut points: Vec<_> = points.into_iter().step_by(skip).collect();
    // A hard transition sampled on only one side is indistinguishable
    // from a flat region. Keep its opposite side in the same comparison.
    for i in 0..points.len() {
        let (x, y, v) = points[i];
        let other = luma(base, x + 1, y);
        if (other - v).abs() > 90 && base.get_pixel((x + 1) as u32, y as u32)[3] > 192 {
            points.push((x + 1, y, other));
        }
    }
    let n = points.len() as i32;
    let cost = |dx: i32, dy: i32| {
        points.iter().map(|&(x, y, v)| if y + dy >= probe.height() as i32 { 65 } else { (v - luma(probe, x + dx, y + dy)).abs().min(65) }).sum::<i32>()
    };
    let initial = cost(0, 0);
    let mut best = (initial, 0, 0);
    let mut scores = Vec::new();
    for dy in [0, -1, 1, -2, 2, -3, 3, -4, 4, -5, 5, -6, 6] {
        for dx in -span..=span {
            let s = cost(dx, dy);
            if s + (dy - best.2).abs() * n < best.0 {
                best = (s, dx, dy);
            }
            scores.push((s, dx, dy));
        }
    }
    let (err, dx, dy) = best;
    if err > 21 * n || scores.iter().any(|&(s, x, _)| (x - dx).abs() > 2 && s <= err + n) {
        return None;
    }
    Some((dx, dy, (initial - err) / n))
}

// A single displaced outer strip needs independent evidence at BOTH seams.
// Measure the strongest signed vertical edge on each row. Ties, repeated
// edges and transparent boundaries cannot establish a correspondence.
fn seam_shift(base: &RgbaImage, probe: &RgbaImage, left: i32, right: i32, start: i32, rows: i32, expected: f32) -> Option<f32> {
    let mut offsets = Vec::new();
    let mut positions = Vec::new();
    for y in start..start + rows {
        let edge = |im: &RgbaImage| {
            let strength = |x: i32| {
                if [x - 2, x + 2].iter().any(|&u| im.get_pixel(u as u32, y as u32)[3] < 192) {
                    return 0;
                }
                luma(im, x - 2, y) - luma(im, x + 2, y)
            };
            let range = left + 2..right - 2;
            let x = range.clone().max_by_key(|&x| strength(x).abs())?;
            let g = strength(x);
            if g.abs() < 48 || range.filter(|u| (u - x).abs() > 6).any(|u| strength(u).abs() * 5 >= g.abs() * 4) {
                return None;
            }
            Some((x, g.signum()))
        };
        if let (Some((a, sa)), Some((b, sb))) = (edge(base), edge(probe)) {
            if sa == sb && ((b - a) as f32 - expected).abs() <= 2. {
                offsets.push(b - a);
                positions.push(a);
            }
        }
    }
    if offsets.len() * 4 < rows as usize * 3 {
        return None;
    }
    offsets.sort_unstable();
    positions.sort_unstable();
    let mid = offsets.len() / 2;
    if positions.iter().filter(|&&x| (x - positions[mid]).abs() <= 3).count() * 4 < rows as usize * 3 {
        return None;
    }
    // Refine at quarter-pixel resolution so a soft edge does not jump
    // between neighbouring pixels when composited through a feathered mask.
    let center = positions[mid];
    let estimate = offsets[mid];
    if center.min(center + estimate) < left + 8 || center.max(center + estimate) >= right - 8 {
        return None;
    }
    let cost = |q: i32| {
        let dx = q.div_euclid(4);
        let fraction = q.rem_euclid(4);
        let mut error = 0;
        for y in start..start + rows {
            for x in center - 6..=center + 6 {
                let v = luma(probe, x + dx, y) * (4 - fraction) + luma(probe, x + dx + 1, y) * fraction;
                error += (v - 4 * luma(base, x, y)).abs().min(260);
            }
        }
        error
    };
    let (error, q) = (estimate * 4 - 4..=estimate * 4 + 4).map(|q| (cost(q), q)).min()?;
    (error < 20 * 4 * 13 * rows && error * 2 < cost(0)).then_some(q as f32 / 4.)
}

// Move only the unsupported gap and the drifting end. A verified stationary
// strip pins the interior, including any newly generated content there.
fn local_edge(base: &RgbaImage, probe: &RgbaImage, source: &RgbaImage, knots: &[(i32, f32, f32, f32, i32)]) -> Option<RgbaImage> {
    let (w, h) = (base.width() as i32, base.height() as i32);
    let &(x, expected, _, _, gain) = knots.iter().find(|p| p.4 >= 8)?;
    let left = x < w / 10;
    if (!left && x < w * 9 / 10) || gain < 16 || expected.abs() < 5. {
        return None;
    }
    let (lo, hi) = if left { (0, w / 10) } else { (w * 9 / 10, w) };
    let rows = 24.min(h / 5);
    let top = seam_shift(base, probe, lo, hi, 7, rows, expected)?;
    let bottom = seam_shift(base, probe, lo, hi, h - 7 - rows, rows, expected)?;
    if (top - bottom).abs() > 2. {
        return None;
    }
    let pin = knots.iter().filter(|p| p.1.abs() <= 2.).min_by_key(|p| (p.0 - x).abs())?.0;
    let shift = top.abs().max(bottom.abs()).ceil() as i32;
    let end = if left { hi } else { lo };
    let width = (pin - end).abs().min((shift * 14).max(w / 5));
    if width < shift * 10 {
        return None;
    }
    let sx = source.width() as f32 / w as f32;
    let sy = source.height() as f32 / h as f32;
    Some(RgbaImage::from_fn(w as u32, h as u32, |u, v| {
        let distance = if left { u as i32 - end } else { end - u as i32 };
        let weight = 1. - (distance as f32 / width as f32).clamp(0., 1.);
        let t = ((v as f32 - 7. - rows as f32 / 2.) / (h - 14 - rows) as f32).clamp(0., 1.);
        let dx = weight * (top + t * (bottom - top));
        let a = (u as f32 + dx + 0.5) * sx - 0.5;
        let b = (v as f32 + 0.5) * sy - 0.5;
        image::imageops::interpolate_bilinear(source, a, b).unwrap_or_else(|| *base.get_pixel(u, v))
    }))
}

pub(super) fn correct(base: &RgbaImage, probe: &RgbaImage, source: &RgbaImage) -> Option<RgbaImage> {
    let (w, h) = (base.width() as i32, base.height() as i32);
    if w < 512 || h < 100 || w < 2 * h {
        return None;
    }
    let span = (w / 36).clamp(16, 36);
    let band = (h / 3).min(140);
    let mut knots = Vec::new();
    for i in 0..10 {
        let left = (i * w / 10).max(span);
        let right = ((i + 1) * w / 10).min(w - span - 1);
        let Some((a, b, g)) = anchor(base, probe, left, right, 7, band, span) else { continue };
        let Some((c, d, k)) = anchor(base, probe, left, right, h - band, h - 1, span) else { continue };
        if (a - c).abs() > 2 || (b - d).abs() > 3 {
            continue;
        }
        knots.push(((left + right) / 2, (a + c) as f32 / 2., b as f32, d as f32, g.min(k)));
    }
    let first = knots.first()?;
    let last = knots.last()?;
    if knots.len() < 4
        || last.0 - first.0 < w * 6 / 10
        || (last.1 - first.1).abs() < 5.
        || knots.windows(2).any(|p| (p[1].1 - p[0].1).abs() > 0.10 * (p[1].0 - p[0].0) as f32 || (p[1].2 - p[0].2).abs().max((p[1].3 - p[0].3).abs()) > 3.)
    {
        return None;
    }
    if knots.iter().filter(|k| k.4 >= 8).count() < 2 {
        return local_edge(base, probe, source, &knots);
    }
    // A gap between anchors may contain a feature on just one side.
    // Refine within the confirmed range, never extrapolate from a lone match.
    let mut extra = Vec::new();
    for pair in knots.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if b.0 - a.0 < w / 6 {
            continue;
        }
        for i in 1..9 {
            let x = i * w / 10 + w / 20;
            if x <= a.0 + w / 20 || x >= b.0 - w / 20 {
                continue;
            }
            let t = (x - a.0) as f32 / (b.0 - a.0) as f32;
            let (top, bottom) = (a.2 + t * (b.2 - a.2), a.3 + t * (b.3 - a.3));
            let matches =
                anchor(base, probe, x - w / 20, x + w / 20, 7, h - 7, span).or_else(|| anchor(base, probe, x - w / 20, x + w / 20, h - band, h - 1, span));
            if let Some((offset, dy, gain)) = matches {
                let dx = offset as f32;
                if dx >= a.1.min(b.1) && dx <= a.1.max(b.1) && (dy as f32 - bottom).abs() <= 2. && gain > 4 {
                    extra.push((x, dx, top, bottom, gain));
                }
            }
        }
    }
    knots.extend(extra);
    knots.sort_by_key(|v| v.0);
    if knots.windows(2).any(|p| (p[1].1 - p[0].1).abs() > 0.12 * (p[1].0 - p[0].0) as f32) {
        return None;
    }
    let scale_x = source.width() as f32 / w as f32;
    let scale_y = source.height() as f32 / h as f32;
    let offsets: Vec<_> = (0..w)
        .map(|x| {
            let idx = knots.partition_point(|p| p.0 < x).clamp(1, knots.len() - 1);
            let (a, b) = (knots[idx - 1], knots[idx]);
            let t = ((x - a.0) as f32 / (b.0 - a.0) as f32).clamp(0., 1.);
            (a.1 + t * (b.1 - a.1), a.2 + t * (b.2 - a.2), a.3 + t * (b.3 - a.3))
        })
        .collect();
    Some(RgbaImage::from_fn(w as u32, h as u32, |x, y| {
        let (dx, top, bottom) = offsets[x as usize];
        let t = ((y as f32 - band as f32 / 2.) / (h - band) as f32).clamp(0., 1.);
        let u = (x as f32 + dx + 0.5) * scale_x - 0.5;
        let v = (y as f32 + top + t * (bottom - top) + 0.5) * scale_y - 0.5;
        image::imageops::interpolate_bilinear(source, u, v).unwrap_or_else(|| *base.get_pixel(x, y))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn register_wide_single_edge_requires_both_seams() {
        let frame = |top: u32, bottom: u32| {
            RgbaImage::from_fn(1000, 300, |x, y| {
                let v = if x < 450 {
                    ((x * 131 + y * 79 + x * y * 7) % 251) as u8
                } else if x < if y < 150 { top } else { bottom } {
                    218
                } else {
                    26
                };
                Rgba([v, v, v, 255])
            })
        };
        let base = frame(940, 940);
        let mut shifted = frame(956, 956);
        shifted.put_pixel(521, 152, Rgba([244, 0, 91, 255]));
        for mirror in [false, true] {
            let flip = |im: &RgbaImage| if mirror { image::imageops::flip_horizontal(im) } else { im.clone() };
            let reference = flip(&base);
            let candidate = flip(&shifted);
            let corrected = flip(&correct(&reference, &candidate, &candidate).expect("independent edge matches"));
            assert_eq!(corrected.get_pixel(521, 152), shifted.get_pixel(521, 152));
            for y in [10, 150, 290] {
                for x in 900..1000 {
                    assert_eq!(corrected.get_pixel(x, y), base.get_pixel(x, y));
                }
            }
        }
        let partial = frame(956, 940);
        assert!(correct(&base, &partial, &partial).is_none());
        let mut ambiguous = shifted.clone();
        for y in 0..300 {
            for x in 912..924 {
                ambiguous.put_pixel(x, y, Rgba([26, 26, 26, 255]));
            }
        }
        assert!(seam_shift(&base, &ambiguous, 900, 1000, 7, 24, 16.).is_none());
    }

    #[test]
    fn register_wide_keeps_ambiguous_images() {
        for period in [1, 6] {
            let base = RgbaImage::from_fn(1000, 300, |x, _| Rgba([((x % period) * 40) as u8, 0, 0, 255]));
            let shifted = RgbaImage::from_fn(1000, 300, |x, y| *base.get_pixel(x.saturating_sub(3), y));
            assert!(correct(&base, &shifted, &shifted).is_none());
        }
    }

    #[test]
    fn register_wide_preserves_the_edit() {
        let base = RgbaImage::from_fn(1000, 300, |x, y| {
            let k = ((x * 131 + y * 79 + x * y * 7) % 251) as u8;
            Rgba([k, k, k, 255])
        });
        assert!(correct(&base, &base, &base).is_none());
        let candidate = RgbaImage::from_fn(1000, 300, |x, y| {
            if (110..190).contains(&y) && (140..280).contains(&x) {
                return Rgba([222, 10, 90, 255]);
            }
            let delta = if x < 500 {
                0
            } else if x < 700 {
                8
            } else {
                18
            };
            *base.get_pixel(x - delta, y)
        });
        let restored = correct(&base, &candidate, &candidate).unwrap();
        for x in [60, 310, 845, 945] {
            for y in 25..260 {
                assert_eq!(base.get_pixel(x, y), restored.get_pixel(x, y));
            }
        }
        assert_eq!(restored.get_pixel(160, 136).0, [222, 10, 90, 255]);
    }
}
