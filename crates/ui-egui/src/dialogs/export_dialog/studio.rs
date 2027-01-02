//! Native desktop hand-off. Export uses the application's exclusive writer.
//! A delivery never replaces a file and never closes on a warning.
use super::*;
mod batch;
pub(crate) mod workshop;
mod naming;
pub(crate) mod chrome;
mod cutout;
mod redaction;
mod desk;

pub(crate) fn has_pending_layer(app: &PhotocraftApp) -> bool {
    app.session.active().is_some_and(|st| app.delivery.desk.has_pending_layer(st.doc.id.0))
}

pub(crate) fn page_statuses(app: &PhotocraftApp, document: u64) -> Vec<(LayerId, String)> {
    app.delivery.desk.page_statuses(document)
}

pub(crate) fn pending_layers(app: &PhotocraftApp, document: u64) -> Vec<String> {
    app.delivery.desk.pending_layers(document)
}
pub(crate) use desk::external_selection;
mod library;
mod labels;
pub(crate) mod last_saved;
pub(crate) mod live;
mod migrate;
mod music;
pub(crate) mod ocr;
mod pixels;
pub(crate) mod layer_svg;
pub(crate) mod proof;
mod roles;
mod surfaces;
pub(crate) mod workspace;
use std::{collections::HashMap, io::Read, path::Path};
#[derive(Default)]
pub(crate) struct Delivery {
    f10: ArchiveKeys,
    workshop:workshop::Workshop,
    pub(crate) measuring:Option<String>, pub(crate) limits:std::collections::HashMap<String,f32>,
    workspace: workspace::Workspace,
    pub(crate) last_saved: last_saved::LastSaved,
    words_open: bool,
    quick_active: bool,
    quick_edit: Option<ocr::Ocr>,
    quick_preload: Option<ocr::Ocr>,
    quick_origins: HashMap<(u64, LayerId), photocraft_geom::Rect>,
    words_size: Option<egui::Vec2>,
    words_position: ToolPosition,
    last_tool: Option<&'static str>,
    creator_open: bool,
    accounts_open: bool,
    pub(crate) labels: labels::Labels,
    dealer_open: bool,
    dealer_size: Option<egui::Vec2>,
    dealer_position: ToolPosition,
    creator_position: ToolPosition,
    local_open: bool,
    dealer_selection: DealerSelection,
    mix: bool,
    proof: proof::Proof,
    player: music::Player,
    live: live::Editor,
    manage: bool,
    refit_strip: bool,
    migration: migrate::Migration,
    clock: chrome::Clock,
    home: chrome::Home,
    metrics: chrome::Metrics,
    tab_edit: Option<TabEdit>,
    library: library::Library,
    batch: batch::Batch,
    surfaces: surfaces::Editor,
    cutout: Option<cutout::Cutout>,
    visible: bool,
    screen: usize,
    desk: desk::Desk,
    ocr: ocr::Ocr,
    expiry: Option<std::time::Instant>,
    amount: f64,
    minutes: u32,
    bills: Vec<(String, String, f64, u32)>,
    task: String,
    day: String,
    editing: Option<usize>,
    text_count: Option<usize>,
    archives: Vec<PathBuf>,
    folders: Vec<PathBuf>,

