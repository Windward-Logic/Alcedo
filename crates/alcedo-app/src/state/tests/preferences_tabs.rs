//! The Preferences tabs (5.5): which tab shows, each row's change saved to the
//! settings file and shown again after a restart, the comma lists' "saved"
//! toast, refusals said in the window, and rows that follow a change made
//! elsewhere.

use super::session::Session;
use super::*;
use crate::contract::{
    PreferencesAction, PreferencesDto, PreferencesRowDto, PreferencesRowId as Row, PreferencesTab,
    RowControlDto, SettingChange, SettingsDto,
};
use crate::preferences_rows::{TABS_WITH_ROWS, tab_of};
use crate::settings_file::{settings_from_stored, stored_with};

fn prefs(session: &Session) -> PreferencesDto {
    *session
        .state
        .snapshot(0, &base())
        .preferences
        .expect("the window is open")
}

fn open(session: &mut Session) -> u32 {
    session.apply(Intent::OpenPreferences);
    prefs(session).id
}

fn act(session: &mut Session, action: PreferencesAction) -> Outcome {
    let id = prefs(session).id;
    session.apply(Intent::Preferences { id, action })
}

fn show(session: &mut Session, tab: PreferencesTab) {
    act(session, PreferencesAction::ShowTab { tab });
    assert_eq!(prefs(session).tab, tab);
}

fn set(session: &mut Session, change: SettingChange) -> Outcome {
    act(session, PreferencesAction::Set { change })
}

/// The shown tab's rows, an expander's rows after it.
fn rows(session: &Session) -> Vec<PreferencesRowDto> {
    fn flatten(rows: &[PreferencesRowDto], into: &mut Vec<PreferencesRowDto>) {
        for row in rows {
            into.push(row.clone());
            if let RowControlDto::Expander { rows } = &row.control {
                flatten(rows, into);
            }
        }
    }
    let mut out = Vec::new();
    for group in prefs(session).groups {
        flatten(&group.rows, &mut out);
    }
    out
}

fn row(session: &mut Session, id: Row) -> PreferencesRowDto {
    show(session, tab_of(id));
    rows(session)
        .into_iter()
        .find(|row| row.id == id)
        .expect("the row is on its tab")
}

fn toast(session: &Session) -> Option<String> {
    prefs(session).toast.map(|toast| toast.text)
}

fn saved(out: &Outcome) -> Option<SettingsDto> {
    out.effects.iter().find_map(|effect| match effect {
        Effect::SaveSettings { settings } => Some(settings.as_ref().clone()),
        _ => None,
    })
}

#[test]
fn the_window_opens_on_general_and_keeps_the_last_tab() {
    let mut session = Session::inbox();
    let first = open(&mut session);
    let shown = prefs(&session);
    assert_eq!(shown.tab, PreferencesTab::General, "GNOME's first page");
    assert_eq!(
        shown
            .tabs
            .iter()
            .map(|tab| tab.label.as_str())
            .collect::<Vec<_>>(),
        [
            "General",
            "Appearance",
            "Composing",
            "Privacy",
            "Accounts",
            "Contacts",
            "Keyboard"
        ]
    );
    assert_eq!(shown.groups[0].title, "Desktop");

    show(&mut session, PreferencesTab::Privacy);
    session.apply(Intent::ClosePreferences { id: first });
    let second = open(&mut session);
    assert_ne!(second, first);
    assert_eq!(
        prefs(&session).tab,
        PreferencesTab::Privacy,
        "kept, as GNOME's one dialog"
    );
}

