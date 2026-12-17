//! The "Message Source" dialog (task 7.4): the bytes come from the engine
//! when asked, a viewer gets its own key, and closing it drops both. The
//! desktop's `/raw/` route reads [`AppState::raw_sources`]; its own tests
//! are in `desktop/src-tauri/app/src/protocol.rs`.

use super::session::Session;
use super::*;
use crate::contract::{MessageAction, PatchKind, SourceViewerDto};
use crate::state::message_windows;

fn opened() -> (Session, MessageId) {
    let mut session = Session::inbox();
    let id = session.row(0);
    session.apply(click(id));
    session.answer();
    (session, id)
}

fn act(session: &mut Session, id: MessageId, action: MessageAction) -> Outcome {
    session.apply(Intent::Message { id, action })
}

fn fetches(out: &Outcome) -> Vec<MessageId> {
    out.commands
        .iter()
        .filter_map(|command| match command {
            UiCommand::FetchRawMessage(id) => Some(*id),
            _ => None,
        })
        .collect()
}

fn viewer(session: &Session) -> Option<Box<SourceViewerDto>> {
    session.state.snapshot(0, &base()).source_viewer
}

fn saves(outcomes: &[Outcome]) -> Vec<(String, Vec<u8>)> {
    outcomes
        .iter()
        .flat_map(|out| &out.effects)
        .filter_map(|effect| match effect {
            Effect::SaveRawSource { file_name, bytes } => {
                Some((file_name.clone(), bytes.as_bytes().to_vec()))
            }
            _ => None,
        })
        .collect()
}

/// The key on a viewer's address.
fn key_of(viewer: &SourceViewerDto) -> String {
    let url = viewer.frame_url.as_deref().expect("an address");
    url.split_once("?k=").expect("a key").1.to_string()
}

#[test]
fn view_source_asks_the_engine_and_opens_when_the_bytes_come() {
    let (mut session, id) = opened();
    let out = act(&mut session, id, MessageAction::ViewSource);
    assert_eq!(fetches(&out), [id]);
    assert!(viewer(&session).is_none(), "GNOME opens it with the bytes");

    let outcomes = session.answer();
    let patched = outcomes.iter().flat_map(|out| &out.patches).any(
        |patch| matches!(patch, PatchKind::SourceViewer { viewer: Some(v) } if v.message == id),
    );
    assert!(patched);
    let viewer = viewer(&session).expect("the viewer");
    assert_eq!(viewer.title, "Message Source");
    assert_eq!(viewer.save_label, "Save to File…");
    assert!(viewer.can_save);
    let key = key_of(&viewer);
    assert_eq!(
        viewer.frame_url.as_deref(),
        Some(format!("alcedo-mail://localhost/raw/{}?k={key}", id.0).as_str())
    );
    assert_eq!(key.len(), 32);
    assert!(
        key.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );

    let sources = session.state.raw_sources(id);
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].0, key);
    let raw = String::from_utf8_lossy(sources[0].1);
    assert!(raw.contains("Subject: "), "the engine's bytes: {raw}");
}

#[test]
fn closing_the_viewer_drops_its_bytes_and_key() {
    let (mut session, id) = opened();
    act(&mut session, id, MessageAction::ViewSource);
    session.answer();
    let out = act(&mut session, id, MessageAction::CloseSource);
    assert!(
        out.patches
            .iter()
            .any(|patch| matches!(patch, PatchKind::SourceViewer { viewer: None }))
    );
    assert!(viewer(&session).is_none());
    assert!(session.state.raw_sources(id).is_empty());
    let again = act(&mut session, id, MessageAction::CloseSource);
    assert!(again.patches.is_empty(), "nothing open, nothing to say");
}

#[test]
fn each_viewer_has_its_own_key() {
    let (mut session, id) = opened();
    act(&mut session, id, MessageAction::ViewSource);
    session.answer();
    let first = key_of(&viewer(&session).unwrap());
    act(&mut session, id, MessageAction::CloseSource);
    act(&mut session, id, MessageAction::ViewSource);
    session.answer();
    let second = key_of(&viewer(&session).unwrap());
    assert_ne!(first, second, "an old address must not open the new one");
    assert_eq!(session.state.raw_sources(id).len(), 1);
}

#[test]
fn save_from_the_viewer_writes_the_bytes_it_shows_under_the_subject() {
    let (mut session, id) = opened();
    act(&mut session, id, MessageAction::ViewSource);
    session.answer();
    let shown = session.state.raw_sources(id)[0].1.to_vec();
    let subject = session.state.list.find(id).unwrap().subject.clone();
    let out = act(&mut session, id, MessageAction::SaveSource);
    assert!(fetches(&out).is_empty(), "the bytes are here");
    let saved = saves(&[out]);
    assert_eq!(saved.len(), 1);
    assert_eq!(
        saved[0].0,
        crate::attachment_save::suggested_eml_filename(&subject)
    );
    assert!(saved[0].0.ends_with(".eml"));
    assert_eq!(saved[0].1, shown);
}

#[test]
fn save_from_the_menu_fetches_saves_and_keeps_nothing() {
    let (mut session, id) = opened();
    let out = act(&mut session, id, MessageAction::SaveSource);
    assert_eq!(fetches(&out), [id]);
    let outcomes = session.answer();
    let saved = saves(&outcomes);
    assert_eq!(saved.len(), 1);
    assert!(!saved[0].1.is_empty());
    assert!(viewer(&session).is_none(), "a save opens no viewer");
    assert!(
        session.state.raw_sources(id).is_empty(),
        "and no address serves it"
    );
}

