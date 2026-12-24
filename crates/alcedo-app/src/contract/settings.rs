//! Preferences the desktop app keeps in its JSON settings file. How a file is
//! read, key by key, is [`crate::settings_file`]; what a control may change is
//! [`SettingChange`].

use alcedo_core::{
    AccountId, DEFAULT_RISKY_ATTACHMENT_EXTENSIONS, DEFAULT_RISKY_ATTACHMENT_MIME_TYPES,
    DEFAULT_TYPICAL_INLINE_IMAGE_EXTENSIONS, FolderId, tokens_from_strv,
};
use serde::{Deserialize, Serialize};

use super::dto::BodyFormat;
use crate::activity_log::{FILTER_MASK_ALL, LIMIT_DEFAULT, clamp_filter};
use crate::list_density::ListDensity;
use crate::message_list::columns::COLUMNS;
use crate::settings_rules::{
    ACTIVITY_LOG_LIMIT, FOLDER_PANE_WIDTH, FONT_SIZE, MAX_RECENT_MOVE_FOLDERS, SEND_DELAY_SECONDS,
    WINDOW_HEIGHT, WINDOW_POSITION, WINDOW_WIDTH, is_valid_spell_check_language,
    is_valid_tracking_pixel_url, sorted_account_ids,
};

/// The file format's version. A file without one is version 1.
pub const SETTINGS_VERSION: u32 = 1;

/// GNOME's font size default for the application, the reader and the editor.
const DEFAULT_FONT_SIZE: u8 = 14;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(default)]
pub struct SettingsDto {
    /// The format of this file ([`SETTINGS_VERSION`]); kept as read, so a
    /// newer build's file keeps its number.
    pub version: u32,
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
    /// GNOME's `collapsed-personal-folders`: accounts whose "Folders" group
    /// (the folders the user made) is folded.
    #[cfg_attr(feature = "ts", ts(type = "Array<string>"))]
    pub collapsed_personal_folders: Vec<AccountId>,
    /// GNOME's `hidden-accounts`: accounts moved under "Hidden Accounts".
    #[cfg_attr(feature = "ts", ts(type = "Array<string>"))]
    pub hidden_accounts: Vec<AccountId>,
    /// Pixels, 180 to 560.
    pub folder_pane_width: u32,
    pub window_width: u32,
    pub window_height: u32,
    /// The main window was maximised when it last closed. The desktop's own
    /// (GNOME keeps no window state); no control writes it.
    pub window_maximized: bool,
    /// Where the main window last stood, in logical pixels, where the window
    /// system lets an app place its window (not Wayland). The desktop's own.
    pub window_x: Option<i32>,
    pub window_y: Option<i32>,
    pub load_remote_images: bool,
    /// The view to reopen at start.
    pub last_folder: Option<LastFolder>,
    /// GNOME's `last-account`: the account chosen last, which views that span
    /// accounts (Everything) keep. An id no account has is ignored.
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub last_account: Option<AccountId>,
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
    pub sort_column: SortColumn,
    pub sort_order: SortOrder,
    pub message_list_mode: MessageListMode,
    /// GNOME's `keyboard-shortcut-overrides`: `command id`, U+001F, accelerator.
    pub keyboard_shortcut_overrides: Vec<String>,
    /// Whether the app rail beside the folder pane shows.
    pub rail_visible: bool,
    /// GNOME's `folders-docked`: the folder pane stands beside the list.
    /// Off hides it (the desktop has no slide-out).
    pub folders_docked: bool,
    /// GNOME's `activity-log-limit`: the most entries the log keeps (50 to 2000).
    pub activity_log_limit: u16,
    /// GNOME's `activity-log-filter`: the kinds shown, one bit each.
    pub activity_log_filter: i32,
    /// GNOME's `compose-format`: the format a new message starts in.
    pub compose_format: BodyFormat,
    /// GNOME's `compose-format-by-account`: `account id`, U+001F, format.
    pub compose_format_by_account: Vec<String>,
    /// GNOME's `application-font-size`: the interface's text size in pixels
    /// (10 to 24).
    pub application_font_size: u8,
    /// GNOME's `reader-font-size`: the mail body's text size in the reader.
    pub reader_font_size: u8,
    /// GNOME's `editor-font-size`: the body's text size in pixels (10 to 24).
    pub editor_font_size: u8,
    pub color_scheme: ColorScheme,
    pub accent_color: AccentColor,
    /// GNOME's `close-to-tray`: closing the window hides it instead of quitting.
    pub close_to_tray: bool,
    /// GNOME's `show-verification-codes`: a sign-in code in a message shows
    /// in the reader with a copy button.
    pub show_verification_codes: bool,
    /// GNOME's `cleanup-verification-codes`: after the code is copied, the
    /// message goes to Trash. Only while codes are shown.
    pub cleanup_verification_codes: bool,
    /// Mail that goes to Trash, from here or another device, is marked read, so
    /// it does not count as unread.
    pub mark_trash_read: bool,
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
    pub send_delay_seconds: u8,
    /// GNOME's `request-mdn`: outgoing mail asks for a read receipt.
    pub request_mdn: bool,
    /// GNOME's `collect-outgoing-contacts`: addresses written to are kept as
    /// unapproved contacts.
    pub collect_outgoing_contacts: bool,
    /// GNOME's `insert-tracking-pixel`: off unless the user turns it on.
    pub insert_tracking_pixel: bool,
    /// GNOME's `tracking-pixel-url`: used only while the pixel is on and the
    /// address is HTTPS ([`crate::settings_rules::effective_tracking_pixel_url`]).
    pub tracking_pixel_url: String,
}

