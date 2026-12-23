use std::collections::HashSet;

use super::*;
use crate::contract::SettingChange as Change;

/// Every row id. [`position`] has no wildcard, so a new id does not compile
/// until it is placed here.
const ALL: [Row; 27] = [
    Row::CloseToTray,
    Row::MessageListMode,
    Row::ShowMessagePreview,
    Row::ListDensity,
    Row::MarkTrashRead,
    Row::FolderPaneAccounts,
    Row::ShowVerificationCodes,
    Row::CleanupVerificationCodes,
    Row::MessageRules,
    Row::ActivityLogLimit,
    Row::ColorScheme,
    Row::AccentColor,
    Row::ApplicationFontSize,
    Row::ReaderFontSize,
    Row::EditorFontSize,
    Row::ComposeFormat,
    Row::SendDelay,
    Row::TypicalInlineImages,
    Row::LoadRemoteImages,
    Row::RiskyExtensions,
    Row::RiskyMimeTypes,
    Row::RequestMdn,
    Row::OpenTracking,
    Row::InsertTrackingPixel,
    Row::TrackingPixelUrl,
    Row::OpenContacts,
    Row::CollectOutgoingContacts,
];

fn position(id: Row) -> usize {
    match id {
        Row::CloseToTray => 0,
        Row::MessageListMode => 1,
        Row::ShowMessagePreview => 2,
        Row::ListDensity => 3,
        Row::MarkTrashRead => 4,
        Row::FolderPaneAccounts => 5,
        Row::ShowVerificationCodes => 6,
        Row::CleanupVerificationCodes => 7,
        Row::MessageRules => 8,
        Row::ActivityLogLimit => 9,
        Row::ColorScheme => 10,
        Row::AccentColor => 11,
        Row::ApplicationFontSize => 12,
        Row::ReaderFontSize => 13,
        Row::EditorFontSize => 14,
        Row::ComposeFormat => 15,
        Row::SendDelay => 16,
        Row::TypicalInlineImages => 17,
        Row::LoadRemoteImages => 18,
        Row::RiskyExtensions => 19,
        Row::RiskyMimeTypes => 20,
        Row::RequestMdn => 21,
        Row::OpenTracking => 22,
        Row::InsertTrackingPixel => 23,
        Row::TrackingPixelUrl => 24,
        Row::OpenContacts => 25,
        Row::CollectOutgoingContacts => 26,
    }
}

/// The rows of `tab` in the order shown, the expander's own rows after it.
pub(crate) fn listed(tab: PreferencesTab, settings: &SettingsDto) -> Vec<PreferencesRowDto> {
    fn flatten(rows: &[PreferencesRowDto], into: &mut Vec<PreferencesRowDto>) {
        for row in rows {
            into.push(row.clone());
            if let RowControlDto::Expander { rows } = &row.control {
                flatten(rows, into);
            }
        }
    }
    let mut out = Vec::new();
    for group in groups(tab, settings) {
        flatten(&group.rows, &mut out);
    }
    out
}

fn shown(id: Row, settings: &SettingsDto) -> PreferencesRowDto {
    listed(tab_of(id), settings)
        .into_iter()
        .find(|row| row.id == id)
        .expect("the row is on its tab")
}

#[test]
fn every_row_id_is_listed_once() {
    for (at, id) in ALL.iter().enumerate() {
        assert_eq!(position(*id), at, "{id:?}");
    }
}

#[test]
fn every_row_is_on_the_tab_its_map_names_and_on_no_other() {
    let settings = SettingsDto::default();
    let mut seen = HashSet::new();
    for tab in TABS_WITH_ROWS {
        for row in listed(tab, &settings) {
            assert_eq!(tab_of(row.id), tab, "{:?}", row.id);
            assert!(seen.insert(row.id), "{:?} twice", row.id);
        }
    }
    assert_eq!(seen, ALL.into_iter().collect(), "every row is drawn");
    assert!(groups(PreferencesTab::Accounts, &settings).is_empty());
    assert!(groups(PreferencesTab::Keyboard, &settings).is_empty());
}

