//! Candidate sets store names relative to the gallery, never absolute paths.
use super::*;
use photocraft_doc::{Layer, LayerContent};
use photocraft_engine::layer_place::{Place, insert_new};
use std::path::Path;
const KEY: [u8; 4] = *b"PcCa";
fn read(l: &Layer) -> Option<(Vec<String>, usize)> {
    let bytes = l.psd_blocks.iter().find(|(k, _)| *k == KEY)?.1.as_slice();
    if bytes.len() > 8192 {
        return None;
    }
    let (names, i): (Vec<String>, usize) = serde_json::from_slice(bytes).ok()?;
    (names.len() <= 16 && i < names.len()).then_some((names, i))
}
fn load(doc: &Document, names: &[String], i: usize) -> Result<Layer, String> {
    let name = &names[i];
    let (folder, name) = match name.strip_prefix("studio/") {
        Some(file) => ("StudioCandidates",file),
        None => ("Candidates",name.as_str()),
    };
    if Path::new(name).file_name().and_then(|v| v.to_str()) != Some(name) {
        return Err("无效的候选图名称".into());
    }
    let file = config().join(folder).join(name);
    if file.is_symlink() || !file.is_file() || file.metadata().map_err(|e| e.to_string())?.len() > 40 * 1024 * 1024 {
        return Err("请检查本机候选图库，文件已移动或超出大小限制".into());
    }
    let (w, h) = image::image_dimensions(&file).map_err(|e| e.to_string())?;
    if u64::from(w) * u64::from(h) > 40_000_000 {
        return Err("候选图尺寸过大".into());
    }
    let b = doc.bounds();
    let im = image::open(file).map_err(|e| e.to_string())?;
    let pic = if w > b.width() || h > b.height() { im.thumbnail(b.width(), b.height()).to_rgba8() } else { im.to_rgba8() };
    let (w, h) = (pic.width() as i32, pic.height() as i32);
    let (x, y) = ((b.width() as i32 - w) / 2, (b.height() as i32 - h) / 2);
    let mut l = pixels::raster(doc, photocraft_geom::Rect::new(x, y, x + w, y + h), &pic, name)?;
    l.psd_blocks.push((KEY, Arc::new(serde_json::to_vec(&(names, i)).map_err(|e| e.to_string())?)));
    Ok(l)
}
fn attach(app: &mut PhotocraftApp, names: Vec<String>, all: bool) -> Result<(), String> {
    let st = app.session.active().ok_or("请先打开文档")?;
    if names.is_empty() || names.len() > 16 {
        return Err("请选择 1 至 16 张候选图".into());
    }
    let count = if all { names.len() } else { 1 };
    if u64::from(st.doc.bounds().width()) * u64::from(st.doc.bounds().height()) * count as u64 > 160_000_000 {
        return Err("请分批置入以减少内存占用".into());
    }
    let layers = (0..count).map(|i| load(&st.doc, &names, i)).collect::<Result<Vec<_>, _>>()?;
    app.session
        .edit("置入候选图", move |doc, active| {
            for l in layers {
                *active = Some(insert_new(doc, *active, l, Place::AutoEditable));
            }
            Ok(())
        })
        .map_err(|e| e.to_string())
}
fn cycle(app: &mut PhotocraftApp, id: LayerId, names: Vec<String>, i: usize) -> Result<(), String> {
    let st = app.session.active().ok_or("请先打开文档")?;
    if st.doc.effective_locks(id).any() {
        return Err("请先解锁图层".into());
    }
    let mut pic = load(&st.doc, &names, i)?;
    app.session
        .edit("切换候选图", move |doc, _| {
            if let Some(l) = doc.layer_mut(id) {
                l.content = pic.content;
                l.psd_blocks.retain(|(k, _)| *k != KEY);
                l.psd_blocks.append(&mut pic.psd_blocks);
            }
            Ok(())
        })
        .map_err(|e| e.to_string())
}
impl Desk {
    pub(super) fn manage(&mut self, app: &mut PhotocraftApp, ui: &mut Ui) {
        let names = self.chosen.iter().filter_map(|p| p.file_name()?.to_str().map(|name| format!("studio/{name}"))).collect::<Vec<_>>();
        if !names.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{} · {}",crate::i18n::station("已选图片"),names.len()));
                for (key, all) in [(crate::i18n::station("批量置入"), true), (crate::i18n::station("作为同层候选"), false)] {
                    if ui.button(key).clicked() {
                        self.message = attach(app, names.clone(), all).err().unwrap_or_default();
                    }
                }
                if ui.button(crate::i18n::station("取消多选")).clicked() {
                    self.chosen.clear();
                }
            });
        } else {
            ui.weak(crate::i18n::station("⌘ / Ctrl + 点按缩略图可多选"));
        }
        if let Some((id, (names, i))) = app.session.active().and_then(|st| {
            let l = st.doc.layer(st.active_layer?)?;
            matches!(l.content, LayerContent::Raster(_)).then(|| read(l).map(|set| (l.id, set))).flatten()
        }) && names.len() > 1
        {
            ui.horizontal(|ui| {
                ui.label(format!("{} · {} / {}",crate::i18n::station("当前图层候选"), i+1,names.len()));
                for (key, n) in [(crate::i18n::station("上一张"), i + names.len() - 1), (crate::i18n::station("下一张"), i + 1)] {
                    if ui.button(key).clicked() {
                        self.message = cycle(app, id, names.clone(), n % names.len()).err().unwrap_or_default();
                    }
                }
            });
        }
    }
}
