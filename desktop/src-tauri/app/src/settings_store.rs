//! The desktop app's settings file: JSON in the user's config folder
//! (`~/.config/alcedo-desktop/settings.json` on Linux). Mock runs use their own
//! file, so trying the demo never changes the real app's layout.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use alcedo_app::contract::{
    FolderPaneAccounts, MessageListMode, ReadingPane, SettingsDto, first_run_list_mode,
};
use alcedo_app::settings_file::{settings_from_stored, stored_with};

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
/// they were taken. A demo file that leaves a key out, or holds a bad value,
/// gets these for that key.
pub fn mock_defaults() -> SettingsDto {
    SettingsDto {
        reading_pane: ReadingPane::Bottom,
        folder_pane_accounts: FolderPaneAccounts::Stacked,
        window_width: 1600,
        window_height: 900,
        message_list_mode: MessageListMode::Flat,
        ..SettingsDto::default()
    }
}

/// Read the settings at `path`, key by key over `defaults`
/// ([`settings_from_stored`]): a missing or bad value takes the default for
/// that key only. A missing file gives `defaults`; one that is not JSON is
/// logged and also gives `defaults` (it is overwritten on the next save).
pub fn load(path: Option<&Path>, defaults: SettingsDto) -> SettingsDto {
    let Some(path) = path else {
        return defaults;
    };
    let Some(stored) = read_json(path) else {
        return defaults;
    };
    let read = settings_from_stored(&stored, &defaults);
    if !read.reset_keys.is_empty() {
        tracing::warn!(keys = ?read.reset_keys, "settings with a bad value took their default");
    }
    read.settings
}