#[test]
fn tabs_have_gnomes_groups_and_help_topics() {
    let settings = SettingsDto::default();
    let summary = |tab| {
        groups(tab, &settings)
            .into_iter()
            .map(|group| (group.title, group.help))
            .collect::<Vec<_>>()
    };
    let s = |text: &str| text.to_string();
    assert_eq!(
        summary(PreferencesTab::General),
        [
            (s("Desktop"), Some(HelpTopic::Notifications)),
            (s("Message list"), Some(HelpTopic::Reading)),
            (s("Folder pane"), None),
            (s("Verification codes"), None),
            (s("Automation"), Some(HelpTopic::Rules)),
            (s("Activity log"), None),
        ]
    );
    assert_eq!(
        summary(PreferencesTab::Appearance),
        [
            (s("Theme"), Some(HelpTopic::Appearance)),
            (s("Accent color"), None),
            (s("Font size"), None),
        ]
    );
    assert_eq!(
        summary(PreferencesTab::Composing),
        [(s("Messages"), Some(HelpTopic::Compose))]
    );
    assert_eq!(
        summary(PreferencesTab::Privacy),
        [
            (s("Incoming mail"), Some(HelpTopic::Privacy)),
            (s("Attachments"), None),
            (s("Outgoing mail"), None),
        ]
    );
    assert_eq!(
        summary(PreferencesTab::Contacts),
        [(s("Address book"), Some(HelpTopic::Contacts))]
    );
}

#[test]
fn clean_up_after_copy_is_enabled_only_while_codes_show() {
    let mut settings = SettingsDto {
        show_verification_codes: false,
        ..SettingsDto::default()
    };
    assert!(!shown(Row::CleanupVerificationCodes, &settings).enabled);
    settings.show_verification_codes = true;
    assert!(shown(Row::CleanupVerificationCodes, &settings).enabled);
}

#[test]
fn the_tracking_url_is_enabled_only_while_the_pixel_is_on() {
    let mut settings = SettingsDto {
        insert_tracking_pixel: false,
        tracking_pixel_url: "https://track.example/p.gif".into(),
        ..SettingsDto::default()
    };
    let url = shown(Row::TrackingPixelUrl, &settings);
    assert!(!url.enabled);
    assert_eq!(
        url.control,
        RowControlDto::Text {
            text: "https://track.example/p.gif".into()
        },
        "the stored address still shows"
    );
    settings.insert_tracking_pixel = true;
    assert!(shown(Row::TrackingPixelUrl, &settings).enabled);
}

#[test]
fn every_other_row_is_enabled() {
    let settings = SettingsDto {
        show_verification_codes: false,
        insert_tracking_pixel: false,
        ..SettingsDto::default()
    };
    for id in ALL {
        if matches!(id, Row::CleanupVerificationCodes | Row::TrackingPixelUrl) {
            continue;
        }
        assert!(shown(id, &settings).enabled, "{id:?}");
    }
}

fn send_delay(seconds: u8) -> (u32, Vec<String>) {
    let settings = SettingsDto {
        send_delay_seconds: seconds,
        ..SettingsDto::default()
    };
    match shown(Row::SendDelay, &settings).control {
        RowControlDto::Choice { selected, options } => {
            (selected, options.into_iter().map(|o| o.label).collect())
        }
        other => panic!("not a choice: {other:?}"),
    }
}

#[test]
fn undo_send_offers_four_choices_and_shows_other_values_snapped_down() {
    let (_, labels) = send_delay(0);
    assert_eq!(labels, ["Off", "5 seconds", "10 seconds", "20 seconds"]);
    assert_eq!(send_delay(0).0, 0);
    assert_eq!(send_delay(3).0, 0, "3 s shows Off");
    assert_eq!(send_delay(10).0, 2);
    assert_eq!(send_delay(15).0, 2, "15 s shows 10 seconds");
    assert_eq!(send_delay(60).0, 3, "60 s shows 20 seconds");
}

#[test]
fn undo_send_choices_send_their_seconds() {
    let settings = SettingsDto::default();
    let RowControlDto::Choice { options, .. } = shown(Row::SendDelay, &settings).control else {
        panic!("a choice");
    };
    let changes: Vec<Change> = options.into_iter().map(|o| o.change).collect();
    assert_eq!(
        changes,
        [0, 5, 10, 20].map(Change::SendDelaySeconds),
        "GNOME's SEND_DELAY_CHOICES"
    );
}

#[test]
fn a_stored_list_shows_as_one_tidy_line() {
    let settings = SettingsDto {
        risky_attachment_extensions: vec!["exe".into(), "bat".into(), "js".into()],
        ..SettingsDto::default()
    };
    assert_eq!(
        shown(Row::RiskyExtensions, &settings).control,
        RowControlDto::Text {
            text: "exe, bat, js".into()
        }
    );
}