impl Default for SettingsDto {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            reading_pane: ReadingPane::Right,
            folder_pane_accounts: FolderPaneAccounts::Picker,
            show_message_preview: true,
            list_density: ListDensity::Comfortable,
            collapsed_folders: Vec::new(),
            collapsed_accounts: Vec::new(),
            account_order: Vec::new(),
            collapsed_personal_folders: Vec::new(),
            hidden_accounts: Vec::new(),
            folder_pane_width: 240,
            window_width: 1280,
            window_height: 800,
            window_maximized: false,
            window_x: None,
            window_y: None,
            load_remote_images: false,
            last_folder: None,
            last_account: None,
            recent_move_folders: Vec::new(),
            column_order: default_columns(),
            column_visible: default_columns(),
            column_widths: Vec::new(),
            sort_column: SortColumn::Date,
            sort_order: SortOrder::Descending,
            message_list_mode: MessageListMode::Conversation,
            keyboard_shortcut_overrides: Vec::new(),
            rail_visible: true,
            folders_docked: true,
            activity_log_limit: LIMIT_DEFAULT as u16,
            activity_log_filter: FILTER_MASK_ALL,
            compose_format: BodyFormat::Plain,
            compose_format_by_account: Vec::new(),
            application_font_size: DEFAULT_FONT_SIZE,
            reader_font_size: DEFAULT_FONT_SIZE,
            editor_font_size: DEFAULT_FONT_SIZE,
            color_scheme: ColorScheme::System,
            accent_color: AccentColor::Default,
            close_to_tray: false,
            show_verification_codes: true,
            cleanup_verification_codes: false,
            mark_trash_read: true,
            spell_check_inline: true,
            spell_check_language: String::new(),
            risky_attachment_extensions: owned(DEFAULT_RISKY_ATTACHMENT_EXTENSIONS),
            risky_attachment_mime_types: owned(DEFAULT_RISKY_ATTACHMENT_MIME_TYPES),
            typical_inline_image_extensions: owned(DEFAULT_TYPICAL_INLINE_IMAGE_EXTENSIONS),
            send_delay_seconds: 0,
            request_mdn: false,
            collect_outgoing_contacts: true,
            insert_tracking_pixel: false,
            tracking_pixel_url: String::new(),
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
    /// Bring values from a hand-edited or damaged file, or from an action,
    /// into what GNOME would read: sizes in range, lists tidied, values no
    /// control can set replaced by their default.
    pub fn normalize(&mut self) {
        self.window_width = clamp(self.window_width, &WINDOW_WIDTH);
        self.window_height = clamp(self.window_height, &WINDOW_HEIGHT);
        for position in [&mut self.window_x, &mut self.window_y] {
            *position = position.map(|value| clamp(value, &WINDOW_POSITION));
        }
        self.folder_pane_width = clamp(self.folder_pane_width, &FOLDER_PANE_WIDTH);
        self.activity_log_limit = clamp(self.activity_log_limit, &ACTIVITY_LOG_LIMIT);
        self.activity_log_filter = clamp_filter(self.activity_log_filter);
        for size in [
            &mut self.application_font_size,
            &mut self.reader_font_size,
            &mut self.editor_font_size,
        ] {
            *size = clamp(*size, &FONT_SIZE);
        }
        self.send_delay_seconds = clamp(self.send_delay_seconds, &SEND_DELAY_SECONDS);
        // As GNOME reads them: lower case, no dots or quotes, no repeats.
        self.risky_attachment_extensions = tokens_from_strv(&self.risky_attachment_extensions);
        self.risky_attachment_mime_types = tokens_from_strv(&self.risky_attachment_mime_types);
        self.typical_inline_image_extensions =
            tokens_from_strv(&self.typical_inline_image_extensions);
        // Sets of accounts are kept sorted, each once (GNOME's writers); the
        // order list keeps its order.
        self.collapsed_accounts = sorted_account_ids(&self.collapsed_accounts);
        self.collapsed_personal_folders = sorted_account_ids(&self.collapsed_personal_folders);
        self.hidden_accounts = sorted_account_ids(&self.hidden_accounts);
        dedup_in_order(&mut self.account_order);
        dedup_in_order(&mut self.recent_move_folders);
        self.recent_move_folders.truncate(MAX_RECENT_MOVE_FOLDERS);
        // Trash's Deleted sort is never kept (GNOME).
        self.sort_column = self.sort_column.saved();
        if !is_valid_spell_check_language(&self.spell_check_language) {
            self.spell_check_language.clear();
        }
        if !is_valid_tracking_pixel_url(&self.tracking_pixel_url) {
            self.tracking_pixel_url.clear();
        }
    }

