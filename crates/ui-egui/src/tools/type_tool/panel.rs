use craft::behavior::{EditEvent, IconId, Mixed};
use craft::text::ui::DocUnit;
use craft::text::ui::character::{CharacterControls, OpenTypeRow, ParagraphControls};
use craft::text::ui::type_bar::TypeBarChange;
use craft::text::ui::type_options::{TextAntiAlias, TextOrientation, TypeOptionWords};
use craft::ui::buttons::ToggleButton;
use craft::ui::choice::Segmented;
use craft::ui::contract::{Bind, Entry, Show as _, ShowContainer as _};
use craft::ui::pickers::Select;
use craft::ui::runtime::env::Env;
use craft::ui::sections::Section;
use craft::ui::style::TypeRole;
use photocraft_engine::type_extra_cmds::{KANA_FEATURE_TAG, PROPORTIONAL_METRICS_COMMAND, ROMAN_ITALIC_FEATURE_TAG};

use super::defaults::{apply, apply_defaults, formatting_params, opentype_props, target, target_text};
use super::editing::{edit_home, name_edit_history};
use super::{PhotocraftApp, fonts, json, values};

/// The Character panel's OpenType buttons, in Photoshop's order: (feature tag, command id,
/// tooltip). The tooltips are the Type › OpenType menu labels.
pub(crate) const OPENTYPE_BUTTONS: [(&str, &str, &str); 8] = [
    ("liga", "type.openType.standardLigatures", "Standard Ligatures"),
    ("calt", "type.openType.contextualAlternates", "Contextual Alternates"),
    ("dlig", "type.openType.discretionaryLigatures", "Discretionary Ligatures"),
    ("swsh", "type.openType.swash", "Swash"),
    ("salt", "type.openType.stylisticAlternates", "Stylistic Alternates"),
    ("titl", "type.openType.titlingAlternates", "Titling Alternates"),
    ("ordn", "type.openType.ordinals", "Ordinals"),
    ("frac", "type.openType.fractions", "Fractions"),
];

/// The Character panel's OpenType buttons after the eight [`OPENTYPE_BUTTONS`], in Type › OpenType's order (#21404):
/// (feature tag, command id, tooltip, icon). Each is enabled and pressed as its Type menu row is.
const EAST_ASIAN_OPENTYPE_BUTTONS: [(&str, &str, &str, &str); 3] = [
    ("palt", PROPORTIONAL_METRICS_COMMAND, "Proportional Metrics", "text"),
    (KANA_FEATURE_TAG, "type.openType.kana", "Kana", "text"),
    (ROMAN_ITALIC_FEATURE_TAG, "type.openType.romanItalics", "Roman Italics", "text_italic"),
];

/// The command of the Character panel's OpenType button for the feature `tag`.
pub(crate) fn opentype_command(tag: &str) -> Option<&'static str> {
    let eight = OPENTYPE_BUTTONS.iter().map(|&(t, id, _)| (t, id));
    let east_asian = EAST_ASIAN_OPENTYPE_BUTTONS.iter().map(|&(t, id, _, _)| (t, id));
    eight.chain(east_asian).find(|&(button, _)| button == tag).map(|(_, id)| id)
}

/// [`EAST_ASIAN_OPENTYPE_BUTTONS`] as the Character controls draw them, pressed and enabled as the Type menu shows the
/// same rows: Kana and Roman Italics need Japanese text in a font with the feature, Proportional Metrics is always on
/// and greyed. A greyed button's tooltip says why. A pixel layer selected beside the type layers greys only the menu's
/// rows (#32344). With `preview`, a preview of the target's document, Kana and Roman Italics are pressed as it has them.
fn east_asian_opentype_rows(app: &PhotocraftApp, preview: Option<&photocraft_doc::Document>) -> Vec<OpenTypeRow> {
    EAST_ASIAN_OPENTYPE_BUTTONS
        .iter()
        .map(|&(tag, id, name, icon)| {
            let previewed = (id != PROPORTIONAL_METRICS_COMMAND).then(|| values::japanese_toggle_in(app, preview, tag)).flatten();
            let on = previewed.or_else(|| crate::view_cmds::checked(app, id)).unwrap_or(false);
            let row = OpenTypeRow::new(tag, tl!(name), icon).on(Some(on));
            if crate::menus::is_enabled_after_transform(app, id) {
                row
            } else if id == PROPORTIONAL_METRICS_COMMAND {
                row.disabled(tl!("Proportional Metrics is always on"))
            } else {
                row.disabled(tl!("Needs Japanese text in a font that has this feature"))
            }
        })
        .collect()
}

