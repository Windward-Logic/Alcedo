//! The status bar, the toasts that are not delete or move results, and the
//! activity log: what the engine's events and the user's intents cause, with
//! the mock engine answering in the real engine's order.

use chrono::Duration;

use super::session::{Session, select_rows, special_folder};
use super::*;
use crate::activity_log::{KIND_FAILURE, KIND_MAIL, KIND_SYNC};
use crate::contract::{ActivityDto, ToastDto};

const ADA: usize = 0;

fn account_of(session: &Session, index: usize) -> AccountId {
    session.state.accounts[index].id
}

fn email_of(session: &Session, index: usize) -> String {
    session.state.accounts[index].email.clone()
}

fn error_from(account: Option<AccountId>, message: &str) -> SyncEvent {
    SyncEvent::Error {
        account,
        message: message.into(),
    }
}

fn status_of(account: AccountId, text: &str) -> SyncEvent {
    SyncEvent::Status {
        account,
        text: text.into(),
    }
}

fn toasts_of(out: &Outcome) -> Option<Vec<ToastDto>> {
    out.patches.iter().rev().find_map(|patch| match patch {
        PatchKind::Toasts { toasts } => Some(toasts.clone()),
        _ => None,
    })
}

fn open_log(session: &mut Session) -> ActivityDto {
    session.apply(Intent::OpenActivityLog);
    log_now(session)
}

fn log_now(session: &Session) -> ActivityDto {
    session
        .state
        .snapshot(0, &base())
        .activity
        .expect("the dialog is open")
}

fn titles(log: &ActivityDto) -> Vec<String> {
    log.entries
        .iter()
        .map(|entry| entry.title.clone())
        .collect()
}

fn set_filter(session: &mut Session, kind: u32, on: bool) -> Outcome {
    session.apply(Intent::SetActivityFilter { kind, on })
}

// Toasts for engine errors

#[test]
fn an_engine_error_shows_in_a_toast_that_names_the_account() {
    let mut session = Session::inbox();
    let account = account_of(&session, ADA);
    let email = email_of(&session, ADA);

    let out = session
        .state
        .apply_event(error_from(Some(account), "imap: SELECT failed"), &base());

    let toasts = toasts_of(&out).expect("the toasts were sent");
    assert_eq!(toasts.len(), 1);
    assert_eq!(toasts[0].text, format!("{email}: imap: SELECT failed"));
    assert!(!toasts[0].undo);
}

#[test]
fn an_error_toast_clears_by_itself_after_its_time() {
    let mut session = Session::inbox();
    session
        .state
        .apply_event(error_from(None, "Message not found"), &base());
    let toast = session.toasts().remove(0);
    assert_eq!(toast.timeout_ms, Some(8_000), "it must not stay for ever");

    let out = session.apply(Intent::DismissToast { id: toast.id });

    assert_eq!(toasts_of(&out), Some(Vec::new()));
    assert!(session.toasts().is_empty());
}

#[test]
fn the_same_error_twice_shows_one_toast_with_a_new_id() {
    let mut session = Session::inbox();
    session.state.apply_event(error_from(None, "boom"), &base());
    let first = session.toasts()[0].id;
    session.state.apply_event(error_from(None, "boom"), &base());

    let toasts = session.toasts();

    assert_eq!(toasts.len(), 1);
    assert_ne!(toasts[0].id, first, "a new id restarts the time");
}

#[test]
fn at_most_three_error_toasts_show_and_the_oldest_goes_first() {
    let mut session = Session::inbox();
    for text in ["one", "two", "three", "four"] {
        session.state.apply_event(error_from(None, text), &base());
    }

    assert_eq!(session.toast_texts(), ["two", "three", "four"]);
}

#[test]
fn a_toast_of_the_engine_never_shares_an_id_with_a_delete_toast() {
    let mut session = Session::inbox();
    select_rows(&mut session, &[1]);
    session.apply(Intent::Delete);
    session.state.apply_event(error_from(None, "boom"), &base());

    let mut ids: Vec<u32> = session.toasts().iter().map(|toast| toast.id).collect();
    ids.sort_unstable();
    ids.dedup();

    assert_eq!(ids.len(), session.toasts().len());
    assert!(session.toasts().iter().any(|toast| toast.undo));
}

