//! The panel's commands and keys, its panel-menu rows, the row menu with its Label Color submenu and the eye's
//! menu.

use craft_behavior::{EditEvent, Mixed};
use craft_theme::{LabelColor, Srgba};
use craft_ui::contract::{CommandSet, Show as _, ShowContainer as _};
use craft_ui::display::Divider;
use craft_ui::list::label_color_label;
use craft_ui::menu::{Menu, MenuItem, MenuRow, PanelRow, menu_rows};
use craft_ui::primitives::IconSpec;
use craft_ui::runtime::commands::CommandRef;
use egui::{Response, Ui};
use std::sync::Arc;

use super::LayersPanelWords;
use super::Session;
use super::context::PanelContext;
use super::drag::stacking_event;
use super::events::{LayerColumn, LayerToggle, LayersEvent, MenuTarget};
use crate::ui::options::LayersSettings;
use crate::ui::thumbs::ThumbContents;
use crate::ui::tree::{LayerRowKey, LayerTree};

/// The commands of the Layers panel: its panel-menu rows and the stacking keys.
///
/// They are the app's commands; the effects keys are the panel's own ([`LayersPanelKeys`]). Settings commands run with
/// [`settings_action`](LayersPanelCommands::settings_action); the others become events with
/// [`event`](LayersPanelCommands::event), which the app applies like the panel's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, CommandSet)]
#[command(prefix = "layersPanel")]
#[non_exhaustive]
pub enum LayersPanelCommands {
    /// Show or hide the filter bar.
    #[command(label = "Show Filters")]
    ShowFilters,
    /// Open the Panel Options dialog.
    #[command(label = "Panel Options…")]
    PanelOptions,
    /// Close every group.
    #[command(label = "Collapse All Groups")]
    CollapseAll,
    /// Thumbnails show the layer's bounds instead of the document.
    #[command(label = "Clip Thumbnails to Layer Bounds")]
    ClipThumbnails,
    /// Move the selected layers up one place.
    #[command(label = "Bring Forward", default = "Cmd+]")]
    MoveUp,
    /// Move the selected layers down one place.
    #[command(label = "Send Backward", default = "Cmd+[")]
    MoveDown,
    /// Move the selected layers to the top.
    #[command(label = "Bring to Front", default = "Cmd+Shift+]")]
    MoveToTop,
    /// Move the selected layers to the bottom.
    #[command(label = "Send to Back", default = "Cmd+Shift+[")]
    MoveToBottom,
}

/// The effects keys of the Layers panel, on the panel's own scope: they work while focus is anywhere in the panel, and
/// the panel reports them as [`LayersEvent::FxOpen`]. In the rows they are Shift with Left and Right, which the list
/// leaves to the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, CommandSet)]
#[command(prefix = "layersPanel", scope = "layersPanel")]
#[non_exhaustive]
pub enum LayersPanelKeys {
    /// Open the effects and Smart Filter rows of the active layer.
    #[command(label = "Show Effects", default = "Shift+Right")]
    ShowEffects,
    /// Close the effects and Smart Filter rows of the active layer.
    #[command(label = "Hide Effects", default = "Shift+Left")]
    HideEffects,
    /// Open the effects and Smart Filter rows of every layer.
    #[command(label = "Show All Effects", default = "Shift+Alt+Right")]
    ShowAllEffects,
    /// Close the effects and Smart Filter rows of every layer.
    #[command(label = "Hide All Effects", default = "Shift+Alt+Left")]
    HideAllEffects,
}

/// What a settings command asks the app to do besides the change it made to the settings.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LayersMenuAction {
    /// The settings changed: the app saves them.
    SettingsChanged,
    /// Show the Layers panel options dialog.
    OpenOptions,
    /// Close every group.
    CollapseAll,
}

