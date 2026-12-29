//! File › Export As for an imported, multi-page PDF. Keep page extents,
//! including empty margins. A layer export remains an explicit single asset.
use super::*;

pub(super) struct PdfPages {
    pub(super) source: Arc<Document>,
    pub(super) boards: Vec<(usize, LayerId)>,
    pub(super) preview: Arc<Document>,
}

pub(super) fn visible_pages(doc: &Document) -> Result<Option<Vec<(usize, LayerId)>>, String> {
    let mut boards = doc.artboards();
    if boards.len() < 2 {
        return Ok(None);
    }
    boards.sort_by_key(|(_, _, board)| (board.rect.y0, board.rect.x0));
    let pages: Vec<_> =
        boards.into_iter().enumerate().filter(|(_, (id, _, _))| doc.layer(*id).is_some_and(|l| l.visible)).map(|(index, (id, _, _))| (index + 1, id)).collect();
    if pages.is_empty() {
        return Err("没有可见画板".into());
    }
    Ok(Some(pages))
}

pub(super) fn page_document(doc: &Document, id: LayerId) -> Result<Arc<Document>, String> {
    photocraft_engine::artboard_cmds::export_page(doc, id, true).map_err(|e| e.to_string())?.map(Arc::new).ok_or_else(|| "无法获取画板".into())
}

impl PdfPages {
    pub(super) fn write(&self, app: &mut PhotocraftApp, f: &Map<String, Value>, rows: &[ScaleRow], path: &std::path::Path) -> Result<Value, String> {
        let (dir, stem) = if rows.len() > 1 {
            (path, export_name(&stem_of(&self.source.name)))
        } else {
            (path.parent().ok_or("目录无效")?, path.file_stem().and_then(|s| s.to_str()).ok_or("文件名无效")?.to_owned())
        };
        let ext = s_fmt(f);
        batch_file_names(&stem, &ext, rows)?;
        let profile = effective_source_profile(app, &self.source);
        let mut files = Vec::new();
        for &(number, id) in &self.boards {
            let page = page_document(&self.source, id)?;
            for row in rows {
                let tail = format!(" - {number:02}{}", file_suffix(&row.suffix));
                let budget = MAX_GENERATED_EXPORT_NAME_BYTES.saturating_sub(tail.len() + ext.len() + 12);
                if budget == 0 {
                    return Err("文件名后缀过长".into());
                }
                let base = format!("{}{tail}", &stem[..stem.floor_char_boundary(budget)]);
                let target = unused_export_path(dir, &base, &ext, |_| false);
                let fields = scaled_fields(f, row.size.factor());
                let saved = encode_and_save(app, &page, &fields, target.to_str().ok_or("路径无效")?, &profile, Publish::NewOnly, true)
                    .map_err(|e| format!("第 {number} 页导出失败（已导出 {} 个文件）· {e}", files.len()))?;
                files.push(saved);
            }
        }
        app.ui.status = crate::i18n::fmt(tl!("Exported {n} files"), &[("n", &files.len().to_string())]);
        app.ui.status_error = false;
        Ok(json!({"files": files}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdf_pages_keep_page_extents_and_skip_hidden_numbers() {
        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
        app.run("file.new", json!({"width": 460, "height": 210, "background":"transparent", "name":"sample.PDF"})).unwrap();
        let mut ids = Vec::new();
        for (n, rect) in [[320, 0, 140, 160], [0, 0, 90, 200], [160, 0, 120, 180]].into_iter().enumerate() {
            let id = app.run("layer.new.artboard", json!({"rect":rect,"name":format!("Board {n}"),"background":"white"})).unwrap()["layer"].as_u64().unwrap();
            ids.push(LayerId(id));
        }
        let mut doc = app.session.active().unwrap().doc.as_ref().clone();
        let boards = visible_pages(&doc).unwrap().unwrap();
        assert_eq!(boards, [(1, ids[1]), (2, ids[2]), (3, ids[0])]);
        for ((_, id), (w, h)) in boards.into_iter().zip([(90, 200), (120, 180), (140, 160)]) {
            let page = page_document(&doc, id).unwrap();
            assert_eq!((page.size.width, page.size.height), (w, h));
            assert_eq!(page.artboards().len(), 1);
        }
        doc.layer_mut(ids[2]).unwrap().visible = false;
        assert_eq!(visible_pages(&doc).unwrap().unwrap(), [(1, ids[1]), (3, ids[0])]);
        let outputs = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let recorded = outputs.clone();
        app.services.export = Some(Box::new(move |page, path, _| {
            recorded.borrow_mut().push((std::path::Path::new(path).file_name().unwrap().to_string_lossy().into_owned(), page.size.width, page.size.height));
            Ok((vec![1], vec![]))
        }));
        app.services.write_new = Some(Box::new(|_, _| Ok(())));
        let batch = PdfPages { preview: page_document(&doc, ids[1]).unwrap(), boards: visible_pages(&doc).unwrap().unwrap(), source: Arc::new(doc.clone()) };
        let settings = json!({"format":"jpg","sizing":"scale","scale":50.0,"width":45,"height":100});
        let path = std::env::temp_dir().join(format!("pcs-export-test-{}", std::process::id())).join("test.jpg");
        batch.write(&mut app, settings.as_object().unwrap(), &[ScaleRow::default()], &path).unwrap();
        assert_eq!(*outputs.borrow(), vec![("test - 01.jpg".to_owned(), 45, 100), ("test - 03.jpg".to_owned(), 70, 80)]);
        for id in ids {
            doc.layer_mut(id).unwrap().visible = false;
        }
        assert!(visible_pages(&doc).is_err());
    }
}

#[cfg(test)]
#[test]
fn pdf_pages_dialog_previews_the_selected_page() {
    for (theme, name, height) in [(egui::Theme::Dark, "export-dark", 900.), (egui::Theme::Light, "export-light", 700.)] {
        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
        app.run("file.new", json!({"width": 400, "height": 200, "background":"transparent"})).unwrap();
        app.session.active_mut().unwrap().path = Some("preview.PDF".into());
        for x in [0, 160] {
            app.run("layer.new.artboard", json!({"rect":[x,0,100+x/2,180],"background":"white"})).unwrap();
        }
        let mut h = egui_kittest::Harness::builder().allow_missing_glyphs().with_size(egui::vec2(1200., height))
            .with_theme(theme).with_context(app.ctx().clone()).build_ui_state(|ui, app: &mut Box<PhotocraftApp>| crate::dialogs::run(app, ui), app);
        h.run_steps(2);
        open(h.state_mut()).unwrap();
        h.run_steps(5);
        let batch = h.state().export_open.as_ref().unwrap().pdf.as_ref().unwrap();
        assert_eq!(batch.boards.len(), 2);
        assert_eq!(batch.preview.size.width, 180);
        if let Ok(dir) = std::env::var("PCS_SCREENSHOTS") {
            h.render().unwrap().save(format!("{dir}/{name}.png")).unwrap();
        }
    }
}
