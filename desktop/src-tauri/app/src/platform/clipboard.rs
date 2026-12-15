//! The system clipboard. Linux: GTK's, through GNOME's claim window when
//! the app is in the background on Wayland (`linux/clipboard_claim.rs`).
//! Windows and macOS: `native-desktop` (read from docs/source, not run).
//!
//! Only the length of a copied text is ever logged (it may be a code).

#[cfg(target_os = "linux")]
use std::sync::Arc;

use tauri::AppHandle;

use super::Clipboard;
#[cfg(target_os = "linux")]
use super::linux::clipboard_claim::{self, Activation};

pub struct SystemClipboard {
    app: AppHandle,
    /// Where a notification's Copy click leaves its activation token.
    #[cfg(target_os = "linux")]
    activation: Arc<Activation>,
}

impl SystemClipboard {
    #[cfg(target_os = "linux")]
    pub fn new(app: AppHandle, activation: Arc<Activation>) -> Self {
        Self { app, activation }
    }

    #[cfg(not(target_os = "linux"))]
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl Clipboard for SystemClipboard {
    /// GTK, AppKit and the Win32 clipboard belong to the main thread.
    fn copy_text(&mut self, text: &str) {
        let text = text.to_owned();
        #[cfg(target_os = "linux")]
        let token = self.activation.take_clipboard_token();
        let queued = self.app.run_on_main_thread(move || {
            #[cfg(target_os = "linux")]
            clipboard_claim::copy_text(&text, token);
            #[cfg(any(windows, target_os = "macos"))]
            if let Err(err) = native_desktop::clipboard::copy_text(&text) {
                tracing::warn!(%err, chars = text.chars().count(), "text not copied");
            }
        });
        if let Err(err) = queued {
            tracing::warn!(%err, "text not copied: the window is gone");
        }
    }
}