    sources: HashMap<u64, &'static str>,
    paired:Option<PathBuf>,
    rename_choice:u8,
    last_layer:HashMap<u64,photocraft_doc::LayerId>,
    receipt: Option<PathBuf>,
    receipt_until: Option<std::time::Instant>,
    archive: Option<PathBuf>,
    quality: u8,
    jpeg: u8,
    renaming: bool,
    stem: String,
    message: String,
    dirs: [String; 2],
    initialized: bool,
}
impl Delivery {
    fn show_receipt(&mut self, path: PathBuf) {
        self.receipt = Some(path);
        self.receipt_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(9));
        self.renaming = false;
    }
}
fn format_of(path: &str) -> Option<&'static str> {
    let mut buf = [0; 8];
    if std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut buf)).is_ok() {
        if buf.starts_with(&[255, 216, 255]) {
            return Some("jpg");
        }
        if buf == [137, 80, 78, 71, 13, 10, 26, 10] {
            return Some("png");
        }
    }
    match Path::new(path).extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => Some("jpg"),
        "png" => Some("png"),
        _ => None,
    }
}
pub(crate) fn config() -> PathBuf {
    std::env::var_os("PHOTOCRAFT_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| if cfg!(windows) {PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("PhotoCraft Station")} else {PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/Application Support/PhotoCraft Studio")})
}
fn today() -> Result<String, String> {
    Ok(chrono::Local::now().format("%Y-%m-%d").to_string())
}
fn archive_day(root:&str, date:&str)->PathBuf {
    let base=if root.trim().is_empty(){
        PathBuf::from(std::env::var_os(if cfg!(windows) {"USERPROFILE"} else {"HOME"}).unwrap_or_default())
            .join("Desktop").join(&date[..7])
    }else{PathBuf::from(root)};
    base.join(date.replace('-',"."))
}
fn initialize(app: &mut PhotocraftApp) {
    // Adopt content bounds once. Later explicit changes in the thumbnail menu win.
    if !app.delivery.initialized && cfg!(any(target_os = "macos", windows)) {
        let marker = config().join("layer-thumbnail-bounds-v1");
        if !marker.exists() && (app.session.prefs().interface.clip_thumbnails_to_layer_bounds
            || app.run("prefs.set", json!({"path":"interface.clipThumbnailsToLayerBounds","value":true})).is_ok()) {
            let _ = std::fs::create_dir_all(config()).and_then(|_| std::fs::write(marker, b"1"));
        }
    }
    let d = &mut app.delivery;
    if !d.initialized {
        d.initialized = true;
        d.workspace.load();
        d.labels.load();
        d.folders = std::fs::read(config().join("pinned-folders.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        d.jpeg = std::fs::read_to_string(config().join("jpeg-quality")).ok().and_then(|s| s.parse::<u8>().ok()).unwrap_or(92).clamp(1, 100);
        d.bills = std::fs::read(config().join("ledger.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let root = PathBuf::from(std::env::var_os(if cfg!(windows) {"USERPROFILE"} else {"HOME"}).unwrap_or_default()).join("Pictures");
        let old = root.join("PhotoCraft Studio");
        let root = if old.is_dir() { old } else { root.join("PhotoCraft Station") };
        d.dirs = std::fs::read(config().join("folders.json"))
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_else(|| [root.join("Exports").to_string_lossy().into_owned(),String::new()]);
    }
    if let Some(st) = app.session.active()
        && let Some(path) = &st.path
    {
        d.sources.entry(st.doc.id.0).or_insert_with(|| format_of(path).unwrap_or("png"));
    }
}
fn output_root(app: &mut PhotocraftApp) -> Result<PathBuf, String> {
    initialize(app);
    let root = PathBuf::from(&app.delivery.dirs[0]);
    if !root.is_absolute() {
        return Err("请选择绝对路径".into());
    }
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    Ok(root)
}

pub(super) fn export_receipt(app: &mut PhotocraftApp, saved: &str, count: usize, fields: &serde_json::Map<String, Value>) {
    let format = super::s_fmt(fields).to_uppercase();
    let quality = match format.as_str() {
        "JPG" => super::n(fields, "quality", 85.).clamp(1., 100.) as u8,
        "WEBP" if !super::lossless(fields) => super::n(fields, "quality", 85.).clamp(1., 100.) as u8,
        _ => 0,
    };
    let mut detail = match format.as_str() {
        "JPG" => format!("JPEG · 画质 {quality}%"),
        "WEBP" if quality > 0 => format!("WebP · 画质 {quality}%"),
        "WEBP" => "WebP 无损".to_owned(),
        "PNG" => "PNG 无损".to_owned(),
        _ => format,
    };
    if count > 1 { detail.push_str(&format!(" · 已导出 {count} 个文件")); }
    app.delivery.proof.detail = detail;
    reveal_png(app, PathBuf::from(saved));
    app.delivery.quality = quality;
}

fn reveal_png(app: &mut PhotocraftApp, path: PathBuf) {
    reveal_delivery(app, path, false);
}

fn reveal_delivery(app: &mut PhotocraftApp, path: PathBuf, archive: bool) {
    #[cfg(target_os = "macos")]
    let motion = proof::motion(app, archive);
    #[cfg(not(target_os = "macos"))]
    let _ = archive;
    let d = &mut app.delivery;
    d.paired=None;
    d.quality = 0;
    d.renaming = false;
    d.message.clear();
    #[cfg(target_os = "macos")]
    { d.proof.motion = Some(motion); }
    if !cfg!(test) && d.proof.floating(&path).is_ok() {
        d.receipt = Some(path);
        d.receipt_until = None;
    } else {
        d.show_receipt(path);
    }
}

pub(crate) fn quick_layers(app: &mut PhotocraftApp) -> Result<Value, String> {
    let root = output_root(app)?;
    let st = app.session.active().ok_or("请先打开文档")?;
    let docs = exportable_layers(&st.doc, st.selected_layers())?;
    let names = layer_file_names(&docs, "png");
    let reserved: std::collections::HashSet<_> = names.iter().flat_map(|n| export_name_keys(n)).collect();
    let paths = names.iter().map(|n| {
        unused_export_path(&root, n.strip_suffix(".png").unwrap_or(n), "png", |c| export_name_keys(c).iter().any(|k| reserved.contains(k)))
            .to_string_lossy()
            .into_owned()
    });
    let result = write_quick_pngs(app, &docs, paths, true)?;
    if let Some(path) = result["files"].as_array().and_then(|v| v.last()).and_then(|f| f["path"].as_str()) {
        reveal_png(app, path.into());
    }
    Ok(result)
}

fn quick_pages(doc: Arc<Document>) -> Result<Vec<(String, Arc<Document>)>, String> {
    let name = export_name(stem_of(&doc.name).as_ref());
    let Some(boards) = visible_pages(&doc)? else { return Ok(vec![(name, doc)]) };
    boards.into_iter().map(|(number, id)| Ok((format!("{name} - {number:02}"), page_document(&doc, id)?))).collect()
}

pub(crate) fn quick_document(app: &mut PhotocraftApp) -> Result<Value, String> {
    let root = output_root(app)?;
    let st = app.session.active().ok_or("请先打开文档")?;
    let pages = quick_pages(st.doc.clone())?;
    let paths = pages.iter().map(|(name, _)| unused_export_path(&root, name, "png", |_| false).to_string_lossy().into_owned());
    let docs: Vec<_> = pages.iter().map(|(_, doc)| doc.as_ref().clone()).collect();
    let result = write_quick_pngs(app, &docs, paths, true)?;
    if let Some(path) = result["files"].as_array().and_then(|v| v.last()).and_then(|f| f["path"].as_str()) {
        reveal_png(app, path.into());
    }
    Ok(result)
}

fn deliver(app: &mut PhotocraftApp, close: bool) -> Result<(), String> {
    initialize(app);
    let st = app.session.active().ok_or("请先打开文档")?;
    let id = st.doc.id;
    let rev = st.revision;
    let name = export_name(stem_of(&st.doc.name).as_ref());
    let ext = *app.delivery.sources.get(&id.0).unwrap_or(&"png");
    let root = PathBuf::from(&app.delivery.dirs[0]);
    if !root.is_absolute() {
        return Err("请选择绝对路径".into());
    }
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let pages = quick_pages(st.doc.clone())?;
    let mut saved = None;
    if close {
        let day = archive_day(&app.delivery.dirs[1],&today()?);
        if !day.is_absolute() {
            return Err("请设置归档目录".into());
        }
        std::fs::create_dir_all(&day).map_err(|e| e.to_string())?;
        let archive = unused_export_path(&day, &name, if st.doc.size.width.max(st.doc.size.height) > 30000 { "psb" } else { "psd" }, |_| false);
        let path = archive.to_str().ok_or("目录编码无效")?;
        if !photocraft_engine::file_cmds::holds_at(&st.doc, path) {
            return Err("当前项目不能无损归档，请先手动另存工程".into());
        }
        crate::app::ensure_memory_to_save(&st.doc,path,&Default::default())?;
        let (bytes, warnings) = app.services.export.as_ref().ok_or("缺少导出器")?(&st.doc, path, &app.save_settings())?;
        // Preserve unsupported smart filters in the native project instead of closing on a lossy PSD.
        let (archive,bytes)=if warnings.iter().any(|w|w.contains("filter.liquify")) {
            drop(bytes);
            let native=unused_export_path(&day,&name,"pcraft", |_|false);
            let dest=native.to_str().ok_or("归档路径无效")?;
            if !photocraft_engine::file_cmds::holds_at(&st.doc,dest){return Err("液化无法完整归档，原文档已保留".into());}
            crate::app::ensure_memory_to_save(&st.doc,dest,&Default::default())?;
            let (data,issues)=app.services.export.as_ref().ok_or("缺少导出器")?(&st.doc,dest,&app.save_settings())?;
            if !issues.is_empty() || data.is_empty(){return Err("无法完整保存液化工程，已保留原文档".into());}
            (native,data)
        }else if warnings.is_empty(){(archive,bytes)}else{
            return Err(format!("部分内容无法写入 PSD，保留原文档 · {}",warnings.join(" / ")));
        };
        app.services.write_new.as_mut().ok_or("缺少文件写入服务")?(archive.to_str().ok_or("归档路径无效")?, &bytes)?;
        app.delivery.clock.archive(id.0, &archive);
        app.delivery.archive = Some(archive.clone());
        saved = Some(archive);
    }
    let fields = json!({"format":ext,"quality":app.delivery.jpeg,"metadata":"none","embedProfile":true,"profile":"srgb","scale":100.0});
    let fields = fields.as_object().ok_or("导出参数无效")?;
    let count = pages.len();
    let mut last = None;
    for (stem, page) in pages {
        let path = unused_export_path(&root, &stem, ext, |_| false);
        let source = app.delivery.proof.apply(page)?;
        let profile = effective_source_profile(app, &source);
        let result = encode_and_save(app, &source, fields, path.to_str().ok_or("无效路径")?, &profile, Publish::NewOnly, true)?;
        if result["warnings"].as_array().is_some_and(|v| !v.is_empty()) {
            return Err(format!("导出警告 · {}", result["warnings"]));
        }
        last = Some(path);
    }
    let image = last.ok_or("没有可导出的页面")?;
    if count > 1 { app.ui.status = format!("已导出 {count} 个画板"); }
    app.delivery.proof.detail=format!("{} · sRGB · 无个人元数据{}",if ext=="jpg"{format!("JPEG · 画质 {}%",app.delivery.jpeg)}else{"PNG 无损".to_owned()},if saved.as_ref().is_some_and(|p|p.extension().is_some_and(|e|e=="pcraft")){" · 液化已存入 .pcraft"}else{""});
    let paired = app.recent_cap() > 0 && saved.as_ref().and_then(|p| p.to_str()).is_some_and(last_saved::project);
    reveal_delivery(app, image, paired);
    app.delivery.quality = if ext == "jpg" { app.delivery.jpeg } else { 0 };
    app.delivery.renaming = false;
    if let Some(path) = saved {
        if !app.session.active().is_some_and(|s| s.doc.id == id && s.revision == rev) {
            return Err("文档已变化，保留工程".into());
        }
        app.delivery.paired=Some(path.clone());
        // reveal_png already presented the single native receipt.
        app.saved_with_receipt(id, rev, &path.to_string_lossy());
        if app.session.active().is_some_and(|s| s.doc.id == id && !s.is_dirty()) {
            app.run("file.close", json!({"save":"ask"}))?;
        }
    }
    Ok(())
}
// Native events can accumulate during a synchronous PSD write. Only start
// the next archive after the editor has reconciled the newly active tab.
#[derive(Default)]
struct ArchiveKeys {
    released: bool,
    pending: usize,
    expected: Option<photocraft_doc::DocId>,
}

impl ArchiveKeys {
    fn collect(&mut self, raw: &mut egui::RawInput, limit: usize) {
        raw.events.retain(|event| {
            let egui::Event::Key { key: egui::Key::F10, pressed, repeat, modifiers, .. } = event else { return true };
            if !pressed {
                self.released = true;
                return !modifiers.is_none();
            }
            let fresh = std::mem::take(&mut self.released) || !repeat;
            if !modifiers.is_none() { return true; }
            if fresh { self.pending = (self.pending + 1).min(limit); }
            false
        });
    }
}

pub(crate) use surfaces::quality_shortcut;

pub(crate) fn keys(app: &mut PhotocraftApp, ctx: &egui::Context, raw: &mut egui::RawInput) {
    // Bare F2 is reserved for Actions, even when unassigned or held down.
    if !crate::prefs_ui::shortcuts_open(app) {
        raw.events.retain(|event| {
            let egui::Event::Key { key: egui::Key::F2, pressed, modifiers, repeat, .. } = event else { return true };
            if !modifiers.is_none() { return true; }
            if *pressed && !repeat && raw.focused && !ctx.text_edit_focused() && app.ui.text_edit.is_none() && !app.dialog_open() {
                use photocraft_engine::actions_cmds::ActionsExt;
                let prefs = app.session.prefs();
                let bound = app.session.actions().list.actions().iter()
                    .enumerate().filter_map(|(i,_)| crate::actions::shortcut_id(app.session.actions().list.actions(),i))
                    .find(|id| prefs.shortcuts.get(id).is_some_and(|k| k.eq_ignore_ascii_case("F2"))
                        || prefs.alternate_shortcuts.get(id).is_some_and(|keys| keys.iter().any(|k| k.eq_ignore_ascii_case("F2"))));
                if let Some(id) = bound { crate::shortcut_dispatch::dispatch(app, ctx, &id); }
            }
            false
        });
    }
    if crate::prefs_ui::shortcuts_open(app) || app.delivery.desk.close_preview(raw)
        || ctx.text_edit_focused() || app.ui.text_edit.is_some() || app.dialog_open() || !raw.focused
    {
        app.delivery.f10 = ArchiveKeys::default();
        return;
    }
    let active = app.session.active().map(|st| st.doc.id);
    if app.delivery.f10.expected.take().is_some_and(|id| Some(id) != active) {
        app.delivery.f10.pending = 0;
    }
    app.delivery.f10.collect(raw, app.session.documents().len());
    if app.delivery.f10.pending > 0 {
        app.delivery.f10.pending -= 1;
        app.delivery.message = deliver(app, true).err().unwrap_or_default();
        let next = app.session.active().map(|st| st.doc.id);
        if !app.delivery.message.is_empty() || next.is_none() || next == active || app.dialog_open() {
            app.delivery.f10.pending = 0;
        } else if app.delivery.f10.pending > 0 {
            app.delivery.f10.expected = next;
            ctx.request_repaint();
        }
    }
    raw.events.retain(|event| {
        if app.delivery.local_open && app.delivery.surfaces.quality_key(event) {
            app.opacity_keys = Default::default();
            ctx.request_repaint();
            return false;
        }
        if let egui::Event::Key { key: egui::Key::F11, pressed: true, modifiers, repeat, .. } = event
            && *modifiers == egui::Modifiers::SHIFT
        {
            if !repeat {
                workspace::toggle(app, "studioLocal");
            }
            return false;
        }
        if let egui::Event::Key { key, pressed: true, modifiers, repeat, .. } = event
            && modifiers.is_none()
            && matches!(key, egui::Key::F8 | egui::Key::F12)
        {
            if !repeat {
                if *key == egui::Key::F8 {
                    app.delivery.visible = !app.delivery.visible || app.delivery.screen != 1;
                    app.delivery.screen = 1
                } else {
                    app.delivery.message = deliver(app, false).err().unwrap_or_default()
                }
            }
            return false;
        }
        true
    });
}
fn open(path: &Path) {
    let _ = std::process::Command::new(if cfg!(windows) {"explorer.exe"} else {"/usr/bin/open"}).arg(path).spawn();
}
fn checked_stem(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() || name.contains(['/', ':', '\\']) || name.chars().any(char::is_control) || matches!(name, "." | "..") {
        return Err("请输入合法文件名".into());
    }
    Ok(name)
}

fn rename(src: &Path, name: &str) -> Result<PathBuf, String> {
    let name = checked_stem(name)?;
    let mut file_name = std::ffi::OsString::from(name);
    if let Some(ext) = src.extension() {
        file_name.push(".");
        file_name.push(ext);
    }
    let dest = src.with_file_name(file_name);
    if src == dest {
        return Ok(dest);
    }
    std::fs::hard_link(src, &dest).map_err(|e| e.to_string())?;
    if let Err(e)=std::fs::remove_file(src){let _=std::fs::remove_file(&dest);return Err(e.to_string());}
    Ok(dest)
}
pub(crate) fn account_summary(app: &mut PhotocraftApp) -> Value {
    app.delivery.desk.account_summary()
}

pub(crate) fn special_open(app: &PhotocraftApp, id: &str) -> Option<bool> {
    match id {
        "studioProof" => Some(app.delivery.proof.open),
        "studioStrip" => Some(app.delivery.workspace.rail),
        "studioWords" => Some(app.delivery.words_open),
        "studioCreate" => Some(app.delivery.creator_open),
        "studioAccounts" => Some(app.delivery.creator_open && app.delivery.accounts_open),
        "studioDeal" => Some(app.delivery.dealer_open),
        "studioLocal" => Some(app.delivery.local_open),
        _ => None,
    }
}
pub(crate) fn set_special(app: &mut PhotocraftApp, id: &str, open: bool) {
    initialize(app);
    if open {
        match id {
            "studioWords" => app.delivery.last_tool = Some("studioWords"),
            "studioDeal" => app.delivery.last_tool = Some("studioDeal"),
            "studioCreate" | "studioAccounts" => app.delivery.last_tool = Some("studioCreate"),
            _ => {}
        }
    }
    if id=="studioProof" { app.delivery.proof.open=open; } else if id=="studioWords" {
        if open && !app.delivery.words_open && std::fs::read(config().join("words-tab")).ok().as_deref()==Some(b"quick") {
            app.delivery.quick_active=true;
        }
        app.delivery.words_position.closing |= !open && app.delivery.words_open;
        app.delivery.words_open = open;
        if !open {
            app.delivery.words_size = None;
            app.delivery.quick_active = false;
            app.delivery.quick_edit = None;
        }

    } else if id=="studioStrip" {
        if app.delivery.workspace.rail != open {
            app.delivery.workspace.rail = open;
            app.delivery.workspace.persist();
        }
    } else if id=="studioCreate" || id=="studioAccounts" {
        app.delivery.creator_position.closing = !open && app.delivery.creator_open;
        app.delivery.creator_open=open;
        app.delivery.accounts_open=open && id=="studioAccounts";
    } else if id == "studioLocal" {
        app.delivery.local_open = open;
        app.delivery.surfaces.reset_quality();
    } else if id=="studioDeal" {
        app.delivery.dealer_position.closing = !open && app.delivery.dealer_open;
        app.delivery.dealer_open = open;
    }
    app.ctx().request_repaint();
}
// Track each native tool independently. Only Words persists its position across launches.
#[derive(Default)]
struct ToolPosition {
    // A toolbar toggle runs in the root viewport. Give the child one last
    // frame to read its native position, just like a title-bar close.
    closing: bool,
    initial: Option<egui::Pos2>,
    moved: Option<egui::Pos2>,
}

impl ToolPosition {
    fn observe(&mut self, ui: &egui::Ui) {
        // Native title-bar drags can complete without a content input event.
        if ui.input(|i| i.focused) {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        }
        let Some(pos) = ui.input(|i| {
            let v = i.viewport();
            if v.minimized == Some(true) || v.maximized == Some(true) || v.fullscreen == Some(true) {
                return None;
            }
            v.outer_rect.filter(|r| r.is_finite() && r.is_positive()).map(|r| r.min)
        }) else { return };
        if self.initial.is_none() {
            self.initial = Some(pos);
            if let Some(saved) = self.moved {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::OuterPosition(saved));
                ui.ctx().request_repaint();
            }
        } else if self.initial != Some(pos) || self.moved.is_some() {
            self.moved = Some(pos);
        }
    }
}

fn at_tool(ctx:&egui::Context, tool:&str, builder:egui::ViewportBuilder,size:egui::Vec2)->egui::ViewportBuilder {
    let key=egui::Id::unique(("pcs-tool-opening",tool));
    let frame=ctx.cumulative_frame_nr();
    let last=ctx.data_mut(|d|{let last=d.get_temp::<u64>(key);d.insert_temp(key,frame);last});
    if last.is_some_and(|n| n + 1 >= frame) {
        return builder;
    }
    if let Some(button)=crate::export_dialog::studio::workspace::button_rect(ctx,tool)
        && let Some(inner)=ctx.input(|i|i.viewport().inner_rect) {
        let rect=crate::panel_docking::near_button(button,ctx.content_rect(),size+egui::vec2(0.,30.));
        return builder.with_position(inner.min+rect.min.to_vec2());
    }
    builder
}

fn close_requested(ui: &mut egui::Ui) -> bool {
    ui.input(|i| i.viewport().close_requested())
        || (!ui.ctx().any_popup_open() && crate::window_keys::take_escape(ui.ctx()))
}

pub(crate) fn top_tool(app: &PhotocraftApp) -> Option<&'static str> {
    app.delivery.last_tool.into_iter().chain(["studioWords","studioDeal","studioCreate"])
        .find(|id| special_open(app,id) == Some(true))
}

// Keep tool panels above the editor without raising PCS over other applications.
fn tool_level(ctx: &egui::Context) -> egui::WindowLevel {
    if !cfg!(target_os="macos") && ctx.input(|i| i.raw.viewports.values().any(|v| v.focused == Some(true))) {
        egui::WindowLevel::AlwaysOnTop
    } else {
        egui::WindowLevel::Normal
    }
}

fn words_window(app: &mut PhotocraftApp, ctx: &egui::Context) {
    let title = crate::i18n::station("大爆炸");
    let limit = (ctx.content_rect().size()-egui::vec2(16.,52.)).max(egui::vec2(280.,200.));
    let size = app.delivery.words_size.unwrap_or(egui::vec2(356.,(limit.y * 0.86).clamp(360.,590.))).min(limit);
    let builder = egui::ViewportBuilder::default().with_title(title).with_window_level(tool_level(ctx)).with_inner_size(size)
        .with_min_inner_size(egui::vec2(308.,380.)).with_resizable(true);
    let position = &mut app.delivery.words_position;
    if position.initial.is_none() && position.moved.is_none() {
        position.moved = std::fs::read(config().join("words-window-position")).ok()
            .and_then(|bytes| serde_json::from_slice::<[f32; 2]>(&bytes).ok())
            .filter(|v| v.iter().all(|n| n.abs() < 100_000.))
            .map(|[x,y]| egui::pos2(x,y));
    }
    let builder = match (position.initial, position.moved) {
        (None,Some(pos)) => builder.with_position(pos),
        (_,None) => at_tool(ctx,"studioWords",builder,size),
        _ => builder,
    };
    let mut embedded = false;
    let mut open = true;
    let shown = ctx.try_show_viewport_immediate(egui::ViewportId::from_hash_of("station-words"),builder,|ui,class|{
        if class == egui::ViewportClass::EmbeddedWindow { embedded = true; return; }
        let position = &mut app.delivery.words_position;
        let previous = position.moved;
        position.observe(ui);
        if let Some(pos) = position.moved && previous != Some(pos) {
            let dir = config();
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("words-window-position"), json!([pos.x,pos.y]).to_string());
        }
        if !app.delivery.words_open || close_requested(ui) { open = false; return; }
        egui::CentralPanel::default().show(ui, |ui| {
            let actual = ui.ctx().content_rect().size();
            let result = egui::ScrollArea::vertical()
                .scroll_source(egui::scroll_area::ScrollSource::SCROLL_BAR)
                .max_height((ui.available_height() - ocr::mode::FOOTER).max(1.))
                .auto_shrink([false, false])
                .show(ui, |ui| panel(app,ui,"studioWords"));
            if ocr::mode::footer(ui) { open = false; return; }
            if !app.delivery.words_open || app.delivery.quick_active { return; }
            let overflow = (result.content_size.y - result.inner_rect.height()).ceil();
            // Measure wrapped rows again after each width change. Never resize during a drag.
            if overflow > 1. && !ui.input(|i| i.pointer.any_down()) {
                let mut next = actual;
                next.y = (actual.y + overflow + 8.).min(limit.y);
                if actual.y + overflow > limit.y {
                    next.x = (actual.x * 1.35).ceil().min(limit.x);
                }
                if next.x > actual.x + 1. || next.y > actual.y + 1. {
                    app.delivery.words_size = Some(next);
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(next));
                    if app.delivery.words_position.moved.is_none()
                        && let Some(parent) = ctx.input(|i| i.viewport().inner_rect)
                        && let Some(button) = workspace::button_rect(ctx,"studioWords") {
                        let fit = crate::panel_docking::near_button(button,ctx.content_rect(),next+egui::vec2(0.,30.));
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::OuterPosition(parent.min + fit.min.to_vec2()));
                    }
                    ctx.request_repaint();
                }
            }
        });
    });
    if embedded || shown.is_none() {
        let mut window = egui::Window::new(title).open(&mut open).default_size(size);
        if let Some(button) = workspace::button_rect(ctx,"studioWords") {
            window = window.default_pos(crate::panel_docking::near_button(button,ctx.content_rect(),size).min);
        }
        window.show(ctx, |ui| {
            utility_escape(ui);
            panel(app,ui,"studioWords");
            if ocr::mode::footer(ui) { ui.close_kind(egui::UiKind::Window); }
        });
    }
    if !open || !app.delivery.words_open {
        set_special(app,"studioWords",false);
        app.delivery.words_position.closing = false;
        app.delivery.words_position.initial = None;
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
}

