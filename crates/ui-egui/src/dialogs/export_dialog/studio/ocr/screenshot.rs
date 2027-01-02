// Keep this conservative phone portrait heuristic in sync with Patchy Station.
// Manual recognition is independent of these limits.
pub(super) fn should_preload(width: u32, height: u32) -> bool {
    let (w, h) = (u64::from(width), u64::from(height));
    (480..=1600).contains(&w) && h * 4 >= w * 7 && h * 2 <= w * 5 && w * h <= 5_000_000
}

#[cfg(test)]
mod tests {
    use super::should_preload;

    #[test]
    fn phone_portraits_only() {
        for (w, h) in [(750, 1334), (1170, 2532), (1080, 2400), (1440, 3200)] {
            assert!(should_preload(w, h));
            assert!(!should_preload(h, w));
        }
        for (w, h) in [(0, 0), (1200, 1600), (1000, 1500), (3024, 4032), (4000, 6000),
                       (2400, 5000), (1600, 3500), (1080, 8000), (u32::MAX, u32::MAX)] {
            assert!(!should_preload(w, h));
        }
    }
}