    /// [`Self::normalize`], by value.
    pub fn normalized(mut self) -> Self {
        self.normalize();
        self
    }
}

fn clamp<T: Ord + Copy>(value: T, range: &std::ops::RangeInclusive<T>) -> T {
    value.clamp(*range.start(), *range.end())
}

fn dedup_in_order<T: Eq + std::hash::Hash + Copy>(items: &mut Vec<T>) {
    let mut seen = std::collections::HashSet::new();
    items.retain(|item| seen.insert(*item));
}

/// One setting a control (a Preferences row, a menu item) changes, with its
/// new value. Rust checks the value ([`crate::settings_rules`]) and refuses
/// one out of range: no control can send it. Settings an action writes on
/// the way (the sort, the columns, the last folder) have their own intents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "key", content = "value", rename_all = "snake_case")]
pub enum SettingChange {
    LoadRemoteImages(bool),
    ShowVerificationCodes(bool),
    CleanupVerificationCodes(bool),
    ShowMessagePreview(bool),
    MarkTrashRead(bool),
    ListDensity(ListDensity),
    /// Regroups the list, as the View menu's "Group by Conversation" does.
    MessageListMode(MessageListMode),
    ColorScheme(ColorScheme),
    AccentColor(AccentColor),
    /// Pixels, 10 to 24.
    ApplicationFontSize(u8),
    /// Pixels, 10 to 24.
    ReaderFontSize(u8),
    /// Pixels, 10 to 24.
    EditorFontSize(u8),
    CloseToTray(bool),
    ReadingPane(ReadingPane),
    /// Also forgets each account's own format that is now the same.
    ComposeFormat(BodyFormat),
    /// Seconds, 0 to 60.
    SendDelaySeconds(u8),
    RequestMdn(bool),
    CollectOutgoingContacts(bool),
    InsertTrackingPixel(bool),
    TrackingPixelUrl(String),
    FolderPaneAccounts(FolderPaneAccounts),
    RailVisible(bool),
    FoldersDocked(bool),
    /// Entries, 50 to 2000; a lower limit drops the oldest at once.
    ActivityLogLimit(u16),
    /// The text as typed ("exe, .bat cmd"); Rust splits it as GNOME does.
    RiskyAttachmentExtensions(String),
    RiskyAttachmentMimeTypes(String),
    TypicalInlineImageExtensions(String),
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

/// Replies grouped into conversations, or one row per message. The engine's
/// own type is [`alcedo_core::MessageListMode`]; this one is the file's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum MessageListMode {
    Conversation,
    Flat,
}