#[test]
fn a_password_in_an_error_never_reaches_the_toast_or_the_log() {
    let mut session = Session::inbox();
    session.state.apply_event(
        error_from(None, "could not reach imap://ada:hunter2@mail.example"),
        &base(),
    );

    let log = open_log(&mut session);

    assert_eq!(
        session.toast_texts(),
        ["could not reach imap://mail.example"]
    );
    assert!(!format!("{log:?}").contains("hunter2"));
}

#[test]
fn a_network_failure_in_the_first_half_minute_is_logged_but_not_toasted() {
    let mut session = Session::inbox();
    let message = "Temporary failure in name resolution";

    session
        .state
        .apply_event(error_from(None, message), &base());

    assert!(session.toasts().is_empty());
    assert_eq!(titles(&open_log(&mut session)), [message]);
}

#[test]
fn a_network_failure_after_start_up_is_toasted_once_until_the_account_syncs_again() {
    let mut session = Session::inbox();
    let account = account_of(&session, ADA);
    let message = "Temporary failure in name resolution";
    // The state learns the time from the calls it is given.
    session
        .state
        .apply_event(status_of(account, "Connecting…"), &base());
    let later = base() + Duration::seconds(45);

    session
        .state
        .apply_event(error_from(Some(account), message), &later);
    assert_eq!(session.toasts().len(), 1);
    let dismissed = session.toasts()[0].id;
    session.apply(Intent::DismissToast { id: dismissed });
    session
        .state
        .apply_event(error_from(Some(account), message), &later);
    assert!(session.toasts().is_empty(), "one toast for the outage");

    session
        .state
        .apply_event(status_of(account, "IDLE"), &later);
    session
        .state
        .apply_event(error_from(Some(account), message), &later);
    assert_eq!(session.toasts().len(), 1, "a new outage speaks again");
}

#[test]
fn an_account_that_must_sign_in_again_says_so_once_in_a_toast_and_in_the_log() {
    let mut session = Session::inbox();
    let account = account_of(&session, ADA);
    let email = email_of(&session, ADA);
    let notice = |message: &str| SyncEvent::AuthRequired {
        account,
        message: message.into(),
    };

    session.state.apply_event(notice("Sign in again"), &base());
    let id = session.toasts()[0].id;
    session.apply(Intent::DismissToast { id });
    session.state.apply_event(notice("Sign in again"), &base());

    assert!(
        session.toasts().is_empty(),
        "the same notice is not repeated"
    );
    let log = open_log(&mut session);
    assert_eq!(
        titles(&log),
        [format!("{email} is offline — reconnect required")]
    );
}

// The activity log

#[test]
fn an_engine_error_is_written_to_the_log_as_a_failure_of_its_account() {
    let mut session = Session::inbox();
    let account = account_of(&session, ADA);
    let email = email_of(&session, ADA);
    session
        .state
        .apply_event(error_from(Some(account), "imap: SELECT failed"), &base());

    let log = open_log(&mut session);

    assert_eq!(log.entries.len(), 1);
    assert_eq!(
        log.entries[0].title,
        format!("{email} · imap: SELECT failed")
    );
    assert_eq!(log.entries[0].outcome, crate::contract::LogOutcome::Failure);
    assert!(log.entries[0].debug.contains("status: imap: SELECT failed"));
}

#[test]
fn a_status_change_is_logged_once_and_the_same_status_again_is_not() {
    let mut session = Session::inbox();
    let account = account_of(&session, ADA);
    for text in ["Connecting…", "Connecting…", "IDLE", "Sign-in required"] {
        session.state.apply_event(status_of(account, text), &base());
    }

    let log = open_log(&mut session);

    let email = email_of(&session, ADA);
    assert_eq!(
        titles(&log),
        [
            format!("{email} · Up to date"),
            format!("{email} · Connecting…")
        ]
    );
}

#[test]
fn polling_counts_as_a_finished_sync_like_idle() {
    let mut session = Session::inbox();
    let account = account_of(&session, ADA);
    session
        .state
        .apply_event(status_of(account, "Polling"), &base());

    assert_eq!(
        session.state.status_dto().last_sync_text,
        "Last sync just now"
    );
    assert_eq!(
        open_log(&mut session).entries[0].outcome,
        crate::contract::LogOutcome::Success
    );
}

#[test]
fn a_delete_is_written_to_the_log_once_the_engine_confirms_it() {
    let mut session = Session::inbox();
    select_rows(&mut session, &[1]);
    session.apply(Intent::Delete);
    assert!(
        open_log(&mut session).entries.is_empty(),
        "nothing is done yet"
    );

    session.answer();

    let log = log_now(&session);
    assert_eq!(
        titles(&log)
            .iter()
            .filter(|t| *t == "Moved to Trash.")
            .count(),
        1
    );
}

