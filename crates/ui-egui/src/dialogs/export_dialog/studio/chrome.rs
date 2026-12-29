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
    handoff: Option<egui::Pos2>,
    pub(crate) theme: Option<crate::theme::AppTheme>,
    pub(crate) prefs: Option<(&'static str, &'static str)>,
}
impl Appearance {
    pub(crate) fn apply(self, app: &mut PhotocraftApp, ctx: &egui::Context) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(anchor) = self.handoff.filter(|_| app.session.active().is_some()) {
            let en = crate::i18n::current().code() == "en";
            let msg = if app.control.is_none() {
                crate::prefs_ui::open_preferences(app, "integrations");
                if en { "Enable MCP in Settings first." } else { "请先在设置中启用 MCP" }
            } else if crate::control::handoff::copy(app) {
                if en { "Instructions copied. Paste into Codex, Claude Code or another AI chat." }
                else { "已复制连接指令，可直接粘贴到 Codex、Claude Code 等 AI 工具的对话框中。" }
            } else if en { "Copy failed. Please try again." } else { "复制失败，请重试。" };
            ctx.data_mut(|data| data.insert_temp(egui::Id::unique("pcs-copy-feedback"), (Instant::now(), msg.to_owned(), anchor)));
            ctx.request_repaint();
        }
        if let Some((key, value)) = self.prefs {
            match app.run("prefs.set", json!({"values": {(key): value}})) {
                Ok(_) => {
                    if key == "interface.language" {
                        crate::i18n::set_context_language(ctx, &app.session.prefs().interface.language);
                    }
                    ctx.request_repaint();
                }
                Err(error) => app.ui.status = error,
            }
        }
        if let Some(theme) = self.theme {
            app.set_theme(ctx, theme);
        }
    }
}

pub(crate) fn language_popup(host: &'static str) -> egui::Id {
    egui::Id::unique(("station-language", host))
}

pub(crate) fn appearance_open(ctx: &egui::Context, host: &'static str) -> bool {
    [language_popup(host), egui::Id::unique(("station-scale", host)), egui::Id::unique(("station-theme", host))]
        .into_iter().any(|id| egui::Popup::is_id_open(ctx, id))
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
// Keep each flag in the same text run as its label.
pub(crate) fn language_caption(code: &str, caption: &str) -> String {
    let flag = match code {
        "en" => "🇺🇸",
        "ja" => "🇯🇵",
        "zh-hans" | "zh-hant" => "🇨🇳",
        "es" => "🇪🇸",
        "ru" => "🇷🇺",
        "uk" => "🇺🇦",
        "sr-latn" => "🇷🇸",
        "bs" => "🇧🇦",
        "cs" => "🇨🇿",
        "fr" => "🇫🇷",
        "id" => "🇮🇩",
        "ko" => "🇰🇷",
        "pl" => "🇵🇱",
        "de" => "🇩🇪",
        "pt-br" => "🇧🇷",
        "el" => "🇬🇷",
        "nl" => "🇳🇱",
        "it" => "🇮🇹",
        "hu" => "🇭🇺",
        "tr" => "🇹🇷",
        "az" => "🇦🇿",
        "vi" => "🇻🇳",
        "th" => "🇹🇭",
        "hi" => "🇮🇳",
        "ar" => "🇸🇦",
        "sv" => "🇸🇪",
        "fi" => "🇫🇮",
        "da" => "🇩🇰",
        "nb" => "🇳🇴",
        "he" => "🇮🇱",
        "ur" => "🇵🇰",
        "ro" => "🇷🇴",
        "ta" => "🇮🇳",
        "ka" => "🇬🇪",
        _ => return caption.to_owned(),
    };
    let caption=match code {
        "he"=>"Hebrew", "ar"=>"Arabic", "ur"=>"Urdu", "hi"=>"Hindi", "ta"=>"Tamil",
        "th"=>"Thai", "ka"=>"Georgian", _=>caption,
    };
    format!("{flag} {caption}")
}

// Isolate the regional-indicator pair from system and monochrome fallback fonts.
fn language_label(ui: &Ui, code: &str, label: &str) -> egui::WidgetText {
    let caption = language_caption(code, label);
    let Some((flag, text)) = caption.split_once(' ') else { return caption.into() };
    if !flag.chars().all(|c| ('🇦'..='🇿').contains(&c)) { return caption.into() }
    let mut job = egui::text::LayoutJob::default();
    let font = egui::TextStyle::Button.resolve(ui.style());
    let flags = egui::FontId::new(font.size, egui::FontFamily::Name("station-flags".into()));
    job.append(flag, 0., egui::TextFormat::simple(flags, Color32::WHITE));
    job.append(&format!(" {text}"), 0., egui::TextFormat::simple(font, Color32::PLACEHOLDER));
    job.into()
}

fn pinned_icon(psd: bool, selected: bool) -> egui::Atom<'static> {
    egui::Atom::paint(vec2(18., 18.), move |ui, args| {
        let paint = ui.painter();
        let at = |x, y| args.rect.min + vec2(x, y);
        let rgb = Color32::from_rgb;
        if psd {
            let page = vec![at(2., 0.5), at(11., 0.5), at(16., 5.5), at(16., 17.5), at(2., 17.5)];
            paint.add(egui::Shape::convex_polygon(page, rgb(9, 38, 78), (0.8, rgb(91, 189, 255))));
            paint.add(egui::Shape::convex_polygon(
                vec![at(11., 0.5), at(16., 5.5), at(11., 5.5)], rgb(91, 189, 255), egui::Stroke::NONE,
            ));
            paint.text(at(9., 10.5), egui::Align2::CENTER_CENTER, "Ps", egui::FontId::proportional(10.), rgb(99, 204, 255));
        } else {
            let tab = if selected { Color32::WHITE } else { rgb(118, 199, 255) };
            let front = if selected { rgb(194, 232, 255) } else if ui.visuals().dark_mode { rgb(45, 164, 255) } else { rgb(16, 133, 225) };
            paint.rect_filled(egui::Rect::from_min_max(at(0., 2.), at(8., 8.)), 2., tab);
            paint.rect_filled(egui::Rect::from_min_max(at(0., 4.), at(18., 14.)), 2., tab);
            paint.rect_filled(egui::Rect::from_min_max(at(0., 6.), at(18., 16.)), 2., front);
        }
    })
}