// Studio utility windows are egui areas, outside the dock window machinery.
fn utility_escape(ui: &egui::Ui) {
    let ctx = ui.ctx();
    if ui.is_enabled() && ctx.top_layer_id() == Some(ui.layer_id())
        && !ctx.any_popup_open() && crate::window_keys::take_escape(ctx)
    {
        // The closest closable parent may only be the collapsible body.
        ui.close_kind(egui::UiKind::Window);
    }
}

pub(crate) fn show(app: &mut PhotocraftApp, ctx: &egui::Context) {
    let key=egui::Id::unique("load-font-history");
    if !ctx.data(|d|d.get_temp::<bool>(key).unwrap_or(false)){
        ctx.data_mut(|d|d.insert_temp(key,true));
        if app.ui.recent_fonts.is_empty(){
            app.ui.recent_fonts=std::fs::read(config().join("recent-families.json")).ok().and_then(|b|serde_json::from_slice(&b).ok()).unwrap_or_default();
        }
    }
    initialize(app);
    chrome::show_history(&mut app.delivery.home, ctx);
    labels::show(app,ctx);
    let remember = app.recent_cap() > 0;
    app.delivery.last_saved.tick(ctx, remember);
    workshop::show(app,ctx);
    tab_edit(app, ctx);
    if let Some(st)=app.session.active(){
        let id=st.doc.id.0;
        if let Some(current)=st.active_layer.filter(|&i|st.doc.layer(i).is_some()){
            app.delivery.last_layer.insert(id,current);
        }else if let Some(next)=st.selected_layers().last().copied()
            .or_else(||app.delivery.last_layer.get(&id).copied().filter(|&i|st.doc.layer(i).is_some()))
            .or_else(||st.doc.top_layer()){
            let _=app.session.select_layer(next);
        }
    }
    app.delivery.workspace.pins(ctx);
    workspace::float_pins(app,ctx);
    redaction::show(app, ctx);
    app.delivery.player.tick(ctx);
    #[cfg(not(test))]
    if !ctx.data(|d|d.get_temp::<bool>(egui::Id::new("station-atn-once")).unwrap_or(false)){
        ctx.data_mut(|d|d.insert_temp(egui::Id::new("station-atn-once"),true));
        let pending=config().join("PendingActions.atn");
        if pending.is_file(){
            let done=config().join("ImportedActions.atn");
            if !done.exists(){
                match app.run("actions.load",json!({"path":pending,"replace":false,"skipShortcuts":true})){
                    Ok(r)=>{
                        let n=r["actions"].as_array().map_or(0,Vec::len);
                        let missing=r["unsupported"].as_array().map_or(0,Vec::len);
                        app.ui.status=format!("已导入 {n} 个动作，{missing} 步需核对。保留现有快捷键。");
                        if let Err(e)=std::fs::rename(pending,done){app.delivery.message=e.to_string();}
                    }
                    Err(e)=>app.delivery.message=e,
                }
            }
        }
    }
    app.delivery.proof.tick(ctx);
    if std::mem::take(&mut app.delivery.proof.rename_requested) && let Some(path)=app.delivery.receipt.clone(){
        app.delivery.show_receipt(path.clone());
        app.delivery.stem=path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        app.delivery.renaming=true;
        app.delivery.rename_choice=if app.delivery.paired.is_some(){2}else{0};
    }
    cutout::show(app, ctx);
    app.delivery.clock.tick(ctx, app.session.active().map(|st| st.doc.id.0), app.session.active().and_then(|st| st.path.as_deref()));
    chrome::windows(&mut app.delivery, ctx);
    if app.delivery.local_open { surfaces::quality_window(app, ctx); }
    manage(app, ctx);
    migrate::show(app, ctx);
    let mut desk = std::mem::take(&mut app.delivery.desk);
    desk.tick(app, ctx);
    let words_open = app.delivery.words_open;
    if !app.delivery.quick_active { ocr::warm(app, ctx, words_open); }
    if words_open || std::mem::take(&mut app.delivery.words_position.closing) { words_window(app,ctx); }
    if app.delivery.creator_open || std::mem::take(&mut app.delivery.creator_position.closing) {desk.creator_window(app,ctx);} else { app.delivery.creator_position.initial = None; }
    if app.delivery.dealer_open || std::mem::take(&mut app.delivery.dealer_position.closing) { desk.dealer_window(app, ctx); } else { app.delivery.dealer_position.initial = None; app.delivery.dealer_size = None; app.delivery.dealer_selection = Default::default(); desk.dealer_accounts = false; }
    desk.preview_windows(app, ctx);
    app.delivery.desk = desk;
    let mut what = std::mem::take(&mut app.delivery.mix).then_some(4);
    let d = &mut app.delivery;
    let mut reopen = None;
    if let Some(end) = d.expiry {
        if std::time::Instant::now() >= end {
            d.message = "专注时间结束，休息一下".into();
            d.expiry = None;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
    }
    let mut visible = d.visible;
    let title = "交付设置";
    egui::Window::new(title)
        .id(egui::Id::unique(("studio-tools", d.screen)))
        .open(&mut visible)
        .default_width(495.)
        .default_height(460.)
        .resizable(true)
        .vscroll(true)
        .show(ctx, |ui| {
            crate::export_dialog::studio::utility_escape(ui);
            ui.label(format!(
                "快速导出 · {}  /  无源格式时使用 PNG",
                app.session.active().and_then(|s| d.sources.get(&s.doc.id.0)).copied().unwrap_or("png").to_uppercase()
            ));
            ui.horizontal(|ui| {
                if ui.button("保存导出关闭  F10").clicked() {
                    what = Some(1)
                }
                if ui.button("快速导出  F12").clicked() {
                    what = Some(0)
                }
            });
            let q = ui.add(egui::Slider::new(&mut d.jpeg, 1..=100).text("JPEG 品质"));
            if q.drag_stopped() || (q.changed() && !q.dragged()) {
                if let Err(e) = std::fs::create_dir_all(config()).and_then(|_| std::fs::write(config().join("jpeg-quality"), d.jpeg.to_string())) {
                    d.message = e.to_string()
                }
            }
            ui.weak("仅影响 F10 和 F12。手动导出保留独立的设置。");
            for (i, label) in ["成品目录", "工程归档"].iter().enumerate() {
                ui.label(*label);
                if i==1 {
                    ui.weak("留空按当天归档到桌面 / 年-月 / 年.月.日");
                    if let Ok(day)=today(){ ui.weak(archive_day(&d.dirs[i],&day).display().to_string()); }
                }
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut d.dirs[i]).desired_width((ui.available_width()-80.).max(80.)));
                    if ui.button("选择…").clicked()
                        && let Some(dir) = rfd::FileDialog::new().set_directory(&d.dirs[i]).pick_folder() {
                        d.dirs[i] = dir.display().to_string();
                    }
                });
            }
            if ui.button("保存目录").clicked() {
                d.message = match std::fs::create_dir_all(config()).and_then(|_| std::fs::write(config().join("folders.json"), json!(d.dirs).to_string())) {
                    Ok(()) => "已保存目录".into(),
                    Err(e) => e.to_string(),
                };
            }
            if let Some(path) = &d.archive
                && ui.button("查看最近归档").clicked()
            {
                open(path.parent().unwrap_or(path))
            }
            if let Some(st) = app.session.active() {
                let count = st.doc.walk().into_iter().filter(|(_, _, l)| matches!(l.content, photocraft_doc::LayerContent::Text(_))).count();
                ui.horizontal(|ui| {
                    ui.label("文字层数");
                    if let Some(custom) = &mut d.text_count {
                        ui.add(egui::DragValue::new(custom));
                        if ui.button("恢复自动").clicked() {
                            d.text_count = None;
                        }
                    } else if ui.button(format!("{count} · 自动")).clicked() {
                        d.text_count = Some(count);
                    }
                });
            }
            if ui.button("备份与迁移…").clicked() {
                d.migration.open = true;
            }
            if let Some(path) = d.receipt.clone()
                && ui.button("查看上次导出").clicked()
            {
                d.show_receipt(path);
            }
            if ui.button("浏览今日归档").clicked() {
                d.archives.clear();
                if let Ok(day) = today()
                    && let Ok(files) = std::fs::read_dir(archive_day(&d.dirs[1],&day))
                {
                    d.archives = files
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| {
                            p.is_file()
                                && p.extension().and_then(|e| e.to_str()).is_some_and(|s| s.eq_ignore_ascii_case("psd") || s.eq_ignore_ascii_case("psb"))
                        })
                        .collect();
                    d.archives.sort();
                }
                if d.archives.is_empty() {
                    d.message = "今天还没有归档".to_string();
                }
            }
            for path in &d.archives {
                ui.horizontal(|ui| {
                    if ui.button("打开").clicked() {
                        reopen = Some(path.clone())
                    }
                    if ui.button("定位").clicked() {
                        open(path.parent().unwrap_or(path))
                    }
                    ui.add(egui::Label::new(path.file_name().unwrap_or_default().to_string_lossy().as_ref()).truncate())
                        .on_hover_text(path.to_string_lossy().as_ref());
                });
            }
        });
    d.visible = visible;
    if let Some(path) = reopen {
        match app.open_path(&path.to_string_lossy()) {
            Ok(warnings) => {
                app.delivery.visible = false;
                app.delivery.message = warnings.join(" / ");
            }
            Err(e) => app.delivery.message = e,
        }
    }
    let d = &mut app.delivery;
    if let Some(end) = d.receipt_until {
        if std::time::Instant::now() >= end && !d.renaming {
            d.receipt_until = None;
        } else if !d.renaming {
            ctx.request_repaint_after(end.saturating_duration_since(std::time::Instant::now()));
        }
    }
    let mut export_only=false;
    if d.receipt_until.is_some() || !d.message.is_empty() {
        let mut visible = true;
        let note = egui::Window::new("交付记录").open(&mut visible).anchor(egui::Align2::RIGHT_TOP, [-18.0, 84.0]).resizable(false).collapsible(false).show(
            ctx,
            |ui| {
            crate::export_dialog::studio::utility_escape(ui);
                if let Some(p) = d.receipt.clone().filter(|_| d.receipt_until.is_some()) {
                    ui.strong(p.file_name().unwrap_or_default().to_string_lossy().as_ref());
                    if let Ok(meta) = p.metadata() {
                        ui.label(format!(
                            "{}  ·  {}",
                            if meta.len() >= 1_048_576 {
                                format!("{:.2} MB", meta.len() as f64 / 1_048_576.)
                            } else {
                                format!("{:.1} KB", meta.len() as f64 / 1024.)
                            },
                            {
                                let format = p.extension().unwrap_or_default().to_string_lossy().to_uppercase();
                                if d.quality == 0 { format } else { format!("{format} · 画质 {}%", d.quality) }
                            }
                        ));
                    }
                    ui.horizontal(|ui| {
                        if ui.button("查看预览").clicked() {
                            open(&p)
                        }
                        if ui.button("进入文件夹").clicked() {
                            open(p.parent().unwrap_or(&p))
                        }
                        if ui.button("拖出文件").clicked()
                            && let Err(e) = d.proof.floating(&p)
                        {
                            d.message = e;
                        }
                        if ui.button("重命名").clicked() {
                            d.rename_choice=if d.paired.is_some(){2}else{0};
                            d.renaming = true;
                            d.stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned()
                        }
                    });
                    if d.renaming {
                        if d.paired.is_some(){
                            ui.horizontal(|ui|{
                                ui.selectable_value(&mut d.rename_choice,0,"只改成片");
                                ui.selectable_value(&mut d.rename_choice,1,"只改归档");
                                ui.selectable_value(&mut d.rename_choice,2,"同时改名");
                            });
                        }
                        ui.horizontal(|ui| {
                            ui.text_edit_singleline(&mut d.stem);
                            if ui.button("确定").clicked() {
                                match naming::rename_pair(&p,d.paired.as_deref(),d.rename_choice,&d.stem) {
                                    Ok((new,archive)) => {
                                        if let Some(a)=&archive{d.archive=Some(a.clone());}
                                        d.paired=archive;
                                        d.show_receipt(new);
                                        d.message.clear()
                                    }
                                    Err(e) => d.message = e.to_string(),
                                }
                            }
                        });
                    }
                }
                if !d.message.is_empty() {
                    ui.label(&d.message);
                    if d.message.contains("归档") || d.message.contains("保留原文档") {export_only=ui.button("仅导出成片，保留文档").clicked();}
                }
            },
        );
        if d.receipt_until.is_some() && note.is_some_and(|n| n.response.contains_pointer()) {
            d.receipt_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(9));
        }
        if !visible {
            d.receipt_until = None;
            d.renaming = false;
            d.message.clear()
        }
    }
    if let Some(action) = what {
        app.delivery.message = if action == 4 {
            app.delivery.visible = false;
            workshop::color_master(app, [0.; 9])
                .and_then(|_| crate::panel_docking::show_panel(app, "properties", Some(true)))
                .map(|_| ())
        } else if action >= 2 {
            sample(app, action == 3)
        } else {
            deliver(app, action == 1)
        }
        .err()
        .unwrap_or_default()
    }
    if export_only {app.delivery.message=deliver(app,false).err().unwrap_or_default();}
}

