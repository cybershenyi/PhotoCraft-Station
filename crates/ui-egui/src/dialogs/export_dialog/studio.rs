//! Native desktop hand-off. Export uses the application's exclusive writer.
//! A delivery never replaces a file and never closes on a warning.
use super::*;
mod batch;
pub(crate) mod chrome;
mod cutout;
mod desk;
pub(crate) use desk::external_selection;
mod library;
pub(crate) mod last_saved;
pub(crate) mod live;
mod migrate;
mod music;
pub(crate) mod ocr;
mod pixels;
pub(crate) mod proof;
mod roles;
mod surfaces;
pub(crate) mod workspace;
use std::{collections::HashMap, io::Read, path::Path};
#[derive(Default)]
pub(crate) struct Delivery {
    workspace: workspace::Workspace,
    pub(crate) last_saved: last_saved::LastSaved,
    ultimate: Option<ocr::Ocr>,
    dealer_open: bool,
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
    ambience: Option<std::process::Child>,
    gains: [f32; 3],
    muted_mix: [f32; 3],
    day: String,
    editing: Option<usize>,
    text_count: Option<usize>,
    archives: Vec<PathBuf>,
    folders: Vec<PathBuf>,

    sources: HashMap<u64, &'static str>,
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
fn config() -> PathBuf {
    std::env::var_os("PHOTOCRAFT_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| if cfg!(windows) {PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("PhotoCraft Station")} else {PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/Application Support/PhotoCraft Studio")})
}
fn today() -> Result<String, String> {
    Ok(chrono::Local::now().format("%Y-%m-%d").to_string())
}
fn initialize(app: &mut PhotocraftApp) {
    let d = &mut app.delivery;
    if !d.initialized {
        d.initialized = true;
        d.workspace.load();
        d.folders = std::fs::read(config().join("pinned-folders.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        d.jpeg = std::fs::read_to_string(config().join("jpeg-quality")).ok().and_then(|s| s.parse::<u8>().ok()).unwrap_or(92).clamp(1, 100);
        d.bills = std::fs::read(config().join("ledger.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let root = PathBuf::from(std::env::var_os(if cfg!(windows) {"USERPROFILE"} else {"HOME"}).unwrap_or_default()).join("Pictures");
        let old = root.join("PhotoCraft Studio");
        let root = if old.is_dir() { old } else { root.join("PhotoCraft Station") };
        d.dirs = std::fs::read(config().join("folders.json"))
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_else(|| ["Exports", "Archive"].map(|n| root.join(n).to_string_lossy().into_owned()));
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

fn reveal_png(app: &mut PhotocraftApp, path: PathBuf) {
    let d = &mut app.delivery;
    d.quality = 0;
    d.renaming = false;
    d.message.clear();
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

pub(crate) fn quick_document(app: &mut PhotocraftApp) -> Result<Value, String> {
    let root = output_root(app)?;
    let st = app.session.active().ok_or("请先打开文档")?;
    let path = unused_export_path(&root, &export_name(stem_of(&st.doc.name).as_ref()), "png", |_| false);
    let doc = st.doc.clone();
    let result = write_quick_pngs(app, std::slice::from_ref(&*doc), [path.to_string_lossy().into_owned()], true)?;
    reveal_png(app, path);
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
    let image = unused_export_path(&root, &name, ext, |_| false);
    let mut saved = None;
    if close {
        let day = PathBuf::from(&app.delivery.dirs[1]).join(today()?);
        if !day.is_absolute() {
            return Err("请设置归档目录".into());
        }
        std::fs::create_dir_all(&day).map_err(|e| e.to_string())?;
        let archive = unused_export_path(&day, &name, if st.doc.size.width.max(st.doc.size.height) > 30000 { "psb" } else { "psd" }, |_| false);
        let path = archive.to_str().ok_or("目录编码无效")?;
        if !photocraft_engine::file_cmds::holds_at(&st.doc, path) {
            return Err("当前项目不能无损归档，请先手动另存工程".into());
        }
        crate::app::ensure_memory_to_save(&st.doc, path)?;
        let (bytes, warnings) = app.services.export.as_ref().ok_or("缺少导出器")?(&st.doc, path, &app.save_settings())?;
        app.services.write_new.as_mut().ok_or("缺少文件写入服务")?(path, &bytes)?;
        app.delivery.clock.archive(id.0, &archive);
        app.delivery.archive = Some(archive.clone());
        if !warnings.is_empty() {
            return Err(format!("归档有警告，保留工程 · {}", warnings.join(" / ")));
        }
        saved = Some(archive);
    }
    let fields = json!({"format":ext,"quality":app.delivery.jpeg,"metadata":"none","embedProfile":true,"profile":"srgb","scale":100.0});
    let fields = fields.as_object().ok_or("导出参数无效")?;
    let source = app.delivery.proof.apply(source_document(app, fields)?)?;
    let profile = effective_source_profile(app, &source);
    let result = encode_and_save(app, &source, fields, image.to_str().ok_or("无效路径")?, &profile, true, true)?;
    reveal_png(app, image);
    app.delivery.quality = if ext == "jpg" { app.delivery.jpeg } else { 0 };
    app.delivery.renaming = false;
    // JPEG quality is explicit in this workflow. All unexpected warnings keep the source open.
    if result["warnings"].as_array().is_some_and(|v| !v.is_empty()) {
        return Err(format!("导出警告 · {}", result["warnings"]));
    }
    if let Some(path) = saved {
        if !app.session.active().is_some_and(|s| s.doc.id == id && s.revision == rev) {
            return Err("文档已变化，保留工程".into());
        }
        app.saved(id, rev, &path.to_string_lossy(), &[], false);
        if app.session.active().is_some_and(|s| s.doc.id == id && !s.is_dirty()) {
            app.run("file.close", json!({"save":"ask"}))?;
        }
    }
    Ok(())
}
pub(crate) fn keys(app: &mut PhotocraftApp, ctx: &egui::Context, raw: &mut egui::RawInput) {
    if app.delivery.desk.close_preview(raw) {
        return;
    }
    if ctx.text_edit_focused() || app.ui.text_edit.is_some() || app.dialog_open() {
        return;
    }
    raw.events.retain(|event| {
        if let egui::Event::Key { key, pressed: true, modifiers, repeat, .. } = event
            && modifiers.is_none()
            && matches!(key, egui::Key::F8 | egui::Key::F10 | egui::Key::F12)
        {
            if !repeat {
                if *key == egui::Key::F8 {
                    app.delivery.visible = !app.delivery.visible || app.delivery.screen != 1;
                    app.delivery.screen = 1
                } else {
                    app.delivery.message = deliver(app, *key == egui::Key::F10).err().unwrap_or_default()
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
fn rename(src: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty() || name.contains(['/', ':', '\0']) || matches!(name, "." | "..") {
        return Err("请输入合法文件名".into());
    }
    let dest = src.with_file_name(format!("{}.{}", name, src.extension().unwrap_or_default().to_string_lossy()));
    if src == dest {
        return Ok(dest);
    }
    std::fs::hard_link(src, &dest).map_err(|e| e.to_string())?;
    std::fs::remove_file(src).map_err(|e| e.to_string())?;
    Ok(dest)
}
pub(crate) fn special_open(app: &PhotocraftApp, id: &str) -> Option<bool> {
    match id {
        "studioStrip" => Some(app.delivery.workspace.rail),
        "studioUltimate" => Some(app.delivery.ultimate.is_some()),
        "studioDeal" => Some(app.delivery.dealer_open),
        _ => None,
    }
}
pub(crate) fn set_special(app: &mut PhotocraftApp, id: &str, open: bool) {
    initialize(app);
    if id=="studioStrip" {
        if app.delivery.workspace.rail != open {
            app.delivery.workspace.rail = open;
            app.delivery.workspace.persist();
        }
    } else if id == "studioUltimate" {
        app.delivery.ultimate = None;
        if open {
            match ocr::scan(app) {
                Ok(scan) => app.delivery.ultimate = Some(scan),
                Err(e) => app.delivery.message = e,
            }
        }
    } else if id=="studioDeal" {
        app.delivery.dealer_open = open;
    }
    app.ctx().request_repaint();
}
pub(crate) fn show(app: &mut PhotocraftApp, ctx: &egui::Context) {
    initialize(app);
    let remember = app.recent_cap() > 0;
    app.delivery.last_saved.tick(ctx, remember);
    tab_edit(app, ctx);
    app.delivery.workspace.pins(ctx);
    app.delivery.player.tick(ctx);
    app.delivery.proof.tick(ctx);
    cutout::show(app, ctx);
    app.delivery.clock.tick(ctx, app.session.active().map(|st| st.doc.id.0), app.session.active().and_then(|st| st.path.as_deref()));
    chrome::windows(&mut app.delivery, ctx);
    manage(app, ctx);
    migrate::show(app, ctx);
    let mut desk = std::mem::take(&mut app.delivery.desk);
    desk.tick(app, ctx);
    if app.delivery.dealer_open { desk.dealer_window(app, ctx); } else { app.delivery.dealer_selection = Default::default(); }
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
                if ui.button("设为 300 ppi · 保留像素尺寸").clicked() {
                    what = Some(5);
                }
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
                    && let Ok(files) = std::fs::read_dir(Path::new(&d.dirs[1]).join(day))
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
    if d.receipt_until.is_some() || !d.message.is_empty() {
        let mut visible = true;
        let note = egui::Window::new("交付记录").open(&mut visible).anchor(egui::Align2::RIGHT_TOP, [-18.0, 84.0]).resizable(false).collapsible(false).show(
            ctx,
            |ui| {
                if let Some(p) = d.receipt.clone().filter(|_| d.receipt_until.is_some()) {
                    ui.strong(p.file_name().unwrap_or_default().to_string_lossy().as_ref());
                    if let Ok(meta) = p.metadata() {
                        ui.label(format!(
                            "{}  ·  {}  ·  无个人元数据 · sRGB",
                            if meta.len() >= 1_048_576 {
                                format!("{:.2} MB", meta.len() as f64 / 1_048_576.)
                            } else {
                                format!("{:.1} KB", meta.len() as f64 / 1024.)
                            },
                            if d.quality == 0 { "PNG 无损".to_owned() } else { format!("JPEG {}", d.quality) }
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
                            d.renaming = true;
                            d.stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned()
                        }
                    });
                    if d.renaming {
                        ui.horizontal(|ui| {
                            ui.text_edit_singleline(&mut d.stem);
                            if ui.button("确定").clicked() {
                                match rename(&p, &d.stem) {
                                    Ok(new) => {
                                        let _ = d.proof.floating(&new);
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
        app.delivery.message = if action == 5 {
            app.run("image.imageSize", json!({"resolution":300,"resample":"none"})).map(|_| ())
        } else if action == 4 {
            app.delivery.visible = false;
            app.run("layer.studioMix", json!({"create":true,"values":[0,0,0,0,0,0,0,0,0]}))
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
    fn noise(&mut self, ui: &mut egui::Ui) {
        use std::{
            io::Write,
            process::{Command, Stdio},
        };
        ui.strong("环境声 · 本地合成");
        let mut change = false;
        ui.horizontal_wrapped(|ui| {
            for (name, mix) in [("雨夜",[0.06,0.38,0.]),("海岸",[0.,0.08,0.42]),("专注",[0.18,0.12,0.])] {
                if ui.selectable_label(self.gains == mix, name).clicked() {
                    self.gains = mix;
                    change = true;
                }
            }
        });
        ui.separator();
        for (gain, label) in self.gains.iter_mut().zip(["白噪音", "细雨", "潮声"]) {
            ui.horizontal(|ui| {
                ui.label(label);
                ui.spacing_mut().slider_width = (ui.available_width() - 55.).clamp(60., 210.);
                change |= ui.add(egui::Slider::new(gain, 0.0..=1.0).show_value(false)).changed();
                ui.monospace(format!("{:3.0}%", *gain * 100.));
            });
        }
        ui.separator();
        let silent = self.gains == [0.; 3];
        if ui.button(if silent { "恢复播放" } else { "全部静音" }).clicked() {
            if silent && self.muted_mix == [0.; 3] {
                self.muted_mix = [0.06, 0.38, 0.];
            }
            std::mem::swap(&mut self.gains, &mut self.muted_mix);
            if !silent { self.gains = [0.; 3]; }
            change = true;
        }
        if !change {
            return;
        }
        if self.gains == [0.; 3] {
            if let Some(mut child) = self.ambience.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            return;
        }
        if self.ambience.is_none() {
            self.ambience = std::env::current_exe().and_then(|exe| Command::new(exe.with_file_name("ambience")).stdin(Stdio::piped()).spawn()).ok();
        }
        let [a, b, c] = self.gains;
        if !self.ambience.as_mut().and_then(|v| v.stdin.as_mut()).is_some_and(|stream| writeln!(stream, "{a} {b} {c}").is_ok()) {
            self.message = "未能启动本地音频".into();
            self.gains = [0.; 3];
            self.ambience = None;
        }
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
    egui::Window::new("面板布局").collapsible(false).default_size(egui::vec2(498., 520.)).open(&mut keep).show(ctx, |ui| {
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
        if matches!(id, "studioPerspective" | "studioPhoto" | "studioLocal") {
            let mut state = std::mem::take(&mut app.delivery.surfaces);
            egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| state.panel(app, ui, id));
            app.delivery.surfaces = state;
            return;
        }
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
                "studioMusic" => d.player.show(ui),
                "studioFilters" => live::panel(app, ui),
                "studioProof" => app.delivery.proof.edit(ui),
                "studioSound" => d.noise(ui),
                "studioWords" => {
                    if let Some(p) = d.ocr.show(ui, app.session.active().map(|st| (st.doc.as_ref(), st.revision))) {
                        app.delivery.message = if p.is_null() {
                            ocr::start(app)
                        } else {
                            app.run("type.create", p).map(|_| {
                                if let Some(st) = app.session.active() {
                                    app.delivery.ocr.accept_revision(st.doc.id.0, st.revision);
                                }
                            })
                        }
                        .err()
                        .unwrap_or_default();
                    }
                }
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
    let (w, h) = image::image_dimensions(&path).map_err(|e| e.to_string())?;
    if u64::from(w) * u64::from(h) > 64_000_000 {
        return Err("请先缩小参考图".into());
    }
    let pic = image::open(&path).map_err(|e| e.to_string())?.to_rgba8();
    Ok(Some((path.file_name().unwrap_or_default().to_string_lossy().into_owned(), bounded(&pic))))
}

struct TabEdit {
    id: photocraft_doc::DocId,
    path: String,
    stem: String,
    error: String,
    first: bool,
}

fn tab_edit(app: &mut PhotocraftApp, ctx: &egui::Context) {
    if let Some((id, path)) = ctx.data_mut(|d| d.remove_temp::<(u64, String)>(egui::Id::unique("fox-tab-rename"))) {
        let stem = Path::new(&path).file_stem().unwrap_or_default().to_string_lossy().into_owned();
        app.delivery.tab_edit = Some(TabEdit { id: photocraft_doc::DocId(id), path, stem, error: String::new(), first: true });
    }
    let Some(mut edit) = app.delivery.tab_edit.take() else { return };
    if !app.session.active().is_some_and(|s| s.doc.id == edit.id && s.path.as_ref() == Some(&edit.path)) {
        return;
    }
    let src = Path::new(&edit.path);
    let mut accept = false;
    let mut cancel = false;
    let en = crate::i18n::current().code() == "en";
    egui::Modal::new(egui::Id::unique("fox-rename-dialog")).show(ctx, |ui| {
        ui.heading(if en { "Rename file" } else { "重命名文件" });
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut edit.stem).desired_width(280.));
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
            ui.label(format!(".{}", src.extension().unwrap_or_default().to_string_lossy()));
        });
        if !edit.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &edit.error);
        }
        ui.horizontal(|ui| {
            cancel = ui.button(if en { "Cancel" } else { "取消" }).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
            accept = ui.button(if en { "Rename" } else { "重命名" }).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter));
        });
    });
    if cancel {
        return;
    }
    if accept && crate::jobs_ui::save_progress(app, edit.id).is_none() {
        let name = edit.stem.trim();
        let name = if Path::new(name).extension().zip(src.extension()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b)) {
            Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or(name)
        } else {
            name
        };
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
