//! Studio chrome uses the shell's theme and preference store.
use super::*;
use egui::{Button, Color32, RichText, Ui, vec2};
use std::time::{Duration, Instant};

pub(super) fn primary<'a>(text: &str, dark: bool) -> Button<'a> {
    let fill = if dark { Color32::from_rgb(0, 103, 186) } else { Color32::from_rgb(0, 99, 181) };
    Button::new(RichText::new(text.to_owned()).strong().color(Color32::WHITE)).fill(fill).min_size(vec2(74., 26.))
}
#[derive(Default)]
pub(crate) struct Appearance {
    pub(crate) theme: Option<crate::theme::AppTheme>,
    pub(crate) prefs: Option<(&'static str, &'static str)>,
}
pub(super) fn toolbar(ui: &mut Ui) {
    let v = ui.visuals_mut();
    v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.hovered.weak_bg_fill = v.text_color().gamma_multiply(0.11);
    // egui also uses selection.stroke.color for selected captions and glyphs.
    v.selection.bg_fill = if v.dark_mode { Color32::from_rgb(0, 86, 155) } else { Color32::from_rgb(202, 229, 255) };
    v.selection.stroke = egui::Stroke::new(0., if v.dark_mode { Color32::WHITE } else { Color32::from_rgb(10, 48, 83) });
    v.widgets.active.weak_bg_fill = v.selection.bg_fill;
    for state in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        state.bg_stroke = egui::Stroke::NONE;
        state.expansion = 0.;
    }
}
fn flag(ui: &Ui, rect: egui::Rect, code: &str) {
    let p = ui.painter();
    let at = |x: f32, y: f32| rect.min + vec2(x * rect.width(), y * rect.height());
    let red = Color32::from_rgb(221, 42, 50);
    if code == "en" {
        p.rect_filled(rect, 1., Color32::WHITE);
        for i in (0..13).step_by(2) {
            p.rect_filled(egui::Rect::from_min_max(at(0., i as f32 / 13.), at(1., (i + 1) as f32 / 13.)), 0., red);
        }
        p.rect_filled(egui::Rect::from_min_max(rect.min, at(0.45, 0.54)), 0., Color32::from_rgb(40, 61, 136));
        for i in 0..3 {
            for j in 0..2 {
                p.circle_filled(at(0.09 + i as f32 * 0.13, 0.16 + j as f32 * 0.21), 0.55, Color32::WHITE);
            }
        }
    } else {
        p.rect_filled(rect, 1., red);
        for (x, y, r) in [(0.23, 0.32, 0.21), (0.43, 0.11, 0.06), (0.51, 0.25, 0.06), (0.51, 0.41, 0.06), (0.43, 0.55, 0.06)] {
            let pts = (0..5)
                .map(|i| {
                    let a = i as f32 * std::f32::consts::TAU / 5.;
                    at(x, y) + vec2(a.sin(), -a.cos()) * rect.height() * r
                })
                .collect::<Vec<_>>();
            for i in 0..5 {
                p.add(egui::Shape::convex_polygon(vec![at(x, y), pts[i], pts[(i + 2) % 5]], Color32::YELLOW, egui::Stroke::NONE));
            }
        }
    }
}
pub(crate) fn appearance(display: &str, current: &crate::theme::AppTheme, ui: &mut Ui) -> Appearance {
    use crate::theme::AppTheme;
    let mut prefs = None;
    let mut theme = None;

    ui.spacing_mut().button_padding = vec2(5., 2.);
    let zoom = if display == "auto" { "100%".to_owned() } else { format!("{display}%") };
    let lang = crate::i18n::current().code();
    ui.horizontal_wrapped(|ui| {
        toolbar(ui);
        ui.spacing_mut().item_spacing.x = 5.;
        ui.menu_button(zoom, |ui| {
            ui.strong("界面缩放");
            for v in ["auto", "75", "80", "85", "90", "95", "100", "105", "110", "115", "120", "125", "150", "175", "200", "250", "300"] {
                if ui.selectable_label(display == v, if v == "auto" { "跟随系统".into() } else { format!("{v}%") }).clicked() {
                    prefs = Some(("interface.uiScale", v));
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text("界面缩放");
        ui.menu_button("主题", |ui| {
            for (name, choice) in [
                ("深灰", AppTheme::pro()),
                ("中灰", AppTheme::pro_medium()),
                ("浅灰", AppTheme::pro_light_gray()),
                ("亮白", AppTheme::pro_light()),
                ("工作室 · 深", AppTheme::studio()),
                ("工作室 · 浅", AppTheme::studio_light()),
                ("柔和 · 深", AppTheme::soft_dark()),
                ("柔和 · 浅", AppTheme::soft_light()),
            ] {
                if ui.selectable_label(current.id() == choice.id() && current.is_dark() == choice.is_dark(), name).clicked() {
                    theme = Some(choice);
                    ui.close();
                }
            }
        });
        if matches!(lang, "en" | "zh-hans") {
            ui.add_space(8.);
            ui.spacing_mut().item_spacing.x = 0.;
            ui.spacing_mut().button_padding.x = 3.;
            let (rect, _) = ui.allocate_exact_size(vec2(19., 13.), egui::Sense::hover());
            flag(ui, rect, lang);
        }
        ui.menu_button(
            match lang {
                "zh-hans" => "简中",
                "zh-hant" => "繁中",
                "en" => "EN",
                other => other,
            },
            |ui| {
                ui.strong("主界面语言");
                for (id, label) in [
                    ("auto", "跟随系统"),
                    ("zh-hans", "简体中文"),
                    ("zh-hant", "繁體中文"),
                    ("en", "English"),
                    ("ja", "日本語"),
                    ("ko", "한국어"),
                    ("fr", "Français"),
                    ("de", "Deutsch"),
                    ("it", "Italiano"),
                    ("es", "Español"),
                    ("pt-br", "Português"),
                    ("ru", "Русский"),
                    ("tr", "Türkçe"),
                    ("ar", "العربية"),
                ] {
                    let row = ui.selectable_label(lang == id, if matches!(id, "en" | "zh-hans") { format!("       {label}") } else { label.to_owned() });
                    if matches!(id, "en" | "zh-hans") {
                        flag(ui, egui::Rect::from_center_size(row.rect.left_center() + vec2(14., 0.), vec2(18., 12.)), id);
                    }
                    if row.clicked() {
                        prefs = Some(("interface.language", id));
                        ui.close();
                    }
                }
            },
        )
        .response
        .on_hover_text("主界面语言 / Language");
    });
    Appearance { prefs, theme }
}
#[derive(Default)]
pub(super) struct Clock {
    elapsed: HashMap<u64, Duration>,
    last: Option<(u64, Instant)>,
    previous: HashMap<String, u64>,
    active: HashMap<u64, (String, u64)>,
    loaded: bool,
    dirty: bool,
    flush: Option<Instant>,
    paused: bool,
    laps: Vec<(u64, String, Duration)>,
    pub(super) noise: bool,
    pub(super) timer: bool,
    pub(super) shortcuts: bool,
}
fn time(d: Duration) -> String {
    let t = d.as_secs();
    format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}
impl Clock {
    fn save(&mut self) {
        if !self.dirty {
            return;
        }
        let path = config().join("durations.json");
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        if std::fs::create_dir_all(config())
            .and_then(|_| std::fs::write(&temp, json!(self.previous).to_string()))
            .and_then(|_| std::fs::rename(temp, path))
            .is_ok()
        {
            self.dirty = false;
        }
        self.flush = Some(Instant::now());
    }
    pub(super) fn archive(&mut self, id: u64, path: &Path) {
        let previous = self.active.get(&id).map_or(0, |a| a.1);
        let elapsed = self.elapsed.get(&id).map_or(0, Duration::as_secs);
        self.previous.insert(path.to_string_lossy().into_owned(), previous.saturating_add(elapsed));
        self.dirty = true;
        self.save();
    }
    pub(super) fn tick(&mut self, ctx: &egui::Context, doc: Option<u64>, path: Option<&str>) {
        if !self.loaded {
            self.previous = std::fs::read(config().join("durations.json")).ok().and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default();
            self.loaded = true;
        }
        if let (Some(id), Some(file)) = (doc, path)
            && self.active.get(&id).is_none_or(|v| v.0 != file)
        {
            self.active.insert(id, (file.into(), self.previous.get(file).copied().unwrap_or(0)));
        }
        let now = Instant::now();
        if let Some((id, then)) = self.last.take() {
            let delta = now.saturating_duration_since(then);
            if delta < Duration::from_secs(3) {
                let value = self.elapsed.entry(id).or_default();
                let old = value.as_secs();
                *value += delta;
                if value.as_secs() != old
                    && let Some((file, base)) = self.active.get(&id)
                {
                    self.previous.insert(file.clone(), base.saturating_add(value.as_secs()));
                    self.dirty = true;
                }
            }
        }
        if self.dirty && (self.flush.is_none_or(|t| t.elapsed().as_secs() >= 10) || self.paused || doc.is_none()) {
            self.save();
        }
        if let Some(id) = doc
            && !self.paused
            && ctx.input(|i| i.focused)
        {
            self.last = Some((id, now));
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }
}
impl Drop for Clock {
    fn drop(&mut self) {
        self.save();
    }
}
pub(crate) fn status(app: &mut PhotocraftApp, ui: &mut Ui, bar_width: f32) {
    let Some(st) = app.session.active() else { return };
    let id = st.doc.id.0;
    let name = st.doc.name.clone();
    let mut panel = None;
    let d = &mut app.delivery;
    let clock = &mut d.clock;
    let elapsed = *clock.elapsed.get(&id).unwrap_or(&Duration::ZERO);
    let compact = bar_width < 1320.;
    let mini = bar_width < 1210.;
    let anchor = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = if compact { 2. } else { 5. };
        ui.spacing_mut().button_padding = vec2(5., 1.);
        let t = if clock.paused { "暂停" } else { "编辑" };
        let before = Duration::from_secs(clock.active.get(&id).map_or(0, |v| v.1));
        let total = before.saturating_add(elapsed);
        if ui
            .selectable_label(clock.paused, RichText::new(format!("{t}  {}", time(total))).monospace())
            .on_hover_text(format!("上次累计  {}\n本次编辑  {}\n合计  {}\n点击暂停或恢复", time(before), time(elapsed), time(total)))
            .clicked()
        {
            clock.paused = !clock.paused
        }
        if mini {
            ui.menu_button("更多", |ui| {
                if ui.button("打点").clicked() {
                    clock.laps.push((id, name.clone(), elapsed));
                    ui.close();
                }
                for (title, id) in [("记账", "studioLedger"), ("番茄钟", "studioTimer"), ("白噪音", "studioSound"), ("在线音乐", "studioMusic")] {
                    if ui.button(title).clicked() {
                        panel = Some(id);
                        ui.close();
                    }
                }
                if ui.button("快捷键").clicked() {
                    clock.shortcuts = !clock.shortcuts;
                    ui.close();
                }
            });
            return;
        }
        if ui.button("打点").clicked() {
            clock.laps.push((id, name.clone(), elapsed));
        }
        if !clock.laps.is_empty() && ui.button("↶").on_hover_text("撤销最后一次打点").clicked() {
            clock.laps.pop();
        }
        if ui.selectable_label(d.visible && d.screen == 3, "记账").clicked() {
            panel = Some("studioLedger");
            if d.editing.is_none() {
                d.task = name.clone();
                d.minutes = elapsed.as_secs().div_ceil(60).clamp(1, 1440) as u32;
            }
        }
        let label = d.expiry.map(|end| time(end.saturating_duration_since(Instant::now()))).unwrap_or_else(|| "番茄钟".to_owned());
        if ui.selectable_label(clock.timer || d.expiry.is_some(), label).clicked() {
            panel = Some("studioTimer");
        }
        if ui.selectable_label(clock.noise || d.ambience.is_some(), "白噪音").clicked() {
            panel = Some("studioSound");
        }
        if ui.button("在线音乐").clicked() {
            panel = Some("studioMusic");
        }
        if !compact && ui.selectable_label(clock.shortcuts, "快捷键").clicked() {
            clock.shortcuts = !clock.shortcuts;
        }
    });
    if let Some(id) = panel {
        let mut button = anchor.response.rect;
        if let Some(pos) = ui.ctx().pointer_interact_pos() {
            button.set_center(egui::pos2(pos.x, button.center().y));
        }
        if let Err(e) = crate::panel_docking::toggle_at_status(app, id, button, ui.ctx().content_rect()) {
            app.delivery.message = e;
        }
    }
}
pub(super) fn windows(d: &mut Delivery, ctx: &egui::Context) {
    if d.clock.shortcuts {
        egui::Window::new("常用快捷键").open(&mut d.clock.shortcuts).resizable(false).show(ctx, |ui| {
            for (cmd, key) in [
                ("自动布局", "Shift + A"),
                ("自由变换", "⌘ T"),
                ("复制到新图层", "⌘ J"),
                ("取消选择", "⌘ D"),
                ("交付设置", "F8"),
                ("保存、导出并关闭", "F10"),
                ("快速导出", "F12"),
                ("关闭大图预览", "空格 / Esc"),
            ] {
                ui.horizontal(|ui| {
                    ui.add_sized([170., 20.], egui::Label::new(cmd));
                    ui.strong(key);
                });
            }
        });
    }
}
pub(super) fn history(d: &mut Delivery, ui: &mut Ui) {
    if !d.clock.laps.is_empty() {
        ui.collapsing(format!("打点记录  ·  {}", d.clock.laps.len()), |ui| {
            for (_, name, t) in d.clock.laps.iter().rev() {
                ui.horizontal(|ui| {
                    ui.monospace(time(*t));
                    ui.label(name);
                });
            }
            if ui.button("复制全部记录").clicked() {
                ui.ctx().copy_text(d.clock.laps.iter().map(|(_, name, t)| format!("{}  {name}", time(*t))).collect::<Vec<_>>().join("\n"));
            }
        });
    }
}
pub(crate) fn home(app: &mut PhotocraftApp, ui: &mut Ui) {
    initialize(app);
    let mut command = None;
    let scale = app.session.prefs().interface.ui_scale.name();
    let theme = app.ui.theme.clone();
    let mut appearance_change = Appearance::default();
    let mut create = false;
    let mut paste = false;
    let mut browse = None;
    let mut choose = false;
    let mut today_view = false;
    let mut remove = None;
    let d = &mut app.delivery;
    let colors = crate::theme::Tokens::get(ui.ctx());
    let recent = if app.session.prefs().interface.show_home_recent_files { app.ui.recent_files.iter().take(24).cloned().collect::<Vec<_>>() } else { vec![] };
    let width = (ui.available_width().min(1130.) - 32.).max(80.);
    let offset = ((ui.available_width() - width) * 0.5).max(0.);
    let top = if recent.is_empty() && !d.library.active() { (ui.available_height() * 0.09).min(76.) } else { (ui.available_height() * 0.055).clamp(20., 54.) };
    let mut recent_action = None;
    let mut back = false;
    // Keep the settings in the viewport header, outside the centered project scroller.
    ui.add_space(10.);
    ui.horizontal_top(|ui| {
        ui.add_space(10.);
        if !app.session.documents().is_empty() {
            let button = Button::new(RichText::new("   返回画布").strong())
                .min_size(vec2(100., 28.)).corner_radius(14.);
            let r = ui.add(button).on_hover_text("返回画布  Esc");
            let center = r.rect.left_center() + vec2(14., 0.);
            let pen = egui::Stroke::new(1.6, ui.style().interact(&r).text_color());
            for end in [vec2(1., -5.), vec2(1., 5.), vec2(6., 0.)] {
                ui.painter().line_segment([center - vec2(4., 0.), center + end], pen);
            }
            back = r.clicked();
        }
        let room = (ui.available_width() - 14.).max(1.);
        let gap = (room - d.home.controls_width - 1.).max(0.);
        let start = ui.cursor().min + vec2(if d.home.controls_width > 0. {gap} else {0.}, 0.);
        let bounds = egui::Rect::from_min_size(start, vec2(room, 28.));
        let controls = ui.scope_builder(egui::UiBuilder::new().max_rect(bounds)
            .layout(egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true)), |ui| {
            if ui.button("快捷键").clicked() {
                command = Some("edit.keyboardShortcuts");
            }
            if ui.button("面板布局").clicked() { d.manage = true; }
            if ui.button("暂存盘").clicked() {
                command = Some("edit.preferences.scratchDisks");
            }
            d.home.scratch.show(ui);
            ui.separator();
            ui.label("UI 缩放");
            appearance_change = appearance(scale, &theme, ui);
        });
        let actual = controls.response.rect.width();
        if (actual - d.home.controls_width).abs() > 0.5 {
            d.home.controls_width = actual;
            ui.ctx().request_discard("align welcome controls");
        }
    });
    egui::ScrollArea::vertical().id_salt("studio-welcome").show(ui, |ui| {
        ui.add_space(top);
        ui.horizontal_top(|ui| {
            ui.add_space(offset);
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.horizontal_wrapped(|ui| {
                    if d.home.logo.is_none()
                        && let Ok(im) = image::load_from_memory(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/app-icon/studio-fox.png")))
                    {
                        d.home.logo = Some(pixels::texture(ui.ctx(), "PhotoCraft", &im.to_rgba8()));
                    }
                    if let Some(tex) = &d.home.logo {
                        ui.image((tex.id(), vec2(86., 86.)));
                    }
                    ui.add_space(10.);
                    ui.vertical(|ui| {
                        ui.add_space(5.);
                        ui.label(RichText::new("PhotoCraft Station").size(32.).strong());
                        ui.add_space(2.);
                        ui.horizontal_wrapped(|ui| {
                            ui.weak(format!("PhotoCraft Station 0.3.0    ·    构建时间 {}    ·", env!("PC_LAB_DATE")));
                            ui.hyperlink_to("我的项目", "https://github.com/cybershenyi?tab=repositories");
                        });
                    });
                });
                ui.add_space(22.);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.;
                    create = ui.add_sized([135., 36.], primary("新建…", colors.dark)).clicked();
                    paste = ui.add_sized([135., 36.], Button::new("剪贴板")).clicked();
                    if ui.add_sized([135., 36.], Button::new("打开…")).clicked() {
                        browse = Some(PathBuf::new());
                    }
                    ui.add_space(12.);
                    ui.weak("也可以将照片或 PSD 拖到此处");
                });
                ui.add_space(18.);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("交付设置").clicked() {
                        d.screen = 1;
                        d.visible = true;
                    }
                    today_view = ui.button("今日归档").clicked();
                    ui.separator();
                    ui.label("常用文件夹");
                    choose = ui.button("＋ 固定").clicked();
                    for (n, folder) in d.folders.iter().enumerate() {
                        let name = folder.file_name().unwrap_or_default().to_string_lossy();
                        let r = ui.button(name.as_ref()).on_hover_text(folder.display().to_string());
                        if r.clicked() {
                            browse = Some(folder.clone());
                        }
                        r.context_menu(|ui| {
                            if ui.button("在访达中显示").clicked() {
                                open(folder);
                                ui.close();
                            }
                            if ui.button("取消固定").clicked() {
                                remove = Some(n);
                                ui.close();
                            }
                        });
                    }
                });
                ui.add_space(16.);
                if d.library.active() {
                    let current = app.session.documents().iter().filter_map(|st| st.path.clone()).collect::<Vec<_>>();
                    let files = d.library.view(ui, &current);
                    recent_action = d.home.grid(ui, &files, true);
                } else if !recent.is_empty() {
                    ui.separator();
                    ui.add_space(10.);
                    ui.label(RichText::new("最近项目").size(17.).strong());
                    ui.add_space(10.);
                    recent_action = d.home.grid(ui, &recent, false);
                } else {
                    ui.collapsing("版本更新   ·   PhotoCraft Station 0.3", |ui| {
                        ui.label("面板可拖放、浮动并保存布局。支持通道抠图、模型对比与选区返图。");
                    });
                }
            });
        });
    });
    if back {
        app.ui.chrome.home = None;
    }
    if choose || remove.is_some() {
        if let Some(i) = remove {
            d.folders.remove(i);
        }
        if choose
            && let Some(p) = rfd::FileDialog::new().pick_folder()
            && !d.folders.contains(&p)
        {
            d.folders.push(p);
        }
        if let Err(e) = std::fs::create_dir_all(config()).and_then(|_| std::fs::write(config().join("pinned-folders.json"), json!(d.folders).to_string())) {
            d.message = e.to_string();
        }
    }
    if today_view && let Ok(day) = today() {
        let date = Path::new(&d.dirs[1]).join(day);
        if date.is_dir() {
            browse = Some(date);
        } else {
            d.message = "今天还没有归档".into();
        }
    }
    if let Some(cmd) = command
        && let Err(e) = crate::menus::invoke(app, ui.ctx(), cmd, json!({}))
    {
        app.ui.status = e;
    }
    if let Some((key, value)) = appearance_change.prefs
        && let Err(e) = app.run("prefs.set", json!({"path":key,"value":value}))
    {
        app.ui.status = e;
    }
    if let Some(t) = appearance_change.theme {
        app.set_theme(ui.ctx(), t);
    }
    if let Some(action) = recent_action {
        crate::home_recent_ui::act(app, &action);
    }
    if create {
        crate::new_doc_ui::open(app);
    }
    if paste && let Err(e) = crate::menus::invoke(app, ui.ctx(), "edit.paste", json!({})) {
        app.delivery.message = e;
    }
    if let Some(folder) = browse {
        if folder.as_os_str().is_empty() {
            let _ = app.open_dialog_file();
        } else {
            app.delivery.library.scan(folder, ui.ctx());
        }
    }
}
#[derive(Default)]
struct ScratchMeter {
    dir: Option<PathBuf>,
    measured: Option<Instant>,
    space: Option<(u64, u64)>,
    pending: Option<std::sync::mpsc::Receiver<Option<(u64, u64)>>>,
}

