//! The rows of the Preferences tabs other than Accounts (and Keyboard,
//! task 5.7): the former GNOME app's groups
//! and rows, with the values the settings hold
//! now. Pure: the words, which row is enabled, the Undo send choice shown for
//! a value the row does not offer, the stored lists as one line of text.
//!
//! [`row`] is the one place a row's words and value come from; [`groups`]
//! lists them per tab, so the Preferences search (5.7) finds the same titles
//! the tabs show.

use alcedo_core::format_type_list;
use alcedo_i18n::tr;

use crate::accent_colors::{ACCENT_COLORS, accent_hex};
use crate::contract::{
    AccentColor, BodyFormat, ChoiceOptionDto, ColorScheme, FolderPaneAccounts, HelpTopic,
    MessageListMode, PreferencesGroupDto, PreferencesRowDto, PreferencesRowId, PreferencesTab,
    RowControlDto, SettingChange, SettingsDto, SwatchDto,
};
use crate::list_density::ListDensity;
use crate::settings_rules::{
    ACTIVITY_LOG_LIMIT, FONT_SIZE, SEND_DELAY_CHOICES, send_delay_index, send_delay_label,
};

use PreferencesRowId as Row;

/// The tabs whose rows are listed here, in GNOME's page order.
pub const TABS_WITH_ROWS: [PreferencesTab; 5] = [
    PreferencesTab::General,
    PreferencesTab::Appearance,
    PreferencesTab::Composing,
    PreferencesTab::Privacy,
    PreferencesTab::Contacts,
];

/// The groups of `tab`, top to bottom. Accounts and Keyboard have none here.
#[expect(clippy::too_many_lines)]
pub fn groups(tab: PreferencesTab, settings: &SettingsDto) -> Vec<PreferencesGroupDto> {
    let group = |title: String, help: Option<HelpTopic>, rows: &[Row]| PreferencesGroupDto {
        title,
        description: None,
        help,
        rows: rows.iter().map(|&id| row(id, settings)).collect(),
    };
    match tab {
        PreferencesTab::General => vec![
            group(
                tr!("Desktop"),
                Some(HelpTopic::Notifications),
                &[Row::CloseToTray],
            ),
            group(
                tr!("Message list"),
                Some(HelpTopic::Reading),
                &[
                    Row::MessageListMode,
                    Row::ShowMessagePreview,
                    Row::ListDensity,
                    Row::MarkTrashRead,
                ],
            ),
            group(tr!("Folder pane"), None, &[Row::FolderPaneAccounts]),
            group(
                tr!("Verification codes"),
                None,
                &[Row::ShowVerificationCodes, Row::CleanupVerificationCodes],
            ),
            group(
                tr!("Automation"),
                Some(HelpTopic::Rules),
                &[Row::MessageRules],
            ),
            PreferencesGroupDto {
                description: Some(tr!(
                    "Keeps a session history of sends, sync, and other actions. Open it from Idle on the status bar."
                )),
                ..group(tr!("Activity log"), None, &[Row::ActivityLogLimit])
            },
        ],
        PreferencesTab::Appearance => vec![
            group(
                tr!("Theme"),
                Some(HelpTopic::Appearance),
                &[Row::ColorScheme],
            ),
            PreferencesGroupDto {
                description: Some(tr!(
                    "Applies to buttons, links, and highlights throughout Alcedo."
                )),
                ..group(tr!("Accent color"), None, &[Row::AccentColor])
            },
            group(
                tr!("Font size"),
                None,
                &[
                    Row::ApplicationFontSize,
                    Row::ReaderFontSize,
                    Row::EditorFontSize,
                ],
            ),
        ],
        PreferencesTab::Composing => vec![group(
            tr!("Messages"),
            Some(HelpTopic::Compose),
            &[Row::ComposeFormat, Row::SendDelay, Row::TypicalInlineImages],
        )],
        PreferencesTab::Privacy => vec![
            group(
                tr!("Incoming mail"),
                Some(HelpTopic::Privacy),
                &[Row::LoadRemoteImages],
            ),
            PreferencesGroupDto {
                description: Some(tr!(
                    "Risky types stay stored, but opening or saving them asks for confirmation. Edit the lists to match what you want flagged."
                )),
                ..group(
                    tr!("Attachments"),
                    None,
                    &[Row::RiskyExtensions, Row::RiskyMimeTypes],
                )
            },
            group(
                tr!("Outgoing mail"),
                None,
                &[Row::RequestMdn, Row::OpenTracking],
            ),
        ],
        PreferencesTab::Contacts => vec![group(
            tr!("Address book"),
            Some(HelpTopic::Contacts),
            &[Row::OpenContacts, Row::CollectOutgoingContacts],
        )],
        PreferencesTab::Accounts | PreferencesTab::Keyboard => Vec::new(),
    }
}

