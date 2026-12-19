//! Where a run keeps the files it writes besides its settings (local compose
//! drafts, the attachments it opens, and in mock mode the queued sends), and
//! where it reads the OAuth client settings. Mock runs keep all of them inside the config folder, so a
//! demo, a test or a screenshot run can never read, or on recovery delete, the
//! drafts of a real profile, nor read its OAuth settings.

use std::path::{Path, PathBuf};

use alcedo_app::attachments_temp::{OPENED_ATTACHMENTS_FOLDER_NAME, wipe_opened_attachments_in};
use alcedo_app::compose_draft_store::DraftStore;

/// Folder name for local drafts, under the config folder in mock mode and
/// beside the database when `ALCEDO_DB` names one.
const DRAFTS_FOLDER: &str = "compose-drafts";

/// File the mock engine keeps its queued sends in.
const MOCK_QUEUED_SENDS_FILE: &str = "mock-queued-sends.json";

/// The OAuth client settings file, the same name the GNOME app reads.
const OAUTH_CONFIG_FILE: &str = "oauth.toml";

/// The desktop app's own folder under the system's runtime or cache folder:
/// never GNOME's `alcedo`, whose running app's files it must not wipe.
const DESKTOP_FOLDER: &str = "email.alcedo.Desktop";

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

/// The folder this run copies an attachment to before opening it with
/// another app, wiped by the first instance at start (the plan's decision 6).
/// A mock run uses a folder under `config_dir` and, with none, no folder at
/// all; a real run on a database named by `ALCEDO_DB` uses one beside it (as
/// its drafts), so its wipe never reaches the default run's files. Any other
/// real run uses `email.alcedo.Desktop/opened-attachments` under the system's
/// runtime folder (Linux) or else its cache folder (`%LOCALAPPDATA%`,
/// `~/Library/Caches`).
pub fn opened_attachments_folder(
    mock: bool,
    config_dir: Option<&Path>,
    runtime_or_cache_dir: Option<&Path>,
    database: Option<&Path>,
) -> Option<PathBuf> {
    if mock {
        return config_dir.map(|dir| dir.join(OPENED_ATTACHMENTS_FOLDER_NAME));
    }
    if let Some(database) = database {
        return database
            .parent()
            .map(|dir| dir.join(OPENED_ATTACHMENTS_FOLDER_NAME));
    }
    runtime_or_cache_dir.map(|dir| {
        dir.join(DESKTOP_FOLDER)
            .join(OPENED_ATTACHMENTS_FOLDER_NAME)
    })
}

/// [`opened_attachments_folder`] for this run, from the system's folders.
pub fn opened_attachments_folder_now(mock: bool, config_dir: Option<&Path>) -> Option<PathBuf> {
    let dirs = directories::BaseDirs::new();
    let base = dirs
        .as_ref()
        .map(|dirs| dirs.runtime_dir().unwrap_or(dirs.cache_dir()));
    let database = std::env::var("ALCEDO_DB").ok().map(PathBuf::from);
    opened_attachments_folder(mock, config_dir, base, database.as_deref())
}

/// Remove the copies an earlier run of this app opened (`folder` from
/// [`opened_attachments_folder`]: never GNOME's). Start-up calls it in the
/// first instance only, before the window opens; a failure is logged and
/// start-up goes on.
pub fn wipe_opened_attachments(folder: &Path) {
    match wipe_opened_attachments_in(folder) {
        Ok(wiped) => tracing::debug!(wiped, "opened attachments of an earlier run"),
        Err(err) => tracing::warn!(kind = ?err.kind(), "could not wipe opened attachments"),
    }
}

/// The draft store of this run.
pub fn draft_store(mock: bool, config_dir: Option<&Path>) -> Option<DraftStore> {
    let data_local_dir =
        directories::BaseDirs::new().map(|dirs| dirs.data_local_dir().to_path_buf());
    let database = std::env::var("ALCEDO_DB").ok().map(PathBuf::from);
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

    #[test]
    fn a_mock_run_opens_attachments_from_under_its_config_folder_only() {
        let config = Path::new("/tmp/throwaway/config");
        let runtime = Some(Path::new("/run/user/1000"));
        assert_eq!(
            opened_attachments_folder(true, Some(config), runtime, None),
            Some(config.join("opened-attachments"))
        );
        assert_eq!(
            opened_attachments_folder(true, None, runtime, None),
            None,
            "never the real folder"
        );
    }

    #[test]
    fn a_real_run_opens_attachments_from_its_own_folder_never_gnomes() {
        let folder = opened_attachments_folder(
            false,
            Some(Path::new("/home/me/.config/alcedo-desktop")),
            Some(Path::new("/run/user/1000")),
            None,
        );
        assert_eq!(
            folder,
            Some(PathBuf::from(
                "/run/user/1000/email.alcedo.Desktop/opened-attachments"
            ))
        );
        assert_ne!(
            folder,
            Some(PathBuf::from("/run/user/1000/alcedo/opened-attachments"))
        );
    }

    #[test]
    fn a_real_run_on_another_database_opens_attachments_beside_it() {
        let folder = opened_attachments_folder(
            false,
            None,
            Some(Path::new("/run/user/1000")),
            Some(Path::new("/tmp/test-profile/alcedo.db")),
        );
        assert_eq!(
            folder,
            Some(PathBuf::from("/tmp/test-profile/opened-attachments"))
        );
    }

    /// One file in `folder`, made with its parents.
    fn a_file_in(folder: &Path) -> PathBuf {
        std::fs::create_dir_all(folder).unwrap();
        let file = folder.join("abcd1234_contract.pdf");
        std::fs::write(&file, b"%PDF").unwrap();
        file
    }

    #[test]
    fn wipe_touches_only_the_desktop_folder() {
        let runtime = tempfile::tempdir().unwrap();
        let gnomes = a_file_in(&runtime.path().join("alcedo/opened-attachments"));
        let beside = a_file_in(&runtime.path().join("email.alcedo.Desktop/other"));
        let ours = a_file_in(
            &runtime
                .path()
                .join("email.alcedo.Desktop/opened-attachments"),
        );
        let folder = opened_attachments_folder(false, None, Some(runtime.path()), None).unwrap();
        wipe_opened_attachments(&folder);
        assert!(!ours.exists() && !folder.exists(), "this app's copies go");
        assert!(gnomes.exists(), "GNOME's running app keeps its copies");
        assert!(beside.exists());
    }

    #[test]
    fn a_demo_run_uses_its_config_folder() {
        let config = tempfile::tempdir().unwrap();
        let runtime = tempfile::tempdir().unwrap();
        let database = runtime.path().join("profile/alcedo.db");
        let real = a_file_in(
            &runtime
                .path()
                .join("email.alcedo.Desktop/opened-attachments"),
        );
        let by_database = a_file_in(&runtime.path().join("profile/opened-attachments"));
        let demos = a_file_in(&config.path().join("opened-attachments"));
        let folder = opened_attachments_folder(
            true,
            Some(config.path()),
            Some(runtime.path()),
            Some(&database),
        )
        .unwrap();
        assert!(folder.starts_with(config.path()));
        wipe_opened_attachments(&folder);
        assert!(!demos.exists());
        assert!(real.exists(), "a demo never wipes a real run's copies");
        assert!(by_database.exists());
    }
}
