//! #31797: Ripple uses the Patchy Station document-space pattern.

use photocraft_color::{ColorMode, PixelFormat, SampleType};
use photocraft_geom::Rect;
use photocraft_raster::Surface;

use crate::{FilterParams, RippleSize, apply_tiled};

const CANVAS: Rect = Rect { x0: 0, y0: 0, x1: 256, y1: 256 };
const SIZES: [RippleSize; 3] = [RippleSize::Small, RippleSize::Medium, RippleSize::Large];

/// Reference displacements from Patchy Station render_ripple at 100%.
type Row = ((i32, i32), [(f32, f32); 3]);
const MEASURED: [Row; 6] = [
    ((32, 32), [(-0.638053, -0.464542), (-1.677379, 1.436305), (-3.334792, 3.801058)]),
    ((64, 64), [(0.126804, -1.203542), (-1.103777, -0.683986), (4.876134, 1.091644)]),
    ((100, 100), [(-0.349233, 0.290355), (-0.982667, 0.225631), (-0.716367, -2.609860)]),
    ((128, 128), [(-0.171893, 0.413229), (1.497939, 1.199034), (3.316075, 1.044869)]),
    ((150, 150), [(-0.140416, -0.081255), (-1.562565, -0.797476), (-2.967507, -1.066763)]),
    ((178, 178), [(0.057097, 0.342170), (0.721729, -1.225922), (4.737914, 4.134703)]),
];

/// The pixel at each place of the canvas after Ripple within `bounds`, on a layer that stores where each pixel was.
fn rippled(bounds: Rect, amount: f32, size: RippleSize) -> Surface {
    let mut surface = Surface::new(PixelFormat::new(ColorMode::Rgb, SampleType::F32, true));
    for (x, y) in (0..256).flat_map(|y| (0..256).map(move |x| (x, y))) {
        surface.write_pixel(x, y, &[x as f32 / 256.0, y as f32 / 256.0, 0.0, 1.0]);
    }
    apply_tiled(&surface, &FilterParams::Ripple { amount, size }, bounds, bounds, None, 256, Some(CANVAS))
}

/// How far from `(x, y)` its colour was taken.
fn shift(surface: &Surface, x: i32, y: i32) -> (f32, f32) {
    let px = surface.pixel(x, y);
    (px[0] * 256.0 - x as f32, px[1] * 256.0 - y as f32)
}

#[test]
fn the_shifts_match_the_measured_ones_and_grow_with_the_amount() {
    for (i, size) in SIZES.into_iter().enumerate() {
        for (amount, k) in [(100.0, 1.0), (-100.0, -1.0), (50.0, 0.5), (999.0, 9.99), (0.0, 0.0)] {
            let out = rippled(CANVAS, amount, size);
            for ((x, y), shifts) in MEASURED {
                let ((dx, dy), (want_x, want_y)) = (shift(&out, x, y), shifts[i]);
                // Allow f32 pixel-centre interpolation error.
                let close = |pos: i32, got: f32, want: f32| (pos as f32 + got - (pos as f32 + k * want).clamp(0., 255.)).abs() <= 0.001 * k.abs().max(1.0);
                assert!(close(x, dx, want_x) && close(y, dy, want_y), "{size:?}, amount {amount}, ({x}, {y}): {dx} {dy}, not {k} * {want_x} {want_y}");
            }
        }
    }
}

#[test]
fn selection_uses_the_same_document_space_pattern() {
    let bounds = Rect::new(40, 30, 200, 180);
    for size in SIZES {
        let (whole, part) = (rippled(CANVAS, 100.0, size), rippled(bounds, 100.0, size));
        for (x, y) in [(20, 25), (64, 64), (99, 40), (120, 120)] {
            let ((a, b), (c, d)) = (shift(&whole, x + 40, y + 30), shift(&part, x + 40, y + 30));
            assert!((a - c).abs() < 0.01 && (b - d).abs() < 0.01, "{size:?}, ({x}, {y}): {a} {b} and {c} {d}");
        }
    }
}

#[test]
fn a_place_outside_the_bounds_takes_the_edge_pixel() {
    let bounds = Rect::new(40, 30, 200, 180);
    // The pattern repeats every 99 px. From 99 to 197 no shift at Amount 100 reaches the edge of the canvas.
    let free = rippled(CANVAS, 100.0, RippleSize::Large);
    for amount in [999.0, -999.0] {
        let out = rippled(bounds, amount, RippleSize::Large);
        let mut past = 0;
        for (x, y) in (30..180).flat_map(|y| (40..200).map(move |x| (x, y))) {
            let (dx, dy) = shift(&free, x, y);
            let from = (x as f32 + dx * amount / 100.0, y as f32 + dy * amount / 100.0);
            let edge = (from.0.clamp(40.0, 199.0), from.1.clamp(30.0, 179.0));
            let (dx, dy) = shift(&out, x, y);
            let got = (x as f32 + dx, y as f32 + dy);
            assert!((got.0 - edge.0).abs() < 0.05 && (got.1 - edge.1).abs() < 0.05, "({x}, {y}) comes from {got:?}, not {edge:?}");
            past += usize::from(from != edge);
        }
        assert!(past > 1000, "{past} pixels look past the edge");
    }
}

/// #31797: a red square on a transparent layer spreads as far as the Patchy reference at Amount 999, Large.
#[test]
fn the_transparency_moves_with_the_colour() {
    let mut surface = Surface::new(PixelFormat::new(ColorMode::Rgb, SampleType::U8, true));
    surface.fill_rect(Rect::new(60, 108, 100, 148), &[1.0, 0.0, 0.0, 1.0]);
    let out = apply_tiled(&surface, &FilterParams::Ripple { amount: 999.0, size: RippleSize::Large }, CANVAS, CANVAS, None, 256, Some(CANVAS));
    let visible: Vec<(i32, i32)> = (0..256).flat_map(|y| (0..256).map(move |x| (x, y))).filter(|&(x, y)| out.pixel(x, y)[3] > 0.0).collect();
    assert!(visible.iter().all(|&(x, y)| out.pixel(x, y)[0] > 0.99), "the colour goes with the opacity");
    let (columns, rows) = (visible.iter().map(|p| p.0), visible.iter().map(|p| p.1));
    let seen = [columns.clone().min(), rows.clone().min(), columns.max(), rows.max()].map(|v| v.expect("something is visible"));
    for (got, want) in seen.into_iter().zip([12, 72, 143, 196]) {
        assert!((got - want).abs() <= 2, "{seen:?}, not 12, 72, 143, 196");
    }
}