/// The tab a row is on.
pub fn tab_of(id: Row) -> PreferencesTab {
    match id {
        Row::CloseToTray
        | Row::MessageListMode
        | Row::ShowMessagePreview
        | Row::ListDensity
        | Row::MarkTrashRead
        | Row::FolderPaneAccounts
        | Row::ShowVerificationCodes
        | Row::CleanupVerificationCodes
        | Row::MessageRules
        | Row::ActivityLogLimit => PreferencesTab::General,
        Row::ColorScheme
        | Row::AccentColor
        | Row::ApplicationFontSize
        | Row::ReaderFontSize
        | Row::EditorFontSize => PreferencesTab::Appearance,
        Row::ComposeFormat | Row::SendDelay | Row::TypicalInlineImages => PreferencesTab::Composing,
        Row::LoadRemoteImages
        | Row::RiskyExtensions
        | Row::RiskyMimeTypes
        | Row::RequestMdn
        | Row::OpenTracking
        | Row::InsertTrackingPixel
        | Row::TrackingPixelUrl => PreferencesTab::Privacy,
        Row::OpenContacts | Row::CollectOutgoingContacts => PreferencesTab::Contacts,
    }
}

/// The row whose control makes `change`, if a Preferences row does (the
/// reading pane and the rail are View menu settings).
pub fn row_of(change: &SettingChange) -> Option<Row> {
    use SettingChange as Change;
    Some(match change {
        Change::LoadRemoteImages(_) => Row::LoadRemoteImages,
        Change::ShowVerificationCodes(_) => Row::ShowVerificationCodes,
        Change::CleanupVerificationCodes(_) => Row::CleanupVerificationCodes,
        Change::ShowMessagePreview(_) => Row::ShowMessagePreview,
        Change::ListDensity(_) => Row::ListDensity,
        Change::MarkTrashRead(_) => Row::MarkTrashRead,
        Change::MessageListMode(_) => Row::MessageListMode,
        Change::ColorScheme(_) => Row::ColorScheme,
        Change::AccentColor(_) => Row::AccentColor,
        Change::ApplicationFontSize(_) => Row::ApplicationFontSize,
        Change::ReaderFontSize(_) => Row::ReaderFontSize,
        Change::EditorFontSize(_) => Row::EditorFontSize,
        Change::CloseToTray(_) => Row::CloseToTray,
        Change::ComposeFormat(_) => Row::ComposeFormat,
        Change::SendDelaySeconds(_) => Row::SendDelay,
        Change::RequestMdn(_) => Row::RequestMdn,
        Change::CollectOutgoingContacts(_) => Row::CollectOutgoingContacts,
        Change::InsertTrackingPixel(_) => Row::InsertTrackingPixel,
        Change::TrackingPixelUrl(_) => Row::TrackingPixelUrl,
        Change::FolderPaneAccounts(_) => Row::FolderPaneAccounts,
        Change::ActivityLogLimit(_) => Row::ActivityLogLimit,
        Change::RiskyAttachmentExtensions(_) => Row::RiskyExtensions,
        Change::RiskyAttachmentMimeTypes(_) => Row::RiskyMimeTypes,
        Change::TypicalInlineImageExtensions(_) => Row::TypicalInlineImages,
        Change::ReadingPane(_) | Change::RailVisible(_) | Change::FoldersDocked(_) => {
            return None;
        }
    })
}

