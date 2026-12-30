use std::sync::TryLockError;

use craft::font_manager::picker::{FontFilters, FontPickerSettings, FontPreviewSize, FontScript};
use craft::text::ui::character::FontPickerSource;
use craft::ui::contract::Bind;
use photocraft_engine::prefs::FontPreview;

use super::{Arc, PhotocraftApp, PoisonError, json};

/// Font families: the catalog's (bundled and installed) and those the host serves
/// (`photocraft_text::served`, fetched when picked). Cached until the catalog or the served list changes.
pub fn families() -> Arc<Vec<String>> {
    type Cached = Option<((u64, u64, bool), Arc<Vec<String>>)>;
    static FAMILIES: std::sync::Mutex<Cached> = std::sync::Mutex::new(None);
    let catalog = photocraft_text::fonts::catalog();
    let key = families_key();
    let mut cached = FAMILIES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((k, v)) = cached.as_ref()
        && *k == key
    {
        return v.clone();
    }
    let mut v: Vec<String> = catalog.families().to_vec();
    for f in photocraft_text::served::families() {
        if !v.contains(&f) {
            v.push(f);
        }
    }
    v.sort_by_key(|s| s.to_lowercase());
    let v = Arc::new(v);
    *cached = Some((key, v.clone()));
    v
}

/// Whether the first scan of the installed fonts still runs, so a catalog lookup would wait for it.
fn scanning() -> bool {
    let catalog = photocraft_text::fonts::catalog();
    // A catalog without the installed fonts (web, tests) has nothing to wait for: its first lookup reads the bundled ones.
    Arc::ptr_eq(catalog, photocraft_text::fonts::installed_catalog()) && !catalog.is_ready()
}

/// [`families`] for the panels, which draw every frame: empty while the font scan runs, instead of freezing the window
/// until it ends (#22904). The font picker is disabled meanwhile and wakes the window afterwards.
pub(crate) fn families_unless_scanning() -> Arc<Vec<String>> {
    if scanning() { Arc::default() } else { families() }
}

/// [`styles`] for the panels: empty while the font scan runs.
pub(crate) fn styles_unless_scanning(family: &str) -> Vec<String> {
    if scanning() { Vec::new() } else { styles(family) }
}

/// Changes whenever [`families`] does: a family installed or served while the app runs reaches the font menus with no
/// command or input, so the regions that show them hold this in their versions.
pub(crate) fn families_key() -> (u64, u64, bool) {
    // The scan publishes its families, moving the generation, just before lookups stop waiting for it.
    let scanning = scanning();
    (photocraft_text::fonts::catalog().generation(), photocraft_text::served::generation(), scanning)
}

/// Style names available for a family: the names of the catalog's faces of it (named instances included),
/// "Regular" when it has none. The picker's style rows list the same faces.
pub fn styles(family: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut faces=photocraft_text::fonts::catalog().styles(family);
    faces.sort_by_key(|f|(!regular(&f.style),f.weight as u16,f.italic));
    for face in faces {
        if !names.contains(&face.style) {
            names.push(face.style);
        }
    }

    if names.is_empty() { vec!["Regular".into()] } else { names }
}

fn regular(name:&str)->bool {
    name.eq_ignore_ascii_case("regular") || matches!(name,"常规"|"標準"|"常規")
}

#[cfg(any(target_os="macos",windows))]
pub(crate) fn display_family(family:&str,english:bool)->String {
    if !english {
        let faces=photocraft_text::fonts::catalog().styles(family);
        if let Some(local)=faces.iter().flat_map(|f|&f.localized_families)
            .filter(|n| n.language.as_deref().is_some_and(|tag|tag.starts_with("zh")) && !n.name.is_empty())
            .min_by_key(|n|n.language.as_deref().is_some_and(|tag|tag.contains("Hant") || tag.contains("TW"))) {
            return local.name.clone();
        }
    }
    family.into()
}
/// The faces of `family` in the shared font engine, without waiting for it: `None` while the font scan runs or
/// another thread holds the engine (a background job laying out or re-rendering type, which can take seconds on a
/// large document). The panels draw every frame, so they show what they can meanwhile instead of freezing.
pub(crate) fn faces_unless_busy(family: &str) -> Option<Vec<photocraft_text::FaceInfo>> {
    let engine = photocraft_text::try_shared()?;
    let mut held = match engine.try_lock() {
        Ok(held) => held,
        Err(TryLockError::Poisoned(e)) => e.into_inner(),
        Err(TryLockError::WouldBlock) => return None,
    };
    Some(held.fonts.faces(family))
}

