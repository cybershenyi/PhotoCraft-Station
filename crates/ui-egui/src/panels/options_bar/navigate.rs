//! The options bar's members of the Move, Eyedropper, Zoom, Rotate View and Hand tools.

use craft::behavior::IconId;
use craft::ui::buttons::ToggleButton;
use craft::ui::canvas::{NavigateBar, NavigationOptions};
use craft::ui::contract::{Bind, Entry, Props as _, Show as _, bind_tracked};
use craft::ui::display::Divider;
use craft::ui::pickers::Select;

use super::check;
use crate::PhotocraftApp;
use crate::state::Tool;

/// The members of the shown `tool` when it is one of the navigation tools.
pub(super) fn members(app: &mut PhotocraftApp, ui: &mut egui::Ui, tool: Tool) {
    match tool {
        Tool::Move => move_members(app, ui),
        Tool::Eyedropper => crate::eyedropper_ui::options(app, ui),
        Tool::Zoom | Tool::RotateView | Tool::Hand => view_members(app, ui, tool),
        _ => {}
    }
}

/// Auto-Select, its target, Show Transform Controls, then canvas rotation and alignment.
fn move_members(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let compact = app.session.prefs().workspace.narrow_options_bar();
    let (auto_select, target, transform) = bind_tracked!(app.ui.tool_options => move_auto_select, move_target, move_show_transform);
    if compact {
        ToggleButton::new(tl!("Auto-Select:"), auto_select).icon(IconId::new("layers")).icon_only().tooltip(tl!("Auto-Select:")).show(ui);
    } else {
        check(ui, tl!("Auto-Select:"), auto_select);
    }
    let targets = [Entry::new("group".to_owned(), tl!("Group").to_owned()), Entry::new("layer".to_owned(), tl!("Layer").to_owned())];
    Select::new(tl!("Auto-Select:").to_owned(), target, &targets).show(ui);
    Divider::vertical().show(ui);
    if compact {
        ToggleButton::new(tl!("Show Transform Controls"), transform)
            .icon(IconId::new("bounding_box"))
            .icon_only()
            .tooltip(tl!("Show Transform Controls"))
            .show(ui);
    } else {
        check(ui, tl!("Show Transform Controls"), transform);
    }
    Divider::vertical().show(ui);
    use craft::behavior::IconId;
    use craft::ui::buttons::IconButton;
    use craft::ui::contract::Props as _;
    use craft::ui::runtime::commands::CommandRef;

    let pdf = multi_page_pdf(app);
    for (icon, label, id) in [
        ("rotate_ccw", tl!("Rotate 90° Counter Clockwise"), "image.imageRotation.90ccw"),
        ("rotate_cw", tl!("Rotate 90° Clockwise"), "image.imageRotation.90cw"),
    ] {
        let enabled = app.session.is_enabled(id) && crate::menus::allows(app, &CommandRef::new(id));
        let hint = if pdf && crate::i18n::current().code().starts_with("zh") { format!("当前页 · {label}") } else { label.to_string() };
        if IconButton::new(IconId::new(icon)).label(label).tooltip(hint).enabled(enabled).show(ui).clicked() {
            let result = if pdf { rotate_page(app, id.ends_with(".90cw")) } else { crate::menus::invoke(app, ui.ctx(), id, serde_json::json!({})).map(|_| ()) };
            if let Err(error) = result {
                app.ui.status = error;
                app.ui.status_error = true;
            }
        }
    }
    Divider::vertical().show(ui);
    crate::align_bar::show(app, ui);
}

/// The navigation choices the bar edits: the preferences and the tools' own options, as the framework's
/// [`NavigationOptions`].
fn navigation_options(app: &PhotocraftApp) -> NavigationOptions {
    let general = &app.session.prefs().general;
    let mut options = NavigationOptions::default();
    options.zoom_resizes_windows = general.zoom_resizes_windows;
    options.animated_zoom = general.animated_zoom;
    options.scrubby_zoom = app.ui.tool_options.zoom_scrubby;
    options.scroll_all_windows = app.ui.tool_options.hand_scroll_all;
    options.rotate_all_windows = app.ui.tool_options.rotate_all_windows;
    options
}