impl From<MessageListMode> for alcedo_core::MessageListMode {
    fn from(mode: MessageListMode) -> Self {
        match mode {
            MessageListMode::Conversation => Self::Conversation,
            MessageListMode::Flat => Self::Flat,
        }
    }
}

impl From<alcedo_core::MessageListMode> for MessageListMode {
    fn from(mode: alcedo_core::MessageListMode) -> Self {
        match mode {
            alcedo_core::MessageListMode::Conversation => Self::Conversation,
            alcedo_core::MessageListMode::Flat => Self::Flat,
        }
    }
}

/// GNOME's `color-scheme`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum ColorScheme {
    System,
    Light,
    Dark,
}

/// GNOME's `accent-color`: `default` and nine named colours, in the order
/// the Appearance tab shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum AccentColor {
    Default,
    Blue,
    Teal,
    Green,
    Yellow,
    Orange,
    Red,
    Pink,
    Purple,
    Slate,
}

/// A column the list sorts by. `deleted` sorts Trash and is never kept: a
/// saved one reads as `date`, as in GNOME.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum SortColumn {
    From,
    Folder,
    Account,
    AccountChip,
    Subject,
    Size,
    Date,
    Deleted,
}

impl SortColumn {
    pub const ALL: [Self; 8] = [
        Self::From,
        Self::Folder,
        Self::Account,
        Self::AccountChip,
        Self::Subject,
        Self::Size,
        Self::Date,
        Self::Deleted,
    ];