fn sample(app: &mut PhotocraftApp, example: bool) -> Result<(), String> {
    app.run("file.new", json!({"width":1000,"height":800,"background":"white"}))?;
    app.delivery.visible = false;
    if example {
        let mut ids = Vec::new();
        for i in 1..=4 {
            let result = app.run("type.create", json!({"text":format!("¥ {i}000.00"),"size":56,"x":280,"y":i*146,"color":"#2159de"}))?;
            ids.push(LayerId(result["layer"].as_u64().ok_or("无法创建文字")?));
        }
        photocraft_engine::layer_multi_cmds::set_selection(&mut app.session, ids.clone(), ids.first().copied(), ids.first().copied())
            .map_err(|e| e.to_string())?;
        app.run("layer.flow", json!({}))?;
    }
    Ok(())
}

impl Delivery {
    fn ledger(&mut self, ui: &mut egui::Ui) {
        ui.label("项目名称 · 金额 · 有效用时");
        ui.text_edit_singleline(&mut self.task);
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut self.amount).prefix("¥ ").range(0.0..=1e8));
            ui.add(egui::DragValue::new(&mut self.minutes).suffix(" 分钟").range(0..=1440));
            if self.minutes > 0 {
                ui.label(format!("¥ {:.2} / h", self.amount * 60. / f64::from(self.minutes)));
            }
        });
        ui.horizontal(|ui| {
            let editing = self.editing;
            if ui
                .add_enabled(self.minutes > 0 && !self.task.trim().is_empty(), egui::Button::new(if editing.is_some() { "保存修改" } else { "记录" }))
                .clicked()
            {
                match self.save_bill() {
                    Err(e) => self.message = e,
                    Ok(()) => self.clear_entry(),
                }
            }
            if editing.is_some() && ui.button("取消").clicked() {
                self.clear_entry();
            }
        });
        ui.horizontal(|ui| {
            ui.label("按日期筛选");
            ui.add(egui::TextEdit::singleline(&mut self.day).desired_width(118.).hint_text("YYYY-MM"));
            if ui.button("今天").clicked()
                && let Ok(day) = today()
            {
                self.day = day;
            }
            if ui.button("全部").clicked() {
                self.day.clear();
            }
        });
        let (sum, min) = self.bills.iter().filter(|x| x.3 > 0 && x.0.starts_with(self.day.trim())).fold((0., 0.), |(a, b), v| (a + v.2, b + f64::from(v.3)));
        if min > 0. {
            let info = format!("合计 ¥ {sum:.2}  ·  {min} 分钟   /   ¥ {:.2} 每小时", sum * 60. / min);
            ui.strong(&info);
            if ui.button("复制汇总").clicked() {
                ui.ctx().copy_text(info);
            }
        }
        for (i, (date, name, amount, min)) in self.bills.iter().enumerate().rev().filter(|(_, x)| x.0.starts_with(self.day.trim())) {
            if ui.button(format!("{date}  {name}   ¥ {amount:.2}  ·  {min} min")).on_hover_text("双击修改").double_clicked() {
                self.editing = Some(i);
                self.task = name.clone();
                self.amount = *amount;
                self.minutes = *min;
            }
        }
    }
    fn clear_entry(&mut self) {
        self.task.clear();
        self.minutes = 0;
        self.amount = 0.;
        self.editing = None;
    }
    fn save_bill(&mut self) -> Result<(), String> {
        let mut next = self.bills.clone();
        let mut row = (today()?, self.task.clone(), self.amount, self.minutes);
        if let Some(i) = self.editing {
            let old = next.get_mut(i).ok_or("项目已变化")?;
            row.0 = old.0.clone();
            *old = row;
        } else {
            next.push(row);
        }
        let tmp = config().join(format!("ledger-{}.tmp", std::process::id()));
        std::fs::create_dir_all(config())
            .and_then(|_| std::fs::write(&tmp, json!(next).to_string()))
            .and_then(|_| std::fs::rename(&tmp, config().join("ledger.json")))
            .map_err(|e| e.to_string())?;
        self.bills = next;
        Ok(())
    }

}