/// The file's JSON, or `None` (logged) when it is missing, unreadable or not
/// JSON.
fn read_json(path: &Path) -> Option<serde_json::Value> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return None,
        Err(err) => {
            tracing::warn!(%err, "could not read the settings file; using defaults");
            return None;
        }
    };
    match serde_json::from_str(&text) {
        Ok(value) => Some(value),
        Err(err) => {
            tracing::warn!(%err, "settings file is not valid; using defaults");
            None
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
    settings.message_list_mode = first_run_list_mode(has_accounts);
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

/// Write `settings` to `path` over what the file holds, so keys this build
/// does not know stay ([`stored_with`]). Written through a temporary file
/// that is flushed to disk before it replaces the old one, so a crash
/// mid-write never leaves half a file.
pub fn save(path: &Path, settings: &SettingsDto) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let previous = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok());
    let json = stored_with(previous, settings);
    let text = serde_json::to_string_pretty(&json).map_err(io::Error::other)?;
    let temp = path.with_extension("json.tmp");
    let mut file = std::fs::File::create(&temp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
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
        assert_eq!(settings.message_list_mode, MessageListMode::Flat);
        assert_eq!(load(Some(&path), SettingsDto::default()), settings);
    }

    #[test]
    fn first_run_without_accounts_groups_conversations() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut settings = load(Some(&path), SettingsDto::default());

        assert!(settle_list_mode(Some(&path), &mut settings, false));

        assert_eq!(settings.message_list_mode, MessageListMode::Conversation);
    }

    #[test]
    fn a_saved_list_mode_is_kept_whatever_the_accounts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"message_list_mode": "conversation"}"#).unwrap();
        let mut settings = load(Some(&path), SettingsDto::default());

        assert!(!settle_list_mode(Some(&path), &mut settings, true));

        assert_eq!(settings.message_list_mode, MessageListMode::Conversation);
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
    fn a_partial_demo_file_keeps_the_demo_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings-mock.json");
        // As e2e/columns.mjs writes it: two keys, and one of them bad.
        std::fs::write(
            &path,
            r#"{"reading_pane": "right", "folder_pane_accounts": "sideways"}"#,
        )
        .unwrap();
        let loaded = load(Some(&path), mock_defaults());
        assert_eq!(loaded.reading_pane, ReadingPane::Right);
        assert_eq!(loaded.folder_pane_accounts, FolderPaneAccounts::Stacked);
        assert_eq!((loaded.window_width, loaded.window_height), (1600, 900));
        assert_eq!(loaded.message_list_mode, MessageListMode::Flat);
    }

    #[test]
    fn unknown_keys_survive_a_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(
            &path,
            r#"{"window_width": 1111, "a_newer_builds_key": {"kept": [1, 2]}}"#,
        )
        .unwrap();
        let mut settings = load(Some(&path), SettingsDto::default());
        settings.show_message_preview = false;

        save(&path, &settings).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        let raw: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            raw["a_newer_builds_key"],
            serde_json::json!({"kept": [1, 2]})
        );
        assert_eq!(raw["show_message_preview"], false);
        assert_eq!(load(Some(&path), SettingsDto::default()), settings);
    }

    /// Every key a file from the build before typed settings could hold, none
    /// at its default.
    const FILE_BEFORE_TYPED_SETTINGS: &str = r#"{
        "reading_pane": "bottom",
        "folder_pane_accounts": "stacked",
        "show_message_preview": false,
        "list_density": "compact",
        "collapsed_folders": [{"account": "11111111-2222-3333-4444-555555555555", "path": "Work"}],
        "collapsed_accounts": ["11111111-2222-3333-4444-555555555555"],
        "account_order": ["11111111-2222-3333-4444-555555555555"],
        "folder_pane_width": 300,
        "window_width": 1400,
        "window_height": 950,
        "load_remote_images": true,
        "last_folder": {"kind": "mailbox", "account": "11111111-2222-3333-4444-555555555555", "path": "Sent"},
        "recent_move_folders": [9, 4],
        "column_order": ["unread", "subject", "from", "attachments", "star", "size", "date"],
        "column_visible": ["unread", "subject", "from", "date"],
        "column_widths": ["from:200"],
        "sort_column": "account-chip",
        "sort_order": "ascending",
        "message_list_mode": "conversation",
        "keyboard_shortcut_overrides": ["win.mail-reply\u001f<Control>j"],
        "rail_visible": false,
        "activity_log_limit": 500,
        "activity_log_filter": 3,
        "compose_format": "markdown",
        "compose_format_by_account": ["11111111-2222-3333-4444-555555555555\u001fhtml"],
        "editor_font_size": 18,
        "spell_check_inline": false,
        "spell_check_language": "de_DE",
        "risky_attachment_extensions": ["exe"],
        "risky_attachment_mime_types": ["text/html"],
        "typical_inline_image_extensions": ["png"],
        "send_delay_seconds": 10
    }"#;

    #[test]
    fn an_old_file_loads_unchanged() {
        use alcedo_app::contract::{BodyFormat, SortColumn, SortOrder};
        use alcedo_app::list_density::ListDensity;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, FILE_BEFORE_TYPED_SETTINGS).unwrap();
        let loaded = load(Some(&path), SettingsDto::default());
        let account = AccountId("11111111-2222-3333-4444-555555555555".parse().unwrap());
        let expected = SettingsDto {
            reading_pane: ReadingPane::Bottom,
            folder_pane_accounts: FolderPaneAccounts::Stacked,
            show_message_preview: false,
            list_density: ListDensity::Compact,
            collapsed_folders: vec![alcedo_app::contract::FolderPath {
                account,
                path: "Work".into(),
            }],
            collapsed_accounts: vec![account],
            account_order: vec![account],
            folder_pane_width: 300,
            window_width: 1400,
            window_height: 950,
            load_remote_images: true,
            last_folder: Some(LastFolder::Mailbox {
                account,
                path: "Sent".into(),
            }),
            recent_move_folders: vec![FolderId(9), FolderId(4)],
            column_order: [
                "unread",
                "subject",
                "from",
                "attachments",
                "star",
                "size",
                "date",
            ]
            .map(String::from)
            .to_vec(),
            column_visible: ["unread", "subject", "from", "date"]
                .map(String::from)
                .to_vec(),
            column_widths: vec!["from:200".into()],
            sort_column: SortColumn::AccountChip,
            sort_order: SortOrder::Ascending,
            message_list_mode: MessageListMode::Conversation,
            keyboard_shortcut_overrides: vec!["win.mail-reply\u{1f}<Control>j".into()],
            rail_visible: false,
            activity_log_limit: 500,
            activity_log_filter: 3,
            compose_format: BodyFormat::Markdown,
            compose_format_by_account: vec![format!("{}\u{1f}html", account.0)],
            editor_font_size: 18,
            spell_check_inline: false,
            spell_check_language: "de_DE".into(),
            risky_attachment_extensions: vec!["exe".into()],
            risky_attachment_mime_types: vec!["text/html".into()],
            typical_inline_image_extensions: vec!["png".into()],
            send_delay_seconds: 10,
            ..SettingsDto::default()
        };
        assert_eq!(loaded, expected);
        // Written back, it keeps every value and reads the same again.
        save(&path, &loaded).unwrap();
        assert_eq!(load(Some(&path), SettingsDto::default()), expected);
    }

    #[test]
    fn the_saved_file_is_complete_and_no_temporary_file_is_left() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        save(&path, &mock_defaults()).unwrap();
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(raw["version"], 1);
        assert_eq!(raw["message_list_mode"], "flat");
        assert!(!path.with_extension("json.tmp").exists());
    }

    #[test]
    fn mock_and_real_runs_use_different_files() {
        assert_ne!(settings_path(true), settings_path(false));
    }

    /// "Delete app data" in the Windows uninstaller (`windows/hooks.nsh`)
    /// must name this folder (`%APPDATA%` is the config folder there).
    #[test]
    fn the_uninstaller_removes_this_settings_folder() {
        let hooks = include_str!("../../windows/hooks.nsh");
        let folder = format!("RMDir /r \"$APPDATA\\{CONFIG_FOLDER}\"");
        assert!(hooks.contains(&folder), "no {folder}");
    }
}