impl LayersPanelCommands {
    /// Runs a settings command on `settings`; `None` for a command that is not one.
    pub fn settings_action(self, settings: &mut LayersSettings) -> Option<LayersMenuAction> {
        match self {
            LayersPanelCommands::ShowFilters => {
                settings.show_filters = !settings.show_filters;
                Some(LayersMenuAction::SettingsChanged)
            }
            LayersPanelCommands::ClipThumbnails => {
                settings.options.thumbnail_contents = match settings.options.thumbnail_contents {
                    ThumbContents::LayerBounds => ThumbContents::EntireDocument,
                    ThumbContents::EntireDocument => ThumbContents::LayerBounds,
                };
                Some(LayersMenuAction::SettingsChanged)
            }
            LayersPanelCommands::PanelOptions => Some(LayersMenuAction::OpenOptions),
            LayersPanelCommands::CollapseAll => Some(LayersMenuAction::CollapseAll),
            _ => None,
        }
    }

    /// The event a stacking command makes over `tree`'s selection; `None` when there is nothing to do. `label` names
    /// the undo step of a move.
    pub fn event<T: LayerTree>(self, tree: &T, label: impl Into<Arc<str>>) -> Option<LayersEvent<T::Id>> {
        match self {
            LayersPanelCommands::MoveUp | LayersPanelCommands::MoveDown | LayersPanelCommands::MoveToTop | LayersPanelCommands::MoveToBottom => {
                stacking_event(tree, self, label.into())
            }
            _ => None,
        }
    }
}

impl LayersPanelKeys {
    /// The event the key makes over `tree`'s active layer; `None` when it has no effects or Smart Filters.
    pub(super) fn event<T: LayerTree>(self, tree: &T) -> Option<LayersEvent<T::Id>> {
        let (open, all) = match self {
            LayersPanelKeys::ShowEffects => (true, false),
            LayersPanelKeys::HideEffects => (false, false),
            LayersPanelKeys::ShowAllEffects => (true, true),
            LayersPanelKeys::HideAllEffects => (false, true),
        };
        let layer = tree.selection().active?;
        let info = tree.info(&layer);
        (info.has_effects || info.has_smart_filters).then_some(LayersEvent::FxOpen { layer, open, all })
    }
}

/// The rows the panel adds to its panel menu: Filter Options, Panel Options, Collapse All Groups and
/// Clip Thumbnails to Layer Bounds.
pub fn panel_rows(words: &LayersPanelWords) -> Vec<PanelRow> {
    let command = |command: LayersPanelCommands| PanelRow::Command(CommandRef::from(command));
    vec![
        PanelRow::Submenu(words.filter_options.clone(), vec![command(LayersPanelCommands::ShowFilters)]),
        command(LayersPanelCommands::PanelOptions),
        PanelRow::Separator,
        command(LayersPanelCommands::CollapseAll),
        PanelRow::Separator,
        command(LayersPanelCommands::ClipThumbnails),
    ]
}

/// The menu a context request opened, kept until the next request.
#[derive(Clone, Debug)]
pub(super) enum OpenMenu<Id> {
    Row(MenuTarget<Id>),
    /// The eye's menu of `layer`; its colours go to `rows`, which share `current`. The layer's visibility is read
    /// from the tree while the menu shows, so a change while it is open names and records the visibility it has then.
    Eye {
        layer: Id,
        rows: Vec<Id>,
        current: Option<LabelColor>,
    },
}

/// The host's menu for a row: its entries for where it was opened.
pub(super) type RowMenu<'a, Id> = dyn Fn(&MenuTarget<Id>) -> Vec<MenuRow<String>> + 'a;

/// The colour `rows` share, `None` when they have none or differ: the check in the label colour menus.
pub(super) fn shared_label<T: LayerTree>(tree: &T, rows: &[T::Id]) -> Option<LabelColor> {
    let mut labels = rows.iter().map(|id| tree.info(id).label);
    let first = labels.next().flatten();
    if labels.all(|label| label == first) { first } else { None }
}

#[derive(Clone, Copy, PartialEq, craft_ui::contract::MemoProps)]
struct LabelChip(bool);

