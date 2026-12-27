//! The panel registry: every panel PhotoCraft shows in its workspace, with its name, icon, size policy, body and
//! panel menu, and the built-in workspaces those panels are arranged in.
//!
//! The dock (`panel_docking`) reads a panel's spec and body from here; the framework reads each panel's menu states as
//! a command source of its own ([`PanelEntry::states`]) and runs its fired commands through [`run_fired`]. One
//! arrangement serves every theme.

use craft::behavior::Axis;
use craft::behavior::dock::{Action, Column, DockEdge, Floating, Group, Layout, Node, Permissions, SplitSize, Workspace};
use craft::color_ui::ui::{ColorPanelCommand, ColorPanelLayout, ColorPanelMenu, ColorPanelShown};
use craft::ui::contract::{Scroll, ShowContainer as _};
use craft::ui::docking::DockHeights;
use craft::ui::layout_components::Stack;
use craft::ui::menu::PanelRow;
use craft::ui::runtime::commands::{CommandRef, CommandSet as _, CommandState};
use egui::{Rect, pos2, vec2};

use std::sync::Arc;

use super::PhotocraftApp;
use crate::app::framework::{SourceStates, StatesOf, derived_states, no_states};

/// One registered panel.
pub(crate) struct PanelEntry {
    /// The stable id: the dock's panel key, the `window.panel.<id>` command suffix and the saved layouts' name.
    pub id: &'static str,
    /// The translated name: tab text, menu rows and the icon's accessible name.
    pub label: fn() -> String,
    /// The icon of the panel's iconic form.
    pub icon: &'static str,
    /// The heights its group asks for in a dock column; the first panel of each group carries them.
    pub heights: Option<DockHeights>,
    /// The least body size, width and height.
    pub min: [f32; 2],
    /// The size the panel floats at, for the panels that float by default.
    pub float_size: Option<[f32; 2]>,
    /// Draws the panel's contents.
    pub body: fn(&mut PhotocraftApp, &mut egui::Ui),
    /// The rows of the panel's menu, before the dock's own rows.
    pub rows: fn(&PhotocraftApp) -> Vec<PanelRow>,
    /// The state of each command the rows name, for a panel whose rows are a framework command set: a value derived
    /// under the panel's id from what the states read, so one panel's change builds only its own.
    pub states: StatesOf,
    /// Runs a fired command of the panel's command set; `false` when the command is not the panel's.
    pub run: fn(&mut PhotocraftApp, &egui::Context, &CommandRef) -> bool,
}

/// The toolbar: a column of tool buttons that docks, floats and resizes in whole tool columns like a panel of its own.
/// Its group view (`panel_docking`) draws the rail in the group's full rect.
pub(crate) const TOOLBAR: &str = "toolbar";

/// The panel that holds the document area. It never moves, floats or closes, and panels open beside it.
pub(crate) const CANVAS: &str = "canvas";

/// The canvas panel's least body size.
pub(crate) const CANVAS_MIN: [f32; 2] = [200.0, 120.0];

/// The least width of a panel's body.
const MIN_WIDTH: f32 = 220.0;

/// The standalone Tool Presets window, one list cell and its scrollbar gutter wide.
pub(super) const TOOL_PRESETS_FLOAT_WIDTH: f32 = 208.0;

fn no_rows(_: &PhotocraftApp) -> Vec<PanelRow> {
    Vec::new()
}

/// The body of a panel whose group view draws it.
fn drawn_by_group_view(_: &mut PhotocraftApp, _: &mut egui::Ui) {}

fn runs_nothing(_: &mut PhotocraftApp, _: &egui::Context, _: &CommandRef) -> bool {
    false
}

/// A panel with no menu rows, a 220-point least width and `least` points of body height, docked by default.
const fn panel(id: &'static str, label: fn() -> String, icon: &'static str, least: f32, body: fn(&mut PhotocraftApp, &mut egui::Ui)) -> PanelEntry {
    PanelEntry { id, label, icon, heights: None, min: [MIN_WIDTH, least], float_size: None, body, rows: no_rows, states: no_states, run: runs_nothing }
}