#[test]
fn a_fetch_that_never_answered_can_be_asked_again() {
    let (mut session, id) = opened();
    act(&mut session, id, MessageAction::ViewSource);
    // The engine could not fetch it: only its generic error comes.
    session.unsent.clear();
    let again = act(&mut session, id, MessageAction::ViewSource);
    assert_eq!(fetches(&again), [id], "a press tries again");
    session.answer();
    assert!(viewer(&session).is_some());
    assert_eq!(
        session.state.raw_sources(id).len(),
        1,
        "one viewer, one key"
    );
}

#[test]
fn bytes_for_a_message_no_longer_shown_open_nothing() {
    let (mut session, id) = opened();
    act(&mut session, id, MessageAction::ViewSource);
    act(&mut session, id, MessageAction::SaveSource);
    let held = std::mem::take(&mut session.unsent);
    let other = session.row(1);
    session.apply(click(other));
    session.answer();
    session.unsent = held;
    let outcomes = session.answer();
    assert!(viewer(&session).is_none());
    assert!(session.state.raw_sources(id).is_empty());
    assert!(
        saves(&outcomes).is_empty(),
        "nor a save dialog over another mail"
    );
}

#[test]
fn bytes_nobody_asked_for_are_dropped() {
    let (mut session, id) = opened();
    let out = session.state.apply_event(
        SyncEvent::RawMessageReady {
            id,
            raw: b"Subject: stray\r\n\r\n".to_vec(),
        },
        &base(),
    );
    assert!(out.patches.is_empty() && out.effects.is_empty());
    assert!(session.state.raw_sources(id).is_empty());
}

#[test]
fn source_actions_need_the_message_on_screen() {
    let (mut session, id) = opened();
    let other = session.row(1);
    assert_ne!(other, id);
    for action in [MessageAction::ViewSource, MessageAction::SaveSource] {
        let refused = session.state.apply_intent(
            Intent::Message {
                id: other,
                action: action.clone(),
            },
            &base(),
        );
        assert_eq!(
            refused.err(),
            Some(IntentError::UnknownMessage),
            "{action:?}"
        );
    }
}

#[test]
fn the_options_menu_offers_view_source_and_save() {
    let (session, _) = opened();
    let options = session
        .state
        .reader_dto(&base())
        .expect("a reader")
        .extras
        .options;
    let items: Vec<_> = options
        .iter()
        .map(|item| (item.label.as_str(), item.is_enabled, item.action.clone()))
        .collect();
    assert_eq!(
        items,
        [
            ("View Source", true, MessageAction::ViewSource),
            ("Save to File…", true, MessageAction::SaveSource),
        ]
    );
}

#[test]
fn a_message_windows_viewer_is_its_own() {
    let (mut session, main) = opened();
    let other = session.row(1);
    let mut out = Outcome::default();
    message_windows::open_reader(&mut session.state, other, &mut out);
    session.unsent.extend(out.commands);
    session.answer();

    act(&mut session, other, MessageAction::ViewSource);
    let outcomes = session.answer();
    let window_patch = outcomes.iter().flat_map(|out| &out.patches).any(|patch| {
        matches!(
            patch,
            PatchKind::MessageWindow { id, window: Some(window) }
                if *id == other && window.source_viewer.is_some()
        )
    });
    assert!(window_patch, "the window's dialog, not the main one");
    assert!(viewer(&session).is_none());
    assert_eq!(session.state.raw_sources(other).len(), 1);
    assert!(session.state.raw_sources(main).is_empty());

    act(&mut session, other, MessageAction::CloseSource);
    assert!(session.state.raw_sources(other).is_empty());
}

#[test]
fn the_bytes_never_show_in_debug_output() {
    let (mut session, id) = opened();
    act(&mut session, id, MessageAction::SaveSource);
    let outcomes = session.answer();
    let shown = format!("{outcomes:?}");
    assert!(shown.contains("RawBytes("), "{shown}");
    assert!(!shown.contains("Subject: "), "mail must not reach logs");
}

#[test]
fn closing_a_message_window_drops_its_viewers_bytes_and_key() {
    let (mut session, _) = opened();
    let other = session.row(1);
    for close_by_message_leaving in [false, true] {
        let mut out = Outcome::default();
        message_windows::open_reader(&mut session.state, other, &mut out);
        session.unsent.extend(out.commands);
        session.answer();
        act(&mut session, other, MessageAction::ViewSource);
        session.answer();
        assert_eq!(session.state.raw_sources(other).len(), 1);

        if close_by_message_leaving {
            let mut out = Outcome::default();
            message_windows::messages_left(&mut session.state, [&other], &mut out);
        } else {
            session.state.message_window_closing(other);
        }
        assert!(
            session.state.raw_sources(other).is_empty(),
            "the address answers nothing once its window is gone"
        );

        let mut out = Outcome::default();
        message_windows::open_reader(&mut session.state, other, &mut out);
        let window = session
            .state
            .snapshot(0, &base())
            .message_windows
            .into_iter()
            .find(|window| window.id == other)
            .expect("the window open again");
        assert!(window.source_viewer.is_none(), "no old dialog in it");
        session.state.message_window_closing(other);
    }
}