/// PSD text can identify a face only by its PostScript name. Show its real subfamily too.
pub(crate) fn selected_style(style: &photocraft_doc::text::CharStyle) -> String {
    // Drawn every frame: while the font scan runs or a job holds the engine, the stored style name stands in.
    if let Some(ps) = &style.postscript_name
        && let Some(faces) = faces_unless_busy(&style.font_family)
        && let Some(face) = faces.into_iter().find(|f| f.postscript_name.as_ref() == Some(ps))
    {
        return face.style;
    }
    if style.font_style.is_empty() { if style.italic { "Italic".into() } else { "Regular".into() } } else { style.font_style.clone() }
}

/// Localized style label for the dropdown. The raw string stays the engine's `fontStyle` key;
/// the words (weights and "Italic") are translated in the `fontWeight` context, where "Light"
/// means a weight — unlike the Camera Raw "Light" section.
pub fn style_label(style: &str) -> String {
    style.split(' ').map(|w| crate::i18n::tr_ctx(crate::i18n::current(), "fontWeight", w)).collect::<Vec<_>>().join(" ")
}

/// Starts scanning the installed fonts on a background thread (desktop start-up), so choosing
/// the Type tool doesn't stall the UI while they are read (#3021), and follows fonts installed
/// while the app runs (`installed_fonts`). Does nothing on the web.
pub fn warm_fonts() {
    #[cfg(not(target_arch = "wasm32"))]
    crate::text::installed_fonts::start();
    photocraft_text::warm_shared();
}

/// The text the font menu's preview sets: the selected characters while typing, else the type
/// target's whole text, on one line and at most 60 characters. `None` without a type target or
/// with blank text (the preview then shows its sample).
pub(super) fn preview_text(app: &PhotocraftApp) -> Option<String> {
    let (layer, range) = defaults::target(app)?;
    let text = &crate::type_tool::text_layer(&app.session.active()?.doc, crate::type_tool::LayerId(layer))?.text;
    use crate::type_tool::defaults;

    let (start, len) = range.map_or((0, usize::MAX), |[a, b]| (a, b.saturating_sub(a)));
    preview_line(text.chars().skip(start).take(len))
}

/// Keep only the preview prefix. Whitespace is tentative until a following nonblank character
/// proves it is inside a line; a line ending discards it, just as trimming before joining does.
pub(super) fn preview_line(chars: impl Iterator<Item = char>) -> Option<String> {
    const LIMIT: usize = 60;
    let mut line = String::with_capacity(LIMIT);
    let (mut count, mut end, mut end_count, mut in_line) = (0, 0, 0, false);
    for c in chars {
        if matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            line.truncate(end);
            count = end_count;
            in_line = false;
        } else if c.is_whitespace() {
            if in_line && count < LIMIT {
                line.push(c);
                count += 1;
            }
        } else {
            if !in_line && !line.is_empty() {
                line.push(' ');
                count += 1;
            }
            if count == LIMIT {
                return Some(line);
            }
            line.push(c);
            count += 1;
            end = line.len();
            end_count = count;
            in_line = true;
            if count == LIMIT {
                return Some(line);
            }
        }
    }
    line.truncate(end);
    (!line.is_empty()).then_some(line)
}