impl ScratchMeter {
    fn show(&mut self, ui: &mut Ui) {
        use photocraft_raster::spill;
        let stats = spill::stats();
        if self.dir != stats.dir {
            *self = Self { dir: stats.dir, ..Default::default() };
        }
        let Some(dir) = self.dir.clone() else {
            ui.weak("未启用");
            return;
        };
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                result => {
                    self.space = result.ok().flatten();
                    self.pending = None;
                }
            }
        }
        if self.pending.is_none() && self.measured.is_none_or(|t| t.elapsed() >= Duration::from_secs(15)) {
            self.measured = Some(Instant::now());
            let (tx, rx) = std::sync::mpsc::channel();
            let path = dir.clone();
            let ctx = ui.ctx().clone();
            self.pending = Some(rx);
            let _ = std::thread::Builder::new().name("scratch-meter".into()).spawn(move || {
                let _ = tx.send(spill::scratch_volume_space(&path));
                ctx.request_repaint();
            });
        }
        ui.ctx().request_repaint_after(Duration::from_secs(15));
        let amount = |bytes: u64| if bytes >= 1_000_000_000 {
            format!("{:.1} GB", bytes as f64 / 1e9)
        } else {
            format!("{:.0} MB", bytes as f64 / 1e6)
        };
        if let Some((available, total)) = self.space {
            let used = total.saturating_sub(available) as f32 / total as f32;
            let color = if used >= 0.9 { ui.visuals().warn_fg_color } else { ui.visuals().hyperlink_color };
            ui.add(egui::ProgressBar::new(used).desired_width(90.).desired_height(8.).fill(color))
                .on_hover_text(format!("{}\n磁盘已用 {:.0}%", dir.display(), used * 100.));
            ui.label(format!("可用 {}", amount(available)));
        } else {
            ui.weak(if self.pending.is_some() { "读取中…" } else { "容量未知" }).on_hover_text(dir.display().to_string());
        }
    }
}

