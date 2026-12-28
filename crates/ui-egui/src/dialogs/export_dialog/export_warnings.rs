// JPEG is lossy by design. Keep specific losses and all other codecs' warnings.
pub(crate) fn filter(path: &str, warnings: &mut Vec<String>) {
    if std::path::Path::new(path).extension().and_then(|s| s.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg")) {
        warnings.retain(|warning| warning != "lossy compression");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_implicit_jpeg_loss_is_silent() {
        for path in ["Page 8.jpg", "page.JPEG", "a.JPG"] {
            let mut warnings = vec!["lossy compression".into(), "profile dropped".into()];
            filter(path, &mut warnings);
            assert_eq!(warnings, ["profile dropped"]);
        }
        let mut warnings = vec!["lossy compression".into()];
        filter("Page 8.webp", &mut warnings);
        assert_eq!(warnings.len(), 1);
    }
}
