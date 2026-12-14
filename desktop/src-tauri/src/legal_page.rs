//! The third-party licence notice, served at `/legal/third-party` on the mail
//! origin for About's frame.
//!
//! The packages carry one file, `THIRD-PARTY-LICENSES.txt`, in the app's
//! resource folder (written by `desktop/scripts/bundle_inputs.py`). A
//! development run has none: no About row and a 404. The path of the file is
//! fixed here at start-up; nothing in a request ever reaches the file system
//! (the route matches one exact path, and the query is not read).

use std::io::Read;
use std::path::{Path, PathBuf};

use alcedo_app::contract::THIRD_PARTY_LICENSES_PATH;

/// The file's name in the resource folder.
const NOTICE_FILE: &str = "THIRD-PARTY-LICENSES.txt";

/// A notice is a few MiB; anything far beyond that is not ours.
const MAX_NOTICE_BYTES: u64 = 64 * 1024 * 1024;

/// The notice file the app ships, found once at start-up.
#[derive(Clone, Debug)]
pub struct ThirdPartyNotice {
    file: PathBuf,
}

impl ThirdPartyNotice {
    /// The notice in `resource_dir`, if the app has one.
    pub fn find(resource_dir: Option<&Path>) -> Option<Self> {
        let file = resource_dir?.join(NOTICE_FILE);
        file.is_file().then_some(Self { file })
    }

    /// The file's bytes, `None` if it went away or is too large. Blocks on
    /// the disk: call it off the webview's thread.
    pub fn read(&self) -> Option<Vec<u8>> {
        let mut bytes = Vec::new();
        let read = std::fs::File::open(&self.file)
            .and_then(|file| file.take(MAX_NOTICE_BYTES + 1).read_to_end(&mut bytes));
        match read {
            Ok(_) if bytes.len() as u64 <= MAX_NOTICE_BYTES => Some(bytes),
            Ok(_) => {
                tracing::warn!("the third-party licence notice is too large; not served");
                None
            }
            Err(err) => {
                tracing::warn!(kind = ?err.kind(), "the third-party licence notice cannot be read");
                None
            }
        }
    }
}

/// Whether a request for `path` is for the notice.
pub fn is_notice_path(path: &str) -> bool {
    path == THIRD_PARTY_LICENSES_PATH
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notice_is_found_only_when_the_resource_folder_holds_it() {
        let dir = tempfile::tempdir().unwrap();
        assert!(ThirdPartyNotice::find(Some(dir.path())).is_none());
        assert!(ThirdPartyNotice::find(None).is_none());
        std::fs::write(dir.path().join(NOTICE_FILE), b"licences").unwrap();
        let notice = ThirdPartyNotice::find(Some(dir.path())).expect("found");
        assert_eq!(notice.read().unwrap(), b"licences");
    }

    #[test]
    fn a_folder_with_the_files_name_is_no_notice() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(NOTICE_FILE)).unwrap();
        assert!(ThirdPartyNotice::find(Some(dir.path())).is_none());
    }

    #[test]
    fn only_the_one_exact_path_is_the_notice() {
        assert!(is_notice_path("/legal/third-party"));
        for path in [
            "/legal/third-party/",
            "/legal/third-party/../../etc/passwd",
            "/legal/",
            "/legal/third-party.txt",
            "/Legal/Third-Party",
            "",
        ] {
            assert!(!is_notice_path(path), "{path}");
        }
    }
}