/// A panel that floats by default at `size`.
const fn floating(id: &'static str, label: fn() -> String, icon: &'static str, size: [f32; 2], body: fn(&mut PhotocraftApp, &mut egui::Ui)) -> PanelEntry {
    PanelEntry { float_size: Some(size), ..panel(id, label, icon, LEAST, body) }
}

/// Shows `body`, whose content neither fills the group nor scrolls itself, in a stack that fills the group and scrolls
/// vertically. Bodies whose root fills the group scroll themselves and are shown as they are.
fn scrolled(app: &mut PhotocraftApp, ui: &mut egui::Ui, body: fn(&mut PhotocraftApp, &mut egui::Ui)) {
    Stack::new().fill().scroll(Scroll::vertical()).show(ui, |ui, _| {
        let y=ui.cursor().top();
        body(app,ui);
        #[cfg(any(target_os="macos",windows))]
        if let Some(id)=app.delivery.measuring.clone(){
            let h=(ui.cursor().top()-y+12.).ceil();
            if h.is_finite() && h>=50.{app.delivery.limits.insert(id,h);}
        }
    });
}

/// The least body height of a group other than Layers and Brushes.
const LEAST: f32 = 50.0;

// Group heights exclude the tab strip. The dock fills each column with its last open group, which asks for its `fill`:
// Layers wants room for about ten rows at 900 points (#147).
const COLOR_HEIGHTS: DockHeights = DockHeights::new(160.0).compact(100.0).fill(LEAST);
const PROPERTIES_HEIGHTS: DockHeights = DockHeights::new(220.0).compact(130.0).fill(LEAST);
const CHARACTER_HEIGHTS: DockHeights = DockHeights::new(378.0).compact(340.0).fill(LEAST);
const NAVIGATOR_HEIGHTS: DockHeights = DockHeights::new(180.0).compact(110.0).fill(LEAST);
const HISTORY_HEIGHTS: DockHeights = DockHeights::new(170.0).compact(100.0).fill(LEAST);
const LAYERS_HEIGHTS: DockHeights = DockHeights::new(290.0).compact(170.0).fill(470.0);
const BRUSHES_HEIGHTS: DockHeights = DockHeights::new(170.0).compact(120.0).fill(70.0);