/// The scripts the font pickers' script row offers: Latin, the Indic scripts, then the East Asian ones and Thai.
const PICKER_SCRIPTS: [FontScript; 13] = [
    FontScript::Latin,
    FontScript::Devanagari,
    FontScript::Bengali,
    FontScript::Gurmukhi,
    FontScript::Gujarati,
    FontScript::Odia,
    FontScript::Tamil,
    FontScript::Telugu,
    FontScript::Kannada,
    FontScript::Malayalam,
    FontScript::EastAsian,
    FontScript::Japanese,
    FontScript::Thai,
];

/// The font picker's most recent families the settings may hold, whatever the preference says.
const MAX_RECENT_FONTS: usize = 100;

/// What the font pickers of one pass edit: the stars, recents and filters. The picker writes them through its
/// `Bind`s, so the values live here, owned by the caller, until [`finish_font_state`] stores what changed.
pub(crate) struct FontSourceState {
    /// The picker's settings as the pass edits them.
    pub(crate) settings: FontPickerSettings,
    /// The settings as the pass began, to tell what the pass changed.
    before: FontPickerSettings,
    filters: FontFilters,
    preview_text: Option<String>,
    served: Vec<String>,
}

/// The state for one pass's pickers: settings from the prefs and `UiState.recent_fonts`, the filters from
/// `UiState.font_filters`, the preview text and the served families the catalog lacks.
pub(crate) fn font_state(app: &PhotocraftApp) -> FontSourceState {
    let prefs = app.session.prefs();
    // `FontPickerSettings` is non-exhaustive: start from its default and set every field.
    let mut settings = FontPickerSettings::default();
    settings.favorites = photocraft_engine::font_library_cmds::favorite_fonts(&app.session);
    settings.recent = app.ui.recent_fonts.clone();
    settings.recent_limit = (prefs.type_.recent_fonts as usize).clamp(10,MAX_RECENT_FONTS);
    settings.preview = match prefs.type_.font_preview {
        FontPreview::Off => FontPreviewSize::None,
        FontPreview::Small => FontPreviewSize::Small,
        FontPreview::Medium => FontPreviewSize::Medium,
        FontPreview::Large => FontPreviewSize::Large,
        FontPreview::ExtraLarge => FontPreviewSize::ExtraLarge,
        FontPreview::Huge => FontPreviewSize::Huge,
    };
    settings.names_in_english = prefs.type_.show_font_names_in_english;
    // The families that cover the interface language's script list as a group under the recents (#15305).
    settings.language_fonts_first = true;
    let catalog = photocraft_text::fonts::catalog();
    let served = photocraft_text::served::families().into_iter().filter(|f| catalog.family(f).is_none()).collect();
    FontSourceState { before: settings.clone(), settings, filters: app.ui.font_filters.clone(), preview_text: preview_text(app), served }
}

#[cfg(test)]
#[path = "localized_font_order_tests.rs"]
mod localized_font_order_tests;

impl FontSourceState {
    /// The picker's source over this state. A typed search matches family and style names and lists "Family Style"
    /// rows (#17345); every picker over it applies the picked style with the family. The unfiltered list has the
    /// emoji families in their own section after the recents (#17350).
    pub(crate) fn source(&mut self) -> FontPickerSource<'_> {
        let catalog = photocraft_text::fonts::catalog();
        let mut source = FontPickerSource::new(catalog)
            .search_styles(true)
            .emoji_section(true)
            .settings(Bind::bound(&mut self.settings))
            .filters(Bind::bound(&mut self.filters))
            .served(&self.served)
            .scripts(&PICKER_SCRIPTS);
        if let Some(text) = self.preview_text.as_deref() {
            source = source.preview_text(text);
        }
        source
    }
}