// Studio tools are ordinary dock members. All moves go through the same
// workspace transaction used by the tab drag handler and the Window menu.
fn position(app: &mut PhotocraftApp, id: &str, anchor: &str, zone: &str) {
    use crate::panel_docking::{command, show_panel};
    let result = (|| -> Result<(), String> {
        show_panel(app, id, Some(true))?;
        let (cmd, p) = if zone == "float" {
            let size = crate::panels::registry::entry(id).and_then(|e| e.float_size).unwrap_or([302., 510.]);
            let screen = app.ctx().content_rect();
            let width = size[0].min(screen.width() * 0.94);
            let height = size[1].min(screen.height() * 0.88);
            ("window.panel.float", json!({"panel":id,"x":(screen.width()-width)/2.,"y":(screen.height()-height)/2.,"width":width,"height":height}))
        } else {
            if anchor != "canvas" {
                show_panel(app, anchor, Some(true))?;
            }
            ("window.panel.move", json!({"panel":id,"anchor":anchor,"zone":zone}))
        };
        command(app, cmd, &p).ok_or("未知布局命令")??;
        if id == "studioStrip" && anchor == "canvas" && matches!(zone, "left" | "bottom" | "right" | "top") {
            // During a panel pass the move is deferred. Read the new split only
            // after the dock has applied its pending moves.
            app.delivery.refit_strip = true;
            app.ctx().request_repaint();
        }
        Ok(())
    })();
    if let Err(e) = result {
        app.delivery.message = e;
    }
}
pub(crate) fn finish_dock(app: &mut PhotocraftApp) {
    if std::mem::take(&mut app.delivery.refit_strip) {
        if let Err(error) = workspace::fit_strip(app) {
            app.delivery.message = error;
        }
        app.ctx().request_repaint();
    }
}
fn manage(app: &mut PhotocraftApp, ctx: &egui::Context) {
    if !app.delivery.manage {
        return;
    }
    use crate::panels::registry::PANELS;
    let mut keep = true;
    let mut change = None;
    let mut toggle = None;
    egui::Window::new(crate::i18n::t("Workspace")).collapsible(false).default_size(egui::vec2(498., 520.)).open(&mut keep).show(ctx, |ui| {
            crate::export_dialog::studio::utility_escape(ui);
        ui.horizontal(|ui| {
            ui.label("拖动标签可以合并或分栏，拖出停靠区可独立浮动。");
            if ui.button("备份与迁移").clicked() {
                app.delivery.migration.open = true;
            }
        });
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for studio in [true, false] {
                ui.strong(if studio { "Studio" } else { "编辑面板" });
                for entry in PANELS.iter().filter(|p| p.id.starts_with("studio") == studio && p.id != "toolbar") {
                    let id = entry.id;
                    ui.push_id(id, |ui| {
                        ui.horizontal(|ui| {
                            let mut visible = crate::panel_docking::is_shown(app, id);
                            if ui.add_sized([137., 24.], egui::Checkbox::new(&mut visible, (entry.label)())).changed() {
                                toggle = Some((id, visible))
                            }
                            if special_open(app,id).is_some() {
                                ui.weak(if id=="studioStrip" { "固定左侧" } else { "独立窗口" });
                                return;
                            }
                            for (v, label) in [("left", "左侧"), ("right", "右侧"), ("bottom", "底部"), ("float", "浮动")] {
                                if ui.button(label).clicked() {
                                    change = Some((id, "canvas", v))
                                }
                            }
                            ui.menu_button("合并到", |ui| {
                                for target in PANELS.iter().filter(|p| p.id != id && p.id != "toolbar" && special_open(app,p.id).is_none() && crate::panel_docking::is_shown(app, p.id)) {
                                    if ui.button((target.label)()).clicked() {
                                        change = Some((id, target.id, "tab"));
                                        ui.close();
                                    }
                                }
                            });
                        });
                    });
                }
            }
        });
    });
    app.delivery.manage = keep;
    if let Some((id, show)) = toggle
        && let Err(e) = crate::panel_docking::show_panel(app, id, Some(show))
    {
        app.delivery.message = e;
    }
    if let Some((id, anchor, zone)) = change {
        position(app, id, anchor, zone)
    }
}
pub(crate) fn edit_selection(app: &mut PhotocraftApp, remove: bool) {
    app.delivery.desk.edit_selection(remove);
    if let Err(e) = crate::panel_docking::show_panel(app, "studioImage", Some(true)) {
        app.delivery.message = e;
    }
}
pub(crate) fn panel(app: &mut PhotocraftApp, ui: &mut egui::Ui, id: &str) {
    initialize(app);
    egui::Frame::new().inner_margin(7).show(ui, |ui| {
        ui.set_min_width((ui.available_width() - 2.).max(1.));
        if matches!(id, "studioImage" | "studioCreate" | "studioDeal" | "studioTasks" | "studioAccounts") {
            let mut desk = std::mem::take(&mut app.delivery.desk);
            desk.panel(app, ui, id);
            app.delivery.desk = desk;
            return;
        }
        if id == "studioText" || id == "studioCopy" {
            let mut state = std::mem::take(&mut app.delivery.batch);
            egui::ScrollArea::vertical()
                .id_salt(id)
                .auto_shrink([false, false])
                .show(ui, |ui| if id == "studioCopy" { state.copy(app, ui) } else { state.text(app, ui) });
            app.delivery.batch = state;
            return;
        }
        if matches!(id, "studioPerspective" | "studioPhoto") {
            let mut state = std::mem::take(&mut app.delivery.surfaces);
            egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| state.panel(app, ui, id));
            app.delivery.surfaces = state;
            return;
        }
        if id == "studioMusic" { app.delivery.player.show(ui); return; }
        if id == "studioStrip" {
            workspace::rail(app, ui);
            return;
        }
        if id == "studioNotes" {
            workspace::reference(app, ui);
            return;
        }
        if id == "studioLook" {
            workspace::compare(app, ui);
            return;
        }
        if id == "studioWords" {
            ocr::panel(app, ui);
            return;
        }
        egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
            let d = &mut app.delivery;
            match id {
                "studioTimer" => {
                    if let Some(end) = d.expiry {
                        let secs = end.saturating_duration_since(std::time::Instant::now()).as_secs();
                        ui.label(egui::RichText::new(format!("{:02} : {:02}", secs / 60, secs % 60)).size(32.).strong());
                        if ui.button("结束专注").clicked() {
                            d.expiry = None;
                        }
                    } else {
                        ui.strong("设定专注时间");
                        ui.horizontal_wrapped(|ui| {
                            for m in [5, 15, 25, 45, 60] {
                                if ui.button(format!("{m} 分钟")).clicked() {
                                    d.expiry = Some(std::time::Instant::now() + std::time::Duration::from_secs(m * 60));
                                }
                            }
                        });
                    }
                }
                "studioLedger" => {
                    chrome::history(d, ui);
                    d.ledger(ui);
                }
                "studioFilters" => live::panel(app, ui),
                "studioProof" => app.delivery.proof.edit(ui),
                "studioTidy" => {
                    if let Some(p) = d.desk.review(ui, app.session.active().map(|st| (&st.doc, st.revision, st.selected_layers()))) {
                        app.delivery.message = app.run("layer.reviewNames", p).err().unwrap_or_default();
                    }
                }
                _ => {}
            }
        });
    });
}
type ImageInput = Result<Option<(String, image::RgbaImage)>, String>;
fn clipboard(reader: &mut Option<crate::services::ClipboardGetFn>) -> ImageInput {
    let (w, h, bytes) = reader.as_mut().ok_or("不可读取剪贴板")?()?.ok_or("剪贴板没有图片")?;
    let pic = image::RgbaImage::from_raw(w, h, bytes).ok_or("图像无法读取")?;
    Ok(Some(("剪贴板".to_owned(), bounded(&pic))))
}
fn bounded(pic: &image::RgbaImage) -> image::RgbaImage {
    let scale = 2048. / pic.width().max(pic.height()) as f32;
    if scale >= 1. {
        return pic.clone();
    }
    image::imageops::thumbnail(pic, (pic.width() as f32 * scale).round().max(1.) as u32, (pic.height() as f32 * scale).round().max(1.) as u32)
}
fn open_image() -> ImageInput {
    let Some(path) = rfd::FileDialog::new().add_filter("图片", &["jpg", "jpeg", "png", "webp"]).pick_file() else { return Ok(None) };
    open_pin(path)
}
fn open_pin(path:PathBuf)->ImageInput{
    let (w, h) = image::image_dimensions(&path).map_err(|e| e.to_string())?;
    if u64::from(w) * u64::from(h) > 64_000_000 {
        return Err("请先缩小参考图".into());
    }
    let pic = image::open(&path).map_err(|e| e.to_string())?.to_rgba8();
    Ok(Some((path.file_name().unwrap_or_default().to_string_lossy().into_owned(), bounded(&pic))))
}