/// Runs an OpenType toggle command on the Character panel's scope: the edited layer's selected
/// characters (or its whole text) while typing, else every selected type layer. The new state
/// is explicit, so it follows the button the user saw rather than the layer's first run. The new
/// state is also new type's (#12463).
pub(crate) fn toggle_opentype(app: &mut PhotocraftApp, id: &str, shown_on: bool) {
    let props = OPENTYPE_BUTTONS.iter().find(|(_, command, _)| *command == id).map(|(tag, _, _)| opentype_props(tag, !shown_on));
    let Some(mut p) = formatting_params(app) else {
        if let Some(props) = props {
            apply_defaults(app, &props);
        }
        return;
    };
    p["on"] = json!(!shown_on);
    if app.run(id, p).is_ok()
        && let Some(props) = props
    {
        apply_defaults(app, &props);
    }
}

/// Properties panel sections for a type layer: Character, Paragraph and Type Options (#155).
pub fn type_properties(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    type_sections(app, ui, true, true, false);
    super::dynamic_text::section(app, ui);
    type_options(app, ui);
}

/// Window › Character / Paragraph (#150): the same controls as Properties, in their own dock
/// group. Without a type target they edit the defaults for the next Type-tool layer.
pub fn character_panel(app: &mut PhotocraftApp, ui: &mut egui::Ui, paragraph: bool) {
    type_sections(app, ui, !paragraph, paragraph, true);
}

/// The Character and/or Paragraph sections.
// Craft can route Escape into a Cancel intent before the field draws.
// Read the original press too, leaving the widget its normal edit semantics.
pub(super) fn field_exit_key(ui: &egui::Ui) -> bool {
    ui.input(|i| i.raw.events.iter().any(|event| matches!(event,
        egui::Event::Key { key: egui::Key::Enter | egui::Key::Escape, pressed: true, modifiers, .. }
            if !modifiers.any()
    ))) || crate::window_keys::escape_this_pass(ui.ctx())
}

fn type_sections(app: &mut PhotocraftApp, ui: &mut egui::Ui, character: bool, paragraph: bool, standalone_panel: bool) {
    if !standalone_panel && target(app).is_none() {
        return;
    }
    // Capture before the fields consume Enter/Escape. Let each field commit
    // or cancel first, then release only the focus that belonged to this panel.
    let exit = field_exit_key(ui);
    let focused = ui.memory(|m| m.focused());
    let start = ui.cursor().top();
    let unit = values::doc_unit(app);
    if character {
        // Only the Character panel has the anti-aliasing select; Properties has it in Type Options.
        if standalone_panel { character_controls(app,ui,unit,true); } else { Section::new(tl!("Character")).show(ui, |ui, _| character_controls(app, ui, unit, false)); }
    }
    if paragraph {
        Section::new(tl!("Paragraph")).show(ui, |ui, _| paragraph_controls(app, ui, unit, standalone_panel));
    }
    if exit && let Some(id) = focused.or_else(|| ui.memory(|m| m.focused())) && let Some(field) = ui.ctx().read_response(id)
        && field.layer_id == ui.layer_id() && field.rect.center().y >= start
        && ui.min_rect().contains(field.rect.center()) {
        ui.memory_mut(|m| m.surrender_focus(id));
        ui.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, egui::Key::Enter);
            i.consume_key(egui::Modifiers::NONE, egui::Key::Escape);
        });
    }
}

