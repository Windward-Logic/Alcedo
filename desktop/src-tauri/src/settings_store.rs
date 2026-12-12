//! The desktop app's settings file: JSON in the user's config folder
//! (`~/.config/alcedo-desktop/settings.json` on Linux). Mock runs use their own
//! file, so trying the demo never changes the real app's layout.

use std::io;
use std::path::{Path, PathBuf};

use alcedo_app::contract::{FolderPaneAccounts, ReadingPane, SettingsDto, first_run_list_mode};

/// Folder name under the config directory.
const CONFIG_FOLDER: &str = "alcedo-desktop";

/// Overrides the config folder (tests, screenshot runs).
const CONFIG_DIR_ENV: &str = "ALCEDO_DESKTOP_CONFIG_DIR";

/// The app's config folder: `ALCEDO_DESKTOP_CONFIG_DIR` when set, else the
/// user's. `None` when the system has none.
pub fn config_dir() -> Option<PathBuf> {
    match std::env::var_os(CONFIG_DIR_ENV) {
        Some(dir) => Some(PathBuf::from(dir)),
        None => Some(
            directories::BaseDirs::new()?
                .config_dir()
                .join(CONFIG_FOLDER),
        ),
    }
}

/// Where the settings live, or `None` when the system has no config folder.
pub fn settings_path(mock: bool) -> Option<PathBuf> {
    let dir = config_dir()?;
    let name = if mock {
        "settings-mock.json"
    } else {
        "settings.json"
    };
    Some(dir.join(name))
}

/// Settings for a first mock run: the layout of the GNOME reference
/// screenshots (reading pane below the list, accounts stacked) at the size
/// they were taken.
pub fn mock_defaults() -> SettingsDto {
    SettingsDto {
        reading_pane: ReadingPane::Bottom,
        folder_pane_accounts: FolderPaneAccounts::Stacked,
        window_width: 1600,
        window_height: 900,
        message_list_mode: "flat".into(),
        ..SettingsDto::default()
    }
}

/// Read the settings at `path`. A missing file gives `defaults`; a file that
/// does not parse is logged and also gives `defaults` (it is overwritten on the
/// next save).
pub fn load(path: Option<&Path>, defaults: SettingsDto) -> SettingsDto {
    let Some(path) = path else {
        return defaults;
    };
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return defaults,
        Err(err) => {
            tracing::warn!(%err, "could not read the settings file; using defaults");
            return defaults;
        }
    };
    match serde_json::from_str::<SettingsDto>(&text) {
        Ok(settings) => settings.clamped(),
        Err(err) => {
            tracing::warn!(%err, "settings file is not valid; using defaults");
            defaults
        }
    }
}

/// The file's key for the list mode; a file written before conversations
/// existed (2.6) has none.
const LIST_MODE_KEY: &str = "message_list_mode";

/// On a first run, or with a file from before conversations, choose the list
/// mode once as GNOME does ([`first_run_list_mode`]) and save it, so it does
/// not change when accounts are added later. A mode already in the file is
/// kept. Returns true when it chose one.
pub fn settle_list_mode(
    path: Option<&Path>,
    settings: &mut SettingsDto,
    has_accounts: bool,
) -> bool {
    if path.is_some_and(has_saved_list_mode) {
        return false;
    }
    settings.message_list_mode = first_run_list_mode(has_accounts).as_str().to_string();
    if let Some(path) = path
        && let Err(err) = save(path, settings)
    {
        tracing::warn!(%err, "could not save the chosen list mode");
    }
    true
}

/// Whether the file at `path` holds a list mode. A missing or unreadable file
/// holds none.
fn has_saved_list_mode(path: &Path) -> bool {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .is_some_and(|value| value.get(LIST_MODE_KEY).is_some())
}

/// Write `settings` to `path`, through a temporary file so a crash mid-write
/// never leaves half a file.
pub fn save(path: &Path, settings: &SettingsDto) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(settings).map_err(io::Error::other)?;
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, path)
}

#[cfg(test)]
mod tests {
    use alcedo_app::contract::LastFolder;
    use alcedo_core::{AccountId, FolderId};

    use super::*;

    /// A settings file as builds before conversations wrote it.
    const OLD_FILE: &str = r#"{"show_message_preview": false, "window_width": 1400}"#;

    #[test]
    fn old_settings_file_with_accounts_opens_a_flat_list_and_saves_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, OLD_FILE).unwrap();
        let mut settings = load(Some(&path), SettingsDto::default());

        let chose = settle_list_mode(Some(&path), &mut settings, true);

        assert!(chose);
        assert_eq!(settings.message_list_mode, "flat");
        assert_eq!(load(Some(&path), SettingsDto::default()), settings);
    }

    #[test]
    fn first_run_without_accounts_groups_conversations() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut settings = load(Some(&path), SettingsDto::default());

        assert!(settle_list_mode(Some(&path), &mut settings, false));

        assert_eq!(settings.message_list_mode, "conversation");
    }

    #[test]
    fn a_saved_list_mode_is_kept_whatever_the_accounts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"message_list_mode": "conversation"}"#).unwrap();
        let mut settings = load(Some(&path), SettingsDto::default());

        assert!(!settle_list_mode(Some(&path), &mut settings, true));

        assert_eq!(settings.message_list_mode, "conversation");
    }

    #[test]
    fn missing_file_gives_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let loaded = load(Some(&dir.path().join("settings.json")), mock_defaults());
        assert_eq!(loaded, mock_defaults());
    }

    #[test]
    fn saved_settings_load_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("settings.json");
        let settings = SettingsDto {
            show_message_preview: false,
            window_width: 1111,
            ..SettingsDto::default()
        };
        save(&path, &settings).unwrap();
        assert_eq!(load(Some(&path), mock_defaults()), settings);
        assert!(!path.with_extension("json.tmp").exists());
    }

    #[test]
    fn the_reopened_folder_loads_in_both_its_saved_forms() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let account = "11111111-2222-3333-4444-555555555555";
        let forms = [
            (
                r#"{"kind":"everything"}"#.to_string(),
                LastFolder::Everything,
            ),
            // As versions before this one wrote it.
            (
                r#"{"kind":"folder","id":7}"#.to_string(),
                LastFolder::Folder { id: FolderId(7) },
            ),
            (
                format!(r#"{{"kind":"mailbox","account":"{account}","path":"Sent"}}"#),
                LastFolder::Mailbox {
                    account: AccountId(account.parse().unwrap()),
                    path: "Sent".into(),
                },
            ),
        ];
        for (json, expected) in forms {
            let text = format!(r#"{{"window_width":1111,"last_folder":{json}}}"#);
            std::fs::write(&path, text).unwrap();
            let loaded = load(Some(&path), mock_defaults());
            assert_eq!(loaded.last_folder, Some(expected));
            // The rest of the file is kept, not replaced by the defaults.
            assert_eq!(loaded.window_width, 1111);
        }
    }

    #[test]
    fn broken_file_gives_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(load(Some(&path), mock_defaults()), mock_defaults());
    }

    #[test]
    fn out_of_range_sizes_are_clamped_on_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"window_width": 3}"#).unwrap();
        assert!(load(Some(&path), mock_defaults()).window_width >= 640);
    }

    #[test]
    fn mock_and_real_runs_use_different_files() {
        assert_ne!(settings_path(true), settings_path(false));
    }
}
