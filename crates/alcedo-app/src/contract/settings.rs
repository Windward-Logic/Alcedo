//! Preferences the desktop app keeps in its JSON settings file. Field defaults
//! match the GNOME app's GSettings schema (`data/dev.alcedo.Mail.gschema.xml`).
//! Unknown keys are ignored and missing keys take their default, so older and
//! newer files both load.

use alcedo_core::{
    AccountId, DEFAULT_RISKY_ATTACHMENT_EXTENSIONS, DEFAULT_RISKY_ATTACHMENT_MIME_TYPES,
    DEFAULT_TYPICAL_INLINE_IMAGE_EXTENSIONS, FolderId, MessageListMode, tokens_from_strv,
};
use serde::{Deserialize, Serialize};

use crate::activity_log::{FILTER_MASK_ALL, LIMIT_DEFAULT, clamp_filter, clamp_limit};
use crate::list_density::ListDensity;
use crate::message_list::columns::COLUMNS;

/// Smallest and largest window and pane sizes a settings file may set; values
/// outside are clamped on load.
const MIN_WINDOW_WIDTH: u32 = 640;
const MIN_WINDOW_HEIGHT: u32 = 480;
const MAX_WINDOW_SIDE: u32 = 16_384;
const MIN_FOLDER_PANE_WIDTH: u32 = 160;
const MAX_FOLDER_PANE_WIDTH: u32 = 600;
/// GNOME's `editor-font-size` range.
const MIN_EDITOR_FONT_PX: i32 = 10;
const MAX_EDITOR_FONT_PX: i32 = 24;
/// GNOME's `send-delay-seconds` range is 0 to 60.
const MAX_SEND_DELAY_SECONDS: u32 = 60;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(default)]
pub struct SettingsDto {
    pub reading_pane: ReadingPane,
    /// Only `stacked` is drawn so far; `picker` falls back to it.
    pub folder_pane_accounts: FolderPaneAccounts,
    pub show_message_preview: bool,
    pub list_density: ListDensity,
    pub collapsed_folders: Vec<FolderPath>,
    #[cfg_attr(feature = "ts", ts(type = "Array<string>"))]
    pub collapsed_accounts: Vec<AccountId>,
    /// Accounts in the user's order; accounts not listed follow in engine order.
    #[cfg_attr(feature = "ts", ts(type = "Array<string>"))]
    pub account_order: Vec<AccountId>,
    pub folder_pane_width: u32,
    pub window_width: u32,
    pub window_height: u32,
    pub load_remote_images: bool,
    /// The view to reopen at start.
    pub last_folder: Option<LastFolder>,
    /// Folders mail was last moved or copied to, newest first.
    #[cfg_attr(feature = "ts", ts(type = "Array<number>"))]
    pub recent_move_folders: Vec<FolderId>,
    /// The list's columns left to right, shown and sized: shared entries, then
    /// one row per view with its own layout. The format is that of GNOME's
    /// `message-list-column-*` keys (see `message_list::columns`).
    pub column_order: Vec<String>,
    pub column_visible: Vec<String>,
    /// `column-id:pixels` entries.
    pub column_widths: Vec<String>,
    /// `from`, `subject`, `size` or `date`.
    pub sort_column: String,
    /// `ascending` or `descending`.
    pub sort_order: String,
    /// `conversation` or `flat`.
    pub message_list_mode: String,
    /// GNOME's `keyboard-shortcut-overrides`: `command id`, U+001F, accelerator.
    pub keyboard_shortcut_overrides: Vec<String>,
    /// Whether the app rail beside the folder pane shows.
    pub rail_visible: bool,
    /// GNOME's `activity-log-limit`: the most entries the log keeps (50 to 2000).
    pub activity_log_limit: i32,
    /// GNOME's `activity-log-filter`: the kinds shown, one bit each.
    pub activity_log_filter: i32,
    /// GNOME's `compose-format`: `plain`, `html` or `markdown`, the format a
    /// new message starts in.
    pub compose_format: String,
    /// GNOME's `compose-format-by-account`: `account id`, U+001F, format.
    pub compose_format_by_account: Vec<String>,
    /// GNOME's `editor-font-size`: the body's text size in pixels (10 to 24).
    pub editor_font_size: i32,
    /// GNOME's `spell-check-inline`: underline misspelled words in the body.
    pub spell_check_inline: bool,
    /// GNOME's `spell-check-language`: a dictionary name such as `en_US`;
    /// empty follows the system language. Only WebKitGTK can be told one.
    pub spell_check_language: String,
    /// GNOME's `risky-attachment-extensions`: files of these types get a
    /// warning when they are attached.
    pub risky_attachment_extensions: Vec<String>,
    /// GNOME's `risky-attachment-mime-types`: the same, by what a file is.
    pub risky_attachment_mime_types: Vec<String>,
    /// GNOME's `typical-inline-image-extensions`: the picture types most mail
    /// programs show inline. Others can still be inserted, with a warning.
    pub typical_inline_image_extensions: Vec<String>,
    /// GNOME's `send-delay-seconds`: how long a sent message is held, with
    /// Undo, before it goes (0 to 60; 0 sends at once).
    pub send_delay_seconds: u32,
}