#[test]
fn a_move_is_written_to_the_log_when_it_is_made() {
    // Carol is the demo account with an Archive folder.
    let fixture = MockFixture::standard(base());
    let inbox = special_folder(&fixture, 2, SpecialUse::Inbox);
    let mut session = Session::new(fixture, ViewKey::Folder { id: inbox });
    select_rows(&mut session, &[1]);
    session.apply(Intent::Archive);
    session.answer();

    assert!(
        titles(&open_log(&mut session))
            .iter()
            .any(|t| t == "Message archived")
    );
}

#[test]
fn the_log_keeps_only_as_many_entries_as_the_limit_allows() {
    let mut session = Session::inbox();
    let account = account_of(&session, ADA);
    session.state.settings.activity_log_limit = 50;
    for n in 0..60 {
        session
            .state
            .apply_event(status_of(account, &format!("Syncing {n}…")), &base());
    }

    let log = open_log(&mut session);

    assert_eq!(log.entries.len(), 50);
    assert!(
        log.entries[0].title.ends_with("Syncing 59…"),
        "newest first"
    );
}

#[test]
fn a_limit_outside_the_range_is_pulled_back_into_it() {
    let mut session = Session::inbox();
    let account = account_of(&session, ADA);
    session.state.settings.activity_log_limit = 3;
    for n in 0..60 {
        session
            .state
            .apply_event(status_of(account, &format!("Syncing {n}…")), &base());
    }

    assert_eq!(open_log(&mut session).entries.len(), 50);
}

#[test]
fn new_entries_have_new_ids_and_old_ones_keep_theirs() {
    let mut session = Session::inbox();
    let account = account_of(&session, ADA);
    session
        .state
        .apply_event(status_of(account, "Syncing one…"), &base());
    let before = open_log(&mut session).entries[0].id;

    session
        .state
        .apply_event(status_of(account, "Syncing two…"), &base());

    let log = log_now(&session);
    assert_eq!(log.entries[1].id, before);
    assert_ne!(log.entries[0].id, before);
}

#[test]
fn the_dialog_is_sent_only_while_it_is_open() {
    let mut session = Session::inbox();
    let account = account_of(&session, ADA);

    let closed = session
        .state
        .apply_event(status_of(account, "Syncing…"), &base());
    assert!(
        !closed
            .patches
            .iter()
            .any(|p| matches!(p, PatchKind::Activity { .. }))
    );

    let opened = session.apply(Intent::OpenActivityLog);
    assert!(opened.patches.iter().any(
        |p| matches!(p, PatchKind::Activity { activity: Some(log) } if log.entries.len() == 1)
    ));

    let more = session
        .state
        .apply_event(status_of(account, "IDLE"), &base());
    assert!(more.patches.iter().any(
        |p| matches!(p, PatchKind::Activity { activity: Some(log) } if log.entries.len() == 2)
    ));

    let shut = session.apply(Intent::CloseActivityLog);
    assert!(
        shut.patches
            .iter()
            .any(|p| matches!(p, PatchKind::Activity { activity: None }))
    );
    assert!(session.state.snapshot(0, &base()).activity.is_none());
}

#[test]
fn the_activity_log_action_opens_the_dialog() {
    let mut session = Session::inbox();

    session.apply(Intent::RunAction {
        id: "win.activity-log".into(),
    });

    assert!(session.state.snapshot(0, &base()).activity.is_some());
}

#[test]
fn an_empty_log_says_so_and_a_filter_that_hides_everything_says_that_instead() {
    let mut session = Session::inbox();
    let log = open_log(&mut session);
    assert_eq!(log.placeholder.expect("a note").title, "No activity yet");
    assert!(!log.has_entries);

    let account = account_of(&session, ADA);
    session
        .state
        .apply_event(status_of(account, "IDLE"), &base());
    set_filter(&mut session, KIND_SYNC, false);

    let log = log_now(&session);
    assert_eq!(
        log.placeholder.expect("a note").title,
        "No matching activity"
    );
    assert!(log.has_entries);
}

