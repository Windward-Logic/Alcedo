//! A message open in a window of its own has a reader of its own, keyed by the
//! message, and the main reader goes on as before.

use super::session::Session;
use super::*;

/// The second row's message, opened in a window beside the main reader.
fn open_second_in_a_window(session: &mut Session) -> MessageId {
    let second = session.row(1);
    let mut out = Outcome::default();
    message_windows::open_reader(&mut session.state, second, &mut out);
    session.unsent.extend(out.commands);
    session.answer();
    second
}

#[test]
fn a_window_reader_gets_its_own_body_and_the_main_reader_is_not_disturbed() {
    let mut session = Session::inbox();
    let main = session.row(0);
    let main_before = session.state.reader_dto(&base()).expect("main reader");

    let second = open_second_in_a_window(&mut session);

    let window = session
        .state
        .reader_dto_for(second, &base())
        .expect("window reader");
    assert!(window.doc_url.is_some(), "the window's body arrived");
    assert_ne!(window.doc_url, main_before.doc_url);
    assert_eq!(session.state.reader_dto(&base()), Some(main_before));
    assert_eq!(session.state.open_id(), Some(main));
}

#[test]
fn a_body_for_a_message_nobody_shows_is_dropped() {
    let mut session = Session::inbox();
    let third = session.row(2);
    session.apply(Intent::Select {
        ids: vec![third],
        mode: SelectMode::Replace,
    });
    session.state.reader = None;
    let mut out = Outcome::default();
    out.commands.push(UiCommand::PrefetchMessage(third));
    session.unsent.extend(out.commands);
    session.answer();
    assert!(session.state.reader_dto_for(third, &base()).is_none());
    assert!(session.state.reader_of(third).is_none());
}

#[test]
fn a_changed_look_prepares_every_open_reader_again() {
    let mut session = Session::inbox();
    let second = open_second_in_a_window(&mut session);
    let before = session.state.reader_dto_for(second, &base()).unwrap();
    let main_before = session.state.reader_dto(&base()).unwrap();

    session.state.system_dark = !session.state.system_dark;
    let mut out = Outcome::default();
    session.state.refresh_document(&base(), &mut out);

    let stored: Vec<MessageId> = out
        .effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::StoreDocument { message, .. } => Some(*message),
            _ => None,
        })
        .collect();
    assert!(stored.contains(&second), "the window's document is new");
    let after = session.state.reader_dto_for(second, &base()).unwrap();
    assert_ne!(after.doc_url, before.doc_url);
    assert_ne!(
        session.state.reader_dto(&base()).unwrap().doc_url,
        main_before.doc_url
    );
}

#[test]
fn a_window_reader_is_in_the_snapshot_and_its_body_makes_a_patch() {
    let mut session = Session::inbox();
    let second = session.row(1);
    let mut out = Outcome::default();
    message_windows::open_reader(&mut session.state, second, &mut out);
    session.unsent.extend(out.commands);
    let patched: Vec<MessageId> = session
        .answer()
        .iter()
        .flat_map(|outcome| outcome.patches.iter())
        .filter_map(|patch| match patch {
            PatchKind::MessageWindow { id, window } => window.as_ref().map(|_| *id),
            _ => None,
        })
        .collect();
    assert!(patched.contains(&second));

    let windows = session.state.snapshot(0, &base()).message_windows;
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].id, second);
    assert!(
        windows[0]
            .reader
            .as_ref()
            .is_some_and(|r| r.doc_url.is_some())
    );
}

#[test]
fn the_window_buttons_wait_for_their_task() {
    let mut session = Session::inbox();
    let id = session.row(0);
    let refused = session.state.apply_intent(
        Intent::Message {
            id,
            action: crate::contract::MessageAction::OpenWindow,
        },
        &base(),
    );
    assert!(matches!(refused, Err(IntentError::NotYet { .. })));
}
