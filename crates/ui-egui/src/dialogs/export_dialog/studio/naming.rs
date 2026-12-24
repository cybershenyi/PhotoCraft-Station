use super::*;

pub(super) fn rename_pair(image: &Path, archive: Option<&Path>, choice: u8, name: &str) -> Result<(PathBuf, Option<PathBuf>), String> {
    let mut picture = image.to_owned();
    let mut project = archive.map(Path::to_owned);
    if choice != 1 {
        picture = rename(image, name)?;
    }
    if choice != 0
        && let Some(src) = archive
    {
        match rename(src, name) {
            Ok(path) => project = Some(path),
            Err(e) => {
                if picture != image
                    && let Err(rollback) = std::fs::hard_link(&picture, image).and_then(|_| std::fs::remove_file(&picture))
                {
                    return Err(format!("归档改名失败 {e}。成片回退失败 {rollback}，请检查 {}", picture.display()));
                }
                return Err(format!("归档改名失败，成片已保留原名。{e}"));
            }
        }
    }
    Ok((picture, project))
}
