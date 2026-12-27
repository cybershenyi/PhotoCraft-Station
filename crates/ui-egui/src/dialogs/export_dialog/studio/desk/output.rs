//! Operate on the full candidate, never on a downsampled preview texture.
use super::*;

fn details(path: &Path) -> Option<String> {
    let bytes = path.metadata().ok()?.len();
    let reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let kind = reader.format()?.extensions_str().first()?.to_uppercase();
    let (w, h) = reader.into_dimensions().ok()?;
    let size = file_size(bytes);
    Some(format!("{w} × {h} px  ·  {kind}  ·  {size}"))
}

pub(super) fn file_size(bytes: u64) -> String {
    if bytes >= 1_000_000 {
        format!("{:.2} MB", bytes as f64 / 1e6)
    } else if bytes >= 1000 {
        format!("{:.1} KB", bytes as f64 / 1e3)
    } else {
        format!("{bytes} B")
    }
}

fn beside(source: &Path, dir: &Path, name: &str) -> Result<PathBuf, String> {
    use std::io::Write;
    let image = image::open(source).map_err(|e| e.to_string())?;
    let mut file;
    let mut path;
    loop {
        path = unused_export_path(dir, name, "png", |_| false);
        match std::fs::File::create_new(&path) {
            Ok(f) => {
                file = std::io::BufWriter::new(f);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    let result = image.write_to(&mut file, image::ImageFormat::Png).map_err(|e| e.to_string()).and_then(|_| file.flush().map_err(|e| e.to_string()));
    drop(file);
    if let Err(e) = result {
        let _ = std::fs::remove_file(&path);
        return Err(e);
    }
    Ok(path)
}

pub(super) type FileInfo = (PathBuf, String, Option<receipt::Receipt>);
pub(super) fn refresh(source: &Path, cache: &mut Option<FileInfo>, notice: &mut String) {
    if cache.as_ref().is_none_or(|(p, ..)| p != source) {
        *cache = Some((source.to_owned(), details(source).unwrap_or_else(|| "图像信息不可用".into()), receipt::Receipt::load(source)));
        notice.clear();
    }
}

pub(super) fn actions(
    ui: &mut Ui,
    source: &Path,
    tasks: &[Task],
    cache: &mut Option<FileInfo>,
    notice: &mut String,
    compact_info: bool,
    extra: impl FnOnce(&mut Ui),
) {
    refresh(source, cache, notice);
    if let Some((_, info, receipt)) = cache {
        let zh = crate::i18n::current().code().starts_with("zh");
        let full = receipt.as_ref().map_or_else(|| info.clone(), |r| format!("{}\n{} {info}", r.describe(zh), if zh { "本地文件" } else { "Local file" }));
        if compact_info {
            if let Some(r) = receipt {
                let tokens = r.tokens.total.map_or_else(|| "—".into(), |n| n.to_string());
                let cost = r.cost.as_deref().unwrap_or("—");
                for line in [
                    format!("{}  ·  {:.1} s  ·  Token {tokens}  ·  {cost}", r.submitted, r.seconds),
                    format!(
                        "{}  →  {}×{} px  ·  {info}",
                        r.inputs.first().copied().flatten().map_or_else(|| "—".into(), |(w, h)| format!("{w}×{h} px")),
                        r.returned.0,
                        r.returned.1
                    ),
                ] {
                    ui.add(egui::Label::new(RichText::new(line).small().weak()).truncate()).on_hover_text(&full);
                }
            } else {
                ui.small(info.as_str());
            }
        } else {
            ui.small(full);
        }
    }
    let compact = ui.available_width() < 680.;
    egui::ScrollArea::horizontal().id_salt("result-actions").show(ui, |ui| {
        ui.horizontal(|ui| {
            if compact {
                ui.spacing_mut().button_padding.x = 3.;
                ui.spacing_mut().item_spacing.x = 3.;
            }
            save_buttons(ui, source, tasks, notice);
            extra(ui);
        });
    });
    if !notice.is_empty() {
        ui.add(egui::Label::new(notice.as_str()).truncate()).on_hover_text(notice.as_str());
    }
}

pub(super) fn save_buttons(ui: &mut Ui, source: &Path, tasks: &[Task], notice: &mut String) {
    let draft = tasks.iter().find(|t| t.images.iter().any(|p| p == source)).map(|t| &t.draft);
    let directory = draft.and_then(|d| d.directory.as_deref());
    let name = export_name(draft);
    let save = ui
        .add_enabled(directory.is_some(), Button::new(crate::i18n::station("存到原路径")))
        .on_disabled_hover_text("请添加来自文件的参考图，或使用「导出 PNG」")
        .on_hover_text(directory.unwrap_or(source).display().to_string());
    if save.clicked()
        && let Some(dir) = directory
    {
        *notice = beside(source, dir, &name).map_or_else(|e| format!("保存失败 · {e}"), |p| format!("已保存 · {}", p.display()));
    }
    if ui.button(crate::i18n::station("导出 PNG")).clicked() {
        save_png(source, &name, notice);
    }
}

pub(super) fn export_png(source: &Path, tasks: &[Task], notice: &mut String) {
    let draft = tasks.iter().find(|t| t.images.iter().any(|p| p == source)).map(|t| &t.draft);
    save_png(source, &export_name(draft), notice);
}

fn export_name(draft: Option<&super::Draft>) -> String {
    draft
        .map(|d| {
            format!("{}-{}", d.seat.model, d.prompt)
                .chars()
                .map(|c| if c.is_alphanumeric() || "-_.".contains(c) { c } else { '_' })
                .take(48)
                .collect::<String>()
        })
        .unwrap_or_else(|| "PCS".into())
}

fn save_png(source: &Path, name: &str, notice: &mut String) {
    if let Some(path) = rfd::FileDialog::new().add_filter("PNG", &["png"]).set_file_name(format!("{name}.png")).save_file()
    {
        *notice = image::open(source)
            .and_then(|img| img.save_with_format(&path, image::ImageFormat::Png))
            .map_or_else(|e| format!("保存失败 · {e}"), |_| format!("已保存 · {}", path.display()));
    }
}

#[test]
fn saves_full_size_without_overwrite() {
    let dir = std::env::temp_dir().join(format!("pcs-beside-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("sample.png");
    image::RgbaImage::new(820, 330).save(&src).unwrap();
    let a = beside(&src, &dir, "sample").unwrap();
    let b = beside(&src, &dir, "sample").unwrap();
    assert!(a != src && b != src && a != b && details(&b).unwrap().contains("820 × 330 px"));
    std::fs::remove_dir_all(dir).unwrap();
}
