//! The desktop's side of "Save to File…" in the "Message Source" dialog and
//! the ⋮ menu (task 7.4): the save dialog of 6.7a, then the message's bytes
//! as the server sent them, written on a blocking thread. As GNOME, a write
//! that fails is logged only. Never a file name or path in a log: they name
//! the person's files and folders.

use std::path::{Path, PathBuf};

use alcedo_app::attachment_save::write_file_atomic;
use alcedo_app::state::RawBytes;

use crate::bridge::{Bridge, Host};
use crate::platform::SavePurpose;

pub(in crate::bridge) fn save<H: Host>(bridge: &mut Bridge<H>, file_name: &str, bytes: RawBytes) {
    tracing::info!("asking where to save a message's source");
    bridge.platform.save_dialog.choose_file(
        SavePurpose::Message,
        file_name,
        Box::new(move |path| chosen(path, bytes)),
    );
}

fn chosen(path: Option<PathBuf>, bytes: RawBytes) {
    let Some(path) = path else {
        tracing::info!("save dialog closed; message source not saved");
        return;
    };
    tauri::async_runtime::spawn_blocking(move || write(&path, &bytes));
}

/// Write `bytes` to `path` as they are; true when written.
fn write(path: &Path, bytes: &RawBytes) -> bool {
    match write_file_atomic(path, bytes.as_bytes()) {
        Ok(()) => {
            tracing::info!("message source saved");
            true
        }
        Err(err) => {
            tracing::warn!(kind = ?err.kind(), "failed to save a message's source");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_source_is_written_byte_for_byte() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Hello.eml");
        let raw = b"Subject: caf\xe9\r\n\r\nbody\r\n".to_vec();
        assert!(write(&path, &RawBytes::from(raw.clone())));
        assert_eq!(std::fs::read(&path).unwrap(), raw, "not made UTF-8");
    }

    #[test]
    fn a_write_that_fails_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing/Hello.eml");
        assert!(!write(&path, &RawBytes::from(b"x".to_vec())));
    }
}
