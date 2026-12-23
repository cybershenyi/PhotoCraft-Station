use super::*;
use photocraft_doc::DocId;
use std::sync::mpsc::{Receiver, channel};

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

struct Row {
    id: DocId,
    revision: u64,
    original: String,
    stem: String,
    page: String,
    selected: bool,
}
pub(super) struct Batch {
    rows: Vec<Row>,
    rx: Receiver<(usize, String)>,
    pending: usize,
    message: String,
}
pub(super) fn show(app: &mut PhotocraftApp, ctx: &egui::Context) {
    if ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::new("station-ocr-batch"))).unwrap_or(false) {
        let (tx, rx) = channel();
        let mut rows = vec![];
        let mut documents = vec![];
        for (i, s) in app.session.documents().iter().enumerate() {
            documents.push(s.doc.clone());
            rows.push(Row {
                id: s.doc.id,
                revision: s.revision,
                original: s.doc.name.clone(),
                stem: String::new(),
                page: format!("{:02}", i + 1),
                selected: true,
            });
        }
        let cx = ctx.clone();
        std::thread::spawn(move || {
            for (n, doc) in documents.into_iter().enumerate() {
                let title = (|| {
                    let r = doc.bounds();
                    if u64::from(r.width()) * u64::from(r.height()) > 40_000_000 {
                        return Err("请手动命名大图".into());
                    }
                    let pic = pixels::snapshot(&doc, None, r)?;
                    ocr::suggest_preview(&pic)
                })()
                .unwrap_or_default();
                if tx.send((n, title)).is_err() {
                    break;
                }
                cx.request_repaint();
            }
        });
        app.delivery.naming = Some(Batch { pending: rows.len(), rows, rx, message: String::new() });
    }
    let Some(mut b) = app.delivery.naming.take() else { return };
    while let Ok((n, name)) = b.rx.try_recv() {
        b.pending -= 1;
        b.rows[n].stem = name;
    }
    let mut accept = false;
    let mut cancel = false;
    let modal = egui::Modal::new(egui::Id::new("station-ocr-list")).show(ctx, |ui| {
        ui.heading("批量 OCR 命名");
        ui.label("修改当前文档标题和建议导出名。原文件与 PDF 保持不变。");
        if b.pending > 0 {
            ui.spinner();
            ui.label(format!("剩余 {} 页", b.pending));
        }
        egui::ScrollArea::vertical().max_height(360.).show(ui, |ui| {
            for r in &mut b.rows {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut r.selected, "");
                    ui.add_sized([145., 22.], egui::Label::new(&r.original).truncate());
                    ui.add_enabled(b.pending == 0, egui::TextEdit::singleline(&mut r.stem).hint_text("未识别，请输入名称").desired_width(230.));
                    ui.label("页码");
                    ui.add(egui::TextEdit::singleline(&mut r.page).desired_width(49.));
                });
            }
        });
        if !b.message.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &b.message);
        }
        ui.horizontal(|ui| {
            cancel = ui.button("取消").clicked();
            accept = ui.add_enabled(b.pending == 0, egui::Button::new("应用名称")).clicked();
        });
    });
    if cancel || modal.should_close() {
        return;
    }
    if accept {
        let mut plan = vec![];
        let mut names = std::collections::HashSet::new();
        for r in &b.rows {
            let mut name = r.stem.trim().to_owned();
            if !r.page.trim().is_empty() {
                name.push_str(&format!("_{}", r.page.trim()));
            }
            if r.selected
                && (r.stem.trim().is_empty()
                    || name.contains(['/', ':', '\\'])
                    || name.chars().any(char::is_control)
                    || name.len() > 220
                    || matches!(name.as_str(), "." | ".."))
            {
                b.message = "请补全名称，检查特殊字符和长度".into();
                app.delivery.naming = Some(b);
                return;
            }
            let label = if r.selected { format!("{name}.psd") } else { r.original.clone() };
            if !names.insert(label.to_lowercase())
                || !app.session.documents().iter().any(|s| s.doc.id == r.id && s.revision == r.revision && s.doc.name == r.original)
            {
                b.message = "名称重复或文档已改变，请检查后重试".into();
                app.delivery.naming = Some(b);
                return;
            }
            if r.selected {
                plan.push((r.id, label));
            }
        }
        for (id, label) in plan {
            if let Some(st) = app.session.document_mut(id) {
                std::sync::Arc::make_mut(st.doc_mut()).name = label;
            }
        }
        return;
    }
    app.delivery.naming = Some(b);
}