#[test]
fn account_settings_opens_on_the_accounts_tab() {
    let mut session = Session::inbox();
    open(&mut session);
    show(&mut session, PreferencesTab::Appearance);
    let carol = super::preferences::carol(&session);
    let page = super::preferences::open_page(&mut session, carol);
    assert_eq!(page.account, carol);
    let shown = prefs(&session);
    assert_eq!(shown.tab, PreferencesTab::Accounts);
    assert!(shown.groups.is_empty());

    // The tab bar is under the page: a tab press changes nothing.
    show(&mut session, PreferencesTab::Accounts);
    act(
        &mut session,
        PreferencesAction::ShowTab {
            tab: PreferencesTab::General,
        },
    );
    assert_eq!(prefs(&session).tab, PreferencesTab::Accounts);
    assert!(prefs(&session).page.is_some());
}

#[test]
fn a_tab_shows_its_groups_and_the_help_topics() {
    let mut session = Session::inbox();
    open(&mut session);
    for tab in TABS_WITH_ROWS {
        show(&mut session, tab);
        assert!(!prefs(&session).groups.is_empty(), "{tab:?}");
    }
    show(&mut session, PreferencesTab::Contacts);
    let group = &prefs(&session).groups[0];
    assert_eq!(group.title, "Address book");
    assert_eq!(group.help, Some(crate::contract::HelpTopic::Contacts));
    assert_eq!(prefs(&session).labels.help, "Help");
}

/// A change for `row` that differs from what it shows, and how the row
/// shows it afterwards.
fn change_for(row: &PreferencesRowDto) -> Option<(SettingChange, RowControlDto)> {
    use SettingChange as Change;
    let control = &row.control;
    Some(match control {
        RowControlDto::Switch { on } => {
            let on = !on;
            let change = match row.id {
                Row::CloseToTray => Change::CloseToTray(on),
                Row::ShowMessagePreview => Change::ShowMessagePreview(on),
                Row::MarkTrashRead => Change::MarkTrashRead(on),
                Row::ShowVerificationCodes => Change::ShowVerificationCodes(on),
                Row::CleanupVerificationCodes => Change::CleanupVerificationCodes(on),
                Row::LoadRemoteImages => Change::LoadRemoteImages(on),
                Row::RequestMdn => Change::RequestMdn(on),
                Row::InsertTrackingPixel => Change::InsertTrackingPixel(on),
                Row::CollectOutgoingContacts => Change::CollectOutgoingContacts(on),
                other => panic!("{other:?} is no switch"),
            };
            (change, RowControlDto::Switch { on })
        }
        RowControlDto::Choice { selected, options } => {
            let other = (*selected as usize + 1) % options.len();
            (
                options[other].change.clone(),
                RowControlDto::Choice {
                    selected: other as u32,
                    options: options.clone(),
                },
            )
        }
        RowControlDto::Toggles { selected, options } => {
            let other = (*selected as usize + 1) % options.len();
            (
                options[other].change.clone(),
                RowControlDto::Toggles {
                    selected: other as u32,
                    options: options.clone(),
                },
            )
        }
        RowControlDto::Swatches { selected, swatches } => {
            let other = (*selected as usize + 1) % swatches.len();
            (
                swatches[other].change.clone(),
                RowControlDto::Swatches {
                    selected: other as u32,
                    swatches: swatches.clone(),
                },
            )
        }
        RowControlDto::Number {
            value,
            min,
            max,
            step,
        } => {
            let value = if value + step <= *max {
                value + step
            } else {
                value - step
            };
            let change = match row.id {
                Row::ApplicationFontSize => Change::ApplicationFontSize(value as u8),
                Row::ReaderFontSize => Change::ReaderFontSize(value as u8),
                Row::EditorFontSize => Change::EditorFontSize(value as u8),
                Row::ActivityLogLimit => Change::ActivityLogLimit(value as u16),
                other => panic!("{other:?} is no number"),
            };
            (
                change,
                RowControlDto::Number {
                    value,
                    min: *min,
                    max: *max,
                    step: *step,
                },
            )
        }
        RowControlDto::Text { .. } => {
            let (change, text) = match row.id {
                Row::TypicalInlineImages => (
                    Change::TypicalInlineImageExtensions(" PNG,, .webp  avif ".into()),
                    "png, webp, avif",
                ),
                Row::RiskyExtensions => (
                    Change::RiskyAttachmentExtensions("Exe, .BAT  js".into()),
                    "exe, bat, js",
                ),
                Row::RiskyMimeTypes => (
                    Change::RiskyAttachmentMimeTypes("TEXT/HTML image/svg+xml".into()),
                    "text/html, image/svg+xml",
                ),
                Row::TrackingPixelUrl => (
                    Change::TrackingPixelUrl("https://track.example/p.gif".into()),
                    "https://track.example/p.gif",
                ),
                other => panic!("{other:?} is no text"),
            };
            (
                change,
                RowControlDto::Text {
                    text: text.to_string(),
                },
            )
        }
        RowControlDto::Link | RowControlDto::Expander { .. } => return None,
    })
}