// Draw the terminal bubble on the same 24-unit grid as mcp-prompt.svg.
fn mcp_icon() -> egui::Atom<'static> {
    egui::Atom::paint(vec2(18., 18.), |ui, args| {
        let scale = args.rect.width() / 24.;
        let at = |x, y| args.rect.min + vec2(x, y) * scale;
        let stroke = egui::Stroke::new(1.9 * scale, args.fallback_text_color);
        let mut outline = Vec::with_capacity(23);
        for (x, y, start) in [(18.5, 7., -1), (18.5, 15., 0), (5.5, 15., 1), (5.5, 7., 2)] {
            if start == 1 {
                outline.extend([at(12., 18.5), at(7., 21.8), at(7., 18.5)]);
            }
            for i in 0..=4 {
                let angle = (start * 4 + i) as f32 * std::f32::consts::FRAC_PI_8;
                outline.push(at(x, y) + egui::Vec2::angled(angle) * (3.5 * scale));
            }
        }
        ui.painter().add(egui::Shape::closed_line(outline, stroke));
        ui.painter().add(egui::Shape::line(vec![at(6.8, 8.), at(10.2, 11.), at(6.8, 14.)], stroke));
        ui.painter().line_segment([at(13., 14.), at(17.3, 14.)], stroke);
    })
}

fn theme_icon() -> egui::Atom<'static> {
    egui::Atom::paint(vec2(13., 13.), |ui, args| {
        let center = args.rect.center();
        let ink = args.fallback_text_color;
        let points = (0..=16)
            .map(|i| {
                let angle = std::f32::consts::PI * (i as f32 / 16. - 0.5);
                center + egui::Vec2::angled(angle) * 5.5
            })
            .collect();
        ui.painter().add(egui::Shape::convex_polygon(points, ink, egui::Stroke::NONE));
        ui.painter().circle_stroke(center, 5.5, egui::Stroke::new(1.2, ink));
    })
}

pub(crate) fn handoff_feedback(ctx: &egui::Context) {
    let id = egui::Id::unique("pcs-copy-feedback");
    let Some((start, msg, anchor)) = ctx.data(|d| d.get_temp::<(Instant, String, egui::Pos2)>(id)) else { return };
    let left = Duration::from_secs(3).saturating_sub(start.elapsed());
    if left.is_zero() {
        ctx.data_mut(|d| d.remove::<(Instant, String, egui::Pos2)>(id));
        return;
    }
    egui::Area::new(id.with("notice")).order(egui::Order::Tooltip).interactable(false)
        .pivot(egui::Align2::RIGHT_TOP)
        .fixed_pos(anchor + vec2(0., 6.))
        .constrain_to(ctx.content_rect().shrink(6.))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width((ctx.content_rect().width()-36.).clamp(100.,500.));
                ui.label(msg);
            });
        });
    ctx.request_repaint_after(left);
}

