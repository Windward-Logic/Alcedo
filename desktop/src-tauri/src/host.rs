//! The bridge's [`Host`] on a real Tauri app: emits patches to the window,
//! opens links with the opener plugin and writes the settings file.

use std::path::PathBuf;

use alcedo_app::contract::{Patch, SettingsDto};
use tauri::{AppHandle, Emitter};
use tauri_plugin_opener::OpenerExt;

use crate::bridge::{Host, PATCH_EVENT, SaveDone};
use crate::settings_store;

pub struct TauriHost {
    app: AppHandle,
    /// `None` when the system has no config folder: settings then last for
    /// this run only.
    settings_path: Option<PathBuf>,
}

impl TauriHost {
    pub fn new(app: AppHandle, settings_path: Option<PathBuf>) -> Self {
        Self { app, settings_path }
    }
}

impl Host for TauriHost {
    fn emit_patch(&self, patch: &Patch) {
        if let Err(err) = self.app.emit(PATCH_EVENT, patch) {
            tracing::warn!(%err, seq = patch.seq, "could not send a patch to the window");
        }
    }

    fn open_external(&self, url: &str) {
        // The opener's error can quote the URL, so it stays at debug level.
        if let Err(err) = self.app.opener().open_url(url, None::<&str>) {
            tracing::warn!("the browser could not be started for a link");
            tracing::debug!(%err, "opener error");
        }
    }

    fn quit(&self) {
        // The run loop's exit event saves what is pending.
        self.app.exit(0);
    }

    fn copy_text(&self, text: &str) {
        copy_to_clipboard(&self.app, text.to_owned());
    }

    fn save_text_file(&self, file_name: &str, text: &str, done: SaveDone) {
        save_with_dialog(&self.app, file_name.to_owned(), text.to_owned(), done);
    }

    fn save_settings(&self, settings: &SettingsDto) {
        let Some(path) = &self.settings_path else {
            return;
        };
        // A small file, written rarely; block_in_place keeps the other
        // runtime workers free while it is written.
        let result = tokio::task::block_in_place(|| settings_store::save(path, settings));
        if let Err(err) = result {
            tracing::warn!(%err, "could not save the settings");
        }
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

/// The system's own "save as" dialog over the main window. The file is written
/// after a choice; `done` hears how it went, and nothing is written when the
/// dialog is closed.
#[cfg(target_os = "linux")]
fn save_with_dialog(app: &AppHandle, file_name: String, text: String, done: SaveDone) {
    use gtk::prelude::*;
    use tauri::Manager;

    let handle = app.clone();
    let queued = app.run_on_main_thread(move || {
        let parent = handle
            .get_webview_window(crate::MAIN_WINDOW)
            .and_then(|window| window.gtk_window().ok());
        let dialog = gtk::FileChooserNative::new(
            Some(&alcedo_i18n::tr!("Save activity log")),
            parent.as_ref(),
            gtk::FileChooserAction::Save,
            Some(&alcedo_i18n::tr!("Save")),
            Some(&alcedo_i18n::tr!("Cancel")),
        );
        dialog.set_do_overwrite_confirmation(true);
        dialog.set_current_name(&file_name);
        let done = std::cell::Cell::new(Some(done));
        // The dialog stays alive in its own signal handler until it answers.
        let keep = dialog.clone();
        dialog.connect_response(move |_, response| {
            let _keep_alive = &keep;
            let Some(done) = done.take() else { return };
            if response != gtk::ResponseType::Accept {
                done(alcedo_app::state::SaveOutcome::Cancelled);
                return;
            }
            let written = dialog_path(&keep).and_then(|path| std::fs::write(path, &text).ok());
            done(if written.is_some() {
                alcedo_app::state::SaveOutcome::Saved
            } else {
                alcedo_app::state::SaveOutcome::Failed
            });
        });
        dialog.show();
    });
    if let Err(err) = queued {
        tracing::warn!(%err, "no save dialog: the window is gone");
    }
}

#[cfg(target_os = "linux")]
fn dialog_path(dialog: &gtk::FileChooserNative) -> Option<PathBuf> {
    use gtk::prelude::*;
    dialog.filename()
}

#[cfg(not(target_os = "linux"))]
fn save_with_dialog(_app: &AppHandle, _file_name: String, _text: String, done: SaveDone) {
    tracing::warn!("saving a file is not built for this system yet");
    done(alcedo_app::state::SaveOutcome::Failed);
}