/// Stores what the pass's pickers changed: a changed star as `type.font.favorite {family, on}` (favourites stay
/// engine prefs), the recent list (capped by the preference at once) and the filters.
pub(crate) fn finish_font_state(app: &mut PhotocraftApp, state: FontSourceState) {
    let FontSourceState { settings, before, filters, .. } = state;
    let stars = before
        .favorites
        .iter()
        .filter(|f| !settings.favorites.contains(f))
        .map(|f| (f, false))
        .chain(settings.favorites.iter().filter(|f| !before.favorites.contains(f)).map(|f| (f, true)));
    for (family, on) in stars {
        if let Err(e) = app.run("type.font.favorite", json!({"family": family, "on": on})) {
            app.ui.status = e;
            app.ui.status_error = true;
        }
    }
    // The cap applies on every pass, so lowering the preference trims the list without a pick.
    let cap = (app.session.prefs().type_.recent_fonts as usize).clamp(10,MAX_RECENT_FONTS);
    let mut recent = settings.recent;
    recent.truncate(cap);
    if recent != app.ui.recent_fonts {
        app.ui.recent_fonts = recent;
    }
    app.ui.font_filters = filters;
}

#[cfg(any(target_os = "macos", windows))]
fn associated(family: &str, query: &str) -> bool {
    const NAMES: &[(&str, &str)] = &[
        ("mtnewdigitaldisplay", "美团 美团新数字体"), ("meituan","美团"), ("mtfin","美团"), ("美团新数字体","美团 mtnewdigitaldisplay"),
        ("misans", "小米 xiaomi redmi 米家 红米 后来者 总有机会"),
        ("opposans", "欧珀 绿厂 黑厂 一加"),
        ("harmonyos", "华为 遥遥领先 永远追不上 鸿蒙 花厂 hm hongmeng"),
        ("huaweisans", "华为 遥遥领先 永远追不上 花厂"),
        ("vivo", "维沃 蓝厂"),
        ("pingfang", "苹果 苹方 萍方 pf"),
        ("sfpro", "苹果 三藩 旧金山"),
        ("sourcehansans", "思源黑体 思黑 adobe"),
        ("sourcehanserif", "思源宋体 思宋 adobe"),
        ("notosans", "谷歌 思源黑体 google"),
        ("notoserif", "谷歌 思源宋体 google"),
        ("alibaba", "阿里巴巴 普惠体 淘宝"),
        ("dingtalk", "钉钉 进步体"),
        ("tencent", "腾讯 企鹅"),
        ("wechat", "微信 微信读书"),
        ("douyin", "抖音 字节"),
        ("microsoftyahei", "微软 微软雅黑 微软正黑 雅黑 windows"),
        ("simhei", "黑体 中易"),
        ("simsun", "宋体 中易"),
        ("kaiti", "楷体"),
        ("songti", "宋体"),
        ("heiti", "黑体"),
        ("fangsong", "仿宋"),
        ("youyuan", "幼圆"),
        ("fz", "方正"),
        ("hanyi", "汉仪"),
        ("helvetica", "赫尔维提卡 瑞士"),
        ("arial", "爱丽儿 微软"),
        ("timesnewroman", "新罗马 衬线"),
        ("din", "数字 德国"),
        ("hanzipen", "翩翩 手写"),
        ("yuanti", "圆体"),
        ("wenquanyi", "文泉驿"),
    ];
    let key: String = family.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    key.contains(query) || NAMES.iter().any(|(name, aliases)| key.contains(name) && aliases.contains(query))
}
#[cfg(any(target_os = "macos", windows))]
type FontLinks = std::collections::BTreeMap<String, Vec<String>>;

#[cfg(any(target_os = "macos", windows))]
pub(crate) struct FamilySearch<'a> {
    term: &'a str,
    aliases: Vec<String>,
}