impl craft_ui::primitives::Glyph for LabelChip {
    fn paint(&self, painter: &egui::Painter, _: &craft_ui::style::UiTokens, rect: egui::Rect, color: egui::Color32, _: bool) {
        let rect = rect.shrink(1.);
        painter.rect_filled(rect, 2., if self.0 { color.gamma_multiply(0.12) } else { color });
        if self.0 {
            let line = rect.shrink(2.);
            painter.line_segment([line.left_bottom(), line.right_top()], (1.5, egui::Color32::from_rgb(230, 62, 75)));
        }
    }
}

fn chip(color: egui::Color32) -> IconSpec<'static> {
    IconSpec::glyph(&LabelChip(false)).data_color(craft_ui::style::DataColor::new(color))
}

enum LabelPick {
    Standard(Option<LabelColor>),
    Custom(Option<[u8; 3]>),
}

impl LabelPick {
    fn event<K>(self, rows: Vec<K>) -> LayersEvent<K> {
        match self {
            Self::Standard(color) => LayersEvent::LabelColor { rows, color },
            Self::Custom(color) => LayersEvent::CustomLabel { rows, color },
        }
    }
}

fn color_rows<T: LayerTree>(
    ui: &mut Ui, cx: &PanelContext<'_, T>, rows: &[T::Id], current: Option<LabelColor>,
) -> Option<LabelPick> {
    let mut picked = None;
    let custom = rows.first().and_then(|id| cx.tree.info(id).custom_label);
    let same = rows.iter().all(|id| {
        let info = cx.tree.info(id);
        info.custom_label == custom && info.label == current
    });
    if MenuItem::new(cx.words.no_color.clone()).icon(IconSpec::glyph(&LabelChip(true)))
        .check(same && current.is_none() && custom.is_none()).show(ui).ran {
        picked = Some(LabelPick::Standard(None));
    }
    Divider::horizontal().show(ui);
    for color in LabelColor::ALL {
        let square = chip(Srgba::from(color.swatch()).into());
        if MenuItem::new(label_color_label(Some(color), cx.list_words)).icon(square).check(same && current == Some(color)).show(ui).ran {
            picked = Some(LabelPick::Standard(Some(color)));
        }
    }
    if let Some((palette, add, first)) = cx.tree.label_palette() {
        Divider::horizontal().show(ui);
        let extra = custom.filter(|c| !palette.contains(c));
        for (i, rgb @ [r, g, b]) in palette.iter().copied().chain(extra).enumerate() {
            let name = if i == 0 { first.to_owned() } else { format!("#{r:02X}{g:02X}{b:02X}") };
            if MenuItem::new(name).icon(chip(egui::Color32::from_rgb(r, g, b))).check(same && custom == Some(rgb)).show(ui).ran {
                picked = Some(LabelPick::Custom(Some(rgb)));
            }
        }
        Divider::horizontal().show(ui);
        if MenuItem::new(add.to_owned()).show(ui).ran {
            picked = Some(LabelPick::Custom(None));
        }
    }
    picked
}

/// What a pick in the eye's menu asks for.
enum EyePick {
    /// Show or hide the row's layer.
    Visibility,
    /// Show or hide every other layer, as Alt-click on the eye does.
    Others,
    /// A label colour.
    Color(LabelPick),
}

/// The eye's menu: Hide this layer (Show this layer on a hidden row) and Show/Hide all other layers, a rule, then
/// the label colours.
fn eye_rows<T: LayerTree>(ui: &mut Ui, cx: &PanelContext<'_, T>, rows: &[T::Id], visible: bool, current: Option<LabelColor>) -> Option<EyePick> {
    let words = cx.words;
    let mut picked = None;
    let toggle = if visible { &words.hide_this_layer } else { &words.show_this_layer };
    if MenuItem::new(toggle.clone()).show(ui).ran {
        picked = Some(EyePick::Visibility);
    }
    if MenuItem::new(words.show_hide_others.clone()).show(ui).ran {
        picked = Some(EyePick::Others);
    }
    Divider::horizontal().show(ui);
    color_rows(ui, cx, rows, current).map(EyePick::Color).or(picked)
}

