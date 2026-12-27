//! What AVA needs of macOS beyond the window's own library.

use objc2::{MainThreadMarker, sel};
use objc2_app_kit::NSApplication;

/// Makes “Quit AVA” (Cmd and Q) close the window, as its red button does, so that AVA can ask about
/// work that is not saved. As the menu comes, it ends the program at once, and what was not saved
/// is gone. Call once the window's library has made the menu.
pub fn quit_asks() {
    let Some(here) = MainThreadMarker::new() else {
        return;
    };
    let Some(bar) = NSApplication::sharedApplication(here).mainMenu() else {
        return;
    };
    for menu in (0..bar.numberOfItems()).filter_map(|k| bar.itemAtIndex(k)?.submenu()) {
        for item in (0..menu.numberOfItems()).filter_map(|k| menu.itemAtIndex(k)) {
            if item.action() == Some(sel!(terminate:)) {
                // SAFETY: the menu item has no target, so macOS sends `performClose:` to the window
                // in front, which has that method and takes the sender it is given.
                #[allow(
                    unsafe_code,
                    reason = "macOS has no other way to change what Quit does"
                )]
                unsafe {
                    item.setAction(Some(sel!(performClose:)));
                }
            }
        }
    }
}