/// Whether `id` is one of GNOME's comma-separated lists, which say
/// "{setting} saved" when a change was kept.
pub fn is_type_list(id: Row) -> bool {
    matches!(
        id,
        Row::TypicalInlineImages | Row::RiskyExtensions | Row::RiskyMimeTypes
    )
}

/// One row with what `settings` holds now.
#[expect(clippy::too_many_lines)]
pub fn row(id: Row, settings: &SettingsDto) -> PreferencesRowDto {
    let entry =
        |title: String, subtitle: Option<String>, control: RowControlDto| PreferencesRowDto {
            id,
            title,
            subtitle,
            tooltip: None,
            enabled: true,
            control,
        };
    let switch = |title: String, subtitle: String, on: bool| {
        entry(title, Some(subtitle), RowControlDto::Switch { on })
    };
    let font = |title: String, subtitle: String, value: u8| {
        entry(
            title,
            Some(subtitle),
            number(value.into(), &widen(&FONT_SIZE), 1),
        )
    };
    let list = |title: String, tooltip: String, items: &[String]| PreferencesRowDto {
        tooltip: Some(tooltip),
        ..entry(
            title,
            None,
            RowControlDto::Text {
                text: format_type_list(items),
            },
        )
    };
    match id {
        Row::CloseToTray => switch(
            tr!("Close to tray"),
            tr!("Window hides in the notification area instead of quitting"),
            settings.close_to_tray,
        ),
        Row::MessageListMode => entry(
            tr!("Grouping"),
            Some(tr!(
                "Group replies into conversations, or show one row per message"
            )),
            choice(
                settings.message_list_mode,
                [
                    (MessageListMode::Conversation, tr!("Conversations")),
                    (MessageListMode::Flat, tr!("One message per row")),
                ],
                SettingChange::MessageListMode,
            ),
        ),
        Row::ShowMessagePreview => switch(
            tr!("Show message previews"),
            tr!("A line of the message body under each subject"),
            settings.show_message_preview,
        ),
        Row::ListDensity => entry(
            tr!("List density"),
            Some(tr!("Spacing in the message list and reading pane")),
            choice(
                settings.list_density,
                [
                    (ListDensity::Compact, tr!("Compact")),
                    (ListDensity::Comfortable, tr!("Comfortable")),
                    (ListDensity::Relaxed, tr!("Relaxed")),
                ],
                SettingChange::ListDensity,
            ),
        ),
        Row::MarkTrashRead => switch(
            tr!("Mark deleted mail as read"),
            tr!("Mail that goes to Trash no longer counts as unread"),
            settings.mark_trash_read,
        ),
        Row::FolderPaneAccounts => entry(
            tr!("Accounts"),
            Some(tr!(
                "Show one account at a time, or every account with its folders"
            )),
            choice(
                settings.folder_pane_accounts,
                [
                    (FolderPaneAccounts::Picker, tr!("Account picker")),
                    (FolderPaneAccounts::Stacked, tr!("All accounts stacked")),
                ],
                SettingChange::FolderPaneAccounts,
            ),
        ),
        Row::ShowVerificationCodes => switch(
            tr!("Show verification codes"),
            tr!("When a message includes a sign-in code, show it in the reader so you can copy it"),
            settings.show_verification_codes,
        ),
        Row::CleanupVerificationCodes => PreferencesRowDto {
            enabled: settings.show_verification_codes,
            ..switch(
                tr!("Clean up after copy"),
                tr!("Move that message to Trash after you copy the code. Undo from the toast."),
                settings.cleanup_verification_codes,
            )
        },
        Row::MessageRules => entry(
            tr!("Message rules"),
            Some(tr!("Automatically file, star, or delete mail")),
            RowControlDto::Link,
        ),
        Row::ActivityLogLimit => entry(
            tr!("Maximum lines"),
            Some(tr!("Oldest entries are dropped when the log is full")),
            number(
                settings.activity_log_limit.into(),
                &widen(&ACTIVITY_LOG_LIMIT),
                10,
            ),
        ),
        Row::ColorScheme => {
            let (selected, options) = options(
                settings.color_scheme,
                [
                    (ColorScheme::System, tr!("System")),
                    (ColorScheme::Light, tr!("Light")),
                    (ColorScheme::Dark, tr!("Dark")),
                ],
                SettingChange::ColorScheme,
            );
            entry(
                tr!("Color scheme"),
                Some(tr!("Follow the system, or always use light or dark")),
                RowControlDto::Toggles { selected, options },
            )
        }
        Row::AccentColor => entry(tr!("Accent color"), None, swatches(settings.accent_color)),
        Row::ApplicationFontSize => font(
            tr!("Application"),
            tr!("Folders, lists, and chrome"),
            settings.application_font_size,
        ),
        Row::ReaderFontSize => font(
            tr!("Reader"),
            tr!("Mail in the reading pane"),
            settings.reader_font_size,
        ),
        Row::EditorFontSize => font(
            tr!("Editor"),
            tr!("Plain, HTML, and Markdown compose"),
            settings.editor_font_size,
        ),
        Row::ComposeFormat => entry(
            tr!("Default format"),
            Some(tr!("Used for new messages and replies")),
            choice(
                settings.compose_format,
                [
                    (BodyFormat::Plain, tr!("Plain text")),
                    (BodyFormat::Html, "HTML".to_string()),
                    (BodyFormat::Markdown, tr!("Markdown")),
                ],
                SettingChange::ComposeFormat,
            ),
        ),
        Row::SendDelay => entry(
            tr!("Undo send"),
            Some(tr!("Wait before sending so you can take a message back")),
            RowControlDto::Choice {
                // A value the row does not offer shows as the choice below it.
                selected: send_delay_index(settings.send_delay_seconds.into()),
                options: SEND_DELAY_CHOICES
                    .iter()
                    .map(|&seconds| ChoiceOptionDto {
                        label: send_delay_label(seconds),
                        change: SettingChange::SendDelaySeconds(
                            u8::try_from(seconds).unwrap_or(u8::MAX),
                        ),
                    })
                    .collect(),
            },
        ),
        Row::TypicalInlineImages => list(
            tr!("Typical inline images"),
            tr!("Comma-separated extensions most email clients can display, for example png, jpeg"),
            &settings.typical_inline_image_extensions,
        ),
        Row::LoadRemoteImages => switch(
            tr!("Load remote images"),
            tr!(
                "HTML mail loads remote images automatically. You can still allow a message or sender from the reader."
            ),
            settings.load_remote_images,
        ),
        Row::RiskyExtensions => list(
            tr!("Risky extensions"),
            tr!("Comma-separated, for example exe, html, svg"),
            &settings.risky_attachment_extensions,
        ),
        Row::RiskyMimeTypes => list(
            tr!("Risky MIME types"),
            tr!("Comma-separated, for example text/html, image/svg+xml"),
            &settings.risky_attachment_mime_types,
        ),
        Row::RequestMdn => switch(
            tr!("Request read receipts"),
            tr!("Recipients may be notified when this is read."),
            settings.request_mdn,
        ),
        Row::OpenTracking => entry(
            tr!("Open tracking"),
            Some(tr!(
                "Know when recipients open your mail. Most people should leave this off."
            )),
            RowControlDto::Expander {
                rows: vec![
                    row(Row::InsertTrackingPixel, settings),
                    row(Row::TrackingPixelUrl, settings),
                ],
            },
        ),
        Row::InsertTrackingPixel => switch(
            tr!("Insert tracking pixel"),
            tr!(
                "Adds a hidden image from your URL to outgoing HTML mail so you can see when it is opened. Recipients are tracked without being asked."
            ),
            settings.insert_tracking_pixel,
        ),
        Row::TrackingPixelUrl => PreferencesRowDto {
            tooltip: Some(tr!("Must start with https://")),
            enabled: settings.insert_tracking_pixel,
            ..entry(
                tr!("Tracking pixel URL"),
                None,
                RowControlDto::Text {
                    text: settings.tracking_pixel_url.clone(),
                },
            )
        },
        Row::OpenContacts => entry(
            tr!("Open Contacts"),
            Some(tr!("Search, add, and edit people in the Contacts view.")),
            RowControlDto::Link,
        ),
        Row::CollectOutgoingContacts => switch(
            tr!("Add outgoing addresses to Unapproved"),
            tr!("Addresses you send to are saved as unapproved contacts until you keep them."),
            settings.collect_outgoing_contacts,
        ),
    }
}