#[derive(Default)]
pub(super) struct Home {
    controls_width: f32,
    scratch: ScratchMeter,
    logo: Option<egui::TextureHandle>,
    files: HashMap<String, Option<egui::TextureHandle>>,
    pending: Option<(String, std::sync::mpsc::Receiver<Option<egui::ColorImage>>)>,
}
impl Home {
    fn grid(&mut self, ui: &mut Ui, paths: &[String], folder: bool) -> Option<craft::ui::shell::StartAction> {
        use craft::ui::shell::StartAction;
        self.files.retain(|k, _| paths.contains(k));
        if let Some((path, rx)) = &self.pending {
            match rx.try_recv() {
                Ok(pic) => {
                    self.files.insert(path.clone(), pic.map(|img| ui.ctx().load_texture("Recent", img, Default::default())));
                    self.pending = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.files.insert(path.clone(), None);
                    self.pending = None;
                }
                _ => {}
            }
        }
        if self.pending.is_none()
            && let Some(path) = paths.iter().find(|p| !self.files.contains_key(*p))
        {
            let (tx, rx) = std::sync::mpsc::channel();
            self.pending = Some((path.clone(), rx));
            let path = path.clone();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let img = std::fs::metadata(&path).ok().and_then(|m| crate::home_recent_ui::load_thumbnail_image_bounded(&path, m.len()));
                let _ = tx.send(img);
                ctx.request_repaint();
            });
        }
        let cols = ((ui.available_width() / 184.).floor() as usize).clamp(1, 6);
        let mut action = None;
        for row in paths.chunks(cols) {
            ui.columns(cols, |cells| {
                for (ui, path) in cells.iter_mut().zip(row) {
                    let file = PathBuf::from(path);
                    let title = file.file_name().unwrap_or_default().to_string_lossy();
                    let size = vec2(ui.available_width() - 4., 121.);
                    let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click());
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title.as_ref()));
                    let bg = if r.hovered() || r.has_focus() { ui.visuals().selection.bg_fill } else { ui.visuals().extreme_bg_color };
                    ui.painter().rect_filled(rect, 6., bg);
                    if let Some(Some(tex)) = self.files.get(path) {
                        let v = tex.size_vec2();
                        let image = egui::Rect::from_center_size(rect.center(), v * ((size.x - 14.) / v.x).min((size.y - 14.) / v.y));
                        ui.painter().image(tex.id(), image, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)), Color32::WHITE);
                    } else {
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            file.extension().unwrap_or_default().to_string_lossy().to_uppercase(),
                            egui::FontId::proportional(18.),
                            ui.visuals().text_color(),
                        );
                    }
                    if r.clicked() {
                        action = Some(StartAction::OpenRecent(file.clone()));
                    }
                    r.context_menu(|ui| {
                        if ui.button("在访达中显示").clicked() {
                            let _ = craft::platform::open::reveal(&file);
                            ui.close();
                        }
                        if !folder && ui.button("从最近项目移除").clicked() {
                            action = Some(StartAction::RemoveRecent(file.clone()));
                            ui.close();
                        }
                    });
                    r.on_hover_text(path);
                    if ui.add(egui::Label::new(title.as_ref()).truncate().sense(egui::Sense::click())).clicked() {
                        action = Some(StartAction::OpenRecent(file.clone()));
                    }
                    ui.add_space(15.);
                }
            });
        }
        action
    }
}

