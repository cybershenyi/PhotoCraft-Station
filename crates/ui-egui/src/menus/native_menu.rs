//! The macOS menu bar: the same menus as the in-window bar ([`crate::menus::items::model`]), laid
//! out the way a Mac app's are by craft-menu's [`mac_layout`] and handed to craft-menu's platform
//! backend.
//!
//! craft-menu owns the layout, the clash rules, the key equivalents and the driver. This module
//! supplies what is PhotoCraft's: the app name, the translated labels, the shortcuts bound outside
//! the menus and the gate and modal rules ([`crate::menus::menu_gate`]). The menus are laid out again
//! only when the model's bar or the keymap changed.
//!
//! A menu click is a fired command ([`poll`] fires it with `FireSource::Menu`); the runtime's
//! drain runs it like any other fired command, so the menu has no command path of its own.

use craft::menu::{Layout, LayoutOptions, NativeMenu, mac_layout};
use craft::ui::runtime::commands::{FireSource, fire, holder};
use craft::ui::runtime::windows::WindowHost;

use crate::PhotocraftApp;
use crate::menus::items;

/// The name the app menu, About, Hide and Quit show.
pub const APP_NAME: &str = "PhotoCraft Station";

/// [`items::model`]'s menus laid out as a Mac menu bar, in the UI language.
///
/// The one place that lays the model out for macOS: the first install, every re-sync and the tests
/// use it. The model itself is the one menu definition both bars read.
pub(crate) fn laid_out(app: &mut PhotocraftApp, ctx: &egui::Context) -> Layout {
    let lang = crate::i18n::current();
    let label = |english: &'static str| crate::i18n::tr(lang, english).to_string();
    // The system items give way to the command the keymap gives a key to, in a menu or not (tool keys, canvas keys).
    // AppKit's automatic Close Window item bypasses the shortcut recorder
    // when the draft has left Cmd+W unassigned.
    let editing = crate::prefs_ui::shortcuts_open(app);
    let keys = |chord: &craft::keymap::Chord| {
        use craft::keymap::{Chord, CommandRef, Key, Mods};
        holder(ctx, chord).or_else(|| {
            (editing && *chord == Chord::new(Mods::CMD, Key::W)).then(|| CommandRef::new("file.close"))
        })
    };
    let options = LayoutOptions::new(APP_NAME).label(&label).keys(&keys);
    let mut layout = mac_layout(items::model(app, ctx).source(), &options);
    if child_has_keys(ctx) {
        for menu in &mut layout.bar.menus {
            let_window_paste(&mut menu.children);
        }
    }
    layout
}

// Immediate windows do not run the root raw_input_hook. Leave Cmd+V to
// winit in that window instead of asking the main menu to relay it.
fn child_has_keys(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.raw.viewports.iter().any(|(id, info)| *id != egui::ViewportId::ROOT && info.focused == Some(true)))
}

fn let_window_paste(nodes: &mut [craft::menu::Node]) {
    use craft::keymap::{Chord, Key, Mods};
    use craft::menu::Node;
    for node in nodes {
        match node {
            Node::Item(item) if item.command.id == "edit.paste" && item.shortcut == Some(Chord::new(Mods::CMD, Key::V)) => {
                item.shortcut = None;
            }
            Node::Submenu { children, .. } => let_window_paste(children),
            _ => {}
        }
    }
}

/// Installs the macOS menu bar; `None` where there is none (every other platform).
#[cfg(target_os = "macos")]
pub fn install(ctx: &egui::Context, app: &mut PhotocraftApp) -> Option<NativeMenu> {
    let layout = laid_out(app, ctx);
    craft::menu::mac::install_with(ctx, &layout.bar, craft::menu::mac::MacOptions::default().window_list(false))
}

/// Installs the macOS menu bar; `None` where there is none (every other platform).
#[cfg(not(target_os = "macos"))]
pub fn install(_ctx: &egui::Context, _app: &mut PhotocraftApp) -> Option<NativeMenu> {
    None
}

/// Before the frame: reads the menu's events and fires the clicks the gate allows into the runtime.
/// Key equivalents reach egui as key presses inside craft-menu's driver.
pub fn poll(app: &mut PhotocraftApp, ctx: &egui::Context) {
    let Some(native) = app.services.native_menu.as_mut() else { return };
    native.poll(ctx);
    for command in native.take_clicks(ctx) {
        fire(ctx, command, FireSource::Menu);
    }
}

/// Once per frame after the pass: sets what may run from the menus and brings the menus up to date
/// when what they show changed: the model's bar (its revision) or the keymap whose keys the layout
/// gives way to.
pub fn sync(app: &mut PhotocraftApp, ctx: &egui::Context) {
    // Taken out for the pass: the layout borrows the whole app.
    let Some(mut native) = app.services.native_menu.take() else { return };
    let (gate, rules) = crate::menus::menu_gate(app);
    native.set_gate(gate.text_editing(ctx.text_edit_focused() || WindowHost::of(ctx).typing()));
    native.set_modal_rules(rules);
    let shown = (items::model(app, ctx).bar.revision(), app.framework.keymap_inputs(), (crate::prefs_ui::shortcuts_open(app), child_has_keys(ctx)));
    for c in native.sync_with(&shown, || laid_out(app, ctx)) {
        log::info!("menu: {} is {} on macOS and {} in PhotoCraft; {}", c.shortcut.portable(), c.system, c.command.id, c.resolution);
    }
    app.services.native_menu = Some(native);
}

#[cfg(test)]
mod tests;