/// Every registered panel: the docked panels in their groups' one tab order, top to bottom, then the panels that
/// float or open below the canvas.
pub(crate) static PANELS: &[PanelEntry] = &[
    PanelEntry { min: [0.0, 0.0], states: super::toolbar::source_states, ..panel(TOOLBAR, || tl!("Tools").to_string(), "move", 0.0, drawn_by_group_view) },
    // The Color panel sizes its field to the group and scrolls its slider modes itself (#6000).
    PanelEntry {
        heights: Some(COLOR_HEIGHTS),
        rows: |_| ColorPanelMenu::rows(ColorPanelLayout::ForegroundBackground),
        states: color_source_states,
        run: color_run,
        ..panel("color", || tl!("Color").to_string(), "palette", LEAST, super::color::panel)
    },
    PanelEntry {
        rows: super::swatches_ui::panel_rows,
        states: super::swatches_ui::source_states,
        run: super::swatches_ui::run_fired,
        ..panel("swatches", || tl!("Swatches").to_string(), "swatch_book", LEAST, super::swatches_ui::panel)
    },
    panel("gradients", || tl!("Gradients").to_string(), "blend", LEAST, super::preset_panels::gradients_panel),
    panel("patterns", || tl!("Patterns").to_string(), "grid", LEAST, super::preset_panels::patterns_panel),
    PanelEntry {
        heights: Some(PROPERTIES_HEIGHTS),
        rows: super::properties::masks_flyout::panel_rows,
        states: super::properties::masks_flyout::source_states,
        run: super::properties::masks_flyout::run_fired,
        ..panel("properties", || tl!("Properties").to_string(), "adjustments", LEAST, super::properties::panel)
    },
    panel("adjustments", || tl!("Adjustments").to_string(), "contrast", LEAST, |app, ui| scrolled(app, ui, super::properties::adjustments::panel)),
    PanelEntry {
        heights: Some(CHARACTER_HEIGHTS),
        ..panel(
            "character",
            || tl!("Character").to_string(),
            "type",
            LEAST,
            |app, ui| scrolled(app, ui, |app, ui| crate::type_tool::character_panel(app, ui, false)),
        )
    },
    panel(
        "paragraph",
        || tl!("Paragraph").to_string(),
        "pilcrow",
        LEAST,
        |app, ui| scrolled(app, ui, |app, ui| crate::type_tool::character_panel(app, ui, true)),
    ),
    // The Navigator's preview grows with its group, as in Photoshop (#2726).
    PanelEntry { heights: Some(NAVIGATOR_HEIGHTS), ..panel("navigator", || tl!("Navigator").to_string(), "navigation", LEAST, super::navigator::navigator) },
    PanelEntry {
        rows: super::histogram_panel::panel_rows,
        states: super::histogram_panel::source_states,
        run: super::histogram_panel::run_fired,
        ..panel("histogram", || tl!("Histogram").to_string(), "chart_line", LEAST, |app, ui| scrolled(app, ui, super::histogram_panel::show))
    },
    PanelEntry {
        rows: |_| vec![PanelRow::Command(CommandRef::from(InfoCommand::ColorSamplers))],
        states: info_source_states,
        run: info_run,
        ..panel("info", || tl!("Info").to_string(), "info", LEAST, |app, ui| scrolled(app, ui, super::info::info_panel))
    },
    PanelEntry {
        heights: Some(HISTORY_HEIGHTS),
        rows: super::history_menu_ui::panel_rows,
        states: super::history_menu_ui::source_states,
        run: super::history_menu_ui::run_fired,
        ..panel("history", || tl!("History").to_string(), "clock", LEAST, super::history::history)
    },
    PanelEntry {
        rows: super::actions::menu::panel_rows,
        states: super::actions::menu::source_states,
        run: super::actions::menu::run_fired,
        ..panel("actions", || tl!("Actions").to_string(), "play", LEAST, super::actions::panel)
    },
    PanelEntry {
        rows: super::comps_ui::panel_rows,
        run: super::comps_ui::run_fired,
        ..panel("layerComps", || tl!("Layer Comps").to_string(), "copy", LEAST, super::comps_ui::panel)
    },
    PanelEntry {
        heights: Some(LAYERS_HEIGHTS),
        rows: super::layers_panel_ui::panel_rows,
        states: super::layers_panel_ui::source_states,
        run: super::layers_panel_ui::run_fired,
        ..panel("layers", || tl!("Layers").to_string(), "layers", 110.0, super::layers::layers)
    },
    PanelEntry {
        rows: super::channels_panel::panel_rows,
        states: super::channels_panel::source_states,
        run: super::channels_panel::run_fired,
        ..panel("channels", || tl!("Channels").to_string(), "squares_subtract", 110.0, super::channels_panel::show)
    },
    panel("paths", || tl!("Paths").to_string(), "pen_tool", 110.0, crate::vector_ui::paths_panel),
    PanelEntry { heights: Some(BRUSHES_HEIGHTS), ..panel("brushes", || tl!("Brushes").to_string(), "brush", 70.0, super::brush_panel::brushes::panel) },
    PanelEntry {
        rows: super::brush_panel::panel_rows,
        states: super::brush_panel::source_states,
        run: super::brush_panel::run_fired,
        ..panel("brushSettings", || tl!("Brush Settings").to_string(), "brush_cleaning", 70.0, super::brush_settings::brush_settings)
    },
    PanelEntry {
        rows: super::preset_browser::styles_rows,
        states: super::preset_browser::styles_source_states,
        run: super::preset_browser::styles_run,
        ..floating("styles", || tl!("Styles").to_string(), "sparkles", [300.0, 420.0], |app, ui| scrolled(app, ui, super::preset_panels::styles_panel))
    },
    floating("shapes", || tl!("Shapes").to_string(), "square", [300.0, 420.0], super::preset_panels::shapes_panel),
    floating("toolPresets", || tl!("Tool Presets").to_string(), "target", [TOOL_PRESETS_FLOAT_WIDTH, 380.0], super::preset_panels::tool_presets_panel),
    floating("cloneSource", || tl!("Clone Source").to_string(), "stamp", [300.0, 360.0], |app, ui| scrolled(app, ui, super::preset_panels::clone_source_panel)),
    PanelEntry {
        rows: super::type_panels_ui::styles::panel_rows,
        run: super::type_panels_ui::styles::run_fired,
        ..floating(
            "characterStyles",
            || tl!("Character Styles").to_string(),
            "type",
            [280.0, 360.0],
            |app, ui| super::type_panels_ui::styles::panel(app, ui, false),
        )
    },
    PanelEntry {
        rows: super::type_panels_ui::styles::panel_rows,
        run: super::type_panels_ui::styles::run_fired,
        ..floating(
            "paragraphStyles",
            || tl!("Paragraph Styles").to_string(),
            "pilcrow",
            [280.0, 360.0],
            |app, ui| super::type_panels_ui::styles::panel(app, ui, true),
        )
    },
    // Glyphs and Measurement Log hold collections that scroll themselves.
    floating("glyphs", || tl!("Glyphs").to_string(), "text_cursor", [360.0, 320.0], super::type_panels_ui::glyphs::body),
    // The Timeline docks below the canvas; it lays out its own tracks.
    panel("timeline", || tl!("Timeline").to_string(), "split_horizontal", LEAST, super::timeline_ui::body),
    floating("modifierKeys", || tl!("Modifier Keys").to_string(), "keyboard", [240.0, 140.0], |app, ui| scrolled(app, ui, crate::modifier_keys::panel)),
    floating("gradientEditor", || tl!("Gradient Editor").to_string(), "blend", [520.0, 440.0], |app, ui| scrolled(app, ui, crate::gradient_ui::editor::show)),
    floating("measurementLog", || tl!("Measurement Log").to_string(), "ruler", [620.0, 320.0], crate::tools::analysis::log_panel::body),
    floating("notes", || tl!("Notes").to_string(), "square_plus", [260.0, 300.0], |app, ui| scrolled(app, ui, crate::tools::analysis::notes_panel::body)),
    #[cfg(any(target_os = "macos", windows))]
    PanelEntry {
        min: [112., 86.],
        ..panel("studioStrip", || crate::export_dialog::studio::workspace::strip_name().into(), "grid", LEAST, |app, ui| crate::export_dialog::studio::panel(app, ui, "studioStrip"))
    },
    #[cfg(any(target_os = "macos", windows))]
    PanelEntry {
        min: [244., 86.],
        ..panel("studioImage", || crate::i18n::station("AI 图像工具").into(), "station-ai", LEAST, |app, ui| crate::export_dialog::studio::panel(app, ui, "studioImage"))
    },
    #[cfg(any(target_os = "macos", windows))]
    floating("studioCreate", || crate::i18n::station("AI 创作台").into(), "palette", [978., 660.], |app, ui| crate::export_dialog::studio::panel(app, ui, "studioCreate")),
    #[cfg(any(target_os = "macos", windows))]
    floating("studioDeal", || crate::i18n::station("AI发牌手").into(), "grid", [1160., 724.], |app, ui| crate::export_dialog::studio::panel(app, ui, "studioDeal")),
    #[cfg(any(target_os = "macos", windows))]
    floating("studioAccounts", || crate::i18n::station("API 控制台").into(), "adjustments", [788., 545.], |app, ui| crate::export_dialog::studio::panel(app, ui, "studioAccounts")),
    #[cfg(any(target_os = "macos", windows))]
    floating("studioWords", || crate::i18n::station("大爆炸").into(), "text_cursor", [480., 550.], |app, ui| crate::export_dialog::studio::panel(app, ui, "studioWords")),
    #[cfg(any(target_os = "macos", windows))]
    floating("studioTidy", || "整理图层".into(), "layers", [416., 510.], |app, ui| crate::export_dialog::studio::panel(app, ui, "studioTidy")),
    #[cfg(any(target_os = "macos", windows))]
    floating("studioLedger", || "计时与记账".into(), "ruler", [415., 470.], |app, ui| crate::export_dialog::studio::panel(app, ui, "studioLedger")),
    #[cfg(any(target_os = "macos", windows))]
    floating("studioMusic", || crate::i18n::station("在线音乐").into(), "history", [660., 456.], |app, ui| crate::export_dialog::studio::panel(app, ui, "studioMusic")),
    #[cfg(any(target_os = "macos", windows))]
    floating("studioTimer", || crate::i18n::station("番茄钟").into(), "history", [316., 134.], |app, ui| crate::export_dialog::studio::panel(app, ui, "studioTimer")),
    #[cfg(any(target_os = "macos", windows))]
    floating("studioNotes", || "参考图钉".into(), "square_plus", [382., 440.], |app, ui| crate::export_dialog::studio::panel(app, ui, "studioNotes")),
    #[cfg(any(target_os = "macos", windows))]
    floating("studioLook", || "画面对比".into(), "split_horizontal", [750., 530.], |app, ui| crate::export_dialog::studio::panel(app, ui, "studioLook")),
    #[cfg(any(target_os = "macos", windows))]
    floating("studioTasks", || crate::i18n::station("生图任务").into(), "history", [320., 448.], |app, ui| crate::export_dialog::studio::panel(app, ui, "studioTasks")),
    #[cfg(any(target_os = "macos", windows))]
    floating("studioLocal", || "区域画质".into(), "contrast", [362., 439.], |app, ui| crate::export_dialog::studio::panel(app, ui, "studioLocal")),
    #[cfg(any(target_os = "macos", windows))]
    floating("studioPhoto", || "图片填充与描边".into(), "grid", [374., 520.], |app, ui| crate::export_dialog::studio::panel(app, ui, "studioPhoto")),
    #[cfg(any(target_os = "macos", windows))]
    floating(
        "studioPerspective",
        || "文字透视".into(),
        "text_cursor",
        [490., 532.],
        |app, ui| crate::export_dialog::studio::panel(app, ui, "studioPerspective"),
    ),
    #[cfg(any(target_os = "macos", windows))]
    floating("studioText", || "批量文案".into(), "text_cursor", [462., 550.], |app, ui| crate::export_dialog::studio::panel(app, ui, "studioText")),
    #[cfg(any(target_os = "macos", windows))]
    floating("studioCopy", || "跨文档复制".into(), "layers", [336., 460.], |app, ui| crate::export_dialog::studio::panel(app, ui, "studioCopy")),
    #[cfg(any(target_os = "macos", windows))]
    floating("studioProof", || "审稿水印".into(), "text_cursor", [366., 445.], |app, ui| crate::export_dialog::studio::panel(app, ui, "studioProof")),
    #[cfg(any(target_os = "macos", windows))]
    floating("studioFilters", || "智能滤镜".into(), "adjustments", [336., 510.], |app, ui| crate::export_dialog::studio::panel(app, ui, "studioFilters")),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, craft::ui::contract::CommandSet)]