/// Zoom, Rotate View and Hand on the framework's `NavigateBar`. The bar edits a copy of the active document's view,
/// which goes back to the document when a field changed it. Its 100 %, Fit Screen and Fill Screen buttons are view
/// commands the canvas runs.
fn view_members(app: &mut PhotocraftApp, ui: &mut egui::Ui, tool: Tool) {
    let mut options = navigation_options(app);
    let before = options;
    if tool == Tool::Hand {
        NavigateBar::hand(&mut options).show(ui);
    } else if let Some(index) = app.session.active_index()
        && let Some(mut view) = crate::canvas::document_display::active_view(app)
    {
        if tool == Tool::Zoom {
            let target = crate::canvas::view_target(app, index, ui.ctx().pixels_per_point(), crate::canvas::scroll_bar_thickness(app, ui));
            // Zoom Out is the bar's `out`; the tool keeps the direction as `zoom_in`.
            let mut out = !app.ui.tool_options.zoom_in;
            // Zoom All Windows is PhotoCraft's own Zoom tool option, not a `NavigationOptions` field.
            let mut all_windows = app.ui.tool_options.zoom_all_windows;
            let shown =
                NavigateBar::zoom(Bind::bound(&mut view), target, &mut options, Bind::bound(&mut out)).zoom_all_windows(Bind::bound(&mut all_windows)).show(ui);
            if app.ui.tool_options.zoom_in == out {
                app.ui.tool_options.zoom_in = !out;
            }
            if app.ui.tool_options.zoom_all_windows != all_windows {
                app.ui.tool_options.zoom_all_windows = all_windows;
            }
            crate::chrome_ui::zoom_alert(app, shown.invalid_zoom);
            write_view(app, index, &view, !shown.view.is_empty());
        } else {
            let shown = NavigateBar::rotate_view(Bind::bound(&mut view)).rotation_options(&mut options).show(ui);
            if !shown.view.is_empty()
                && let Some(stored) = app.ui.views.get_mut(index)
            {
                // The bar only turns the view and already bounds the angle; normalizing would fold -180 to +180.
                stored.rotation = view.rotation as f32;
            }
        }
    }
    if options != before {
        app.ui.tool_options.zoom_scrubby = options.scrubby_zoom;
        app.ui.tool_options.hand_scroll_all = options.scroll_all_windows;
        app.ui.tool_options.rotate_all_windows = options.rotate_all_windows;
        // Resize Windows to Fit is Preferences › Zoom Resizes Windows itself, as in Photoshop: one setting, shown in
        // both places and applied by `canvas/document_windows.rs`.
        if options.zoom_resizes_windows != before.zoom_resizes_windows {
            app.session.prefs.edit(|p| p.general.zoom_resizes_windows = options.zoom_resizes_windows);
        }
    }
}

/// Gives document `index` the bar's `view` when a field edited it this pass.
fn write_view(app: &mut PhotocraftApp, index: usize, view: &craft::behavior::CanvasView, edited: bool) {
    if !edited {
        return;
    }
    let ppp = app.canvas_ppp();
    if let Some(v) = app.ui.views.get_mut(index) {
        v.set_from(view, ppp);
    }
}

fn multi_page_pdf(app: &PhotocraftApp) -> bool {
    app.session.active().is_some_and(|st| {
        (st.doc.name.to_ascii_lowercase().ends_with(".pdf") || st.path.as_deref().is_some_and(|path| path.to_ascii_lowercase().ends_with(".pdf")))
            && st.doc.layers.iter().filter(|l| l.artboard().is_some()).nth(1).is_some()
    })
}

fn rotate_page(app: &mut PhotocraftApp, clockwise: bool) -> Result<(), String> {
    let id = app.session.active().and_then(|st| st.active_layer.and_then(|id| st.doc.artboard_of(id))).ok_or("请先选中要旋转的 PDF 页面")?;
    photocraft_engine::artboard_cmds::rotate_pdf_page(&mut app.session, id, clockwise).map_err(|e| e.to_string())?;
    app.ui.status_error = false;
    app.ui.status = "已旋转当前 PDF 页面".into();
    Ok(())
}

#[test]
fn pdf_turn_only_selected_page_and_undo() {
    use photocraft_doc::LayerId;
    use serde_json::json;
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"name":"pages.PDF","width":340,"height":160,"background":"transparent"})).unwrap();
    let ids =
        [0, 120, 240].map(|x| LayerId(app.run("layer.new.artboard", json!({"rect":[x,0,100,160],"background":"white"})).unwrap()["layer"].as_u64().unwrap()));
    let pages = |a: &PhotocraftApp| ids.map(|id| a.session.active().unwrap().doc.layer(id).unwrap().artboard().unwrap().rect);
    assert!(multi_page_pdf(&app));
    app.run("layer.select", json!({"layer":ids[1].0})).unwrap();
    let before = pages(&app);
    rotate_page(&mut app, true).unwrap();
    let after = pages(&app);
    assert_eq!(after[0], before[0]);
    assert_eq!((after[1].width(), after[1].height()), (160, 100));
    assert_eq!((after[2].width(), after[2].height()), (100, 160));
    assert_eq!(after[2].x0 - after[1].x1, 20);
    rotate_page(&mut app, false).unwrap();
    assert_eq!(pages(&app), before);
    assert!(app.session.undo());
    assert_eq!(pages(&app), after);
    assert!(app.session.undo());
    assert_eq!(pages(&app), before);
}
