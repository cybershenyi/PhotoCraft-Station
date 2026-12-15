//! Native desktop hand-off. Export uses the application's exclusive writer.
//! A delivery never replaces a file and never closes on a warning.
use super::*;
mod desk;
mod ocr;
mod roles;
pub(crate) mod workspace;
use std::{collections::HashMap, io::Read, path::Path};
#[derive(Default)]
pub(crate) struct Delivery {
    workspace: workspace::Workspace,
    mix: bool,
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
    day: String,
    editing: Option<usize>,
    text_count: Option<usize>,
    archives: Vec<PathBuf>,

    sources: HashMap<u64, &'static str>,
    receipt: Option<PathBuf>,
    archive: Option<PathBuf>,
    quality: u8,
    jpeg: u8,
    renaming: bool,
    stem: String,
    message: String,
    dirs: [String; 2],
    initialized: bool,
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
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/Application Support/PhotoCraft Studio"))
}
fn today() -> Result<String, String> {
    let output = std::process::Command::new("/bin/date").arg("+%Y-%m-%d").output().map_err(|e| e.to_string())?;
    let date = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if !output.status.success() || date.len() != 10 {
        return Err("日期读取失败".into());
    }
    Ok(date)
}
fn initialize(app: &mut PhotocraftApp) {
    let d = &mut app.delivery;
    if !d.initialized {
        d.initialized = true;
        d.workspace.load();
        d.jpeg = std::fs::read_to_string(config().join("jpeg-quality")).ok().and_then(|s| s.parse::<u8>().ok()).unwrap_or(92).clamp(1, 100);
        d.bills = std::fs::read(config().join("ledger.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let root = PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Pictures/PhotoCraft Studio");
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
        app.delivery.archive = Some(archive.clone());
        if !warnings.is_empty() {
            return Err(format!("归档有警告，保留工程 · {}", warnings.join(" / ")));
        }
        saved = Some(archive);
    }
    let fields = json!({"format":ext,"quality":app.delivery.jpeg,"metadata":"none","embedProfile":true,"profile":"srgb","scale":100.0});
    let fields = fields.as_object().ok_or("导出参数无效")?;
    let source = source_document(app, fields)?;
    let profile = effective_source_profile(app, &source);
    let result = write_export_file(app, &source, fields, image.to_str().ok_or("无效路径")?, &profile, true)?;
    app.delivery.receipt = Some(image);
    app.delivery.quality = if ext == "jpg" { app.delivery.jpeg } else { 0 };
    app.delivery.renaming = false;
    // JPEG quality is explicit in this workflow. All unexpected warnings keep the source open.
    if result["warnings"].as_array().is_some_and(|v| v.iter().any(|w| ext != "jpg" || w.as_str() != Some("lossy compression"))) {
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
                    app.delivery.visible = !app.delivery.visible || app.delivery.screen != 0;
                    app.delivery.screen = 0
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
    let _ = std::process::Command::new("/usr/bin/open").arg(path).spawn();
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
pub(crate) fn show(app: &mut PhotocraftApp, ctx: &egui::Context) {
    initialize(app);
    app.delivery.workspace.pins(ctx);
    let mut what = std::mem::take(&mut app.delivery.mix).then_some(4);
    let d = &mut app.delivery;
    let mut scan = None;
    let mut reopen = None;
    let mut review = None;
    let mut mode = None;
    if let Some(end) = d.expiry {
        if std::time::Instant::now() >= end {
            d.message = "专注时间结束，休息一下".into();
            d.expiry = None;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
    }
    let mut visible = d.visible;
    let title = ["工作台", "交付设置", "发牌手", "计时与记账", "整理图层", "大爆炸 · 本地识字"][d.screen];
    egui::Window::new(title)
        .id(egui::Id::unique("studio-tools"))
        .open(&mut visible)
        .default_width(495.)
        .default_height(460.)
        .resizable(true)
        .vscroll(true)
        .show(ctx, |ui| {
            if d.screen != 0 && ui.small_button("返回工作台").clicked() {
                d.screen = 0;
            }
            if d.screen == 0 {
                ui.horizontal(|ui| {
                    ui.strong("PhotoCraft Studio");
                    ui.weak(env!("PC_LAB_DATE"));
                    if ui.button("浅色").clicked() {
                        mode = Some(crate::theme::AppTheme::studio_light())
                    }
                    if ui.button("深色").clicked() {
                        mode = Some(crate::theme::AppTheme::studio())
                    }
                });
                ui.add_space(5.);
                ui.horizontal_wrapped(|ui| {
                    for (idx, label) in ["工作台", "交付", "发牌手", "计时", "整理", "识字"].iter().enumerate() {
                        ui.selectable_value(&mut d.screen, idx, *label);
                    }
                });
                ui.separator();
            }
            if d.screen == 0 {
                ui.heading("自动布局   Shift + A");
                ui.label("选中多个图层或文字与圆角矩形，在图层面板右键创建。");
                ui.label("在属性中切换方向、间距、内边距和对齐点。");
                ui.add_space(10.);
                ui.horizontal(|ui| {
                    if ui.button("新建白色画布").clicked() {
                        what = Some(2)
                    }
                    if ui.button("试用四行布局").clicked() {
                        what = Some(3)
                    }
                });
                if ui.add_enabled(app.session.active().is_some(), egui::Button::new("创建调色大师  ·  属性面板")).clicked() {
                    what = Some(4)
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
                ui.add_space(10.);
                ui.label("F8 工作台   ·   F10 保存导出关闭   ·   F12 快速导出");
                ui.separator();
                ui.weak("PhotoCraft Studio   /   0.1   ·   PhotoCraft 0.24.6");
                ui.collapsing("更新记录  ·  Release notes", |ui| {
                    ui.label("自动布局与自适应按钮，组透明度选区，中西文间距和按源格式交付。");
                    ui.label("Auto layout and adaptive buttons, group alpha selection, mixed-script spacing and source-aware export.");
                });
                return;
            }
            if d.screen == 5 {
                scan = d.ocr.show(ui, app.session.active().map(|st| (st.doc.as_ref(), st.revision)));
                return;
            }
            if d.screen == 4 {
                review = d.desk.review(ui, app.session.active().map(|st| (st.doc.as_ref(), st.revision)));
                return;
            }
            if d.screen == 2 {
                d.desk.show(ui);
                return;
            }
            if d.screen == 3 {
                if let Some(end) = d.expiry {
                    let left = end.saturating_duration_since(std::time::Instant::now()).as_secs();
                    ui.heading(format!("{:02} ∶ {:02}", left / 60, left % 60));
                    if ui.button("停止").clicked() {
                        d.expiry = None;
                    }
                } else if ui.button("开始 25 分钟专注").clicked() {
                    d.expiry = Some(std::time::Instant::now() + std::time::Duration::from_secs(1500));
                }
                ui.separator();
                d.ledger(ui);
                ui.separator();
                d.noise(ui);
                return;
            }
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
                ui.text_edit_singleline(&mut d.dirs[i]);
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
    if let Some(m) = mode {
        app.set_theme(ctx, m);
    }
    let d = &mut app.delivery;
    if d.receipt.is_some() || !d.message.is_empty() {
        let mut visible = true;
        egui::Window::new("交付记录").open(&mut visible).anchor(egui::Align2::RIGHT_TOP, [-18.0, 84.0]).resizable(false).collapsible(false).show(ctx, |ui| {
            if let Some(p) = d.receipt.clone() {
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
                                    d.receipt = Some(new);
                                    d.renaming = false;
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
        });
        if !visible {
            d.receipt = None;
            d.message.clear()
        }
    }
    if let Some(path) = app.delivery.desk.place.take() {
        if app.session.active().is_none() {
            app.delivery.message = "请先打开文档".into()
        } else if path.parent() == Some(config().join("Candidates").as_path()) && path.is_file() && !path.is_symlink() {
            match app.run("file.placeEmbedded", json!({"path":path})) {
                Ok(_) => app.delivery.visible = false,
                Err(e) => app.delivery.message = e,
            }
        } else {
            app.delivery.message = "候选文件不可用".into()
        }
    }
    if app.delivery.desk.crop {
        app.delivery.desk.crop = false;
        match extract_region(app) {
            Ok(bytes) => {
                let desk = &mut app.delivery.desk;
                desk.submit(desk.index, false, Some(bytes));
            }
            Err(e) => app.delivery.message = e,
        }
    }
    if let Some(p) = scan {
        app.delivery.message = if p.is_null() { ocr::start(app) } else { app.run("type.create", p).map(|_| ()) }.err().unwrap_or_default();
    }
    if let Some(p) = review {
        app.delivery.message = app.run("layer.reviewNames", p).err().unwrap_or_else(|| "已应用图层名称".into());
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

fn extract_region(app: &PhotocraftApp) -> Result<(Vec<u8>, String), String> {
    let st = app.session.active().ok_or("请先打开文档")?;
    let doc = &st.doc;
    let r = doc.selection.as_ref().ok_or("请先建立选区")?.content_bounds().intersect(&doc.bounds());
    if r.is_empty() {
        return Err("选区为空".into());
    }
    if u64::from(doc.size.width) * u64::from(doc.size.height) > 32000000 {
        return Err("选区快照暂限 3200 万像素内的画布".into());
    }
    let fields = json!({"format":"png","metadata":"none","profile":"srgb","scale":100});
    let fields = fields.as_object().ok_or("缺少参数")?;
    let out = export_for_encoding(doc, fields, None, &effective_source_profile(app, doc))?;
    let (bytes, _) = app.services.export.as_ref().ok_or("缺少编码器")?(&out, "selection.png", &settings(fields))?;
    let image = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
    let clipped = image.crop_imm(r.x0 as u32, r.y0 as u32, r.width() as u32, r.height() as u32);
    let mut dest = std::io::Cursor::new(Vec::new());
    clipped.write_to(&mut dest, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok((dest.into_inner(), format!("文档 {} v{}  ({}, {})  {}×{}", doc.id.0, st.revision, r.x0, r.y0, r.width(), r.height())))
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
        for (gain, label) in self.gains.iter_mut().zip(["白噪音", "细雨", "潮声"]) {
            change |= ui.add(egui::Slider::new(gain, 0.0..=1.0).text(label)).changed();
        }
        if ui.button("全部静音").clicked() {
            self.gains = [0.; 3];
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