#[command(prefix = "info")]
enum InfoCommand {
    #[command(label = "Color Samplers")]
    ColorSamplers,
}

fn has_color_samplers(app: &PhotocraftApp) -> bool {
    app.session.active().is_some_and(|doc| !doc.color_samplers.is_empty())
}

#[derive(craft::ui::contract::MemoProps)]
struct InfoMenuFacts {
    available: bool,
    visible: bool,
}

fn info_source_states(app: &PhotocraftApp, name: &'static str) -> Arc<SourceStates> {
    let facts = InfoMenuFacts { available: has_color_samplers(app), visible: !app.ui.analysis.hide_color_samplers };
    derived_states(app, name, &facts, || {
        vec![(CommandRef::from(InfoCommand::ColorSamplers), CommandState::new().enabled(facts.available).checked(!facts.available || facts.visible))]
    })
}

fn info_run(app: &mut PhotocraftApp, ctx: &egui::Context, command: &CommandRef) -> bool {
    if InfoCommand::from_ref(command) != Some(InfoCommand::ColorSamplers) {
        return false;
    }
    if has_color_samplers(app) {
        app.ui.analysis.hide_color_samplers = !app.ui.analysis.hide_color_samplers;
        ctx.request_repaint();
    }
    true
}

/// The Color panel menu's states, from the panel's own state.
fn color_states(app: &PhotocraftApp) -> SourceStates {
    let state = &app.ui.color_panel.panel;
    // Photoshop's layout: the views follow the state's mode, and the foreground and background always hold a colour.
    ColorPanelMenu::states(ColorPanelLayout::ForegroundBackground, state, &ColorPanelShown::Mode(state.mode), true)
        .into_iter()
        .map(|(command, state)| (command.into(), state))
        .collect()
}