#[cfg(any(target_os = "macos", windows))]
impl<'a> FamilySearch<'a> {
    pub(crate) fn new(ctx: &egui::Context, term: &'a str) -> Self {
        if term.is_empty() {
            return Self { term, aliases: Vec::new() };
        }
        let key = egui::Id::unique("station-font-links");
        let links = ctx.data(|d| d.get_temp::<std::sync::Arc<FontLinks>>(key)).unwrap_or_else(|| {
            let path = crate::export_dialog::studio::config().join("font-keywords.json");
            let map = std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<FontLinks>(&b).ok()).unwrap_or_default();
            let links = std::sync::Arc::new(map);
            ctx.data_mut(|d| d.insert_temp(key, links.clone()));
            links
        });
        Self::with_links(term, &links)
    }

    fn with_links(term: &'a str, links: &FontLinks) -> Self {
        let mut aliases: Vec<_> = include_str!("../../station-fonts.tsv").lines()
            .filter_map(|v| v.split_once('\t'))
            .filter(|(_, keys)| keys.to_lowercase().contains(term))
            .map(|(name, _)| name.to_lowercase()).collect();
        aliases.extend(links.iter().filter(|(key, _)| key.to_lowercase().contains(term))
            .flat_map(|(_, names)| names.iter().map(|n| n.to_lowercase())));
        Self { term, aliases }
    }

    pub(crate) fn matches(&self, family: &str) -> bool {
        if self.term.is_empty() || rank(family, self.term) < 3 { return true; }
        let name = family.to_lowercase();
        self.aliases.iter().any(|alias| !alias.is_empty() && name.contains(alias))
    }
}

#[cfg(all(test, any(target_os = "macos", windows)))]
#[test]
fn station_font_keywords() {
    let links = FontLinks::from([("工作用".into(), vec!["Example Sans".into()])]);
    for (term, name) in [("支付宝", "AlipayNumber"), ("支付宝", "AlibabaSans102 V2 Num_Alipay"),
                         ("微信", "WeChat Sans Std"), ("蓝厂", "vivo Sans SC VF"),
                         ("工作用", "Example Sans"), ("arial", "Arial")] {
        assert!(FamilySearch::with_links(term, &links).matches(name), "{term} / {name}");
    }
    assert!(!FamilySearch::with_links("支付宝", &links).matches("Arial"));
}

#[cfg(any(target_os = "macos", windows))]
pub(super) fn related_search(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    search_field(app, ui, None);
}