#[test]
fn each_rows_change_reaches_the_settings_file_and_comes_back_after_a_restart() {
    let fixture = MockFixture::standard(base());
    let mut changed = 0;
    for tab in TABS_WITH_ROWS {
        let mut session = Session::inbox();
        open(&mut session);
        show(&mut session, tab);
        for before in rows(&session) {
            let Some((change, expected)) = change_for(&before) else {
                continue;
            };
            let out = set(&mut session, change.clone());
            let saved = saved(&out).unwrap_or_else(|| panic!("{change:?} is saved"));
            assert!(
                out.patches
                    .iter()
                    .any(|patch| matches!(patch, PatchKind::Settings { .. })),
                "{change:?}: every window is told"
            );
            assert_eq!(row(&mut session, before.id).control, expected, "{change:?}");

            // The file the host writes, read again at the next start.
            let file = stored_with(None, &saved);
            let read = settings_from_stored(&file, &SettingsDto::default()).settings;
            let mut restarted = Session::restarted(fixture.clone(), read);
            open(&mut restarted);
            assert_eq!(
                row(&mut restarted, before.id).control,
                expected,
                "{change:?} after a restart"
            );
            changed += 1;
        }
    }
    assert_eq!(changed, 24, "every row but the two links and the expander");
}

#[test]
fn a_change_to_the_value_held_saves_nothing() {
    let mut session = Session::inbox();
    open(&mut session);
    let on = session.state.settings.show_message_preview;
    let out = set(&mut session, SettingChange::ShowMessagePreview(on));
    assert!(saved(&out).is_none());
}

#[test]
fn a_comma_list_says_saved_only_when_the_list_changed() {
    let mut session = Session::inbox();
    open(&mut session);
    show(&mut session, PreferencesTab::Privacy);
    set(
        &mut session,
        SettingChange::RiskyAttachmentExtensions("exe, bat ".into()),
    );
    assert_eq!(toast(&session).as_deref(), Some("Risky extensions saved"));
    let number = prefs(&session).toast.expect("a toast").number;

    // The same list typed differently: nothing to keep, no new toast.
    let out = set(
        &mut session,
        SettingChange::RiskyAttachmentExtensions(".EXE,bat".into()),
    );
    assert!(saved(&out).is_none());
    assert_eq!(prefs(&session).toast.expect("the old toast").number, number);

    // A switch says nothing.
    set(&mut session, SettingChange::RequestMdn(true));
    assert_eq!(prefs(&session).toast.expect("the old toast").number, number);
}