/// What a row menu pick ran: the host's command, or a colour of the Label Color submenu.
enum RowPick {
    Command(String),
    Color(LabelPick),
}

/// The layers the row menu's Label Color submenu colours: every selected layer when the menu acts on the selection,
/// else the row's layer. `None` where the submenu is not shown: on effects and Smart Filter rows, the empty space, and
/// where the tree leaves it out ([`LayerTree::label_colors_in_menu`]).
fn label_rows<T: LayerTree>(tree: &T, target: &MenuTarget<T::Id>, selected: &[T::Id]) -> Option<Vec<T::Id>> {
    let Some(LayerRowKey::Layer(layer)) = &target.row else { return None };
    if !tree.label_colors_in_menu(target) {
        return None;
    }
    Some(if target.on_selection { selected.to_vec() } else { vec![layer.clone()] })
}

/// Shows the menu the last context request chose, hanging from `opener` (the list). A right-click
/// on a row opens it at the pointer; a layer row's menu ends with the Label Color submenu where the tree asks for it,
/// under the tree's title for it ([`LayerTree::label_color_menu_title`]).
pub(super) fn show_row_menus<T: LayerTree>(
    ui: &mut Ui,
    cx: &PanelContext<'_, T>,
    opener: &Response,
    row_menu: Option<&RowMenu<'_, T::Id>>,
    session: &Session<T::Id>,
) -> Vec<LayersEvent<T::Id>> {
    let words = cx.words;
    match session.menu.clone() {
        Some(OpenMenu::Row(target)) => {
            let Some(menu) = row_menu else { return Vec::new() };
            let rows = menu(&target);
            let colored = label_rows(cx.tree, &target, &cx.selection.layers);
            let current = colored.as_deref().and_then(|rows| shared_label(cx.tree, rows));
            let color_title = cx.tree.label_color_menu_title(&target).unwrap_or_else(|| words.label_color_menu.clone());
            let shown = Menu::context(words.row_menu.clone(), opener).show(ui, |ui, _| {
                let ran = menu_rows(ui, &rows);
                let mut color = None;
                if colored.is_some() {
                    let _ = Menu::submenu_row(ui, color_title.clone(), |ui, _| {
                        if let Some(picked) = color_rows(ui, cx, colored.as_deref().unwrap_or_default(), current) {
                            color = Some(picked);
                        }
                    });
                }
                ran.map(RowPick::Command).or(color.map(RowPick::Color))
            });
            match shown.inner.flatten() {
                Some(RowPick::Command(command)) => vec![LayersEvent::Menu { target, command }],
                Some(RowPick::Color(color)) => colored.map(|rows| color.event(rows)).into_iter().collect(),
                None => Vec::new(),
            }
        }
        Some(OpenMenu::Eye { layer, rows, current }) => {
            let visible = cx.tree.info(&layer).visible;
            let picked = Menu::context(words.label_color_menu.clone(), opener)
                .show(ui, |ui, _| eye_rows(ui, cx, &rows, visible, current))
                .inner
                .flatten();
            match picked {
                Some(EyePick::Visibility) => {
                    let label = if visible { &words.hide_this_layer } else { &words.show_this_layer };
                    let edit = EditEvent::set(Mixed::Same(visible), !visible, Arc::from(label.as_str()), None);
                    vec![LayersEvent::Toggle(LayerToggle::new(vec![LayerRowKey::Layer(layer)], LayerColumn::Visibility, edit))]
                }
                Some(EyePick::Others) => vec![LayersEvent::ShowOnly(LayerRowKey::Layer(layer))],
                Some(EyePick::Color(color)) => vec![color.event(rows)],
                None => Vec::new(),
            }
        }
        None => Vec::new(),
    }
}
