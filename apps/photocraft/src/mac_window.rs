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