fn character_controls(app: &mut PhotocraftApp, ui: &mut egui::Ui, unit: DocUnit, anti_alias: bool) {
    #[cfg(any(target_os = "macos", windows))]
    ui.horizontal(|ui|{
        let w=(ui.available_width()*0.55).floor();
        ui.allocate_ui(egui::vec2(w,23.),|ui| {ui.set_width(w);fonts::related_search(app,ui);});
        let current=values::character_values(app);
        let style=current.style.clone().unwrap_or_default();
        let mut hover = None;
        let mut pick = None;
        let top = ui.cursor().top();
        let screen = ui.ctx().content_rect();
        let height = (top - screen.top()).max(screen.bottom() - top - 24.) - 20.;
        let style_picker = egui::ComboBox::from_id_salt("station-style")
            .width(ui.available_width()).height(height.max(80.)).selected_text(&style).show_ui(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.;
                ui.spacing_mut().interact_size.y = 19.;
                ui.spacing_mut().button_padding.y = 1.;
                for name in values::style_names(app, &current) {
                    let row = ui.selectable_label(style == name, &name);
                    if row.clicked() { pick = Some(name); }
                    else if row.hovered() { hover = Some(name); }
                }
            });
        let key = style_picker.response.id.with("style-hover");
        if let (Some(name), Some(family)) = (hover, current.family.as_ref()) {
            let face = photocraft_text::fonts::catalog().styles(family).into_iter()
                .find(|f| f.style == name).map(|f| (f.style, f.weight as u16, f.italic))
                .unwrap_or((name, 400, false));
            crate::type_font_preview::preview_weight(app, family.clone(), Some(face));
            ui.data_mut(|d| d.insert_temp(key, true));
        } else if ui.data_mut(|d| d.remove_temp::<bool>(key)).is_some() {
            crate::type_font_preview::clear(app);
            ui.ctx().request_repaint();
        }
        if let Some(name) = pick {
            app.ui.tool_options.type_style = name.clone();
            super::defaults::apply(app, serde_json::json!({"fontStyle":name}), None);
        }
        ui.ctx().accesskit_node_builder(style_picker.response.id, |node| node.set_label(if crate::i18n::current().code().starts_with("zh") { "字体样式" } else { "Font style" }));
    });
    let shown = values::character_values(app);
    #[cfg(any(target_os="macos",windows))]
    let families:Vec<String>=Vec::new();
    #[cfg(not(any(target_os="macos",windows)))]
    let families=fonts::families();
    let styles = values::style_names(app, &shown);
    let face = values::face_axes(app,None);
    let mut font_state = fonts::font_state(app);
    let mut controls = CharacterControls::new(tl!("Character"), &shown, &families, &styles).unit(unit);
    let rows=values::character_rows();
    #[cfg(any(target_os="macos",windows))]
    let rows=rows.with(craft::text::ui::character::CharacterRows::STYLE_TOGGLES | craft::text::ui::character::CharacterRows::OPENTYPE,false);
    controls = controls.rows(rows).font_picker(font_state.source());
    if let Some(face) = &face {
        controls = controls.axes(face.view());
    }
    controls = controls.mixed_mark(craft::ui::primitives::MixedMark::QuestionOnWhite);
    // A Type Mask edit has no text colour: the well shows "?", as the options bar's does (#12081).
    if !super::options_bar::colour_applies(app) {
        controls = controls.color_placeholder(craft::behavior::IconId::new(super::options_bar::NO_COLOUR_GLYPH));
    }
    let mut out = controls.show(ui);
    #[cfg(any(target_os="macos",windows))]
    {
        use craft::behavior::IconId;
        use craft::ui::buttons::ToggleButton;
        use craft::ui::contract::Props as _;
        use craft::text::ui::character::{BaselinePosition as Pos, Caps, CharacterChange as Change};
        let styles=[
            ("text_bold","Faux Bold",shown.faux_bold),
            ("text_italic","Faux Italic",shown.faux_italic),
            ("text_all_caps","All Caps",shown.caps.map(|c|c==Caps::AllCaps)),
            ("text_small_caps","Small Caps",shown.caps.map(|c|c==Caps::SmallCaps)),
            ("text_superscript","Superscript",shown.position.map(|c|c==Pos::Superscript)),
            ("text_subscript","Subscript",shown.position.map(|c|c==Pos::Subscript)),
            ("text_underline","Underline",shown.underline),
            ("text_strikethrough","Strikethrough",shown.strikethrough),
        ];
        ui.horizontal_wrapped(|ui|{
            ui.spacing_mut().item_spacing.x=4.;
            for (i,(icon,label,value)) in styles.into_iter().enumerate(){
                let tip=crate::i18n::t(label).to_string();
                let button=ToggleButton::new(tip.clone(),Bind::given(values::shown(value))).icon(IconId::new(icon)).icon_only().tooltip(tip).show(ui);
                out.edits.extend(button.edit.events.map(|on| match i {
                    0=>Change::FauxBold(on),1=>Change::FauxItalic(on),
                    2=>Change::Caps(if on {Caps::AllCaps}else{Caps::Normal}),
                    3=>Change::Caps(if on {Caps::SmallCaps}else{Caps::Normal}),
                    4=>Change::Position(if on {Pos::Superscript}else{Pos::Normal}),
                    5=>Change::Position(if on {Pos::Subscript}else{Pos::Normal}),
                    6=>Change::Underline(on),_=>Change::Strikethrough(on)
                }));
            }
        });
        ui.horizontal_wrapped(|ui|{
            ui.spacing_mut().item_spacing.x=4.;
            let icons=["ligature","ligature","ligature","font_variable","font_similar","text","text_superscript","slash"];
            for ((tag,command,label),icon) in OPENTYPE_BUTTONS.into_iter().zip(icons){
                let tip=crate::i18n::t(label).to_string();
                let button=ToggleButton::new(tip.clone(),Bind::given(shown.opentype.contains(&tag))).icon(IconId::new(icon)).icon_only().tooltip(tip).show(ui);
                if let Some(&on)=button.value() { toggle_opentype(app,command,!on); }
            }
        });
    }
    fonts::finish_font_state(app, font_state);
    values::apply_character_events(app, &out.edits);
    // A typed value outside a field's range committed the closest limit (#17864); text that is not a valid number
    // kept the size (#17865). Either opens its alert once.
    if let Some(alert) = out.invalid_size.take() {
        crate::tools::option_cells::invalid_entry_alert(app, ui, &alert);
    } else if let Some(alert) = out.out_of_range.take() {
        crate::tools::option_cells::range_alert(app, ui, &alert);
    }
    let owner = if anti_alias { crate::type_font_preview::PreviewOwner::CharacterPanel } else { crate::type_font_preview::PreviewOwner::PropertiesPanel };
    values::follow_family(app, owner, std::mem::take(&mut out.preview_family), out.rested_family.as_deref());
    if let Some(request) = out.requests.take_color() {
        values::pick_color(app, request.color.map(|c| [c.r, c.g, c.b]));
    }
    let zh=crate::i18n::current().code().starts_with("zh");
    if anti_alias { ui.horizontal(|ui|{
        ui.spacing_mut().item_spacing.x=3.;
        {
            ui.add_space((ui.available_width() - if zh { 158. } else { 210. }).max(0.));
            ui.label(if zh {"抗锯齿"}else{"Anti-aliasing"});
            let width=ui.available_width();
            let words=Env::of(ui).words::<TypeOptionWords>();
            let active=values::anti_alias(app);
            let mono = values::windows_mono(app);
            let mono_title = if zh { "Windows 风格无抗锯齿" } else { "Windows-style No Anti-Alias" };
            let mut name=active.map(|m|m.label(&words).as_str().to_owned()).unwrap_or_else(||"—".to_string());
            if mono { name = mono_title.into(); }
            #[cfg(any(target_os="macos",windows))]
            if crate::export_dialog::studio::live::weight_active(app){name=crate::i18n::station("浑厚 Plus").into();}
            let picker = egui::ComboBox::from_id_salt("aa").width(width).height(420.).truncate().selected_text(name).show_ui(ui,|ui|{
                for m in values::anti_alias_methods(){
                    #[cfg(any(target_os="macos",windows))]
                    if m == TextAntiAlias::Smooth {
                        crate::export_dialog::studio::live::weight_control(app,ui);
                    }
                    let mut selected=active==Some(m);
                    #[cfg(any(target_os="macos",windows))]
                    { selected &= !crate::export_dialog::studio::live::weight_active(app); }
                    if m == TextAntiAlias::WindowsLcd { ui.separator(); }
                    let option = ui.selectable_label(selected,m.label(&words).as_str().to_owned());
                    ui.ctx().accesskit_node_builder(option.id, |node| node.set_role(egui::accesskit::Role::ListBoxOption));
                    if option.clicked(){
                        #[cfg(any(target_os="macos",windows))]
                        crate::export_dialog::studio::live::weight_off(app);
                        values::station_aa(app,m);
                    }
                }
                let mut show_mono = mono;
                #[cfg(any(target_os="macos",windows))]
                { show_mono &= !crate::export_dialog::studio::live::weight_active(app); }
                if ui.selectable_label(show_mono, mono_title).clicked() {
                    #[cfg(any(target_os="macos",windows))]
                    crate::export_dialog::studio::live::weight_off(app);
                    values::run_command(app, "type.antiAlias.windowsMono");
                }
            }).response.on_hover_text(if zh{"文字抗锯齿"}else{"Anti-aliasing"});
            ui.ctx().accesskit_node_builder(picker.id, |node| node.set_label(words.anti_alias.as_str()));
        }
    }); }
    #[cfg(any(target_os="macos",windows))]
    ui.horizontal(|ui|{
        ui.set_min_height(30.);
        ui.spacing_mut().interact_size.y=26.;
        use craft::text::ui::character::TextAlign;
        ui.spacing_mut().item_spacing.x=2.;
        ui.spacing_mut().button_padding.x=0.;
        let unit = ((ui.available_width()-20.) / 3.).max(1.);
        let align_width = (unit*0.5).min(42.);
        let sizing_menu = target_text(app).is_some_and(|t| matches!(t.shape,photocraft_doc::text::TextShape::Box{..}));
        let size_width = unit-align_width-if sizing_menu { 8. } else { 0. };
        let current=values::paragraph_panel_values(app).align;
        for (i,(align,key,hint)) in [(TextAlign::Left,"left","左对齐"),(TextAlign::Center,"center","居中"),(TextAlign::Right,"right","右对齐")].into_iter().enumerate(){
            let resp=ui.add(egui::Button::selectable(current == Some(align), "").min_size(egui::vec2(align_width,26.))).on_hover_text(crate::i18n::station(hint));
            ui.ctx().accesskit_node_builder(resp.id, |node| node.set_label(crate::i18n::station(hint)));
            let center=resp.rect.center();
            for n in 0..4{
                let w=if n%2==0{13.}else{8.};
                let a=center+egui::vec2(-6.5+(13.-w)*i as f32/2.,n as f32*3.-4.5);
                ui.painter().line_segment([a,a+egui::vec2(w,0.)],egui::Stroke::new(1.35,ui.visuals().text_color()));
            }
            if resp.clicked(){values::station_edit(app,json!({"align":key}));}
        }
        let available=target(app).is_some() && target_text(app).is_some_and(|t|t.orientation==photocraft_doc::text::Orientation::Horizontal && matches!(t.shape,photocraft_doc::text::TextShape::Box{..}|photocraft_doc::text::TextShape::Point));
        ui.add_space(8.);
        if available { studio_sizes(app,ui,size_width); } else {
            for label in ["自动宽度","自动高度","固定尺寸"] {
                size_icon(ui,label,size_width,false,false);
            }
        }
    });
}