#[cfg(any(target_os = "macos", windows))]
pub(super) fn search_field(app: &mut PhotocraftApp, ui: &mut egui::Ui, compact: Option<(&str, &str)>) {
    let id = ui.scope_id().with("studio-find-font")
        .with(app.session.active().map(|s| (s.doc.id.0, s.active_layer)));

    let mut pick = None;
    let english=app.session.prefs().type_.show_font_names_in_english;
    let mut picked_style=None;
    let mut hovered=None;
    let search = ui.ctx().data(|v| v.get_temp::<String>(id));
    let width = if compact.is_some() { 180. } else { ui.available_width().max(100.) };
    let current = compact.map(|(name, _)| name.to_owned())
        .unwrap_or_else(|| super::values::character_values(app).family.unwrap_or_default());
    // Keep the displayed name selectable without filtering until the first edit.
    let mut query = search.clone().unwrap_or_else(|| display_family(&current, english));
    let input = id.with("input");
    let edit = ui.add(egui::TextEdit::singleline(&mut query).id(input).margin(egui::Margin::symmetric(5,3))
        .desired_width(width));
    ui.ctx().accesskit_node_builder(edit.id, |node| node.set_label(if english { "Font family" } else { "字体名称" }));
    if edit.gained_focus() && search.is_none() && !edit.changed()
        && let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), input)
    {
        use egui::text::{CCursor, CCursorRange};
        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(query.chars().count()))));
        state.store(ui.ctx(), input);
        ui.ctx().request_repaint();
    }
    let popup=id.with("list");
    if edit.changed(){ui.ctx().data_mut(|d|d.insert_temp(id,query.clone()));}
    if edit.clicked() || edit.changed() || edit.gained_focus() { egui::Popup::open_id(ui.ctx(),popup); }
    let filter = if search.is_some() || edit.changed() { query.as_str() } else { "" };
    let term: String = filter.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    // A menu handles letter keys itself. Keep typing and IME composition in the editor.
    let list_width = edit.rect.width().max(300.).min(ui.ctx().content_rect().width() - 18.);
    let screen = ui.ctx().content_rect();
    let above = edit.rect.top() - screen.top();
    let below = screen.bottom() - edit.rect.bottom();
    let upward = below < 560. && above > below;
    let height = (if upward { above } else { below } - 24.).clamp(110., 650.);
    use egui::emath::RectAlign;
    egui::Popup::from_response(&edit).id(popup).open_memory(None)
        .align(if upward { RectAlign::TOP_START } else { RectAlign::BOTTOM_START })
        .align_alternatives(&[])
        .layout(egui::Layout::top_down_justified(egui::Align::Min))
        .width(list_width).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(list_width - 16.);
        ui.set_max_height(height);
        let names = families();
        let search = FamilySearch::new(ui.ctx(), &term);
        let mut found: Vec<_> = names.iter().filter(|n| search.matches(n)).collect();
        if term.is_empty() {
            found.sort_by_cached_key(|name| app.ui.recent_fonts.iter().position(|n| n == *name).unwrap_or(usize::MAX));
        } else {
            found.sort_by_cached_key(|n| rank(n, &term));
        }
        if term.starts_with("vivo") {
            if let Some(index) = found.iter().position(|name| name.eq_ignore_ascii_case("vivo Sans SC VF")) {
                found[..=index].rotate_right(1);
            }
        }
        ui.weak(format!("{} · {}",crate::i18n::station("字体家族"),found.len()));
        let cursor=id.with("family-cursor");
        let mut ix=if edit.changed(){0}else{ui.ctx().data(|d|d.get_temp::<usize>(cursor)).unwrap_or(0)};
        if edit.has_focus() && !term.is_empty(){
            if ui.input(|i|i.key_pressed(egui::Key::ArrowDown)){ix=ix.saturating_add(1);}
            if ui.input(|i|i.key_pressed(egui::Key::ArrowUp)){ix=ix.saturating_sub(1);}
        }
        let expanded_id = id.with("expanded-family");
        let searching = !term.is_empty();
        let expanded = ui.ctx().data(|d| d.get_temp::<String>(expanded_id));
        let mut rows=Vec::new();
        for family in &found {
            rows.push((*family,None));
            if searching || expanded.as_ref() == Some(*family) {
                let mut faces=photocraft_text::fonts::catalog().styles(family);
                faces.sort_by_key(|f|(!regular(&f.style),f.weight as u16,f.italic));
                faces.dedup_by(|a,b|a.style==b.style);
                for f in faces { rows.push((*family,Some((f.style,f.weight as u16,f.italic)))); }
            }
        }
        ix = ix.min(rows.len().saturating_sub(1));
        ui.ctx().data_mut(|d| d.insert_temp(cursor, ix));
        if searching && edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            if let Some((family, face)) = rows.get(ix) {
                pick = Some((*family).clone());
                picked_style = face.as_ref().map(|f| f.0.clone());
            }
            ui.close();
        }
        const ROW: f32 = 20.;
        ui.spacing_mut().item_spacing.y = 1.;
        let list_height = ui.available_height().clamp(ROW, 20. * (ROW + 1.) - 1.);
        egui::ScrollArea::vertical().id_salt((&term,id)).min_scrolled_height(list_height).max_height(list_height).auto_shrink([false, true])
            .show_rows(ui, ROW, rows.len(), |ui, range| {
            for i in range {
                let (family,face)=&rows[i];
                let (label,pad)=match face {
                    Some((name,w,_))=>(format!("{name}  ·  {w}"),24.),
                    None=>(display_family(family,english),7.),
                };
                let (rect,r)=ui.allocate_exact_size(egui::vec2(ui.available_width(),ROW),egui::Sense::click());
                if searching && ix == i {
                    ui.painter().rect_filled(rect,4.,ui.visuals().selection.bg_fill.gamma_multiply(0.28));
                    if ui.input(|i|i.key_pressed(egui::Key::ArrowDown)||i.key_pressed(egui::Key::ArrowUp)){r.scroll_to_me(None);}
                }
                if r.hovered() {
                    ui.painter().rect_filled(rect,4.,ui.visuals().widgets.hovered.bg_fill);
                    hovered=Some(((*family).clone(),face.clone()));
                }
                ui.painter().with_clip_rect(rect).text(rect.left_center()+egui::vec2(pad,0.),egui::Align2::LEFT_CENTER,
                    &label,egui::FontId::proportional(12.),ui.visuals().text_color());
                if face.is_none() && !searching {
                    let center = rect.right_center() - egui::vec2(12., 0.);
                    let open = expanded.as_ref() == Some(*family);
                    let axis = if open { egui::vec2(0., 1.) } else { egui::vec2(1., 0.) };
                    let cross = egui::vec2(-axis.y, axis.x);
                    let base = center - axis * 2.;
                    for sign in [-1., 1.] {
                        ui.painter().line_segment([base + cross * (sign * 3.5), center + axis * 2.],
                            egui::Stroke::new(1.3, ui.visuals().text_color()));
                    }
                    if r.clicked() && r.interact_pointer_pos().is_some_and(|p| p.x >= rect.right() - 26.) {
                        ui.ctx().data_mut(|d| {
                            if open { d.remove::<String>(expanded_id); }
                            else { d.insert_temp(expanded_id, (*family).clone()); }
                        });
                        edit.request_focus();
                        continue;
                    }
                }
                if r.on_hover_text(family.as_str()).clicked(){
                    pick=Some((*family).clone());
                    picked_style=face.as_ref().map(|f|f.0.clone());
                    ui.close();
                }
            }
        });
    });
    let preview_id=id.with("hover");
    if let Some((family,face))=hovered.filter(|_|pick.is_none() && egui::Popup::is_id_open(ui.ctx(),popup)) {
        crate::type_font_preview::preview_weight(app,family,face);
        ui.ctx().data_mut(|d|d.insert_temp(preview_id,true));
    } else if ui.ctx().data_mut(|d|d.remove_temp::<bool>(preview_id)).is_some(){
        crate::type_font_preview::clear(app);
    }
    if edit.has_focus() || edit.lost_focus() {
        if super::panel::field_exit_key(ui) {
            egui::Popup::close_id(ui.ctx(), popup);
            edit.surrender_focus();
        }
    }
    if pick.is_none() && egui::Popup::is_id_open(ui.ctx(), popup)
        && (edit.changed() || edit.clicked() || ui.memory(|m| m.focused().is_none()))
        && !ui.input(|i| i.pointer.any_down() || i.key_pressed(egui::Key::Escape))
    {
        edit.request_focus();
    }
    if edit.has_focus() {
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("station.font-search.focus"), input));
    }
    if pick.is_some() || (!edit.has_focus() && !egui::Popup::is_id_open(ui.ctx(),popup)){
        ui.ctx().data_mut(|d|d.remove::<String>(id));
    }
    if let Some(family) = pick {
        edit.surrender_focus();
        recent(app,&family);
        photocraft_text::served::request(&family);
        let variants = styles(&family);
        let preferred = picked_style.as_deref().unwrap_or_else(|| compact.map_or(app.ui.tool_options.type_style.as_str(), |(_, style)| style));
        let style = variants
            .iter()
            .find(|v| v.as_str() == preferred)
            .or_else(|| variants.iter().find(|v| matches!(v.as_str(), "Regular" | "常规" | "Normal")))
            .or_else(|| variants.first())
            .cloned()
            .unwrap_or_else(|| "Regular".into());
        app.ui.tool_options.type_font = family.clone();
        app.ui.tool_options.type_style = style.clone();
        if picked_style.is_none() && super::defaults::formatting_params(app).is_some() {
            super::defaults::apply(app, serde_json::json!({"font":family,"matchFamilyWeight":true}), None);
        } else {
            super::defaults::apply(app, serde_json::json!({"font":family,"fontStyle":style,"keepMissingGlyphs":true}), None);
        }
    }
}