#[test]
fn a_refused_change_is_said_in_the_window_and_changes_nothing() {
    let mut session = Session::inbox();
    open(&mut session);
    show(&mut session, PreferencesTab::Privacy);
    let before = session.state.settings.clone();

    let long = format!("https://track.example/{}", "a".repeat(2100));
    let out = set(&mut session, SettingChange::TrackingPixelUrl(long.clone()));
    assert!(saved(&out).is_none());
    let said = toast(&session).expect("a message");
    assert!(
        said.starts_with("Tracking pixel URL was not saved"),
        "{said}"
    );
    assert!(
        !said.contains("track.example"),
        "the address is not repeated"
    );

    let list = "exe, ".repeat(1000);
    set(&mut session, SettingChange::RiskyAttachmentMimeTypes(list));
    assert!(
        toast(&session)
            .expect("a message")
            .starts_with("Risky MIME types was not saved")
    );

    show(&mut session, PreferencesTab::Appearance);
    set(&mut session, SettingChange::ReaderFontSize(40));
    assert_eq!(
        toast(&session).as_deref(),
        Some("Reader was not saved: the value is out of range")
    );
    assert_eq!(session.state.settings, before);
}

#[test]
fn a_change_for_a_window_not_open_is_refused() {
    let mut session = Session::inbox();
    let id = open(&mut session);
    let stale = session.state.apply_intent(
        Intent::Preferences {
            id: id + 1,
            action: PreferencesAction::Set {
                change: SettingChange::CloseToTray(true),
            },
        },
        &base(),
    );
    assert!(matches!(stale, Err(IntentError::NoPreferencesWindow)));
    assert!(!session.state.settings.close_to_tray);
}

#[test]
fn rows_follow_a_change_made_elsewhere() {
    let mut session = Session::inbox();
    open(&mut session);
    let on = session.state.settings.show_message_preview;
    // The View menu's "Show Message Previews".
    session.apply(Intent::SetSetting {
        change: SettingChange::ShowMessagePreview(!on),
    });
    assert_eq!(
        row(&mut session, Row::ShowMessagePreview).control,
        RowControlDto::Switch { on: !on }
    );
}

#[test]
fn the_engine_hears_when_deleted_mail_is_no_longer_to_be_marked_read() {
    let mut session = Session::inbox();
    for on in [false, true] {
        let out = session.apply(Intent::SetSetting {
            change: SettingChange::MarkTrashRead(on),
        });
        assert_eq!(out.commands, [UiCommand::SetMarkTrashRead(on)]);
        assert_eq!(
            saved(&out).map(|settings| settings.mark_trash_read),
            Some(on)
        );
    }
}

#[test]
fn the_dependent_rows_follow_their_switch() {
    let mut session = Session::inbox();
    open(&mut session);
    set(&mut session, SettingChange::ShowVerificationCodes(false));
    assert!(!row(&mut session, Row::CleanupVerificationCodes).enabled);
    set(&mut session, SettingChange::ShowVerificationCodes(true));
    assert!(row(&mut session, Row::CleanupVerificationCodes).enabled);

    set(&mut session, SettingChange::InsertTrackingPixel(false));
    assert!(!row(&mut session, Row::TrackingPixelUrl).enabled);
    set(&mut session, SettingChange::InsertTrackingPixel(true));
    assert!(row(&mut session, Row::TrackingPixelUrl).enabled);
}

#[test]
fn a_lower_log_limit_from_the_row_trims_the_log() {
    let mut session = Session::inbox();
    let account = session.state.accounts[0].id;
    for n in 0..80 {
        session.state.apply_event(
            SyncEvent::Status {
                account,
                text: format!("Syncing {n}…"),
            },
            &base(),
        );
    }
    session.apply(Intent::OpenActivityLog);
    open(&mut session);
    set(&mut session, SettingChange::ActivityLogLimit(50));
    let log = session.state.snapshot(0, &base()).activity.expect("open");
    assert_eq!(log.entries.len(), 50);
}

#[test]
fn undo_send_from_the_row_sets_the_delay_the_next_send_waits() {
    let mut session = Session::inbox();
    open(&mut session);
    let RowControlDto::Choice { options, .. } = row(&mut session, Row::SendDelay).control else {
        panic!("a choice");
    };
    let ten = options
        .iter()
        .find(|option| option.label == "10 seconds")
        .expect("10 seconds");
    set(&mut session, ten.change.clone());
    assert_eq!(session.state.settings.send_delay_seconds, 10);
}
