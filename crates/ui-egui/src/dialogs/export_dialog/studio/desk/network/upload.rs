// Never replay a paid POST once it could have reached the service.
pub(crate) const SUBMITTING: u8 = 201;
pub(crate) const RECEIVING: u8 = 202;
pub(super) const MAX_BODY: usize = 48 * 1024 * 1024;

pub(super) fn part(bytes: &[u8], allow_jpeg: bool) -> Option<(&'static str, Vec<u8>)> {
    use image::{
        ImageEncoder,
        codecs::png::{CompressionType, FilterType, PngEncoder},
    };
    if bytes.len() < 1024 * 1024 {
        return None;
    }
    let src = image::load_from_memory(bytes).ok()?.into_rgba8();
    let mut out = Vec::new();
    let mime = if allow_jpeg && src.pixels().all(|p| p[3] == 255) {
        let rgb = image::DynamicImage::ImageRgba8(src).into_rgb8();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95).encode_image(&rgb).ok()?;
        "jpeg"
    } else {
        // Padded selections and masks must keep exact coverage and alignment.
        PngEncoder::new_with_quality(&mut out, CompressionType::Default, FilterType::Adaptive)
            .write_image(src.as_raw(), src.width(), src.height(), image::ExtendedColorType::Rgba8)
            .ok()?;
        "png"
    };
    (out.len() < bytes.len()).then_some((mime, out))
}

pub(super) fn phase_after_headers(status: u16) -> u8 {
    match status {
        400 | 401 | 403 | 404 | 413 | 415 | 422 | 429 => 0,
        _ => RECEIVING,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn large_upload_keeps_geometry_and_protects_alpha() {
        let mut seed = 7u32;
        let mut src = image::RgbaImage::from_fn(1536, 1024, |x, y| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let v = ((x + y) / 16) as u8;
            image::Rgba([v, v, (seed >> 24) as u8, 255])
        });
        let png = |pic: &image::RgbaImage| {
            let mut out = std::io::Cursor::new(Vec::new());
            pic.write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        let original = png(&src);
        let (mime, compressed) = part(&original, true).unwrap();
        assert_eq!(mime, "jpeg");
        assert_eq!(image::guess_format(&compressed).unwrap(), image::ImageFormat::Jpeg);
        assert_eq!(image::load_from_memory(&compressed).unwrap().to_rgb8().dimensions(), src.dimensions());
        let check_png = |pic: &image::RgbaImage, jpeg| {
            let data = png(pic);
            if let Some((mime, out)) = part(&data, jpeg) {
                assert_eq!(mime, "png");
                assert_eq!(image::load_from_memory(&out).unwrap().to_rgba8(), *pic);
            }
        };
        check_png(&src, false);
        src.get_pixel_mut(0, 0)[3] = 254;
        check_png(&src, true);
    }

    #[test]
    fn no_replay_after_acceptance_timeout_or_gateway_failure() {
        for status in [200, 202, 307, 408, 500, 502, 504] {
            assert_eq!(phase_after_headers(status), RECEIVING);
        }
        assert_eq!(phase_after_headers(413), 0);
    }
}