fn paragraph_controls(app: &mut PhotocraftApp, ui: &mut egui::Ui, unit: DocUnit, standalone_panel: bool) {
    let shown = if standalone_panel { values::paragraph_panel_values(app) } else { values::paragraph_values(app) };
    let vertical = values::orientation(app) == TextOrientation::Vertical;
    let out = ParagraphControls::new(tl!("Paragraph"), &shown).unit(unit).point_text(values::point_text(app)).vertical(vertical).show(ui);
    values::apply_paragraph_events(app, &out.edits);
    let (_, paras) = values::target_styles(app);
    let zh = crate::i18n::current().code().starts_with("zh");
    let first = paras.first().cloned().unwrap_or_default();
    ui.separator();
    ui.add_enabled_ui(target(app).is_some() && !vertical, |ui| {
        let width = (ui.available_width() - if zh { 94. } else { 148. }).clamp(85., 185.);
        egui::Grid::new(ui.id().with("asian_paragraph")).num_columns(2).spacing([10., 6.]).show(ui, |ui| {
            for (index, (key, label, options)) in [
                ("kinsoku", "避头尾法则", ["默认", "基本禁则", "严格禁则"]),
                ("punctuationCompression", "标点挤压", ["无", "相邻标点", "紧凑"]),
                ("hangingPunctuation", "中文标点溢出", ["无", "常规", "强制"]),
            ].into_iter().enumerate() {
                let get = |p: &photocraft_doc::text::ParagraphStyle| match index {
                    0 => p.kinsoku,
                    1 => p.punctuation_compression,
                    _ => p.cjk_hanging,
                };
                let current = get(&first);
                let mixed = paras.iter().any(|p| get(p) != current);
                let options = if zh { options } else {
                    [["Default", "Basic", "Strict"], ["None", "Adjacent", "Compact"], ["None", "Regular", "Forced"]][index]
                };
                let field_label = ui.label(if zh { label } else { ["Kinsoku", "Compression", "Hanging punctuation"][index] });
                egui::ComboBox::from_id_salt(key).width(width).truncate()
                    .selected_text(if mixed { "—" } else { options[current.min(2) as usize] })
                    .show_ui(ui, |ui| {
                        for (i, text) in options.into_iter().enumerate() {
                            if ui.selectable_label(!mixed && i == current as usize, text).clicked() {
                                values::station_edit(app, json!({(key): i}));
                            }
                        }
                    }).response.labelled_by(field_label.id);
                ui.end_row();
            }
            ui.label(if zh { "中西文间距" } else { "CJK spacing" });
            let mut gap = first.mixed_gap;
            let mixed = paras.iter().any(|p| p.mixed_gap != gap);
            let drag = egui::DragValue::new(&mut gap).range(0..=100).suffix("%");
            let drag = if mixed { drag.custom_formatter(|_, _| "—".into()) } else { drag };
            if ui.add_sized([width, ui.spacing().interact_size.y], drag).changed() {
                values::station_edit(app, json!({"mixedGap":gap}));
            }
            ui.end_row();
        });
    });
}