#[test]
fn the_filter_shows_only_the_kinds_that_are_on_and_is_saved() {
    let mut session = Session::inbox();
    let account = account_of(&session, ADA);
    session
        .state
        .apply_event(status_of(account, "IDLE"), &base());
    session
        .state
        .apply_event(error_from(Some(account), "imap: SELECT failed"), &base());
    open_log(&mut session);

    let out = set_filter(&mut session, KIND_SYNC, false);
    assert!(out.effects.iter().any(|effect| matches!(
        effect,
        Effect::SaveSettings { settings } if settings.activity_log_filter == 63 & !(KIND_SYNC as i32)
    )));
    // The failure is a sync line and a failure: the Failures box still shows it.
    assert_eq!(log_now(&session).entries.len(), 1);

    set_filter(&mut session, KIND_FAILURE, false);
    assert!(log_now(&session).entries.is_empty());

    set_filter(&mut session, KIND_MAIL, true);
    set_filter(&mut session, KIND_SYNC, true);
    assert_eq!(log_now(&session).entries.len(), 2);
}

#[test]
fn a_filter_bit_that_is_not_one_of_the_five_kinds_changes_nothing() {
    let mut session = Session::inbox();
    open_log(&mut session);

    for kind in [0, 3, 8, 64, 1 << 20] {
        let out = set_filter(&mut session, kind, false);
        assert!(out.effects.is_empty(), "kind {kind}");
    }
    assert!(log_now(&session).filters.iter().all(|filter| filter.on));
}

#[test]
fn clear_asks_first_and_only_a_yes_empties_the_log() {
    let mut session = Session::inbox();
    let account = account_of(&session, ADA);
    session
        .state
        .apply_event(status_of(account, "IDLE"), &base());
    open_log(&mut session);

    session.apply(Intent::ClearActivityLog);
    let question = session.question().expect("a question");
    assert_eq!(question.title, "Clear activity log?");
    assert!(question.is_destructive);
    session.reply(false);
    assert_eq!(log_now(&session).entries.len(), 1);

    session.apply(Intent::ClearActivityLog);
    session.reply(true);
    assert!(log_now(&session).entries.is_empty());
}

#[test]
fn clearing_an_empty_log_asks_nothing() {
    let mut session = Session::inbox();
    open_log(&mut session);

    session.apply(Intent::ClearActivityLog);

    assert!(session.question().is_none());
}

#[test]
fn copy_gives_the_whole_log_whatever_the_filter_shows_and_says_so() {
    let mut session = Session::inbox();
    let account = account_of(&session, ADA);
    session
        .state
        .apply_event(status_of(account, "IDLE"), &base());
    open_log(&mut session);
    set_filter(&mut session, KIND_SYNC, false);

    let out = session.apply(Intent::CopyActivityLog);

    let text = out
        .effects
        .iter()
        .find_map(|effect| match effect {
            Effect::CopyText { text } => Some(text.clone()),
            _ => None,
        })
        .expect("text to copy");
    assert!(text.starts_with("Alcedo activity log\n"));
    assert!(text.contains("Entries: 1 (newest first)"));
    assert!(text.contains("Up to date"));
    assert_eq!(session.toast_texts(), ["Activity log copied"]);
}

#[test]
fn copying_an_empty_log_does_nothing() {
    let mut session = Session::inbox();
    open_log(&mut session);

    let out = session.apply(Intent::CopyActivityLog);

    assert!(out.effects.is_empty());
    assert!(session.toasts().is_empty());
}

#[test]
fn save_offers_a_dated_file_name_and_the_result_comes_back_as_a_toast() {
    let mut session = Session::inbox();
    let account = account_of(&session, ADA);
    session
        .state
        .apply_event(status_of(account, "IDLE"), &base());
    open_log(&mut session);

    let out = session.apply(Intent::SaveActivityLog);

    let file_name = out
        .effects
        .iter()
        .find_map(|effect| match effect {
            Effect::SaveTextFile { file_name, .. } => Some(file_name.clone()),
            _ => None,
        })
        .expect("a file to save");
    assert_eq!(file_name, "alcedo-activity-20260909-120000.txt");

    let saved = session.state.text_file_saved(SaveOutcome::Saved);
    assert_eq!(toasts_of(&saved).unwrap()[0].text, "Activity log saved");
    let failed = session.state.text_file_saved(SaveOutcome::Failed);
    assert!(
        toasts_of(&failed)
            .unwrap()
            .iter()
            .any(|t| t.text == "Could not save activity log")
    );
    let cancelled = session.state.text_file_saved(SaveOutcome::Cancelled);
    assert!(cancelled.patches.is_empty());
}

