//! The Appearance and Language menus in the whole app: a pick changes the theme the framework draws with and the
//! language, whether it comes from a click on the in-window bar or from the macOS menu, which fires the row's command.
//! Both menus work with or without a document open.

use craft::keymap::CommandRef;
use craft::menu::{LANGUAGE_COMMAND, ThemeChoice};
use craft::ui::runtime::commands::{FireSource, fire};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{AccessKitNode, Queryable};

use crate::PhotocraftApp;
use crate::theme::AppTheme;

/// The whole app, empty or with one document open.
fn harness(document: bool) -> Harness<'static, Box<PhotocraftApp>> {
    let mut session = photocraft_engine::Session::new();
    if document {
        session.execute("file.new", serde_json::json!({"width": 64, "height": 48})).unwrap();
    }
    appearance_harness(session, egui::vec2(1440., 900.))
}

fn appearance_harness(session: photocraft_engine::Session, size: egui::Vec2) -> Harness<'static, Box<PhotocraftApp>> {
    let app = PhotocraftApp::new(session, crate::Services::default());
    let ctx = app.ctx().clone();
    // The headless renderer may not provide glyphs for the whole Studio toolbar.
    let mut h = Harness::builder().with_size(size).with_context(ctx).with_max_steps(64)
        .with_step_dt(1.0 / 60.0).allow_missing_glyphs().build_eframe(move |_cc| app);
    h.run_steps(8);
    h
}

/// The theme the framework's root takes each frame (`frame_input`) and the panel fill the theme installs.
fn shown(h: &Harness<'_, Box<PhotocraftApp>>) -> (String, bool, egui::Color32) {
    let theme = &h.state().ui.theme;
    (theme.id().as_str().to_string(), theme.is_dark(), h.ctx.global_style().visuals.panel_fill)
}

/// Classic in light mode: a light theme of its own row, unlike the dark theme the app starts with.
fn classic() -> (AppTheme, ThemeChoice) {
    let theme = AppTheme::classic();
    let choice = ThemeChoice::theme(theme.id().clone(), false);
    (theme, choice)
}

/// Runs the frames that take a fired command and show its result.
fn settle(h: &mut Harness<'_, Box<PhotocraftApp>>) {
    h.run_steps(6);
}

/// The centre of the top-most menu title or row labelled `label`.
fn top(h: &Harness<'_, Box<PhotocraftApp>>, label: &str) -> egui::Pos2 {
    let named = |node: &AccessKitNode<'_>| {
        node.label().as_deref() == Some(label) && matches!(node.role(), Role::MenuItem | Role::MenuItemRadio | Role::MenuItemCheckBox)
    };
    let node = h.get_all_by(named).min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y)).unwrap_or_else(|| panic!("no menu row {label}"));
    node.rect().center()
}

/// Moves the pointer over the top-most node labelled `label`.
fn hover_top(h: &mut Harness<'_, Box<PhotocraftApp>>, label: &str) {
    let at = top(h, label);
    h.event(egui::Event::PointerMoved(at));
    settle(h);
}

/// Clicks the top-most node labelled `label` with the pointer, a frame for the press and one for the release.
fn click_top(h: &mut Harness<'_, Box<PhotocraftApp>>, label: &str) {
    let at = top(h, label);
    h.event(egui::Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
        h.step();
    }
    settle(h);
}

/// Asserts the app shows Classic light after a pick, with the panel fill it installs.
fn assert_classic(h: &Harness<'_, Box<PhotocraftApp>>, before: &(String, bool, egui::Color32), document: bool) {
    let (theme, _) = classic();
    let after = shown(h);
    assert_eq!((after.0.as_str(), after.1), (theme.id().as_str(), false), "document {document}; status: {}", h.state().ui.status);
    assert_ne!(after.2, before.2, "document {document}: the panels take the theme's fill");
    assert_eq!(after.2, theme.tokens().chrome, "document {document}");
}

#[test]
fn a_theme_fired_from_the_menu_shows_it() {
    for document in [true, false] {
        let mut h = harness(document);
        let (theme, choice) = classic();
        let before = shown(&h);
        assert_ne!(before.0, theme.id().as_str(), "the app starts on another theme");
        assert!(fire(&h.ctx.clone(), choice.command(), FireSource::Menu), "the runtime takes the menu's theme row");
        settle(&mut h);
        assert_classic(&h, &before, document);
    }
}

#[test]
fn a_theme_clicked_in_the_window_menu_shows_it() {
    for document in [true, false] {
        let mut h = harness(document);
        let (theme, _) = classic();
        let before = shown(&h);
        click_top(&mut h, "Window");
        hover_top(&mut h, "Appearance");
        let name = h.state().framework.theme_name(theme.id(), false);
        click_top(&mut h, &name);
        assert_classic(&h, &before, document);
    }
}

#[test]
fn a_language_fired_from_the_menu_is_saved() {
    // A language other than English where the build has the catalogs; English (from Automatic) where it has only that.
    let code = crate::i18n::Lang::all().map(crate::i18n::Lang::code).find(|code| *code != "en").unwrap_or("en");
    for document in [true, false] {
        let mut h = harness(document);
        assert_eq!(h.state().session.prefs().interface.language, "auto");
        let row = CommandRef::with_params(LANGUAGE_COMMAND, serde_json::json!({"lang": code}));
        assert!(fire(&h.ctx.clone(), row, FireSource::Menu), "the runtime takes the menu's language row");
        settle(&mut h);
        assert_eq!(h.state().session.prefs().interface.language, code, "document {document}; status: {}", h.state().ui.status);
    }
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn station_language_clicks_in_title_and_home() {
    assert!(crate::i18n::Lang::from_code("zh-hans").is_some(), "include CRAFT_I18N_DIR for Station language tests");
    let _guard = crate::i18n::language_scope(crate::i18n::current());
    for document in [true, false] {
        let mut session = photocraft_engine::Session::new();
        if document {
            session.execute("file.new", serde_json::json!({"width": 64, "height": 48})).unwrap();
        }
        session.execute("prefs.set", serde_json::json!({"values": {"interface.language":"en", "interface.uiScale":"125"}})).unwrap();
        session.edit_prefs(|prefs| prefs.general.auto_show_home_screen = true);
        let mut h = appearance_harness(session, egui::vec2(1800., 1000.));
        let click = |h: &mut Harness<'_, Box<PhotocraftApp>>, label: &str| {
            // With the complete locale bundle, Chinese is near the bottom
            // of the scrollable picker. Move it into view before clicking.
            h.get_by_label(label).scroll_to_me();
            h.run_steps(18);
            let at = h.get_by_label(label).rect().center();
            h.event(egui::Event::PointerMoved(at));
            h.step();
            for pressed in [true, false] {
                h.event(egui::Event::PointerButton {pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default()});
                h.step();
            }
            settle(h);
        };
        for (button, row, code) in [("🇺🇸 EN", "🇨🇳 简体中文", "zh-hans"), ("🇨🇳 简中", "🇺🇸 English", "en")] {
            click(&mut h, button);
            let host = "title";
            assert!(egui::Popup::is_id_open(&h.ctx, crate::export_dialog::studio::chrome::language_popup(host)), "{host} {button}");
            click(&mut h, row);
            assert_eq!(h.state().session.prefs().interface.language, code, "{host} {row}: {}", h.state().ui.status);
            assert!(!egui::Popup::is_any_open(&h.ctx));
        }
    }
}