    /// The id of its column in the column table.
    pub fn id(self) -> &'static str {
        match self {
            Self::From => "from",
            Self::Folder => "folder",
            Self::Account => "account",
            Self::AccountChip => "account-chip",
            Self::Subject => "subject",
            Self::Size => "size",
            Self::Date => "date",
            Self::Deleted => "deleted",
        }
    }

    /// The sort column of the column with id `id`, if it sorts.
    pub fn of_column(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|column| column.id() == id)
    }

    /// What is saved for this sort: Deleted is Trash's own and not kept.
    pub fn saved(self) -> Self {
        match self {
            Self::Deleted => Self::Date,
            other => other,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum SortOrder {
    Ascending,
    Descending,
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
    use uuid::Uuid;

    #[test]
    fn a_new_install_sends_and_loads_nothing_unasked() {
        let settings = SettingsDto::default();
        assert!(!settings.load_remote_images);
        assert!(!settings.insert_tracking_pixel);
        assert!(!settings.request_mdn);
        assert_eq!(settings.send_delay_seconds, 0);
    }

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
        let settings = settings.normalized();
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
        assert_eq!(settings.sort_column, SortColumn::Date);
        assert_eq!(settings.sort_order, SortOrder::Descending);
        assert_eq!(settings.compose_format, BodyFormat::Plain);
        assert!(settings.compose_format_by_account.is_empty());
        assert_eq!(settings.editor_font_size, 14);
        assert!(settings.spell_check_inline);
        assert!(settings.mark_trash_read);
        assert!(settings.spell_check_language.is_empty());
        assert_eq!(settings.version, SETTINGS_VERSION);
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let settings: SettingsDto =
            serde_json::from_str(r#"{"reading_pane": "bottom", "from_a_newer_version": 1}"#)
                .expect("newer settings parse");
        assert_eq!(settings.reading_pane, ReadingPane::Bottom);
    }

    #[test]
    fn normalize_keeps_sizes_in_range() {
        let settings = SettingsDto {
            window_width: 10,
            window_height: 1_000_000,
            folder_pane_width: 5_000,
            editor_font_size: 90,
            reader_font_size: 3,
            send_delay_seconds: 200,
            activity_log_limit: 9,
            ..SettingsDto::default()
        }
        .normalized();
        assert_eq!(settings.window_width, *WINDOW_WIDTH.start());
        assert_eq!(settings.window_height, *WINDOW_HEIGHT.end());
        assert_eq!(settings.folder_pane_width, *FOLDER_PANE_WIDTH.end());
        assert_eq!(settings.editor_font_size, *FONT_SIZE.end());
        assert_eq!(settings.reader_font_size, *FONT_SIZE.start());
        assert_eq!(settings.send_delay_seconds, *SEND_DELAY_SECONDS.end());
        assert_eq!(settings.activity_log_limit, *ACTIVITY_LOG_LIMIT.start());
    }

    #[test]
    fn normalize_keeps_the_window_position_on_any_screen_row_and_none_as_none() {
        let settings = SettingsDto {
            window_x: Some(-5_000_000),
            window_y: Some(240),
            ..SettingsDto::default()
        }
        .normalized();
        assert_eq!(settings.window_x, Some(*WINDOW_POSITION.start()));
        assert_eq!(settings.window_y, Some(240));
        let unplaced = SettingsDto::default().normalized();
        assert_eq!((unplaced.window_x, unplaced.window_y), (None, None));
        assert!(!unplaced.window_maximized);
    }

    /// The JSON string a value serialises to.
    fn wire(value: impl Serialize) -> String {
        serde_json::to_value(value)
            .unwrap()
            .as_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn the_wire_strings_are_those_files_already_hold() {
        assert_eq!(wire(SortColumn::Date), "date");
        assert_eq!(wire(SortColumn::AccountChip), "account-chip");
        assert_eq!(wire(SortOrder::Descending), "descending");
        assert_eq!(wire(MessageListMode::Conversation), "conversation");
        assert_eq!(wire(BodyFormat::Plain), "plain");
        assert_eq!(wire(FolderPaneAccounts::Picker), "picker");
        assert_eq!(wire(ColorScheme::System), "system");
        assert_eq!(wire(AccentColor::Default), "default");
    }

    #[test]
    fn every_sortable_column_has_its_sort_column() {
        for column in COLUMNS.iter().filter(|column| column.sort_key.is_some()) {
            let sort = SortColumn::of_column(column.id).expect(column.id);
            assert_eq!(sort.id(), column.id);
            assert_eq!(serde_json::to_value(sort).unwrap(), column.id);
        }
        assert_eq!(SortColumn::of_column("star"), None);
    }

    #[test]
    fn a_kept_deleted_sort_reads_as_date() {
        let settings = SettingsDto {
            sort_column: SortColumn::Deleted,
            ..SettingsDto::default()
        }
        .normalized();
        assert_eq!(settings.sort_column, SortColumn::Date);
    }

    #[test]
    fn account_sets_are_sorted_and_the_order_keeps_its_order() {
        let (a, b) = (AccountId(Uuid::from_u128(1)), AccountId(Uuid::from_u128(2)));
        let settings = SettingsDto {
            hidden_accounts: vec![b, a, b],
            collapsed_accounts: vec![b, a],
            collapsed_personal_folders: vec![a, a],
            account_order: vec![b, a, b],
            ..SettingsDto::default()
        }
        .normalized();
        assert_eq!(settings.hidden_accounts, [a, b]);
        assert_eq!(settings.collapsed_accounts, [a, b]);
        assert_eq!(settings.collapsed_personal_folders, [a]);
        assert_eq!(settings.account_order, [b, a]);
    }

    #[test]
    fn at_most_five_recent_folders_are_kept_each_once() {
        let settings = SettingsDto {
            recent_move_folders: [1, 2, 1, 3, 4, 5, 6].map(FolderId).to_vec(),
            ..SettingsDto::default()
        }
        .normalized();
        assert_eq!(settings.recent_move_folders, [1, 2, 3, 4, 5].map(FolderId));
    }

    #[test]
    fn a_bad_spell_check_language_or_pixel_url_is_dropped() {
        let settings = SettingsDto {
            spell_check_language: "../dict".into(),
            tracking_pixel_url: "https://a.example/\n".into(),
            ..SettingsDto::default()
        }
        .normalized();
        assert!(settings.spell_check_language.is_empty());
        assert!(settings.tracking_pixel_url.is_empty());
    }

    #[test]
    fn a_setting_change_is_its_key_and_value() {
        let change = SettingChange::ApplicationFontSize(16);
        let json = serde_json::to_value(&change).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"key": "application_font_size", "value": 16})
        );
        let back: SettingChange =
            serde_json::from_value(serde_json::json!({"key": "color_scheme", "value": "dark"}))
                .unwrap();
        assert_eq!(back, SettingChange::ColorScheme(ColorScheme::Dark));
    }

    #[test]
    fn a_setting_change_with_a_free_key_is_refused() {
        let refused = serde_json::from_value::<SettingChange>(
            serde_json::json!({"key": "window_width", "value": 10}),
        );
        assert!(refused.is_err());
    }
}