#[derive(Default)]
pub(super) struct Metrics {
    system: sysinfo::System,
    last: Option<Instant>,
    value: String,
}
pub(crate) fn metrics(app: &mut PhotocraftApp, ui:&mut Ui) {
    use sysinfo::{ProcessesToUpdate,ProcessRefreshKind};
    let m=&mut app.delivery.metrics;
    if m.last.is_none_or(|t| t.elapsed()>=Duration::from_millis(900)) {
        if let Ok(pid)=sysinfo::get_current_pid() {
            m.system.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]),false,ProcessRefreshKind::nothing().with_cpu().with_memory());
            if let Some(proc)=m.system.process(pid) {
                // Pad after the unit so the label stays next to its value.
                let cpu = format!("{:.1}%", proc.cpu_usage());
                let ram = format!("{:.0} MB", proc.memory() as f64 / 1048576.);
                m.value = format!("CPU {cpu:<7} RAM {ram:<8}");
            }
        }
        m.last=Some(Instant::now());
    }
    ui.ctx().request_repaint_after(Duration::from_secs(1));
    let size=app.session.active().and_then(|st|st.path.as_ref()).and_then(|p|std::fs::metadata(p).ok())
        .map(|f|if f.len()<1048576 {format!("{:.1} KB",f.len() as f64/1024.)} else {format!("{:.2} MB",f.len() as f64/1048576.)}).unwrap_or_else(||"—".into());
    ui.separator();
    ui.label(RichText::new(format!("文件 {size:<10} {:<24}",m.value)).monospace().size(11.5)).on_hover_text("磁盘文件大小 · PhotoCraft Station 进程 CPU 和常驻内存");
}