pub(crate) fn appearance(available: Option<bool>, host: &'static str, preferred: &str, display: &str, current: &crate::theme::AppTheme, ui: &mut Ui) -> Appearance {
    use crate::theme::AppTheme;
    let mut handoff = None;
    let mut prefs = None;
    let mut theme = None;

    let zoom = if display == "auto" { "100%".to_owned() } else { format!("{display}%") };
    let lang = crate::i18n::current().code();
    let en = lang == "en";
    // Keep all three buttons on the same center line in both hosts.
    ui.horizontal(|ui| {
        toolbar(ui);
        ui.spacing_mut().button_padding = vec2(5., 2.);
        ui.spacing_mut().interact_size.y = 24.;
        ui.spacing_mut().item_spacing.x = 5.;
        let caption = match lang {
            "zh-hans" => "简中",
            "zh-hant" => "繁中",
            "en" => "EN",
            _ => crate::i18n::current().name(),
        };
        // The two hosts can coexist. Anchor each menu inward from its own button.
        let popup = language_popup(host);
        let draw_scale = |ui: &mut Ui| ui.button(zoom).on_hover_text(if en { "UI scale" } else { crate::i18n::station("界面缩放") });
        let draw_theme = |ui: &mut Ui| ui.button((theme_icon(), if en { "Theme" } else { crate::i18n::station("主题") }));
        let draw_language = |ui: &mut Ui| ui.add(Button::new(language_label(ui, lang, caption)).selected(egui::Popup::is_id_open(ui.ctx(), popup)))
            .on_hover_text(crate::i18n::station("主界面语言"));
        let draw_copy = |ui: &mut Ui| {
            let label = if en { "Copy for AI" } else { "复制给 AI" };
            let tip = match available {
                None => if en { "Open a document first" } else { "请先打开文档" },
                Some(false) => if en { "Enable MCP in Settings first" } else { "请先在设置中启用 MCP" },
                Some(true) => if en { "Copy MCP instructions for the current document" } else { "复制当前文档的 MCP 指令" },
            };
            let button = ui.add_enabled(available.is_some(), Button::new((mcp_icon(), "MCP")))
                .on_disabled_hover_text(tip).on_hover_text(tip);
            ui.ctx().accesskit_node_builder(button.id, |n| n.set_label(format!("MCP · {label}")));
            button.clicked().then_some(button.rect.right_bottom())
        };
        // Preserve the visual order when the welcome header starts at the right edge.
        let (scale, theme_button, button) = if ui.layout().main_dir == egui::Direction::RightToLeft {
            let language = draw_language(ui);
            handoff = draw_copy(ui);
            ui.add_space(8.);
            let switch = draw_theme(ui);
            (draw_scale(ui), switch, language)
        } else {
            let scale = draw_scale(ui);
            let switch = draw_theme(ui);
            ui.add_space(8.);
            handoff = draw_copy(ui);
            (scale, switch, draw_language(ui))
        };
        if host == "home" && !cfg!(test) && ui.is_rect_visible(button.rect) {
            let id = egui::Id::unique("station-language-hint");
            let start = ui.ctx().data_mut(|data| *data.get_temp_mut_or_insert_with(id, || {
                let dir = super::config();
                if dir.join("station-release-notices.json").exists() { return None; }
                std::fs::create_dir_all(&dir).ok()?;
                std::fs::File::create_new(dir.join("language-hint-shown")).ok()?;
                Some(std::time::Instant::now())
            }));
            if button.clicked() {
                ui.ctx().data_mut(|data| data.insert_temp(id, None::<std::time::Instant>));
            } else if let Some(start) = start.filter(|t| t.elapsed().as_secs() < 6) {
                let pos = button.rect.right_bottom() + egui::vec2(0., 6.);
                egui::Area::new(id.with("tip")).order(egui::Order::Tooltip)
                    .pivot(egui::Align2::RIGHT_TOP).fixed_pos(pos).interactable(false).show(ui.ctx(), |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            ui.small(crate::i18n::station("点击这里切换语言"));
                        });
                    });
                ui.ctx().request_repaint_after(std::time::Duration::from_secs(6).saturating_sub(start.elapsed()));
            }
        }
        egui::Popup::menu(&scale).id(egui::Id::unique(("station-scale", host)))
            .align(egui::emath::RectAlign::BOTTOM_END).show(|ui| {
            ui.strong(if en { "UI scale" } else { crate::i18n::station("界面缩放") });
            for v in ["auto", "75", "80", "85", "90", "95", "100", "105", "110", "115", "120", "125", "150", "175", "200", "250", "300"] {
                if ui.selectable_label(display == v, if v == "auto" { (if en { "System" } else { crate::i18n::station("跟随系统") }).into() } else { format!("{v}%") }).clicked() {
                    prefs = Some(("interface.uiScale", v));
                    ui.close();
                }
            }
        });
        egui::Popup::menu(&theme_button).id(egui::Id::unique(("station-theme", host)))
            .align(egui::emath::RectAlign::BOTTOM_END).show(|ui| {
            for (name, choice) in [
                (if en { "Dark gray" } else { crate::i18n::station("深灰") }, AppTheme::pro()),
                (if en { "Medium gray" } else { crate::i18n::station("中灰") }, AppTheme::pro_medium()),
                (if en { "Light gray" } else { crate::i18n::station("浅灰") }, AppTheme::pro_light_gray()),
                (if en { "White" } else { crate::i18n::station("亮白") }, AppTheme::pro_light()),
                (if en { "Studio dark" } else { crate::i18n::station("工作室 · 深") }, AppTheme::studio()),
                (if en { "Studio light" } else { crate::i18n::station("工作室 · 浅") }, AppTheme::studio_light()),

                (if en { "Soft dark" } else { crate::i18n::station("柔和 · 深") }, AppTheme::soft_dark()),
                (if en { "Soft light" } else { crate::i18n::station("柔和 · 浅") }, AppTheme::soft_light()),
            ] {
                if ui.selectable_label(current.id() == choice.id() && current.is_dark() == choice.is_dark(), name).clicked() {
                    theme = Some(choice);
                    ui.close();
                }
            }
        });
        egui::Popup::menu(&button)
            .id(popup)
            .align(egui::emath::RectAlign::BOTTOM_END)
            .width(158.)
            .show(|ui| {
                ui.strong(if en { "Language" } else { crate::i18n::station("主界面语言") });
                let height = (ui.ctx().content_rect().bottom() - button.rect.bottom() - 48.).max(80.);
                let pinned = [("zh-hans","简体中文"), ("zh-hant","繁體中文"), ("en","English")];
                for (id,label) in pinned {
                    if crate::i18n::Lang::all().any(|l|l.code()==id) && ui.selectable_label(preferred==id,language_label(ui, id,label)).clicked(){
                        prefs=Some(("interface.language",id));
                        ui.close();
                    }
                }
                ui.separator();
                egui::ScrollArea::vertical().max_height((height-96.).max(50.)).show(ui, |ui| {
                    let system = ("auto", if en { "System" } else { crate::i18n::station("跟随系统") });
                    for (id, label) in std::iter::once(system).chain(crate::i18n::Lang::for_picker().into_iter().filter(|l|!pinned.iter().any(|p|p.0==l.code())).map(|l| (l.code(),l.name()))) {
                        if ui.selectable_label(preferred == id, language_label(ui, id, label)).clicked() {
                            prefs = Some(("interface.language", id));
                            ui.close();
                        }
                    }
                });
            });
    });
    Appearance { prefs, theme, handoff }
}
#[derive(Default)]
pub(super) struct Clock {
    elapsed: HashMap<u64, Duration>,
    last: Option<(u64, Instant)>,
    history: HashMap<String,Vec<(String,u64)>>,
    started: HashMap<u64,String>,
    previous: HashMap<String, u64>,
    active: HashMap<u64, (String, u64)>,
    loaded: bool,
    dirty: bool,
    flush: Option<Instant>,
    paused: bool,
    laps: Vec<(u64, String, Duration)>,
    pub(super) timer: bool,
    pub(super) shortcuts: bool,
    shortcut_button: Option<egui::Rect>,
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
        for (id,(file,_)) in &self.active {
            let Some(start)=self.started.get(id) else {continue};
            let secs=self.elapsed.get(id).map_or(0,Duration::as_secs);
            if secs==0 {continue}
            let records=self.history.entry(file.clone()).or_default();
            if let Some(record)=records.iter_mut().find(|v|v.0==*start){record.1=secs;}else{records.push((start.clone(),secs));}
        }
        let path = config().join("durations.json");
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        if std::fs::create_dir_all(config())
            .and_then(|_| std::fs::write(config().join("edit-sessions.json"),json!(self.history).to_string()))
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
            self.history=std::fs::read(config().join("edit-sessions.json")).ok().and_then(|v|serde_json::from_slice(&v).ok()).unwrap_or_default();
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
            self.started.entry(id).or_insert_with(||chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string());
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
    let Some(st) = app.session.active() else {
        let r=ui.add(Button::new(crate::i18n::station("在线音乐")).frame(false));
        if r.clicked() && let Err(e)=crate::panel_docking::toggle_at_status(app,"studioMusic",r.rect,ui.ctx().content_rect()){app.delivery.message=e;}
        return
    };
    let id = st.doc.id.0;
    let name = st.doc.name.clone();
    let mut panel = None;
    let d = &mut app.delivery;
    let clock = &mut d.clock;
    let elapsed = *clock.elapsed.get(&id).unwrap_or(&Duration::ZERO);
    let compact = bar_width < 1320.;
    let mini = bar_width < 1210.;
    ui.horizontal(|ui| {
        let v=ui.visuals_mut();
        v.widgets.inactive.bg_fill=Color32::TRANSPARENT;
        v.widgets.inactive.weak_bg_fill=Color32::TRANSPARENT;
        v.widgets.inactive.bg_stroke=egui::Stroke::NONE;
        v.widgets.hovered.bg_stroke=egui::Stroke::NONE;
        v.widgets.active.bg_stroke=egui::Stroke::NONE;
        v.widgets.open.bg_stroke=egui::Stroke::NONE;
        v.selection.stroke.width=0.;
        ui.spacing_mut().item_spacing.x = if compact { 2. } else { 5. };
        ui.spacing_mut().button_padding = vec2(5., 1.);
        let t = if clock.paused { "暂停" } else { crate::i18n::station("编辑") };
        let before = Duration::from_secs(clock.active.get(&id).map_or(0, |v| v.1));
        let total = before.saturating_add(elapsed);
        ui.menu_button(RichText::new(format!("{t}  {}",time(total))).monospace(),|ui|{
            ui.strong(format!("本次 {}   累计 {}",time(elapsed),time(total)));
            if ui.button(if clock.paused {"继续计时"}else{"暂停计时"}).clicked(){clock.paused=!clock.paused;}
            if let Some((file,_))=clock.active.get(&id) && let Some(records)=clock.history.get(file){
                egui::ScrollArea::vertical().max_height(300.).show(ui,|ui|{
                    for (date,secs) in records.iter().rev(){
                        if Some(date)!=clock.started.get(&id){ui.label(format!("{date}   {}",time(Duration::from_secs(*secs))));}
                    }
                });
            }
        });
        if mini {
            ui.menu_button(crate::i18n::station("更多"), |ui| {
                if ui.button(crate::i18n::station("打点")).clicked() {
                    clock.laps.push((id, name.clone(), elapsed));
                    ui.close();
                }
                for (title, id) in [(crate::i18n::station("番茄钟"), "studioTimer"), (crate::i18n::station("在线音乐"), "studioMusic")] {
                    let r = ui.button(title);
                    if r.clicked() {
                        panel = Some((id, r.rect));
                        ui.close();
                    }
                }
                let shortcuts = ui.button(crate::i18n::station("快捷键"));
                if shortcuts.clicked() {
                    clock.shortcut_button = Some(shortcuts.rect);
                    clock.shortcuts = !clock.shortcuts;
                    ui.close();
                }
            });
            return;
        }
        let mark=ui.add(Button::new(crate::i18n::station("打点")).frame(false)).on_hover_text("点击记录时间，右键撤销最近一次打点");
        if mark.clicked(){clock.laps.push((id,name.clone(),elapsed));}
        if mark.secondary_clicked() && let Some(k)=clock.laps.iter().rposition(|v|v.0==id){clock.laps.remove(k);}
        let label = d.expiry.map(|end| time(end.saturating_duration_since(Instant::now()))).unwrap_or_else(|| crate::i18n::station("番茄钟").to_owned());
        let r = ui.selectable_label(clock.timer || d.expiry.is_some(), label);
        if r.clicked() {
            panel = Some(("studioTimer", r.rect));
        }
        let r = ui.add(Button::new(crate::i18n::station("在线音乐")).frame_when_inactive(false));
        if r.clicked() {
            panel = Some(("studioMusic", r.rect));
        }
        if !compact {
            let r = ui.selectable_label(clock.shortcuts, crate::i18n::station("快捷键"));
            if r.clicked() {
                clock.shortcuts = !clock.shortcuts;
                clock.shortcut_button = Some(r.rect);
            }
        }
    });
    if let Some((id, button)) = panel {
        if let Err(e) = crate::panel_docking::toggle_at_status(app, id, button, ui.ctx().content_rect()) {
            app.delivery.message = e;
        }
    }
}
pub(super) fn windows(d: &mut Delivery, ctx: &egui::Context) {
    if d.clock.shortcuts {
        let mut window=egui::Window::new("常用快捷键").resizable(false)
            .collapsible(false).pivot(egui::Align2::CENTER_BOTTOM);
        if let Some(button)=d.clock.shortcut_button.take() {
            let rect=crate::panel_docking::near_button(button,ctx.content_rect(),vec2(330.,305.));
            window=window.current_pos(rect.center_bottom());
        }
        window.open(&mut d.clock.shortcuts).show(ctx, |ui| {
            crate::export_dialog::studio::utility_escape(ui);
            for (cmd, key) in [
                ("自动布局", "Shift + A"),
                ("自由变换", "⌘ T"),
                ("复制到新图层", "⌘ J"),
                ("取消选择", "⌘ D"),
                (crate::i18n::station("交付设置"), "F8"),
                ("保存、导出并关闭", "F10"),
                ("快速导出", "F12"),
                ("区域压缩", "Shift + F11"),
                ("关闭浮窗", "Esc"),
                #[cfg(target_os="macos")]
                ("上一首 / 播放暂停 / 下一首", "系统媒体键"),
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
fn first_history_view(root: &std::path::Path, version: &str) -> bool {
    let dir = root.join("viewed-releases");
    let result = std::fs::create_dir_all(&dir)
        .and_then(|_| std::fs::File::create_new(dir.join(version)));
    // A read-only profile should still be able to see the notes.
    !matches!(result, Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists)
}

pub(super) fn show_history(home: &mut Home, ctx: &egui::Context) {
    if !home.history_checked {
        home.history_checked = true;
        let version = format!("{}{}", crate::updates_ui::station_version(), crate::updates_ui::beta_suffix());
        home.history_open |= first_history_view(&config(), &version);
    }
    if home.history_open {
        egui::Window::new(format!("{} · PhotoCraft Station",crate::i18n::station("更新日志"))).open(&mut home.history_open)
            .default_pos(ctx.content_rect().center()-vec2(310.,255.)).default_size(vec2(620.,510.)).collapsible(false).show(ctx,|ui|{
            crate::export_dialog::studio::utility_escape(ui);
            egui::ScrollArea::vertical().auto_shrink([false,false]).show(ui,|ui|{
                for line in include_str!(concat!(env!("CARGO_MANIFEST_DIR"),"/../../RELEASE-HISTORY.md")).lines().skip(1) {
                    if let Some(title)=line.strip_prefix("## ") { ui.add_space(12.); ui.heading(title); ui.separator(); }
                    else if let Some(title)=line.strip_prefix("### ") {ui.add_space(5.);ui.strong(title);}
                    else if let Some((summary, detail)) = line.strip_prefix("- **").and_then(|s| s.split_once("**")) {
                        let mut job = egui::text::LayoutJob::default();
                        let body = egui::TextStyle::Body.resolve(ui.style());
                        job.append(&format!("• {summary}"), 0., egui::TextFormat {
                            font_id: crate::theme::semibold(body.size),
                            color: ui.visuals().strong_text_color(),
                            ..Default::default()
                        });
                        job.append(detail.trim_start(), body.size, egui::TextFormat {
                            font_id: body, color: ui.visuals().text_color(), ..Default::default()
                        });
                        ui.label(job);
                    }
                    else if !line.is_empty() {ui.label(line.replacen("- ","• ",1).replace("**","")); }
                }
            });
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
    #[cfg(any(target_os = "macos", windows))]
    let updates = &mut app.updates_rt;
    let d = &mut app.delivery;
    let colors = crate::theme::Tokens::get(ui.ctx());
    // The editor surround follows the upstream pasteboard. Home keeps Station's contrast.
    let home_bg = if !theme.is_dark() && theme.id() == crate::theme::AppTheme::pro_light().id() {
        Color32::from_gray(214)
    } else if !theme.is_dark() && theme.id() == crate::theme::AppTheme::pro_light_gray().id() {
        Color32::from_gray(160)
    } else if theme == crate::theme::AppTheme::pro() {
        Color32::from_gray(40)
    } else {
        colors.canvas
    };
    ui.painter().rect_filled(ui.max_rect(), 0., home_bg);
    let limit_key=egui::Id::unique("home-limit");
    let mut limit=ui.data_mut(|d|*d.get_temp_mut_or_insert_with(limit_key,||std::fs::read_to_string(config().join("recent-limit")).ok().and_then(|s|s.parse::<usize>().ok()).unwrap_or(50)));
    let mut drop_at=None;
    let recent = if app.session.prefs().interface.show_home_recent_files { crate::home_recent_ui::recent_projects(&app.ui.recent_files, limit) } else { vec![] };
    let inset = (ui.available_width() * 0.035).clamp(16., 48.);
    let width = (ui.available_width() - 2. * inset).max(80.);
    let offset = ((ui.available_width() - width) * 0.5).max(0.);
    let top = if recent.is_empty() && !d.library.active() { (ui.available_height() * 0.09).min(76.) } else { (ui.available_height() * 0.055).clamp(20., 54.) };
    let mut recent_action = None;
    let mut back = false;
    // Keep the settings in the viewport header, outside the centered project scroller.
    ui.add_space(10.);
    ui.horizontal_top(|ui| {
        ui.add_space(inset);
        if !app.session.documents().is_empty() {
            let arrow = egui::Atom::paint(vec2(14., 14.), |ui, args| {
                let center = args.rect.center();
                let pen = egui::Stroke::new(1.6, args.fallback_text_color);
                for end in [vec2(0., -5.), vec2(0., 5.), vec2(6., 0.)] {
                    ui.painter().line_segment([center - vec2(5., 0.), center + end], pen);
                }
            });
            let label = crate::i18n::station("返回画布");
            let button = Button::new((arrow, label)).min_size(vec2(100., 28.)).corner_radius(14.);
            let r = ui.add(button).on_hover_text(format!("{label}  Esc"));
            back = r.clicked();
        }
        let room = (ui.available_width() - inset).max(1.);
        // Anchor appearance first. Only the controls to its left may wrap as disk stats arrive.
        let bounds = egui::Rect::from_min_size(ui.cursor().min, vec2(room, 28.));
        ui.scope_builder(egui::UiBuilder::new().max_rect(bounds)
            .layout(egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true)), |ui| {
            appearance_change = appearance(None, "home", &app.session.prefs().interface.language, scale, &theme, ui);
            ui.separator();
            d.home.scratch.show(ui);
            if ui.button(crate::i18n::station("暂存盘")).clicked() {
                command = Some("edit.preferences.scratchDisks");
            }
            if ui.button(crate::i18n::t("Workspace")).clicked() { d.manage = true; }
            if ui.button(crate::i18n::station("快捷键")).clicked() {
                command = Some("edit.keyboardShortcuts");
            }
        });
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
                    let logo = d.home.logo.as_ref().map(|tex| {
                        let side=if width>=700. {112.}else{96.};
                        let (_, slot) = ui.allocate_space(vec2(side,side));
                        (tex.id(), slot)
                    });
                    ui.add_space(10.);
                    let intro = ui.vertical(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(crate::i18n::station("PhotoCraft Station 图像编辑器")).font(crate::theme::semibold(30.)).strong());
                            let beta = crate::updates_ui::beta_suffix();
                            if !beta.is_empty() {
                                ui.label(RichText::new(beta.trim()).font(crate::theme::semibold(17.)).color(ui.visuals().hyperlink_color));
                            }
                        });
                        ui.label(crate::i18n::station("开源桌面修图工具"));
                        ui.horizontal_wrapped(|ui| {
                            ui.weak(crate::i18n::station("基于"));
                            ui.hyperlink_to("PhotoCraft", "https://github.com/storytold/photocraft");
                            ui.weak(crate::i18n::station("开发  ·  定制分支"));
                            ui.hyperlink_to("PhotoCraft Station", "https://github.com/cybershenyi/PhotoCraft-Station");
                        });
                        ui.add_space(2.);
                        ui.horizontal_wrapped(|ui| {
                            ui.weak(format!("PhotoCraft Station {}    ·    {} {}    ·", crate::updates_ui::station_version(), crate::i18n::station("构建时间"),env!("PC_LAB_DATE")));
                            #[cfg(any(target_os = "macos", windows))]
                            if ui.button(if crate::i18n::current().code().starts_with("zh") { "检查更新" } else { "Check for updates" }).clicked() {
                                updates.station.manual(ui.ctx());
                            }
                            if ui.button(crate::i18n::station("更新日志")).clicked() { d.home.history_open=true; }
                        });
                    });
                    if let Some((texture, slot)) = logo {
                        let text = intro.response.rect;
                        // Measure after wrapping. Keep the original slot if the text moved below it.
                        let y = if text.left() >= slot.right() {
                            text.center().y
                        } else {
                            slot.center().y
                        };
                        ui.painter().image(
                            texture,
                            egui::Rect::from_center_size(egui::pos2(slot.center().x, y), vec2(1.,1.) * (text.height()-8.).clamp(80.,slot.width())),
                            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                            egui::Color32::WHITE,
                        );
                    }
                });
                ui.add_space(22.);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.;
                    create = ui.add_sized([135., 36.], primary(crate::i18n::station("新建…"), colors.dark)).clicked();
                    paste = ui.add_sized([135., 36.], Button::new(crate::i18n::station("剪贴板"))).clicked();
                    if ui.add_sized([135., 36.], Button::new(crate::i18n::station("打开…"))).clicked() {
                        browse = Some(PathBuf::new());
                    }
                    ui.add_space(12.);
                    ui.weak(crate::i18n::station("也可以将照片或 PSD 拖到此处"));
                });
                ui.add_space(18.);
                ui.horizontal_wrapped(|ui| {
                    if ui.button(crate::i18n::station("交付设置")).clicked() {
                        d.screen = 1;
                        d.visible = true;
                    }
                    today_view = ui.button(crate::i18n::station("今日归档")).clicked();
                });
                ui.add_space(12.);
                ui.separator();
                ui.horizontal_top(|ui|{
                    ui.vertical(|ui|{
                        ui.set_width((ui.available_width()*0.2).clamp(108.,176.));
                        if ui.selectable_label(!d.library.active(),crate::i18n::station("最近项目")).clicked(){d.library=library::Library::default();}
                        ui.separator();
                        let header=ui.strong(if crate::i18n::current().code().starts_with("zh"){"固定项目"}else{"Pinned"});
                        if let Some(path)=header.dnd_release_payload::<PathBuf>(){drop_at=Some(((*path).clone(),0));}
                    let day = chrono::Local::now().date_naive();
                    let days = [0,1,2].map(|offset| {
                        let date = day - chrono::Days::new(offset);
                        super::archive_day(&d.dirs[1], &date.format("%Y-%m-%d").to_string())
                    });
                    let pinned = d.folders.iter().enumerate().map(|(n,p)| (Some(n),p));
                    for (n, folder) in days.iter().filter(|p|!d.folders.contains(p)).map(|p| (None,p)).chain(pinned) {
                        let name = folder.file_name().unwrap_or_default().to_string_lossy();
                        let selected = d.library.path.as_ref() == Some(folder);
                        let psd = folder.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("psd")) && !folder.is_dir();
                        let r = ui.add(egui::Button::selectable(selected, (pinned_icon(psd, selected), name.as_ref()))
                            .sense(egui::Sense::click_and_drag()).truncate()).on_hover_text(folder.display().to_string());
                        if r.clicked() {
                            if folder.is_file(){recent_action=Some(craft::ui::shell::StartAction::OpenRecent(folder.clone()));}
                            else if n.is_none() && !folder.is_dir() {
                                d.message = format!("{name} 暂无归档");
                            } else {
                                browse = Some(folder.clone());
                            }
                        }
                        if folder.exists(){r.dnd_set_drag_payload(folder.clone());}
                        let below=ui.ctx().pointer_hover_pos().is_some_and(|p|p.y>r.rect.center().y);
                        if r.dnd_hover_payload::<PathBuf>().is_some(){
                            let y=if below{r.rect.bottom()}else{r.rect.top()};
                            ui.painter().hline(r.rect.x_range(),y,(2.,ui.visuals().selection.bg_fill));
                        }
                        if let Some(path)=r.dnd_release_payload::<PathBuf>(){drop_at=Some(((*path).clone(),n.map_or(0,|i|i+usize::from(below))));}
                        r.context_menu(|ui| {
                            if ui.button(crate::i18n::station("在访达中显示")).clicked() {
                                open(folder);
                                ui.close();
                            }
                            if n.is_some() && ui.button(crate::i18n::station("取消固定")).clicked() {
                                remove = n;
                                ui.close();
                            }
                        });
                    }

                        let add=ui.menu_button(crate::i18n::station("＋ 固定"),|ui|{
                            if ui.button("文件夹").clicked(){choose=true;ui.close();}
                            if ui.button("PSD").clicked(){ui.close();if let Some(path)=rfd::FileDialog::new().add_filter("PSD",&["psd","psb"]).pick_file(){drop_at=Some((path,d.folders.len()));}}
                        }).response;
                        if let Some(path)=add.dnd_release_payload::<PathBuf>(){drop_at=Some(((*path).clone(),d.folders.len()));}
                    });
                    ui.separator();
                    ui.vertical(|ui|{
                        let folder=d.library.active();
                        let key=ui.id().with(("view",&d.library.path));
                        let (mut list,mut thumb)=ui.ctx().data(|d|d.get_temp::<(bool,f32)>(key)).unwrap_or((false,110.));
                        ui.horizontal_wrapped(|ui|{
                            ui.heading(if folder {crate::i18n::station("文件夹")}else{crate::i18n::station("最近项目")});
                            if !folder {egui::ComboBox::from_id_salt("recent-count").width(64.).selected_text(limit.to_string()).show_ui(ui,|ui|{
                                for n in [50,100,200] {if ui.selectable_value(&mut limit,n,n.to_string()).clicked(){
                                    ui.data_mut(|d|d.insert_temp(limit_key,n));let _=std::fs::create_dir_all(config());let _=std::fs::write(config().join("recent-limit"),n.to_string());ui.close();
                                }}
                            });}
                            if !folder && ui.add_enabled(!recent.is_empty(), Button::new(crate::i18n::station("清空")))
                                .on_hover_text(crate::i18n::station("仅清空最近项目，不删除文件")).clicked() {
                                recent_action = Some(craft::ui::shell::StartAction::ClearRecent);
                            }
                            ui.selectable_value(&mut list,false,crate::i18n::station("网格"));
                            ui.selectable_value(&mut list,true,crate::i18n::station("列表"));
                            if !list {let button = ui.button(crate::i18n::station("视图设置")); egui::Popup::menu(&button).id(key.with("settings")).show(|ui|{ui.add(egui::Slider::new(&mut thumb,60.0..=200.0).text(crate::i18n::station("缩略图")));});}
                        });
                        ui.ctx().data_mut(|d|d.insert_temp(key,(list,thumb)));
                        d.home.thumb=thumb;
                        let files=if folder{
                            let current=app.session.documents().iter().filter_map(|st|st.path.clone()).collect::<Vec<_>>();
                            d.library.view(ui,&current,list)
                        }else{recent.clone()};
                        if list {for path in &files {
                            let path=Path::new(path);
                            let item=ui.add(Button::new(path.file_name().unwrap_or_default().to_string_lossy()).frame(false).sense(egui::Sense::click_and_drag())).on_hover_text(path.display().to_string());
                            pin_item(&item,path,true);
                            if item.clicked(){
                                recent_action=Some(craft::ui::shell::StartAction::OpenRecent(path.to_owned()));
                            }
                        }} else {
                            let fill = thumbnail_fill(home_bg, colors.dark);
                            if let Some(action) = d.home.grid(ui, &files, folder, fill) {
                                recent_action = Some(action);
                            }
                        }
                    });
                });
            });
        });
    });
    if back {
        app.ui.chrome.home = None;
    }
    if let Some(path)=ui.data_mut(|d|d.remove_temp::<PathBuf>(egui::Id::unique("pin-project"))){drop_at=Some((path,d.folders.len()));}
    if choose || remove.is_some() || drop_at.is_some() {
        if let Some((path,mut at))=drop_at{
            if let Some(old)=d.folders.iter().position(|x|x==&path){d.folders.remove(old);if old<at{at-=1;}}
            d.folders.insert(at.min(d.folders.len()),path);
        }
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
        let date = super::archive_day(&d.dirs[1],&day);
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
    appearance_change.apply(app, ui.ctx());
    if let Some(action) = recent_action {
        crate::home_recent_ui::act(app, &action);
    }
    if create {
        crate::new_doc_ui::open(app);
    }
    if paste && let Err(e) = crate::menus::invoke(app, ui.ctx(), "file.newFromClipboard", json!({})) {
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
            ui.label(format!("{} {}", crate::i18n::station("可用"), amount(available)));
            ui.add(egui::ProgressBar::new(used).desired_width(90.).desired_height(8.).fill(color))
                .on_hover_text(format!("{}\n{} {:.0}%", dir.display(), crate::i18n::station("磁盘已用"), used * 100.));
        } else {
            ui.weak(crate::i18n::station(if self.pending.is_some() { "读取中…" } else { "容量未知" })).on_hover_text(dir.display().to_string());
        }
    }
}