/// [`color_states`], derived from the panel's state.
fn color_source_states(app: &PhotocraftApp, name: &'static str) -> Arc<SourceStates> {
    derived_states(app, name, &app.ui.color_panel.panel, || color_states(app))
}

/// Runs a fired Color panel menu command; Copy Color as HTML and Copy Color's Hex Code put their text on the
/// clipboard.
fn color_run(app: &mut PhotocraftApp, ctx: &egui::Context, command: &CommandRef) -> bool {
    let Some(command) = ColorPanelCommand::from_ref(command) else { return false };
    if let Some(text) = super::color::run_menu_command(app, command) {
        ctx.copy_text(text);
    }
    true
}

/// The entry of panel `id`.
pub(crate) fn entry(id: &str) -> Option<&'static PanelEntry> {
    static BY_ID: std::sync::OnceLock<std::collections::HashMap<&'static str, &'static PanelEntry>> = std::sync::OnceLock::new();
    BY_ID
        .get_or_init(|| {
            let mut panels = std::collections::HashMap::new();
            for panel in PANELS {
                panels.entry(panel.id).or_insert(panel);
            }
            panels
        })
        .get(id)
        .copied()
}

/// The id of the panel `name` names: its id or its label, in any case. The canvas is not a registered panel.
pub(crate) fn normalize(name: &str) -> Option<&'static str> {
    let name = name.trim();
    type PanelLabels = std::sync::Arc<Vec<(&'static str, String)>>;
    static LABELS: crate::i18n::LangCache<(), PanelLabels> = crate::i18n::LangCache::new();
    let labels = LABELS.get_or_build((), || std::sync::Arc::new(PANELS.iter().map(|panel| (panel.id, (panel.label)())).collect()));
    labels.iter().find(|(id, label)| id.eq_ignore_ascii_case(name) || label.eq_ignore_ascii_case(name)).map(|(id, _)| *id)
}

