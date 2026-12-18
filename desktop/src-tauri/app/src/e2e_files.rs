//! Test-only answer for the file dialog, which no test can drive: when a run
//! on mock data names a folder in `ALCEDO_E2E_PICK_DIR`, "Attach files",
//! "Insert image", the account page's photo dialog and its OpenPGP "Import
//! key" dialog answer with the files in that folder (the first, for the one-
//! file dialogs) instead of showing the dialog (`e2e/attachments.mjs` and
//! `e2e/account-settings.mjs` fill the folder, `e2e/run-e2e.sh` names it).
//! An extension's file pick ([`offered_extension_file`]) is answered the same
//! way, from the first file its filter offers, on seeded runs too.
//!
//! The module is compiled into debug builds only (`lib.rs`), so a release
//! binary has neither the switch nor the way to answer for the person.
//! `e2e/check-release.sh` proves that.

use std::path::{Path, PathBuf};

use crate::host_extension::FilePick;

/// Set by `e2e/run-e2e.sh`, nowhere else.
const PICK_DIR_ENV: &str = "ALCEDO_E2E_PICK_DIR";

/// The files the test offers, or `None` when this run is not that check.
pub fn offered_files() -> Option<Vec<PathBuf>> {
    // Never on the real mail store: the switch works on mock data only.
    std::env::var_os("ALCEDO_MOCK")?;
    files_in(Path::new(&std::env::var_os(PICK_DIR_ENV)?))
}

/// The file the test offers an extension's dialog: the first in the folder
/// that `pick`'s filter matches (as the dialog would offer only those), or
/// none, which answers as a closed dialog. `None` when this run is not a
/// test run: on mock data, or seeded with its database inside the e2e
/// sandbox (`extension.mjs` runs seeded, as an extension's own checks may).
/// Never on the person's own mail store.
pub fn offered_extension_file(pick: &FilePick) -> Option<Vec<PathBuf>> {
    let is_test_run = std::env::var_os("ALCEDO_MOCK").is_some()
        || crate::secret_stores::is_sandboxed_database_run();
    if !is_test_run {
        return None;
    }
    let files = files_in(Path::new(&std::env::var_os(PICK_DIR_ENV)?))?;
    Some(first_offered(files, pick))
}

/// The first of `files` the filter of `pick` offers, as a one-file answer.
fn first_offered(files: Vec<PathBuf>, pick: &FilePick) -> Vec<PathBuf> {
    files
        .into_iter()
        .find(|file| pick.matches(file))
        .into_iter()
        .collect()
}

/// The plain files in `dir`, by name.
fn files_in(dir: &Path) -> Option<Vec<PathBuf>> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .collect();
    files.sort();
    Some(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_offer_is_the_plain_files_of_the_folder_in_name_order() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("b.txt"), "b").unwrap();
        std::fs::write(dir.path().join("a.txt"), "a").unwrap();
        std::fs::create_dir(dir.path().join("folder")).unwrap();
        let names: Vec<_> = files_in(dir.path())
            .unwrap()
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["a.txt", "b.txt"]);
    }

    #[test]
    fn an_extension_pick_is_answered_with_the_first_file_its_filter_offers() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a-first.bin", "b-notes.TXT", "c-later.txt"] {
            std::fs::write(dir.path().join(name), name).unwrap();
        }
        let files = files_in(dir.path()).unwrap();
        let text = FilePick::new("Pick", "Text", &["txt"]).unwrap();
        assert_eq!(
            first_offered(files.clone(), &text),
            [dir.path().join("b-notes.TXT")]
        );
        let calendar = FilePick::new("Pick", "Calendar", &["ics"]).unwrap();
        assert!(
            first_offered(files, &calendar).is_empty(),
            "nothing offered: a closed dialog"
        );
    }

    #[test]
    fn a_missing_folder_offers_nothing_rather_than_a_dialog_answer() {
        assert_eq!(files_in(Path::new("/nonexistent/alcedo-e2e")), None);
    }
}
