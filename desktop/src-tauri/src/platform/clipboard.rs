//! The system clipboard: GTK's on Linux (as before Phase 6); Windows and
//! macOS come with task 6.5b (`native-desktop`).

use tauri::AppHandle;

use super::Clipboard;

pub struct SystemClipboard {
    app: AppHandle,
}

impl SystemClipboard {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl Clipboard for SystemClipboard {
    fn copy_text(&mut self, text: &str) {
        copy_to_clipboard(&self.app, text.to_owned());
    }
}

/// GTK widgets and the clipboard belong to the main thread.
#[cfg(target_os = "linux")]
fn copy_to_clipboard(app: &AppHandle, text: String) {
    let queued = app.run_on_main_thread(move || {
        gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).set_text(&text);
    });
    if let Err(err) = queued {
        tracing::warn!(%err, "text not copied: the window is gone");
    }
}

#[cfg(not(target_os = "linux"))]
fn copy_to_clipboard(_app: &AppHandle, _text: String) {
    tracing::warn!("copying to the clipboard is not built for this system yet");
}