/// Type Options: anti-aliasing and orientation of the whole layer (the Type menu's commands).
fn type_options(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    if target_text(app).is_none() {
        return;
    }
    let words = Env::of(ui).words::<TypeOptionWords>();
    let methods = values::anti_alias_methods();
    let method_entries: Vec<Entry<TextAntiAlias>> = methods.iter().map(|&m| Entry::new(m, m.label(&words).clone())).collect();
    let orientation_entries =
        [Entry::new(TextOrientation::Horizontal, words.horizontal.clone()), Entry::new(TextOrientation::Vertical, words.vertical.clone())];
    Section::new(tl!("Type Options")).show(ui, |ui, _| {
        let mut edits: Vec<EditEvent<TypeBarChange>> = Vec::new();
        let method = Select::new(words.anti_alias.clone(), Bind::given(values::shown(values::anti_alias(app))), &method_entries).show(ui);
        edits.extend(method.events.map(TypeBarChange::AntiAlias));
        let orientation = Segmented::new(words.orientation.clone(), Bind::given(Mixed::Same(values::orientation(app))), &orientation_entries).show(ui);
        edits.extend(orientation.events.map(TypeBarChange::Orientation));
        values::apply_bar_events(app, &edits);
    });
}

#[cfg(test)]
#[path = "character_panel_leading_auto_display_tests.rs"]
mod character_panel_leading_auto_display_tests;