#[cfg(any(target_os="macos",windows))]
pub(crate) fn rank(name:&str,q:&str)->u8{
    if q.is_empty(){return 0}
    let normalize=|s:&str|s.to_lowercase().replace('鴻',"鸿").replace('體',"体").replace('蘋',"苹").chars().filter(|c|c.is_alphanumeric()).collect::<String>();
    let key=normalize(name);
    let local=normalize(&display_family(name,false));
    let q=normalize(q);
    if key == "misans" && matches!(q.as_str(), "米" | "小米" | "米家" | "红米" | "xiaomi" | "redmi" | "mi") {0}
    else if local==q || key==q {0}
    else if local.starts_with(&q)||key.starts_with(&q){1}
    else if local.contains(&q)||associated(name,&q)||
        (key.starts_with("harmonyossans") && "鸿蒙黑体".contains(&q))||
        (key.starts_with("pingfang") && "苹方".contains(&q)){2}
    else {3}
}
#[cfg(any(target_os="macos",windows))]
pub(crate) fn recent(app:&mut PhotocraftApp,name:&str){
    let list=&mut app.ui.recent_fonts;
    list.retain(|v|v!=name);
    list.insert(0,name.to_owned());
    list.truncate((app.session.prefs().type_.recent_fonts as usize).clamp(10,MAX_RECENT_FONTS));
    let dir=crate::export_dialog::studio::config();
    if std::fs::create_dir_all(&dir).is_ok(){
        let _=std::fs::write(dir.join("recent-families.json"),serde_json::to_vec(list).unwrap_or_default());
    }
}

