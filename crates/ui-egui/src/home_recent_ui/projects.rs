use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Keep the newest position of each project, even if an export was opened
/// after its PSD. Only compare entries in history; never scan the disk.
pub(crate) fn recent_projects(files: &[String], limit: usize) -> Vec<String> {
    let mut originals = HashMap::new();
    for file in files {
        let path = Path::new(file);
        if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("psd")) {
            originals.entry(path.with_extension("")).or_insert(file);
        }
    }

    let mut shown = HashSet::new();
    files
        .iter()
        .filter_map(|file| {
            let path = Path::new(file);
            let ext = path.extension().unwrap_or_default();
            if ["png", "jpg", "jpeg", "psd"].iter().any(|e| ext.eq_ignore_ascii_case(e)) {
                if let Some(&psd) = originals.get(&path.with_extension("")) {
                    return shown.insert(psd).then(|| psd.clone());
                }
            }
            Some(file.clone())
        })
        .take(limit)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(paths: &[&str], limit: usize) -> Vec<String> {
        recent_projects(&paths.iter().map(|s| s.to_string()).collect::<Vec<_>>(), limit)
    }

    #[test]
    fn psd_takes_the_newest_slot_before_the_limit() {
        let paths = ["图.1.PNG", "other.pdf", "图.1.jpg", "图.1.JPEG", "图.1.PsD", "last.png"];
        assert_eq!(view(&paths, 2), ["图.1.PsD", "other.pdf"]);
        assert_eq!(view(&paths, 100), ["图.1.PsD", "other.pdf", "last.png"]);
        assert!(view(&paths, 0).is_empty());
    }

    #[test]
    fn only_same_folder_and_stem_are_grouped() {
        let paths = ["a/test.psd", "b/test.jpg", "a/test.PNG", "a/test-2.jpg", "a/test.pdf", "a/test.webp"];
        assert_eq!(view(&paths, 100), ["a/test.psd", "b/test.jpg", "a/test-2.jpg", "a/test.pdf", "a/test.webp"]);
    }

    #[test]
    fn raster_entries_reappear_when_psd_leaves_history() {
        let paths = ["one.jpg", "one.png", "two.jpeg"];
        assert_eq!(view(&paths, 100), paths);
    }
}