#[test]
fn every_choice_selects_the_stored_value_and_sends_a_change_of_its_own_row() {
    let settings = SettingsDto::default();
    for tab in TABS_WITH_ROWS {
        for row in listed(tab, &settings) {
            let (selected, options) = match row.control {
                RowControlDto::Choice { selected, options }
                | RowControlDto::Toggles { selected, options } => (selected, options),
                RowControlDto::Swatches { selected, swatches } => (
                    selected,
                    swatches
                        .into_iter()
                        .map(|swatch| ChoiceOptionDto {
                            label: swatch.label,
                            change: swatch.change,
                        })
                        .collect(),
                ),
                _ => continue,
            };
            assert!((selected as usize) < options.len(), "{:?}", row.id);
            for option in options {
                assert_eq!(row_of(&option.change), Some(row.id), "{:?}", option.change);
            }
        }
    }
}

#[test]
fn number_rows_take_gnomes_ranges_and_steps() {
    let settings = SettingsDto::default();
    let number = |id| match shown(id, &settings).control {
        RowControlDto::Number { min, max, step, .. } => (min, max, step),
        other => panic!("{id:?}: {other:?}"),
    };
    for id in [
        Row::ApplicationFontSize,
        Row::ReaderFontSize,
        Row::EditorFontSize,
    ] {
        assert_eq!(number(id), (10, 24, 1), "{id:?}");
    }
    assert_eq!(number(Row::ActivityLogLimit), (50, 2000, 10));
}

#[test]
fn the_accent_swatches_start_with_default_and_mark_the_stored_one() {
    let settings = SettingsDto {
        accent_color: AccentColor::Teal,
        ..SettingsDto::default()
    };
    let RowControlDto::Swatches { selected, swatches } = shown(Row::AccentColor, &settings).control
    else {
        panic!("swatches");
    };
    assert_eq!(swatches.len(), 10);
    assert!(swatches[0].is_default && swatches[1..].iter().all(|s| !s.is_default));
    assert_eq!(
        swatches[selected as usize].change,
        Change::AccentColor(AccentColor::Teal)
    );
    assert_eq!(swatches[2].color, "#2190a4");
}

#[test]
fn every_setting_a_row_writes_maps_back_to_its_row() {
    let changes = [
        (Change::CloseToTray(true), Row::CloseToTray),
        (Change::ShowMessagePreview(true), Row::ShowMessagePreview),
        (Change::ActivityLogLimit(100), Row::ActivityLogLimit),
        (Change::SendDelaySeconds(5), Row::SendDelay),
        (
            Change::TrackingPixelUrl(String::new()),
            Row::TrackingPixelUrl,
        ),
        (Change::InsertTrackingPixel(true), Row::InsertTrackingPixel),
        (
            Change::RiskyAttachmentExtensions(String::new()),
            Row::RiskyExtensions,
        ),
        (
            Change::RiskyAttachmentMimeTypes(String::new()),
            Row::RiskyMimeTypes,
        ),
        (
            Change::TypicalInlineImageExtensions(String::new()),
            Row::TypicalInlineImages,
        ),
        (
            Change::CollectOutgoingContacts(true),
            Row::CollectOutgoingContacts,
        ),
    ];
    for (change, id) in changes {
        assert_eq!(row_of(&change), Some(id), "{change:?}");
        assert_eq!(tab_of(id), tab_of(row_of(&change).unwrap()));
    }
    assert_eq!(
        row_of(&Change::ReadingPane(crate::contract::ReadingPane::Bottom)),
        None
    );
    assert_eq!(row_of(&Change::RailVisible(true)), None);
}

#[test]
fn only_the_three_lists_say_saved() {
    let lists: Vec<Row> = ALL.into_iter().filter(|id| is_type_list(*id)).collect();
    assert_eq!(
        lists,
        [
            Row::TypicalInlineImages,
            Row::RiskyExtensions,
            Row::RiskyMimeTypes
        ]
    );
}

#[test]
fn a_rows_title_is_the_one_its_tab_shows() {
    let settings = SettingsDto::default();
    for id in ALL {
        assert_eq!(row_title(id), shown(id, &settings).title, "{id:?}");
    }
    assert_eq!(row_title(Row::RiskyExtensions), "Risky extensions");
}