#[derive(Default)]
pub(super) struct Home {
    history_open: bool,
    history_checked: bool,

    thumb: f32,
    scratch: ScratchMeter,
    logo: Option<egui::TextureHandle>,
    files: HashMap<String, Option<egui::TextureHandle>>,
    pending: Option<(String, std::sync::mpsc::Receiver<Option<egui::ColorImage>>)>,
}
fn thumbnail_fill(canvas: Color32, dark: bool) -> Color32 {
    if dark { canvas.lerp_to_gamma(Color32::BLACK, 0.28) } else { Color32::TRANSPARENT }
}

impl Home {
    fn grid(&mut self, ui: &mut Ui, paths: &[String], folder: bool, fill: Color32) -> Option<craft::ui::shell::StartAction> {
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
        let thumb=if self.thumb>0. {self.thumb}else{121.}; let cols = ((ui.available_width() / (thumb*1.5)).floor() as usize).clamp(1, 12);
        let mut action = None;
        for row in paths.chunks(cols) {
            ui.columns(cols, |cells| {
                for (ui, path) in cells.iter_mut().zip(row) {
                    let file = PathBuf::from(path);
                    let title = file.file_name().unwrap_or_default().to_string_lossy();
                    let size = vec2(ui.available_width() - 4., thumb);
                    let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
                    pin_item(&r,&file,false);
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title.as_ref()));
                    let bg = if r.hovered() || r.has_focus() { ui.visuals().selection.bg_fill } else { fill };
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
                        if ui.button(crate::i18n::station("在访达中显示")).clicked() {
                            let _ = craft::platform::open::reveal(&file);
                            ui.close();
                        }
                        if can_pin(&file){pin_action(ui,&file);}
                        if !folder && ui.button("从最近项目移除").clicked() {
                            action = Some(StartAction::RemoveRecent(file.clone()));
                            ui.close();
                        }
                    });
                    r.on_hover_text(path);
                    let caption = super::workspace::ellipsize(ui, &title, size.x);
                    if ui.add(egui::Label::new(RichText::new(caption).small()).sense(egui::Sense::click()))
                        .on_hover_text(title.as_ref()).clicked() {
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
struct DragRate {
    start: Option<f64>,
    last: f64,
    intervals: u32,
    fps: Option<u32>,
}
impl DragRate {
    fn sample(&mut self, time: f64, moving: bool, held: bool) {
        if !held {
            self.start = None;
        } else if moving {
            if let Some(start) = self.start && time > self.last && time - self.last < 0.25 {
                self.intervals += 1;
                if self.intervals >= 2 {
                    self.fps = Some((self.intervals as f64 / (time - start)).round() as u32);
                }
            } else {
                self.start = Some(time);
                self.intervals = 0;
                self.fps = None;
            }
            self.last = time;
        }
    }
}
pub(crate) fn drag_frame(app: &mut PhotocraftApp, ctx: &egui::Context) {
    let rate = &mut app.delivery.metrics.drag;
    let (time, moving, held) = ctx.input(|i| (i.time, i.pointer.is_decidedly_dragging()
        && i.pointer.delta() != egui::Vec2::ZERO, i.pointer.any_down()));
    let before = rate.fps;
    rate.sample(time, moving, held);
    if before != rate.fps { ctx.request_repaint(); }
}
pub(crate) fn drag_fps(app: &PhotocraftApp) -> Option<u32> { app.delivery.metrics.drag.fps }

#[derive(Default)]
pub(super) struct Metrics {
    drag: DragRate,
    system: sysinfo::System,
    last: Option<Instant>,
    cpu: String,
    ram: String,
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
                m.cpu = cpu;
                m.ram = ram;
            }
        }
        m.last=Some(Instant::now());
    }
    ui.ctx().request_repaint_after(Duration::from_secs(1));
    let size=app.session.active().and_then(|st|st.path.as_ref()).and_then(|p|std::fs::metadata(p).ok())
        .map(|f|if f.len()<1048576 {format!("{:.1} KB",f.len() as f64/1024.)} else {format!("{:.2} MB",f.len() as f64/1048576.)}).unwrap_or_else(||"—".into());
    ui.separator();
    let fps = m.drag.fps.map_or_else(|| "—".to_owned(), |n| n.to_string());
    ui.label(RichText::new(format!("{} {size:<10} CPU {:<7} FPS {fps:>3}  RAM {:<8}", crate::i18n::station("文件"), m.cpu, m.ram))
        .monospace().size(11.5)).on_hover_text(if crate::i18n::current().code()=="en" {
            "File size · Process CPU and memory · Average UI FPS during the current or last drag"
        } else { "磁盘文件大小 · 进程 CPU 和内存 · FPS 为本次或上次拖动时的平均界面帧率" });
}

