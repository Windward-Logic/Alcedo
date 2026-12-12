//! Where a run keeps the files it writes besides its settings: local compose
//! drafts, and in mock mode the queued sends. Mock runs keep all of them inside
//! the config folder, so a demo, a test or a screenshot run can never read, or
//! on recovery delete, the drafts of a real profile.

use std::path::{Path, PathBuf};

use alcedo_app::compose_draft_store::DraftStore;

/// Folder name for local drafts, under the config folder in mock mode.
const MOCK_DRAFTS_FOLDER: &str = "compose-drafts";

/// File the mock engine keeps its queued sends in.
const MOCK_QUEUED_SENDS_FILE: &str = "mock-queued-sends.json";

/// The folder local drafts go to. A mock run uses a folder under `config_dir`
/// and, with no config folder, none at all: it never falls back to the user's
/// data folder. A real run uses the user's own drafts folder, the same one the
/// GNOME app uses (the two share their data on Linux).
pub fn drafts_folder(
    mock: bool,
    config_dir: Option<&Path>,
    data_local_dir: Option<&Path>,
) -> Option<PathBuf> {
    if mock {
        return config_dir.map(|dir| dir.join(MOCK_DRAFTS_FOLDER));
    }
    data_local_dir.map(|dir| dir.join("alcedo").join("compose-drafts"))
}

/// The file the mock engine keeps queued sends in, so a send queued before the
/// app is killed is still there at the next start, as the real engine's store
/// keeps it.
pub fn mock_queued_sends_file(config_dir: Option<&Path>) -> Option<PathBuf> {
    config_dir.map(|dir| dir.join(MOCK_QUEUED_SENDS_FILE))
}

/// The draft store of this run.
pub fn draft_store(mock: bool, config_dir: Option<&Path>) -> Option<DraftStore> {
    let data_local_dir =
        directories::BaseDirs::new().map(|dirs| dirs.data_local_dir().to_path_buf());
    drafts_folder(mock, config_dir, data_local_dir.as_deref()).map(DraftStore::in_folder_now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mock_run_keeps_its_drafts_under_the_config_folder() {
        let config = Path::new("/tmp/throwaway/config");
        let folder = drafts_folder(true, Some(config), Some(Path::new("/home/me/.local/share")));
        assert_eq!(folder, Some(config.join("compose-drafts")));
    }

    #[test]
    fn a_mock_run_without_a_config_folder_keeps_no_drafts_rather_than_use_the_real_ones() {
        let folder = drafts_folder(true, None, Some(Path::new("/home/me/.local/share")));
        assert_eq!(folder, None);
    }

    #[test]
    fn a_real_run_uses_the_folder_the_gnome_app_uses() {
        let folder = drafts_folder(
            false,
            Some(Path::new("/home/me/.config/alcedo-desktop")),
            Some(Path::new("/home/me/.local/share")),
        );
        assert_eq!(
            folder,
            Some(PathBuf::from("/home/me/.local/share/alcedo/compose-drafts"))
        );
    }

    #[test]
    fn the_mock_queued_sends_sit_in_the_config_folder_too() {
        let config = Path::new("/tmp/throwaway/config");
        assert_eq!(
            mock_queued_sends_file(Some(config)),
            Some(config.join("mock-queued-sends.json"))
        );
        assert_eq!(mock_queued_sends_file(None), None);
    }

    #[test]
    fn the_store_of_a_mock_run_writes_inside_the_config_folder() {
        let config = tempfile::tempdir().unwrap();
        let store = draft_store(true, Some(config.path())).unwrap();
        assert!(store.folder().starts_with(config.path()));
    }
}