struct TabEdit {
    anchor: egui::Pos2,
    original: String,
    id: photocraft_doc::DocId,
    path: String,
    stem: String,
    error: String,
    first: bool,
}

pub(crate) fn remember_project(app: &mut PhotocraftApp, path: &str, animate: bool) {
    if !last_saved::project(path) { return; }
    app.delivery.last_saved.remember(path);
    #[cfg(target_os = "macos")]
    if animate && !cfg!(test) {
        proof::archive_flight(app, path);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = animate;
}

fn tab_archive_psd(app: &mut PhotocraftApp, name: &str) -> Result<PathBuf, String> {
    let name = checked_stem(name)?;
    let root = app.delivery.dirs[1].trim();
    if !Path::new(root).is_absolute() { return Err("请设置归档目录".into()); }
    let day = archive_day(root, &today()?);
    let st = app.session.active().ok_or("请先打开文档")?;
    if st.doc.size.width.max(st.doc.size.height) > 30000 { return Err("尺寸超出 PSD 限制，请另存为 PSB".into()); }
    let dest = unused_export_path(&day, name, "psd", |_| false);
    let path = dest.to_str().ok_or("归档路径无效")?;
    if !photocraft_engine::file_cmds::holds_at(&st.doc, path) {
        return Err("当前项目无法无损保存为 PSD".into());
    }
    crate::app::ensure_memory_to_save(&st.doc,path,&Default::default())?;
    let (bytes, warnings) = app.services.export.as_ref().ok_or("缺少导出器")?(&st.doc, path, &app.save_settings())?;
    if !warnings.is_empty() { return Err(warnings.join(" / ")); }
    if bytes.is_empty() { return Err("PSD 数据为空".into()); }
    std::fs::create_dir_all(day).map_err(|e| e.to_string())?;
    app.services.write_new.as_mut().ok_or("缺少文件写入服务")?(path, &bytes)?;
    remember_project(app, path, true);
    Ok(dest)
}

fn tab_edit(app: &mut PhotocraftApp, ctx: &egui::Context) {
    if let Some((id, path, anchor)) = ctx.data_mut(|d| d.remove_temp::<(u64, String, egui::Pos2)>(egui::Id::unique("fox-tab-rename"))) {
        let stem = Path::new(&path).file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let original = ctx.data_mut(|d| d.get_temp_mut_or_insert_with(egui::Id::unique("fox-initial-name").with(id), || stem.clone()).clone());
        app.delivery.tab_edit = Some(TabEdit { anchor, original, id: photocraft_doc::DocId(id), path, stem, error: String::new(), first: true });
    }
    let Some(mut edit) = app.delivery.tab_edit.take() else { return };
    if !app.session.active().is_some_and(|s| s.doc.id == edit.id && s.path.as_ref() == Some(&edit.path)) {
        return;
    }
    let src = Path::new(&edit.path);
    let mut accept = false;
    let mut cancel = false;
    let en = crate::i18n::current().code() == "en";
    let mut save_psd = false;
    let configured = Path::new(app.delivery.dirs[1].trim()).is_absolute();
    let modal_id = egui::Id::unique("fox-rename-dialog");
    let screen = ctx.content_rect();
    let width = (screen.width() - 32.).clamp(180., 380.);
    let left = (edit.anchor.x - width / 2.).clamp(screen.left(), (screen.right() - width - 16.).max(screen.left()));
    let top = (edit.anchor.y + 5.).min(screen.bottom() - 125.).max(screen.top());
    let area = egui::Modal::default_area(modal_id).anchor(egui::Align2::LEFT_TOP, egui::pos2(left, top) - screen.min);
    egui::Modal::new(modal_id).area(area).show(ctx, |ui| {
        ui.set_width(width);
        ui.heading(if en { "Rename file" } else { "重命名文件" });
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut edit.stem).desired_width(width - 120.));
            if edit.first {
                r.request_focus();
                edit.first = false;
                if let Some(mut state) = egui::TextEdit::load_state(ctx, r.id) {
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(edit.stem.chars().count()))));
                    state.store(ctx, r.id);
                }
            }
            if ui.button(if en { "Reset" } else { "重置" }).clicked() {
                edit.stem.clone_from(&edit.original);
                edit.error.clear();
                edit.first = true;
                r.request_focus();
            }
            if let Some(ext) = src.extension() {
                ui.label(format!(".{}", ext.to_string_lossy()));
            }
        });
        if !edit.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &edit.error);
        }
        ui.horizontal(|ui| {
            cancel = ui.button(if en { "Cancel" } else { "取消" }).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
            if configured {
                save_psd = ui.button(if en { "Save PSD" } else { "保存 PSD" })
                    .on_hover_text(if en { "Save a copy in the archive folder" } else { "按输入名称另存到归档目录，保留原文件" }).clicked();
            }
            accept = ui.button(if en { "Rename" } else { "重命名" }).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter));
        });
    });
    if cancel {
        return;
    }
    if (accept || save_psd) && crate::jobs_ui::save_progress(app, edit.id).is_none() {
        let name = edit.stem.trim();
        let name = if Path::new(name).extension().zip(src.extension()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b)) {
            Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or(name)
        } else {
            name
        };
        if save_psd {
            let name = Path::new(name).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("psd"))
                .then(|| Path::new(name).file_stem().and_then(|n| n.to_str())).flatten().unwrap_or(name);
            match tab_archive_psd(app, name) {
                Ok(dest) => {
                    app.ui.status = format!("{} · {}", if en { "PSD saved" } else { "已保存 PSD" }, dest.display());
                    app.ui.status_error = false;
                    return;
                }
                Err(error) => edit.error = error,
            }
            app.delivery.tab_edit = Some(edit);
            return;
        }
        match rename(src, name) {
            Ok(path) => {
                let new = path.to_string_lossy().into_owned();
                let st = app.session.active_mut().unwrap();
                std::sync::Arc::make_mut(st.doc_mut()).name = path.file_name().unwrap().to_string_lossy().into_owned();
                st.path = Some(new.clone());
                if app.delivery.last_saved.matches(&edit.path) {
                    app.delivery.last_saved.remember(&new);
                }
                app.remove_recent(&edit.path);
                app.push_recent(&new);
                ctx.request_repaint();
                return;
            }
            Err(err) => edit.error = err,
        }
    }
    app.delivery.tab_edit = Some(edit);
}

