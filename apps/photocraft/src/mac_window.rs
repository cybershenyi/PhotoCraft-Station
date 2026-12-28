//! macOS window lifecycle: title bar dragging.
//!
//! Dragging: the window draws under a transparent title bar (`main.rs`), so AppKit would
//! otherwise drag the window from anywhere in that strip, menus included: pressing a menu title
//! and dragging down to an item moved the window instead. Turning AppKit's own dragging off leaves
//! only the app's drag region (the free gap between the menus and the controls,
//! `panels::title_bar`), which starts a drag explicitly (`ViewportCommand::StartDrag`, AppKit's
//! `performWindowDragWithEvent:`, which works on an unmovable window).
//!
//! All safe objc2 calls. Quitting goes through the craft runtime's close path (`craft-quit`).

use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;

/// Stop AppKit dragging the app's windows by their title bar strip.
pub fn disable_native_title_drag() {
    let Some(mtm) = MainThreadMarker::new() else {
        log::warn!("title bar: not on the main thread; AppKit window dragging left on");
        return;
    };
    for window in NSApplication::sharedApplication(mtm).windows().iter() {
        window.setMovable(false);
    }
}

/// The receipt is a helper process, so AppKit treats a return to PCS as an
/// external drop. Check only the drag pasteboard, never the user's clipboard.
pub fn filter_receipt_drop(input: &mut egui::RawInput) {
    use objc2_app_kit::NSPasteboard;
    use objc2_foundation::NSString;
    if input.hovered_files.is_empty() && input.dropped_files.is_empty() {
        return;
    }
    // NSPasteboard.Name.drag.rawValue (the extern AppKit constant requires unsafe).
    let drag = NSPasteboard::pasteboardWithName(&NSString::from_str("Apple CFPasteboard drag"));
    let marker = NSString::from_str("local.photocraft.station.export-receipt");
    if drag.stringForType(&marker).is_some_and(|owner| owner.to_string() == std::process::id().to_string()) {
        input.hovered_files.clear();
        input.dropped_files.clear();
    }
}

/// Keep ordinary tool windows above their own editor without using a global floating level.
pub fn order_station_tools(input: &egui::RawInput) {
    use objc2_app_kit::NSWindowOrderingMode;
    if input.viewports.len() < 2 {return;}
    let Some(mtm) = MainThreadMarker::new() else {return};
    let app = NSApplication::sharedApplication(mtm);
    if !app.isActive() {return;}
    let Some(main) = app.keyWindow() else {return};
    let Some(title) = input.viewports.get(&egui::ViewportId::ROOT).and_then(|v|v.title.as_deref()) else {return};
    if title.is_empty() || main.title().to_string() != title {return;}
    let windows = app.orderedWindows();
    let mut behind = false;
    for window in windows.iter() {
        if window.windowNumber() == main.windowNumber() {behind = true;continue;}
        if !window.isVisible() || window.isMiniaturized() {continue;}
        let name = window.title().to_string();
        if input.viewports.get(&egui::ViewportId::from_hash_of("station-words"))
            .and_then(|v| v.title.as_deref()) == Some(name.as_str()) {
            // Keep the utility above the document throughout a drag. Reordering on
            // every change of key window briefly hides it behind the editor.
            let level = main.level() + 1;
            if window.level() != level {
                window.setHidesOnDeactivate(true);
                window.setLevel(level);
            }
            continue;
        }
        if behind && input.viewports.iter().any(|(id,v)| v.title.as_deref()==Some(name.as_str()) &&
            (["station-creator","station-dealer"].iter().any(|key| *id==egui::ViewportId::from_hash_of(*key))
             || *id==egui::ViewportId::from_hash_of(("pc-studio-preview",name.as_str())))) {
            window.orderWindow_relativeTo(NSWindowOrderingMode::Above,main.windowNumber());
        }
    }
}
