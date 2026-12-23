//! The primary selection (what a middle click pastes): WebKitGTK hands it
//! every text selected in the app, which is the one way to read a selection
//! in a mail, whose frame runs no script. Only read, and only while it is the
//! app's own: what is selected in another program is none of ours.
//!
//! WebKitGTK drops a selection when the next one takes its place, so while the
//! app owns it, this is the text that shows as selected.

use gtk::gdk;

/// Whether the primary selection is text selected in this app.
pub fn is_ours() -> bool {
    gdk::selection_owner_get(&gdk::SELECTION_PRIMARY).is_some()
}

/// Hand the text selected in this app to `done`; not called when there is
/// none. On the main thread only, as all of GTK.
pub fn with_text(done: impl FnOnce(&str) + 'static) {
    if !is_ours() {
        return;
    }
    gtk::Clipboard::get(&gdk::SELECTION_PRIMARY).request_text(move |_, text| {
        if let Some(text) = text {
            done(text);
        }
    });
}