#[cfg(all(test, any(target_os = "macos", windows)))]
#[test]
fn station_misans_first() {
    for query in ["米", "小米", "xiaomi", "红米", "mi"] {
        assert!(rank("MiSans", query) < rank("小米兰亭", query));
        assert!(rank("MiSans", query) < rank("MISANS17", query));
    }
    assert!(rank("小米兰亭", "小米兰亭") < rank("MiSans", "小米兰亭"));
}

#[cfg(all(test, any(target_os = "macos", windows)))]
#[test]
fn station_misans_candidate_list_themes() {
    use egui_kittest::{Harness, kittest::Queryable};
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.run("file.new", serde_json::json!({"width": 200, "height": 100})).unwrap();
    app.session.edit_prefs(|p| p.type_.show_font_names_in_english = true);
    let mut h = Harness::builder().allow_missing_glyphs().with_size(egui::vec2(400., 650.))
        .build_ui_state(|ui, app: &mut Box<PhotocraftApp>| search_field(app, ui, None), app);
    h.get_by_label("Font family").click();
    h.run_steps(3);
    h.event(egui::Event::Text("绿".into()));
    h.run_steps(4);
    for (name, visuals) in [("light", egui::Visuals::light()), ("dark", egui::Visuals::dark())] {
        h.ctx.set_visuals(visuals);
        h.run_steps(3);
        if let Ok(dir) = std::env::var("PCS_SCREENSHOTS") {
            h.render().unwrap().save(format!("{dir}/fonts-{name}.png")).unwrap();
        }
    }
}

#[cfg(all(test, any(target_os = "macos", windows)))]
#[test]
fn station_font_name_copies_before_typing() {
    use egui_kittest::{Harness, kittest::Queryable};
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.session.edit_prefs(|p| p.type_.show_font_names_in_english = true);
    let mut h = Harness::builder().allow_missing_glyphs().with_size(egui::vec2(400., 650.))
        .build_ui_state(|ui, app: &mut Box<PhotocraftApp>| search_field(app, ui, Some(("Open Sans", "SemiBold"))), app);
    h.get_by_label("Font family").click();
    h.run_steps(3);
    h.event(egui::Event::Copy);
    h.step();
    assert!(h.output().platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(text) if text == "Open Sans")));
    h.event(egui::Event::Text("MiSans".into()));
    h.run_steps(2);
    assert_eq!(h.get_by_label("Font family").value().as_deref(), Some("MiSans"));
}