#[derive(Default)]
struct DealerSelection {
    previous: Option<(u64, Option<u64>)>,
    pending: bool,
}
impl DealerSelection {
    fn update(&mut self, current: Option<(u64, Option<u64>)>, drawing: bool) -> bool {
        if self.previous != current {
            self.pending = matches!((self.previous, current),
                (Some((old, _)), Some((new, Some(_)))) if old == new);
            self.previous = current;
        }
        !drawing && std::mem::take(&mut self.pending)
    }
}

#[test]
fn station_ui_dealer_focus() {
    let mut state = DealerSelection::default();
    assert!(!state.update(Some((1, Some(7))), false));
    assert!(!state.update(Some((1, Some(8))), true));
    assert!(state.update(Some((1, Some(8))), false));
    assert!(!state.update(Some((1, Some(8))), false));
    assert!(!state.update(Some((1, None)), false));
    assert!(!state.update(Some((2, Some(9))), false));
}

#[test]
fn station_ui_theme_switch() {
    use egui_kittest::Harness;
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width": 320, "height": 240})).unwrap();
    let ctx = app.ctx().clone();
    let mut h = Harness::builder().allow_missing_glyphs().with_context(ctx.clone()).with_size(egui::vec2(1560.,900.)).build_ui_state(
        |ui, app: &mut Box<PhotocraftApp>| {
            ui.horizontal(|ui| workspace::Shortcuts::new(app,ui).draw(ui));
            app.delivery.workspace.dealer_icon(ui);
            workspace::quick_png_button(ui);
            app.delivery.proof.edit(ui);
        }, app);
    for visuals in [egui::Visuals::light(),egui::Visuals::dark()] {
        ctx.set_visuals(visuals);
        h.run_steps(3);
        assert!(!h.output().shapes.is_empty());
    }
}