/// Whether the workspace may hold `panel`: the canvas or a registered panel.
pub(crate) fn registered(panel: &str) -> bool {
    panel == CANVAS || entry(panel).is_some()
}

/// What may happen to `panel`: the canvas stays docked and open and takes no tabs, but panels open beside it; the
/// toolbar never collapses to icons, never shares its column or tab group and docks only in dock columns, so it is
/// always a vertical strip, never one across the window (#12517); every other panel moves, floats and closes. A
/// locked workspace narrows these itself.
pub(crate) fn permissions(panel: &str) -> Permissions {
    match panel {
        CANVAS => Permissions::PROTECTED.accepts_splits(true),
        TOOLBAR => Permissions::ALL.collapses(false).shares_column(false).docks_outside_columns(false),
        _ => Permissions::ALL,
    }
}

/// Runs a fired panel menu command through the panel whose command set it belongs to; `false` when none takes it.
pub(crate) fn run_fired(app: &mut PhotocraftApp, ctx: &egui::Context, command: &CommandRef) -> bool {
    PANELS.iter().any(|panel| (panel.run)(app, ctx, command))
}

/// The groups of saved layouts written before the workspace (`panels.<group>`, `dockTabs.<group>`,
/// `dock.collapsed`): each old group key with its panels in the one tab order. Color, Properties, Character and
/// Layers are the default expanded dock column from top to bottom; Navigator, History and Brushes the default column
/// of icons.
pub(crate) const LEGACY_GROUPS: &[(&str, &[&str])] = &[
    ("color", &["color", "swatches", "gradients", "patterns"]),
    ("properties", &["properties", "adjustments"]),
    ("character", &["character", "paragraph"]),
    ("navigator", &["navigator", "histogram", "info"]),
    ("history", &["history", "actions", "layerComps"]),
    ("layers", &["layers", "channels", "paths"]),
    ("brushes", &["brushes", "brushSettings"]),
];

/// The height of the Timeline's frame below the canvas.
const TIMELINE_HEIGHT: f32 = 220.0;