#[cfg(test)]
mod station_appearance {
    use super::*;
    use crate::theme::AppTheme;
    use egui_kittest::{Harness, kittest::Queryable};

    #[test]
    fn captions_use_complete_flag_sequences() {
        assert_eq!(language_caption("zh-hans", "简中"), "🇨🇳 简中");
        assert_eq!(language_caption("en", "EN"), "🇺🇸 EN");
        assert_eq!(language_caption("zh-hant", "繁中"), "🇨🇳 繁中");
        assert_eq!(language_caption("ja", "日本語"), "🇯🇵 日本語");
        assert_eq!(language_caption("auto", "跟随系统"), "跟随系统");
    }

    #[test]
    fn zoom_theme_mcp_and_language_share_a_center_line() {
        let lang = crate::i18n::Lang::from_code("zh-hans").expect("Simplified Chinese");
        crate::i18n::with_language(lang, || {
            let ctx = egui::Context::default();
            PhotocraftApp::setup_context(&ctx, AppTheme::pro());
            let mut h = Harness::builder().with_context(ctx)
                // Headless builds can load CJK glyphs on demand after the first pass.
                .allow_missing_glyphs().with_size(vec2(270., 48.)).with_pixels_per_point(2.5).build_ui_state(
                |ui, theme: &mut AppTheme| {
                    appearance(Some(true), "title", "zh-hans", "125", theme, ui);
                },
                AppTheme::pro(),
            );
            for (name, theme) in [("dark", AppTheme::pro()), ("light", AppTheme::pro_light())] {
                crate::theme::apply(&h.ctx, &theme);
                *h.state_mut() = theme;
                h.run_steps(4);
                if let Some(dir) = std::env::var_os("PCS_APPEARANCE_RENDER") {
                    h.render().unwrap().save(std::path::Path::new(&dir).join(format!("controls-{name}.png"))).unwrap();
                }
                let zoom = h.get_by_label("125%").rect();
                let switch = h.get_by_label(crate::i18n::station("主题")).rect();
                let lang = h.get_by_label("🇨🇳 简中").rect();
                let mcp = h.get_by_label("MCP · 复制给 AI").rect();
                assert!(zoom.right() < switch.left() && switch.right() < mcp.left() && mcp.right() < lang.left());
                assert!((zoom.center().y - mcp.center().y).abs() < 0.5);
                assert!((zoom.center().y - switch.center().y).abs() < 0.5);
                assert!((zoom.center().y - lang.center().y).abs() < 0.5);
            }
        });
    }
}

fn can_pin(p:&Path)->bool{
    p.is_dir() || p.extension().is_some_and(|e|e.eq_ignore_ascii_case("psd")||e.eq_ignore_ascii_case("psb"))
}
fn pin_action(ui:&mut Ui,p:&Path){
    if ui.button(if crate::i18n::current().code().starts_with("zh"){"固定到常用"}else{"Pin"}).clicked(){
        ui.data_mut(|d|d.insert_temp(egui::Id::unique("pin-project"),p.to_owned()));ui.close();
    }
}
pub(super) fn pin_item(r:&egui::Response,p:&Path,menu:bool){
    if can_pin(p){r.dnd_set_drag_payload(p.to_owned());if menu{r.context_menu(|ui|pin_action(ui,p));}}
}