#[test]
fn station_ui_calendar_and_import() {
    assert!(archive_day("", "2027-01-09").ends_with("Desktop/2027-01/2027.01.09"));
    assert_eq!(archive_day("custom", "2028-02-29"),PathBuf::from("custom/2028.02.29"));
    let mut sandbox=PhotocraftApp::new(photocraft_engine::Session::new(),crate::Services::default());
    sandbox.run("file.new",json!({"width":320,"height":200})).unwrap();
    sandbox.run("file.fileInfo",json!({"stationMake":"Test","stationModel":"Model X","stationLens":"35mm"})).unwrap();
    sandbox.run("type.create",json!({"text":"ABC","stationPosition":[20,30],"runs":[{"start":0,"end":2,"size":21}]})).unwrap();
    if let Some(path)=std::env::var_os("PCS_TEST_ATN"){
        let mut app=PhotocraftApp::new(photocraft_engine::Session::new(),crate::Services::default());
        let r=app.run("actions.load",json!({"path":PathBuf::from(path),"replace":false,"skipShortcuts":true})).unwrap();
        assert!(!r["actions"].as_array().unwrap().is_empty());
        println!("ATN imported {}, review {} steps",r["actions"].as_array().unwrap().len(),r["unsupported"].as_array().unwrap().len());
    }
}

#[cfg(test)]
mod archive_key_tests {
    use super::*;

    #[test]
    fn independent_taps_in_one_batch_survive_repeat_flags_but_holds_do_not() {
        let mut keys = ArchiveKeys::default();
        let mut raw = egui::RawInput::default();
        for (pressed, repeat) in [(true,false),(true,true),(false,false),(true,true),(false,false),(true,false)] {
            raw.events.push(egui::Event::Key {
                key: egui::Key::F10, physical_key: None, pressed, repeat, modifiers: egui::Modifiers::NONE,
            });
        }
        keys.collect(&mut raw, 6);
        assert_eq!(keys.pending, 3);
        assert!(raw.events.is_empty());
    }

    #[test]
    fn burst_archives_one_tab_per_frame_and_stops_on_failure() {
        for (fail, separate) in [(false,false), (true,false), (false,true)] {
            let dir = tempfile::tempdir().unwrap();
            let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Default::default());
            for _ in 0..3 {
                app.run("file.new",json!({"width":40,"height":32,"depth":8})).unwrap();
            }
            app.sync_views();
            app.delivery.initialized = true;
            app.delivery.dirs = [dir.path().display().to_string(), dir.path().display().to_string()];
            app.services.export = Some(Box::new(|_,_,_| Ok((vec![1],vec![]))));
            app.services.write_new = Some(Box::new(move |path,data| {
                if fail { return Err("disk error".into()); }
                assert!(!Path::new(path).exists());
                std::fs::write(path,data).map_err(|e| e.to_string())
            }));
            let ctx = app.ctx().clone();
            let mut raw = egui::RawInput { focused:true, ..Default::default() };
            let tap = |raw: &mut egui::RawInput| {
                for pressed in [true,false] {
                    raw.events.push(egui::Event::Key { key: egui::Key::F10, physical_key:Some(egui::Key::F10), pressed, repeat:false, modifiers:egui::Modifiers::NONE });
                }
            };
            if !separate { for _ in 0..3 { tap(&mut raw); } }
            for remaining in (0..3).rev() {
                if separate {
                    if remaining < 2 { assert!(app.delivery.receipt_until.is_some()); }
                    tap(&mut raw);
                }
                keys(&mut app, &ctx, &mut raw);
                app.sync_views();
                assert_eq!(app.session.documents().len(), if fail {3} else {remaining}, "{}",app.delivery.message);
            }
            assert_eq!(app.delivery.f10.pending,0);
            if fail { assert_eq!(app.delivery.message,"disk error"); }
        }
    }
}

pub(crate) fn expand_canvas(app:&mut PhotocraftApp){
    app.delivery.desk.expand_canvas();
    initialize(app);
    if let Err(e)=crate::panel_docking::show_panel(app,"studioImage",Some(true)){app.delivery.message=e;}
}

#[test]
fn station_tab_archive_and_reset() {
    use egui_kittest::{Harness, kittest::Queryable};
    let dir = tempfile::tempdir().unwrap();
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width": 80, "height": 40})).unwrap();
    let path = dir.path().join("original.jpg").to_string_lossy().into_owned();
    let st = app.session.active_mut().unwrap();
    st.path = Some(path.clone());
    let id = st.doc.id.0;
    assert!(tab_archive_psd(&mut app, "new").is_err());
    app.delivery.dirs[1] = dir.path().to_string_lossy().into_owned();
    app.services.export = Some(Box::new(|_, _, _| Ok((b"test".to_vec(), vec![]))));
    app.services.write_new = Some(Box::new(|p, bytes| std::fs::write(p, bytes).map_err(|e| e.to_string())));
    assert!(tab_archive_psd(&mut app, "../bad").is_err());
    let copy = tab_archive_psd(&mut app, "new").unwrap();
    assert!(copy.starts_with(dir.path()) && copy.ends_with("new.psd"));
    assert_ne!(copy, tab_archive_psd(&mut app, "new").unwrap());
    assert_eq!(app.session.active().unwrap().path.as_deref(), Some(path.as_str()));
    let mut h = Harness::builder().allow_missing_glyphs().with_size(egui::vec2(900., 650.))
        .build_ui_state(|ui, app: &mut Box<PhotocraftApp>| tab_edit(app, ui.ctx()), app);
    h.ctx.data_mut(|d| d.insert_temp(egui::Id::unique("fox-tab-rename"), (id, path, egui::pos2(240., 100.))));
    h.run_steps(4);
    h.state_mut().delivery.tab_edit.as_mut().unwrap().stem = "changed".into();
    h.run_steps(2);
    let reset = if crate::i18n::current().code() == "en" { "Reset" } else { "重置" };
    h.get_by_label(reset).click();
    h.run_steps(3);
    assert_eq!(h.state().delivery.tab_edit.as_ref().unwrap().stem, "original");
    for (name, visuals) in [("light", egui::Visuals::light()), ("dark", egui::Visuals::dark())] {
        h.ctx.set_visuals(visuals);
        h.run_steps(3);
        if let Ok(dir) = std::env::var("PCS_SCREENSHOTS") {
            h.render().unwrap().save(format!("{dir}/rename-{name}.png")).unwrap();
        }
    }
}

fn station_check<'a>(ui: &mut egui::Ui, checked: &'a mut bool, label: impl egui::IntoAtoms<'a>) -> egui::Response {
    if !*checked { return ui.checkbox(checked, label); }
    let saved = ui.visuals().widgets.clone();
    let accent = ui.visuals().selection.bg_fill;
    let mark = if accent.intensity() > 0.58 { egui::Color32::BLACK } else { egui::Color32::WHITE };
    let old_text = ui.visuals().override_text_color;
    let text = ui.visuals().text_color();
    let v = ui.visuals_mut();
    v.override_text_color = Some(text);
    let w = &mut v.widgets;
    for state in [&mut w.inactive, &mut w.hovered, &mut w.active] {
        state.bg_fill = accent;
        state.fg_stroke.color = mark;
    }
    let response = ui.checkbox(checked, label);
    ui.visuals_mut().widgets = saved;
    ui.visuals_mut().override_text_color = old_text;
    response
}