/// The window width the floating panels' default places are laid out for: the Measurement Log and Notes keep their
/// distance from the window's end edge in a window this wide.
const REFERENCE_WIDTH: f32 = 1440.0;

/// Where a panel that floats by default opens: the Measurement Log and Notes at their places near the end edge,
/// the others at (400, 140).
fn float_rect(id: &str, size: [f32; 2]) -> Rect {
    let min = match id {
        "measurementLog" => pos2(REFERENCE_WIDTH - 300.0 - size[0], 470.0),
        "notes" => pos2(REFERENCE_WIDTH - 40.0 - size[0], 300.0),
        _ => pos2(400.0, 140.0),
    };
    Rect::from_min_size(min, vec2(size[0], size[1]))
}

/// The old groups the default expanded column holds, top to bottom; the rest are the column of icons.
const EXPANDED_GROUPS: [&str; 4] = ["color", "properties", "character", "layers"];

/// The width of the Start dock's split: the toolbar's dock takes its column's own width.
const TOOLBAR_DOCK_WIDTH: f32 = 60.0;

/// The old group `key` as a dock group of its panels in the one tab order.
fn legacy_group(key: &str) -> Group<String> {
    let panels: &[&str] = LEGACY_GROUPS.iter().find(|(group, _)| *group == key).map_or(&[], |(_, panels)| *panels);
    Group::new(panels.iter().map(|panel| (*panel).to_owned()).collect(), 0)
}

/// Every panel laid out: the toolbar's column in a dock at the start edge, the canvas with the Timeline below it, an
/// end dock of two columns (from the window edge inward: the expanded groups, then the column of icons Photoshop keeps
/// beside the canvas), and each floating panel in its own window. The built-in workspaces close what they do not show,
/// so every closed panel keeps the place it comes back to.
fn full_layout(name: &str) -> Layout<String> {
    let essentials = name == "Essentials";
    let author = name == "Author Recommended Layout";
    let toolbar = Column::new(vec![Group::new(vec![TOOLBAR.to_owned()], 0)]).with_steps(if author { 2 } else { 1 });
    let expanded = Column::new(EXPANDED_GROUPS.iter().map(|key| legacy_group(key)).collect());
    let icons =
        Column::new(LEGACY_GROUPS.iter().map(|(key, _)| *key).filter(|key| !EXPANDED_GROUPS.contains(key)).map(legacy_group).collect()).with_iconic(true);
    #[cfg(any(target_os = "macos", windows))]
    let (expanded, icons) = if author {
        // The dock lists columns from the outer edge toward the canvas.
        let tabs = |names: &[&str]| Group::new(names.iter().map(|s| s.to_string()).collect(), 0);
        let mut image = tabs(&["studioImage"]);
        image.height = Some(694.);
        let mut type_tools = tabs(&["character", "paragraph", "color"]);
        type_tools.height = Some(358.);
        (Column::new(vec![image, tabs(&["properties", "actions"]), tabs(&["history", "layerComps"])]).with_width(313.),
         Column::new(vec![type_tools, legacy_group("layers"), tabs(&["swatches", "gradients", "patterns", "adjustments"]),
             legacy_group("navigator"), legacy_group("brushes")]).with_width(300.))
    } else if essentials {
        let tabs = |names: &[&str], active| Group::new(names.iter().map(|s| s.to_string()).collect(), active);
        (Column::new(vec![tabs(&["character","paragraph","color","properties"],3), legacy_group("layers"),
            tabs(&["swatches","gradients","patterns","adjustments"],0)]),
         Column::new(vec![tabs(&["history"],0),tabs(&["actions"],0),tabs(&["studioImage"],0),
            tabs(&["layerComps"],0),legacy_group("navigator"),legacy_group("brushes")]).with_iconic(true))
    } else if name=="PhotoCraft Essentials" {
        let mut ai=Group::new(vec!["studioImage".to_owned()],0);
        ai.flyout_width=Some(334.);
        ai.flyout_height=Some(708.);
        (expanded,Column::new(vec![legacy_group("navigator"),legacy_group("history"),legacy_group("brushes"),ai]).with_iconic(true))
    } else { (expanded,icons) };
    let canvas =
        Node::split(Axis::Y, SplitSize::FixedSecond(TIMELINE_HEIGHT), Node::tabs(vec![CANVAS.to_owned()], 0), Node::tabs(vec!["timeline".to_owned()], 0));
    #[cfg(any(target_os = "macos", windows))]
    let canvas = Node::split(
        Axis::X,
        SplitSize::FixedFirst(152.),
        Node::tabs(vec!["studioStrip".to_owned()], 0),
        if essentials || author || name=="PhotoCraft Essentials" {canvas} else {Node::split(Axis::X, SplitSize::FixedSecond(283.), canvas, Node::tabs(vec!["studioImage".to_owned()], 0))},
    );
    let beside = Node::split(Axis::X, SplitSize::Ratio(0.8), canvas, Node::dock(DockEdge::End, vec![expanded, icons]));
    let root = Node::split(Axis::X, SplitSize::FixedFirst(TOOLBAR_DOCK_WIDTH), Node::dock(DockEdge::Start, vec![toolbar]), beside);
    // Ids from the table order, so the built-in layout's windows are the same on every build of it.
    let floating = PANELS
        .iter()
        .filter_map(|panel| panel.float_size.map(|size| (panel.id, size)))
        .zip(1_u64..)
        .map(|((id, size), window)| Floating::single(window, vec![id.to_owned()], 0, float_rect(id, size)))
        .collect();
    Layout::new(Some(root), floating)
}

