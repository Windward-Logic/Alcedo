//! Opening a file with the system's app for its type: `xdg-open` and the
//! portal on Linux, `ShellExecute` on Windows, `open` on macOS, through
//! `tauri-plugin-opener` (its `open_path` starts the program and does not
//! wait for it). Only the attachment area calls it, with its private copy.

use std::path::Path;

use super::FileOpener;

pub struct SystemOpener;

impl FileOpener for SystemOpener {
    fn open(&mut self, path: &Path) {
        if let Err(err) = tauri_plugin_opener::open_path(path, None::<&str>) {
            // Its text can hold the path, which names the file.
            tracing::debug!(%err, "open_path failed");
            tracing::warn!("the system could not open an attachment");
        }
    }
}