/// A row's title, as its tab shows it.
pub fn row_title(id: Row) -> String {
    row(id, &SettingsDto::default()).title
}

/// A combo row over `choices`, with `current` chosen.
fn choice<T: Copy + PartialEq, const N: usize>(
    current: T,
    choices: [(T, String); N],
    change: impl Fn(T) -> SettingChange,
) -> RowControlDto {
    let (selected, options) = options(current, choices, change);
    RowControlDto::Choice { selected, options }
}

/// The index of `current` in `choices`, and each choice with its change.
fn options<T: Copy + PartialEq, const N: usize>(
    current: T,
    choices: [(T, String); N],
    change: impl Fn(T) -> SettingChange,
) -> (u32, Vec<ChoiceOptionDto>) {
    let selected = choices
        .iter()
        .position(|(value, _)| *value == current)
        .unwrap_or(0);
    let options = choices
        .into_iter()
        .map(|(value, label)| ChoiceOptionDto {
            label,
            change: change(value),
        })
        .collect();
    (u32::try_from(selected).unwrap_or(0), options)
}

fn swatches(current: AccentColor) -> RowControlDto {
    let selected = ACCENT_COLORS
        .iter()
        .position(|accent| *accent == current)
        .unwrap_or(0);
    RowControlDto::Swatches {
        selected: u32::try_from(selected).unwrap_or(0),
        swatches: ACCENT_COLORS
            .iter()
            .map(|&accent| SwatchDto {
                label: accent_label(accent),
                tooltip: accent_label(accent),
                color: accent_hex(accent),
                is_default: accent == AccentColor::Default,
                change: SettingChange::AccentColor(accent),
            })
            .collect(),
    }
}

/// GNOME's `AccentColor::label`.
fn accent_label(accent: AccentColor) -> String {
    match accent {
        AccentColor::Default => tr!("Default"),
        AccentColor::Blue => tr!("Blue"),
        AccentColor::Teal => tr!("Teal"),
        AccentColor::Green => tr!("Green"),
        AccentColor::Yellow => tr!("Yellow"),
        AccentColor::Orange => tr!("Orange"),
        AccentColor::Red => tr!("Red"),
        AccentColor::Pink => tr!("Pink"),
        AccentColor::Purple => tr!("Purple"),
        AccentColor::Slate => tr!("Slate"),
    }
}

fn number(value: u32, range: &std::ops::RangeInclusive<u32>, step: u32) -> RowControlDto {
    RowControlDto::Number {
        value,
        min: *range.start(),
        max: *range.end(),
        step,
    }
}

fn widen<T: Copy + Into<u32>>(
    range: &std::ops::RangeInclusive<T>,
) -> std::ops::RangeInclusive<u32> {
    (*range.start()).into()..=(*range.end()).into()
}

#[cfg(test)]
mod tests;