#[cfg(test)]
#[path = "character_panel_preset_lists_tests.rs"]
mod character_panel_preset_lists_tests;

#[cfg(test)]
#[path = "character_panel_digits_tests.rs"]
mod character_panel_digits_tests;

#[cfg(test)]
#[path = "character_panel_anti_alias_tests.rs"]
mod character_panel_anti_alias_tests;

#[cfg(test)]
#[path = "character_panel_language_tests.rs"]
mod character_panel_language_tests;

#[cfg(any(target_os = "macos", windows))]
fn size_icon(ui:&mut egui::Ui,label:&str,width:f32,selected:bool,enabled:bool)->egui::Response{
    let r=ui.add_enabled(enabled,egui::Button::selectable(selected, "").min_size(egui::vec2(width,26.)));
    let color=if enabled {ui.visuals().text_color()}else{ui.visuals().weak_text_color()};
    let stroke=egui::Stroke::new(1.35,color);
    let pt=|x,y|r.rect.center()+if label=="自动高度"{egui::vec2(y,x)}else{egui::vec2(x,y)};
    if label=="固定尺寸" {
        ui.painter().rect_stroke(egui::Rect::from_center_size(r.rect.center(),egui::vec2(14.,12.)),1.,stroke,egui::StrokeKind::Inside);
    } else {
        ui.painter().line_segment([pt(-5.,0.),pt(5.,0.)],stroke);
        for s in [-1.,1.]{
            ui.painter().line_segment([pt(8.*s,-6.),pt(8.*s,6.)],stroke);
            for y in [-3.,3.] {ui.painter().line_segment([pt(2.*s,y),pt(5.*s,0.)],stroke);}
        }
    }
    r.on_hover_text(crate::i18n::station(label)).on_disabled_hover_text(crate::i18n::station(label))
}