impl Default for SettingsDto {
    fn default() -> Self {
        Self {
            reading_pane: ReadingPane::Right,
            folder_pane_accounts: FolderPaneAccounts::Picker,
            show_message_preview: true,
            list_density: ListDensity::Comfortable,
            collapsed_folders: Vec::new(),
            collapsed_accounts: Vec::new(),
            account_order: Vec::new(),
            folder_pane_width: 240,
            window_width: 1280,
            window_height: 800,
            load_remote_images: false,
            last_folder: None,
            recent_move_folders: Vec::new(),
            column_order: default_columns(),
            column_visible: default_columns(),
            column_widths: Vec::new(),
            sort_column: "date".into(),
            sort_order: "descending".into(),
            message_list_mode: "conversation".into(),
            keyboard_shortcut_overrides: Vec::new(),
            rail_visible: true,
            activity_log_limit: LIMIT_DEFAULT,
            activity_log_filter: FILTER_MASK_ALL,
            compose_format: "plain".into(),
            compose_format_by_account: Vec::new(),
            editor_font_size: 14,
            spell_check_inline: true,
            spell_check_language: String::new(),
            risky_attachment_extensions: owned(DEFAULT_RISKY_ATTACHMENT_EXTENSIONS),
            risky_attachment_mime_types: owned(DEFAULT_RISKY_ATTACHMENT_MIME_TYPES),
            typical_inline_image_extensions: owned(DEFAULT_TYPICAL_INLINE_IMAGE_EXTENSIONS),
            send_delay_seconds: 0,
        }
    }
}

fn owned(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_string()).collect()
}

fn default_columns() -> Vec<String> {
    COLUMNS
        .iter()
        .filter(|column| column.is_shown_by_default)
        .map(|column| column.id.to_string())
        .collect()
}

/// The list mode for someone who has never chosen one, as GNOME decides it
/// once (`ensure_message_list_mode_default`): people who already have
/// accounts keep the flat list they know; a new user starts grouped.
pub fn first_run_list_mode(has_accounts: bool) -> MessageListMode {
    if has_accounts {
        MessageListMode::Flat
    } else {
        MessageListMode::Conversation
    }
}

