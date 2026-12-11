//! The bridge's [`Host`] on a real Tauri app: emits patches to the window,
//! opens links with the opener plugin and writes the settings file.

use std::path::PathBuf;

use alcedo_app::contract::{Patch, SettingsDto};
use tauri::{AppHandle, Emitter};
use tauri_plugin_opener::OpenerExt;

use crate::bridge::{Host, PATCH_EVENT};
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
