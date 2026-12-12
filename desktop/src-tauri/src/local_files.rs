//! Where a run keeps the files it writes besides its settings (local compose
//! drafts, and in mock mode the queued sends), and where it reads the OAuth
//! client settings. Mock runs keep all of them inside the config folder, so a
//! demo, a test or a screenshot run can never read, or on recovery delete, the
//! drafts of a real profile, nor read its OAuth settings.

use std::path::{Path, PathBuf};

use alcedo_app::compose_draft_store::DraftStore;

/// Folder name for local drafts, under the config folder in mock mode and
/// beside the database when `ALCEDO_DB` names one.
const DRAFTS_FOLDER: &str = "compose-drafts";

/// File the mock engine keeps its queued sends in.
const MOCK_QUEUED_SENDS_FILE: &str = "mock-queued-sends.json";

/// The OAuth client settings file, the same name the GNOME app reads.
const OAUTH_CONFIG_FILE: &str = "oauth.toml";

/// The folder local drafts go to. A mock run uses a folder under `config_dir`
/// and, with no config folder, none at all: it never falls back to the user's
/// data folder. A real run on a database named by `ALCEDO_DB` (a test or a
/// second profile) keeps its drafts beside that database, so it can never
/// read, or on recovery delete, the drafts of the user's own profile. Any
/// other real run uses the user's own drafts folder, the same one the GNOME
/// app uses (the two share their data on Linux).
pub fn drafts_folder(
    mock: bool,
    config_dir: Option<&Path>,
    data_local_dir: Option<&Path>,
    database: Option<&Path>,
) -> Option<PathBuf> {
    if mock {
        return config_dir.map(|dir| dir.join(DRAFTS_FOLDER));
    }
    if let Some(database) = database {
        return database.parent().map(|dir| dir.join(DRAFTS_FOLDER));
    }
    data_local_dir.map(|dir| dir.join("alcedo").join("compose-drafts"))
}

/// The file the mock engine keeps queued sends in, so a send queued before the
/// app is killed is still there at the next start, as the real engine's store
/// keeps it.
pub fn mock_queued_sends_file(config_dir: Option<&Path>) -> Option<PathBuf> {
    config_dir.map(|dir| dir.join(MOCK_QUEUED_SENDS_FILE))
}

/// The OAuth client settings this run may read (Google's client secret). A mock
/// run reads only the file in its own config folder, and with no config folder
/// none at all: it never falls back to the user's `~/.config/alcedo/oauth.toml`.
/// A real run reads `user_file`, the file the GNOME app reads
/// (`alcedo_oauth::oauth_config_path()`).
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the desktop reads no OAuth settings until browser sign-in (task 4.4) loads them from here"
    )
)]
pub fn oauth_config_file(
    mock: bool,
    config_dir: Option<&Path>,
    user_file: Option<&Path>,
) -> Option<PathBuf> {
    if mock {
        return config_dir.map(|dir| dir.join(OAUTH_CONFIG_FILE));
    }
    user_file.map(Path::to_path_buf)
}

/// The draft store of this run.
pub fn draft_store(mock: bool, config_dir: Option<&Path>) -> Option<DraftStore> {
    let data_local_dir =
        directories::BaseDirs::new().map(|dirs| dirs.data_local_dir().to_path_buf());
    let database = std::env::var_os("ALCEDO_DB").map(PathBuf::from);
    drafts_folder(
        mock,
        config_dir,
        data_local_dir.as_deref(),
        database.as_deref(),
    )
    .map(DraftStore::in_folder_now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mock_run_keeps_its_drafts_under_the_config_folder() {
        let config = Path::new("/tmp/throwaway/config");
        let folder = drafts_folder(
            true,
            Some(config),
            Some(Path::new("/home/me/.local/share")),
            None,
        );
        assert_eq!(folder, Some(config.join("compose-drafts")));
    }

    #[test]
    fn a_mock_run_without_a_config_folder_keeps_no_drafts_rather_than_use_the_real_ones() {
        let folder = drafts_folder(true, None, Some(Path::new("/home/me/.local/share")), None);
        assert_eq!(folder, None);
    }

    #[test]
    fn a_real_run_uses_the_folder_the_gnome_app_uses() {
        let folder = drafts_folder(
            false,
            Some(Path::new("/home/me/.config/alcedo-desktop")),
            Some(Path::new("/home/me/.local/share")),
            None,
        );
        assert_eq!(
            folder,
            Some(PathBuf::from("/home/me/.local/share/alcedo/compose-drafts"))
        );
    }

    #[test]
    fn a_real_run_on_another_database_keeps_its_drafts_beside_it() {
        let folder = drafts_folder(
            false,
            Some(Path::new("/home/me/.config/alcedo-desktop")),
            Some(Path::new("/home/me/.local/share")),
            Some(Path::new("/tmp/throwaway/alcedo.db")),
        );
        assert_eq!(folder, Some(PathBuf::from("/tmp/throwaway/compose-drafts")));
    }

    #[test]
    fn a_mock_run_keeps_to_its_config_folder_whatever_the_database_variable_says() {
        let config = Path::new("/tmp/throwaway/config");
        let folder = drafts_folder(
            true,
            Some(config),
            Some(Path::new("/home/me/.local/share")),
            Some(Path::new("/home/me/.local/share/alcedo/alcedo.db")),
        );
        assert_eq!(folder, Some(config.join("compose-drafts")));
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
    fn a_mock_run_reads_oauth_settings_only_from_its_config_folder() {
        let config = Path::new("/tmp/throwaway/config");
        let user_file = Path::new("/home/me/.config/alcedo/oauth.toml");
        let file = oauth_config_file(true, Some(config), Some(user_file)).unwrap();
        assert_eq!(file, config.join("oauth.toml"));
        assert!(file.starts_with(config));
    }

    #[test]
    fn a_mock_run_without_a_config_folder_reads_no_oauth_settings_rather_than_the_real_ones() {
        let user_file = Path::new("/home/me/.config/alcedo/oauth.toml");
        assert_eq!(oauth_config_file(true, None, Some(user_file)), None);
    }

    #[test]
    fn a_real_run_reads_the_oauth_settings_the_gnome_app_reads() {
        let user_file = Path::new("/home/me/.config/alcedo/oauth.toml");
        assert_eq!(
            oauth_config_file(
                false,
                Some(Path::new("/home/me/.config/alcedo-desktop")),
                Some(user_file)
            ),
            Some(user_file.to_path_buf())
        );
    }

    #[test]
    fn the_store_of_a_mock_run_writes_inside_the_config_folder() {
        let config = tempfile::tempdir().unwrap();
        let store = draft_store(true, Some(config.path())).unwrap();
        assert!(store.folder().starts_with(config.path()));
    }
}