/// The panels a built-in workspace shows, by name; any other name is Essentials.
fn preset_panels(name: &str) -> Vec<&'static str> {
    let groups: &[&str] = match name {
        "Photography" => &["navigator", "history", "properties", "layers"],
        "Painting" => &["color", "layers"],
        // Room for typography beside Properties and Layers.
        "Graphic and Web" => &["properties", "character", "layers"],
        // Color includes Swatches; the Navigator keeps the pixel canvas easy to inspect.
        "Pixel Art" => &["color", "navigator", "layers"],
        "Motion" => &["properties", "layers"],
        _ => &["color", "properties", "layers", "navigator", "history", "brushes"],
    };
    let mut shown: Vec<&'static str> = vec![TOOLBAR];
    // Brush Settings shares the Brushes tab group but starts closed: `load_at_launch` still treats it as a
    // transient panel and closes it on a fresh launch, and Window › Brush Settings (F5) opens it into that group.
    shown.extend(
        LEGACY_GROUPS.iter().filter(|(key, _)| groups.contains(key)).flat_map(|(_, panels)| panels.iter().copied()).filter(|panel| *panel != "brushSettings"),
    );
    #[cfg(any(target_os = "macos", windows))]
    if name == "Author Recommended Layout" {
        return vec![TOOLBAR, "character", "paragraph", "color", "layers", "channels", "paths", "studioImage", "properties", "actions"];
    }
    #[cfg(any(target_os = "macos", windows))]
    if name == "Essentials" {
        return vec![TOOLBAR,"character","paragraph","color","properties","layers","channels","paths","history","actions","studioImage"];
    }
    #[cfg(any(target_os = "macos", windows))]
    if name == "PhotoCraft Essentials" { shown.push("studioImage"); }
    if name == "Motion" {
        shown.push("timeline");
    }
    shown
}

/// The built-in workspace `name` (Essentials for any other name): the full layout with the panels it does not show
/// closed, so each of them reopens at its place.
pub(crate) fn preset(name: &str) -> Workspace<String> {
    let shown = preset_panels(name);
    let closes = PANELS.iter().map(|panel| panel.id).filter(|id| !shown.contains(id)).map(|id| Action::close(id.to_owned()));
    let mut workspace = Workspace::new(full_layout(name));
    // The built-in layout holds every registered panel once and each of them may close, so a refusal does not arise; the
    // full layout with every panel shown is the fallback.
    if workspace.apply_all(closes, false, |panel: &String| permissions(panel)).is_err() {
        workspace = Workspace::new(full_layout(name));
    }
    workspace
}

/// The workspace a first launch and Reset show: Essentials.
pub(crate) fn default_workspace() -> Workspace<String> {
    preset("Essentials")
}