#[cfg(any(target_os="macos",windows))]
fn studio_sizes(app: &mut PhotocraftApp, ui: &mut egui::Ui, width: f32) {
    use photocraft_doc::text::{Orientation, TextShape};
    let (Some((id, _)), Some(t)) = (target(app), target_text(app)) else { return };
    if t.orientation != Orientation::Horizontal {
        return;
    }
    let (current, mut w, mut h) = match t.shape {
        TextShape::Point => ("autoWidth", 0., 0.),
        TextShape::Box { width, height, .. } => (if t.paragraphs.first().is_some_and(|r| r.style.auto_height) { "autoHeight" } else { "fixed" }, width, height),
        _ => return,
    };
    let mut next = None;
    {
        ui.spacing_mut().item_spacing.x = 2.;
        for (key, label, hint) in [
            ("autoWidth", "自动宽度", "文字随输入横向延伸"),
            ("autoHeight", "自动高度", "按固定宽度换行，高度跟随内容"),
            ("fixed", "固定尺寸", "手动调整文本框宽度和高度"),
        ] {
            if size_icon(ui,label,width,current==key,true).on_hover_text(crate::i18n::station(hint)).clicked() && key != current {
                next = Some(json!({"layer":id,"sizing":key}));
            }
        }
    }
    if current != "autoWidth" {
        ui.menu_button("…",|ui| {
            let x = ui.add(egui::DragValue::new(&mut w).range(1.0..=300000.).prefix(crate::i18n::station("宽 ")).suffix(" px"));
            let y = ui.add_enabled(current == "fixed", egui::DragValue::new(&mut h).range(1.0..=300000.).prefix(crate::i18n::station("高 ")).suffix(" px"));
            if x.drag_stopped() || y.drag_stopped() || ((x.changed() || y.changed()) && !x.dragged() && !y.dragged()) {
                next = Some(json!({"layer":id,"sizing":current,"frameWidth":w,"frameHeight":h}));
            }
        });
    }
    if let Some(params) = next
        && let Err(e) = app.run("type.edit", params)
    {
        app.ui.status_error = true;
        app.ui.status = e;
    }
}

#[cfg(all(test, any(target_os="macos",windows)))]
#[test]
fn station_compact_panels() {
    for (name, theme) in [("dark",egui::Theme::Dark),("light",egui::Theme::Light)] {
        for image in [false,true] {
            let mut app=PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
            app.run("file.new",json!({"width":240,"height":180})).unwrap();
            let size=if image {egui::vec2(334.,680.)} else {egui::vec2(300.,358.)};
            let mut h=egui_kittest::Harness::builder().allow_missing_glyphs().with_size(size).with_theme(theme)
                .with_context_setup(crate::theme::install_fonts).build_ui_state(move |ui, app: &mut Box<PhotocraftApp>|{
                    if image {crate::export_dialog::studio::panel(app,ui,"studioImage");}
                    else {character_panel(app,ui,false);}
                },app);
            h.run_steps(4);
            if let Ok(dir)=std::env::var("PCS_SCREENSHOTS"){
                h.render().unwrap().save(format!("{dir}/compact-{name}-{image}.png")).unwrap();
            }
        }
    }
}
