//! The network area (6.8): the status bar's icon, the network state in the
//! sync-error toast rule, and the "my command" mark (Phase 5 finding 9).

use chrono::{DateTime, Duration, Utc};

use super::session::Session;
use super::*;
use crate::contract::{MenuTarget, NetworkDto, NetworkStateDto};
use crate::state::desktop::PlatformEvent;
use crate::state::desktop::network::{NetworkEvent, NetworkLevel};

const RESET: &str = "imap: io: Connection reset by peer (os error 104)";

fn at(seconds: i64) -> DateTime<Utc> {
    base() + Duration::seconds(seconds)
}

fn first_account(session: &Session) -> AccountId {
    session.state.accounts[0].id
}

fn second_account(session: &Session) -> AccountId {
    session.state.accounts[1].id
}

fn the_inbox(session: &Session) -> FolderId {
    let ViewKey::Folder { id } = session.state.view else {
        panic!("the inbox on screen");
    };
    id
}

fn network_is(session: &mut Session, level: NetworkLevel, when: DateTime<Utc>) -> Outcome {
    session.state.platform_event(
        PlatformEvent::Network(NetworkEvent::Changed { level }),
        &when,
    )
}

fn engine_error(session: &mut Session, account: AccountId, when: DateTime<Utc>) {
    session.state.apply_event(
        SyncEvent::Error {
            account: Some(account),
            message: RESET.into(),
        },
        &when,
    );
}

fn intent(session: &mut Session, intent: Intent, when: DateTime<Utc>) -> Outcome {
    session.state.apply_intent(intent, &when).unwrap()
}

/// "Empty Inbox", answered yes: a folder edit of the person's own.
fn empty_inbox(session: &mut Session, when: DateTime<Utc>) -> Outcome {
    let target = MenuTarget::View {
        view: ViewKey::Folder {
            id: the_inbox(session),
        },
    };
    intent(session, Intent::OpenFolderMenu { target }, when);
    intent(
        session,
        Intent::RunAction {
            id: "win.folder-ctx-empty".into(),
        },
        when,
    );
    let id = session.question().expect("the question").id;
    intent(
        session,
        Intent::AnswerConfirm {
            id,
            accept: true,
            date: None,
            other: false,
        },
        when,
    )
}

fn status_network(out: &Outcome) -> Option<Option<NetworkDto>> {
    out.patches.iter().find_map(|patch| match patch {
        PatchKind::Status { status } => Some(status.network.clone()),
        _ => None,
    })
}

#[test]
fn the_status_bar_has_no_network_icon_until_the_system_says() {
    let session = Session::inbox();
    assert_eq!(session.state.snapshot(0, &base()).status.network, None);
}

#[test]
fn the_status_bar_shows_the_systems_state_in_gnomes_words() {
    let mut session = Session::inbox();

    let out = network_is(&mut session, NetworkLevel::Portal, base());
    let shown = NetworkDto {
        state: NetworkStateDto::Portal,
        caption: "Captive portal".into(),
    };
    assert_eq!(status_network(&out), Some(Some(shown.clone())));
    assert_eq!(
        session.state.snapshot(0, &base()).status.network,
        Some(shown)
    );

    let again = network_is(&mut session, NetworkLevel::Portal, base());
    assert!(
        again.patches.is_empty(),
        "the same state again sends nothing"
    );

    let out = network_is(&mut session, NetworkLevel::Offline, base());
    assert_eq!(
        status_network(&out),
        Some(Some(NetworkDto {
            state: NetworkStateDto::Offline,
            caption: "Offline".into(),
        }))
    );
}

#[test]
fn offline_hides_network_toasts() {
    let mut session = Session::inbox();
    let account = first_account(&session);
    network_is(&mut session, NetworkLevel::Offline, base());

    engine_error(&mut session, account, at(45));
    assert!(
        session.toasts().is_empty(),
        "offline, past the start-up grace"
    );

    network_is(&mut session, NetworkLevel::Online, at(46));
    engine_error(&mut session, account, at(47));
    assert_eq!(session.toast_texts().len(), 1, "online again, it speaks");
}

#[test]
fn a_network_state_not_yet_known_counts_as_up() {
    let mut session = Session::inbox();
    let account = first_account(&session);

    engine_error(&mut session, account, at(45));

    assert_eq!(session.toast_texts().len(), 1);
}

#[test]
fn an_error_right_after_my_command_shows() {
    let mut session = Session::inbox();
    let account = first_account(&session);
    network_is(&mut session, NetworkLevel::Offline, base());

    empty_inbox(&mut session, at(2));
    engine_error(&mut session, account, at(5));

    assert_eq!(
        session.toast_texts().len(),
        1,
        "inside the start-up grace and offline, the answer to a command still shows"
    );
}

#[test]
fn only_the_first_error_after_my_command_shows() {
    let mut session = Session::inbox();
    let account = first_account(&session);
    empty_inbox(&mut session, at(2));

    engine_error(&mut session, account, at(5));
    let shown = session.toasts()[0].id;
    intent(&mut session, Intent::DismissToast { id: shown }, at(6));
    engine_error(&mut session, account, at(7));

    assert!(
        session.toasts().is_empty(),
        "the next one is background again"
    );
}

#[test]
fn the_mark_ends_after_the_grace_period() {
    let mut session = Session::inbox();
    let account = first_account(&session);
    network_is(&mut session, NetworkLevel::Offline, base());
    empty_inbox(&mut session, at(2));

    engine_error(&mut session, account, at(32));

    assert!(session.toasts().is_empty());
}

#[test]
fn a_command_for_one_account_does_not_mark_another() {
    let mut session = Session::inbox();
    let other = second_account(&session);
    empty_inbox(&mut session, at(2));

    engine_error(&mut session, other, at(5));

    assert!(session.toasts().is_empty());
}

#[test]
fn sync_now_is_background_sync_and_keeps_the_filter() {
    let mut session = Session::inbox();
    let account = first_account(&session);
    let out = intent(
        &mut session,
        Intent::RunAction {
            id: "win.mail-sync-folder".into(),
        },
        at(2),
    );
    assert!(sent(&out, UiCommand::SyncFolder(the_inbox(&session))));

    engine_error(&mut session, account, at(5));

    assert!(session.toasts().is_empty());
}

#[test]
fn an_error_that_is_no_network_failure_uses_the_mark_up() {
    let mut session = Session::inbox();
    let account = first_account(&session);
    empty_inbox(&mut session, at(2));

    session.state.apply_event(
        SyncEvent::Error {
            account: Some(account),
            message: "imap: EXPUNGE failed".into(),
        },
        &at(3),
    );
    assert_eq!(session.toast_texts().len(), 1);
    let shown = session.toasts()[0].id;
    intent(&mut session, Intent::DismissToast { id: shown }, at(4));
    engine_error(&mut session, account, at(5));

    assert!(session.toasts().is_empty(), "the command had its answer");
}