#[test]
fn the_log_shows_times_in_the_time_zone_of_the_person() {
    let mut session = Session::inbox();
    let account = account_of(&session, ADA);
    let zone = chrono::FixedOffset::east_opt(2 * 3600).unwrap();
    let local = base().with_timezone(&zone);
    session
        .state
        .apply_event(status_of(account, "IDLE"), &local);
    session
        .state
        .apply_intent(Intent::OpenActivityLog, &local)
        .unwrap();

    assert_eq!(log_now(&session).entries[0].time, "14:00:00");
}

// The status bar

#[test]
fn a_status_of_another_account_is_ignored_by_the_bar_when_a_folder_is_open() {
    let mut session = Session::inbox();
    let other = account_of(&session, 1);

    let out = session
        .state
        .apply_event(status_of(other, "Syncing Inbox…"), &base());

    assert!(
        !out.patches
            .iter()
            .any(|p| matches!(p, PatchKind::Status { .. }))
    );
    assert!(!session.state.status_dto().sync_busy);
    // The log still records it.
    assert_eq!(open_log(&mut session).entries.len(), 1);
}

#[test]
fn with_everything_open_the_bar_follows_every_account() {
    let mut session = Session::inbox();
    session.apply(Intent::SelectView {
        view: ViewKey::Everything,
    });
    session.answer();
    let other = account_of(&session, 1);

    session
        .state
        .apply_event(status_of(other, "Syncing Inbox…"), &base());

    assert!(session.state.status_dto().sync_busy);
}

#[test]
fn the_sync_tooltip_names_the_account_of_the_open_folder_and_its_state() {
    let mut session = Session::inbox();
    let account = account_of(&session, ADA);
    session
        .state
        .apply_event(status_of(account, "IDLE"), &base());

    let email = email_of(&session, ADA);
    assert_eq!(
        session.state.status_dto().sync_tip,
        format!("{email} — Up to date. Activity log")
    );
}

#[test]
fn demo_data_and_an_empty_store_are_named_in_the_bar() {
    let fixture = MockFixture::standard(base());
    let mock = AppConfig {
        mock: true,
        ..config()
    };
    let state = AppState::new(mock, SettingsDto::default());
    assert_eq!(state.status_dto().sync_text, "Mock data");

    let empty = AppState::new(
        AppConfig {
            had_accounts: false,
            ..config()
        },
        SettingsDto::default(),
    );
    assert_eq!(empty.status_dto().sync_text, "No accounts");
    drop(fixture);

    let known = AppState::new(config(), SettingsDto::default());
    assert_eq!(known.status_dto().sync_text, "Ready");
}

#[test]
fn the_last_sync_words_move_on_with_the_clock_and_are_sent_only_when_they_change() {
    let mut session = Session::inbox();
    let account = account_of(&session, ADA);
    session
        .state
        .apply_event(status_of(account, "IDLE"), &base());
    assert_eq!(
        session.state.status_dto().last_sync_text,
        "Last sync just now"
    );

    let first = session.apply(Intent::RefreshClock);
    assert!(
        first
            .patches
            .iter()
            .any(|p| matches!(p, PatchKind::Status { .. }))
    );
    let again = session.apply(Intent::RefreshClock);
    assert!(again.patches.is_empty(), "the words have not changed");

    let later = base() + Duration::minutes(5);
    let out = session
        .state
        .apply_intent(Intent::RefreshClock, &later)
        .unwrap();
    assert!(out.patches.iter().any(
        |p| matches!(p, PatchKind::Status { status } if status.last_sync_text == "Last sync 5m ago")
    ));
}

#[test]
fn before_any_sync_the_bar_says_never_synced() {
    let session = Session::inbox();

    assert_eq!(session.state.status_dto().last_sync_text, "Never synced");
}

#[test]
fn a_failed_delete_is_written_to_the_log_as_a_failure_of_its_account() {
    let mut session = Session::inbox();
    let email = email_of(&session, ADA);
    let first = session.row(0);
    session.engine.fail_deletes_of(first);
    session.apply(Intent::Delete);
    session.answer();

    let log = open_log(&mut session);

    let failures: Vec<_> = log
        .entries
        .iter()
        .filter(|entry| entry.outcome == crate::contract::LogOutcome::Failure)
        .collect();
    assert_eq!(failures.len(), 1, "{:?}", titles(&log));
    assert!(failures[0].title.contains("Couldn't move to Trash."));
    assert!(failures[0].title.contains(&email), "{}", failures[0].title);
}