impl SettingsDto {
    /// Bring sizes from a hand-edited or damaged file into a usable range.
    pub fn clamped(mut self) -> Self {
        self.window_width = self.window_width.clamp(MIN_WINDOW_WIDTH, MAX_WINDOW_SIDE);
        self.window_height = self.window_height.clamp(MIN_WINDOW_HEIGHT, MAX_WINDOW_SIDE);
        self.folder_pane_width = self
            .folder_pane_width
            .clamp(MIN_FOLDER_PANE_WIDTH, MAX_FOLDER_PANE_WIDTH);
        self.activity_log_limit = clamp_limit(self.activity_log_limit);
        self.activity_log_filter = clamp_filter(self.activity_log_filter);
        self.editor_font_size = self
            .editor_font_size
            .clamp(MIN_EDITOR_FONT_PX, MAX_EDITOR_FONT_PX);
        // As GNOME reads them: lower case, no dots or quotes, no repeats.
        self.risky_attachment_extensions = tokens_from_strv(&self.risky_attachment_extensions);
        self.risky_attachment_mime_types = tokens_from_strv(&self.risky_attachment_mime_types);
        self.typical_inline_image_extensions =
            tokens_from_strv(&self.typical_inline_image_extensions);
        self.send_delay_seconds = self.send_delay_seconds.min(MAX_SEND_DELAY_SECONDS);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum ReadingPane {
    Bottom,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum FolderPaneAccounts {
    Stacked,
    Picker,
}

/// The mail collection to reopen at start. A folder is kept as account and
/// server path, which stay the same when the account is added again; the id
/// form is what earlier versions saved and is still read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LastFolder {
    Everything,
    Folder {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        id: FolderId,
    },
    Mailbox {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        account: AccountId,
        path: String,
    },
}

/// A folder by account and server path (folder ids can change when an
/// account is re-added; paths do not).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FolderPath {
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub account: AccountId,
    pub path: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_run_with_accounts_lists_flat_and_without_groups() {
        assert_eq!(first_run_list_mode(true), MessageListMode::Flat);
        assert_eq!(first_run_list_mode(false), MessageListMode::Conversation);
    }

    #[test]
    fn the_attachment_lists_start_as_gnomes_defaults() {
        let settings = SettingsDto::default();
        assert!(
            settings
                .risky_attachment_extensions
                .contains(&"exe".to_string())
        );
        assert!(
            settings
                .risky_attachment_mime_types
                .contains(&"text/html".to_string())
        );
        assert_eq!(
            settings.typical_inline_image_extensions,
            ["jpg", "jpeg", "png", "gif", "webp"]
        );
    }

    #[test]
    fn a_hand_edited_attachment_list_is_tidied_as_gnome_reads_it() {
        let settings: SettingsDto = serde_json::from_str(
            r#"{"typical_inline_image_extensions": [".PNG", " jpg ", "png", "", "\"gif\""],
                "risky_attachment_extensions": []}"#,
        )
        .unwrap();
        let settings = settings.clamped();
        assert_eq!(
            settings.typical_inline_image_extensions,
            ["png", "jpg", "gif"]
        );
        // Emptied on purpose: nothing warns.
        assert!(settings.risky_attachment_extensions.is_empty());
    }

    #[test]
    fn missing_keys_take_gsettings_defaults() {
        let settings: SettingsDto = serde_json::from_str(r#"{"show_message_preview": false}"#)
            .expect("partial settings parse");
        assert!(!settings.show_message_preview);
        assert_eq!(settings.reading_pane, ReadingPane::Right);
        assert_eq!(settings.folder_pane_width, 240);
        assert!(!settings.load_remote_images);
        assert_eq!(
            settings.column_visible,
            [
                "unread",
                "from",
                "subject",
                "attachments",
                "star",
                "size",
                "date"
            ]
        );
        assert_eq!(settings.column_order, settings.column_visible);
        assert!(settings.column_widths.is_empty());
        assert_eq!(settings.sort_column, "date");
        assert_eq!(settings.sort_order, "descending");
        assert_eq!(settings.compose_format, "plain");
        assert!(settings.compose_format_by_account.is_empty());
        assert_eq!(settings.editor_font_size, 14);
        assert!(settings.spell_check_inline);
        assert!(settings.spell_check_language.is_empty());
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let settings: SettingsDto =
            serde_json::from_str(r#"{"reading_pane": "bottom", "from_a_newer_version": 1}"#)
                .expect("newer settings parse");
        assert_eq!(settings.reading_pane, ReadingPane::Bottom);
    }

    #[test]
    fn clamped_keeps_sizes_in_range() {
        let settings = SettingsDto {
            window_width: 10,
            window_height: 1_000_000,
            folder_pane_width: 5_000,
            editor_font_size: 90,
            send_delay_seconds: 3_600,
            ..SettingsDto::default()
        }
        .clamped();
        assert_eq!(settings.window_width, MIN_WINDOW_WIDTH);
        assert_eq!(settings.window_height, MAX_WINDOW_SIDE);
        assert_eq!(settings.folder_pane_width, MAX_FOLDER_PANE_WIDTH);
        assert_eq!(settings.editor_font_size, MAX_EDITOR_FONT_PX);
        assert_eq!(settings.send_delay_seconds, MAX_SEND_DELAY_SECONDS);
    }
}
