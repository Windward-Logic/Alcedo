//! The message window (task 7.8): opened by Enter or a double click, its own
//! toolbar, toasts and question, closed when its message leaves, and the main
//! window built again when something needs it (carried item 21).

use alcedo_core::{ListUnsubscribe, SyncEvent};

use super::session::Session;
use super::*;
use crate::contract::{
    ConfirmDto, MessageAction, MessageWindowDto, ReplyMode, SettingChange, ToastDto,
};
use crate::mock_extras::{CODE_MAIL_SUBJECT, ONE_CLICK_MAIL_SUBJECT};
use crate::state::desktop::PlatformCall;
use crate::state::desktop::PlatformEvent;
use crate::state::desktop::window_state::{MainWindowEvent, WindowCall};

fn extras_session() -> Session {
    let fixture = MockFixture::extras(base());
    let inbox = inbox_of(&fixture, 0).id;
    Session::new(fixture, ViewKey::Folder { id: inbox })
}

fn id_of(session: &Session, subject: &str) -> MessageId {
    session
        .ids()
        .into_iter()
        .find(|id| session.state.list.find(*id).unwrap().subject == subject)
        .unwrap_or_else(|| panic!("{subject} is listed"))
}

fn windows(session: &Session) -> Vec<MessageWindowDto> {
    session.state.snapshot(0, &base()).message_windows
}

fn window(session: &Session, id: MessageId) -> MessageWindowDto {
    windows(session)
        .into_iter()
        .find(|window| window.id == id)
        .expect("the window is open")
}

fn open_window(session: &mut Session, id: MessageId) -> Outcome {
    let out = session.apply(Intent::Message {
        id,
        action: MessageAction::OpenWindow,
    });
    session.answer();
    out
}

fn shown(out: &Outcome) -> Vec<MessageId> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::ShowMessageWindow { message, .. } => Some(*message),
            _ => None,
        })
        .collect()
}

fn closed(out: &Outcome) -> Vec<MessageId> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::CloseMessageWindow { message } => Some(*message),
            _ => None,
        })
        .collect()
}

fn window_calls(out: &Outcome) -> Vec<WindowCall> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Platform(PlatformCall::Window(call)) => Some(*call),
            _ => None,
        })
        .collect()
}

fn close_main_window(session: &mut Session) {
    session
        .state
        .platform_event(PlatformEvent::Window(MainWindowEvent::Closed), &base());
}

#[test]
fn enter_on_a_row_opens_its_message_in_a_window_marked_read() {
    let mut session = Session::inbox();
    let id = session.row(1);
    session.apply(Intent::Select {
        ids: vec![id],
        mode: SelectMode::Replace,
    });
    session
        .state
        .list
        .edit(id, |envelope| envelope.seen = false);

    let out = session.apply(Intent::RunAction {
        id: "win.mail-open-window".into(),
    });
    session.answer();

    assert_eq!(shown(&out), [id]);
    let open = window(&session, id);
    assert!(open.reader.is_some_and(|reader| reader.doc_url.is_some()));
    assert!(session.state.list.find(id).unwrap().seen);
    let labels: Vec<_> = open.toolbar.iter().map(|b| b.label.as_str()).collect();
    assert_eq!(labels, ["Compose", "Reply", "Reply All", "Forward"]);
}

#[test]
fn opening_a_message_again_brings_its_window_forward() {
    let mut session = Session::inbox();
    let id = session.row(1);
    open_window(&mut session, id);
    let again = open_window(&mut session, id);
    assert_eq!(shown(&again), [id]);
    assert!(again.commands.is_empty(), "no second reader");
    assert_eq!(windows(&session).len(), 1);
}

#[test]
fn a_window_closes_when_its_message_is_deleted_in_the_main_window() {
    let mut session = Session::inbox();
    let id = session.row(1);
    open_window(&mut session, id);
    session.apply(Intent::Select {
        ids: vec![id],
        mode: SelectMode::Replace,
    });
    let out = session.apply(Intent::Delete);
    assert_eq!(closed(&out), [id]);
    assert!(windows(&session).is_empty());
}

#[test]
fn a_window_closes_when_the_server_removes_its_message() {
    let mut session = Session::inbox();
    let id = session.row(1);
    open_window(&mut session, id);
    let out = session
        .state
        .apply_event(SyncEvent::EnvelopeRemoved { id }, &base());
    assert_eq!(closed(&out), [id]);
    assert!(windows(&session).is_empty());
}

#[test]
fn a_window_stays_when_another_message_is_deleted() {
    let mut session = Session::inbox();
    let id = session.row(1);
    open_window(&mut session, id);
    let other = session.row(2);
    session.apply(Intent::Select {
        ids: vec![other],
        mode: SelectMode::Replace,
    });
    let out = session.apply(Intent::Delete);
    assert!(closed(&out).is_empty());
    assert_eq!(windows(&session).len(), 1);
}

#[test]
fn the_close_button_closes_the_window_and_drops_its_toasts() {
    let mut session = extras_session();
    let id = id_of(&session, ONE_CLICK_MAIL_SUBJECT);
    open_window(&mut session, id);
    let mut out = Outcome::default();
    notices::say_for_message(&mut session.state, id, "About it".into(), &mut out);
    assert_eq!(session.toasts().len(), 1);

    let out = session.state.message_window_closing(id);
    assert_eq!(closed(&out), [id]);
    assert!(windows(&session).is_empty());
    assert!(session.toasts().is_empty());
    // A close for a window nobody knows still lets the desktop close it.
    let stale = session.state.message_window_closing(id);
    assert_eq!(closed(&stale), [id]);
}

#[test]
fn a_toast_about_a_message_shows_in_its_window_else_in_the_main_one() {
    let mut session = Session::inbox();
    let (with_window, without) = (session.row(1), session.row(2));
    open_window(&mut session, with_window);
    let mut out = Outcome::default();
    notices::say_for_message(
        &mut session.state,
        with_window,
        "In the window".into(),
        &mut out,
    );
    notices::say_for_message(&mut session.state, without, "In main".into(), &mut out);

    let toasts: Vec<ToastDto> = session.toasts();
    let place = |text: &str| {
        toasts
            .iter()
            .find(|toast| toast.text == text)
            .map(|toast| (toast.window, toast.message_window))
    };
    assert_eq!(place("In the window"), Some((None, Some(with_window))));
    assert_eq!(place("In main"), Some((None, None)));
}

#[test]
fn a_main_toast_raised_while_the_main_window_is_closed_is_dropped() {
    let mut session = Session::inbox();
    close_main_window(&mut session);
    let mut out = Outcome::default();
    notices::say(&mut session.state, "Nowhere to show".into(), &mut out);
    assert!(out.patches.is_empty());
    assert!(session.toasts().is_empty());

    session.state.platform_event(
        PlatformEvent::Window(MainWindowEvent::Opened {
            placing: crate::window_state::Placing::ByApp,
            window_is_dark: false,
        }),
        &base(),
    );
    notices::say(&mut session.state, "Shown".into(), &mut out);
    assert_eq!(session.toast_texts(), ["Shown"]);
}

#[test]
fn manage_snippets_with_the_main_window_closed_builds_it_again_at_composing() {
    let mut session = Session::inbox();
    close_main_window(&mut session);
    let out = session.apply(Intent::ManageSnippets);
    assert_eq!(window_calls(&out), [WindowCall::Rebuild]);
    let preferences = session
        .state
        .snapshot(0, &base())
        .preferences
        .expect("open");
    assert_eq!(preferences.tab, crate::contract::PreferencesTab::Composing);
}

#[test]
fn a_notification_click_a_second_launch_and_the_tray_rebuild_a_closed_main_window() {
    use crate::state::desktop::tray::TrayEvent;
    let mut session = Session::inbox();
    close_main_window(&mut session);
    let out = session
        .state
        .platform_event(PlatformEvent::Tray(TrayEvent::ShowWindow), &base());
    assert_eq!(window_calls(&out), [WindowCall::Rebuild]);
    let out = session.state.platform_event(
        PlatformEvent::Launch(crate::state::desktop::launch::LaunchEvent::SecondLaunch {
            args: Vec::new(),
        }),
        &base(),
    );
    assert_eq!(window_calls(&out), [WindowCall::Rebuild]);
}

#[test]
fn an_open_main_window_is_only_brought_forward() {
    let mut session = Session::inbox();
    let out = session.apply(Intent::ManageSnippets);
    assert_eq!(window_calls(&out), [WindowCall::Present]);
}

#[test]
fn a_question_in_a_window_leaves_the_main_windows_question_alone() {
    let mut session = extras_session();
    let id = id_of(&session, ONE_CLICK_MAIL_SUBJECT);
    open_window(&mut session, id);
    // The main window is asking something else.
    let mut out = Outcome::default();
    asking::ask(
        &mut session.state,
        asking::Ask::OpenLink {
            url: "https://example.com/".into(),
            named: "example".into(),
        },
        &mut out,
    );
    let main: ConfirmDto = session.question().expect("main question");

    session.apply(Intent::Message {
        id,
        action: MessageAction::Unsubscribe,
    });
    let asked = window(&session, id).confirm.expect("the window asks");
    assert!(asked.title.starts_with("Unsubscribe from"));
    assert_eq!(session.question(), Some(main), "the main question stays");

    // Answering the window's question carries it out and leaves main's.
    let accepted = session.apply(Intent::AnswerConfirm {
        id: asked.id,
        accept: true,
        date: None,
        other: false,
    });
    assert!(
        accepted
            .commands
            .iter()
            .any(|command| matches!(command, UiCommand::OneClickUnsubscribe(sent) if *sent == id))
    );
    assert!(window(&session, id).confirm.is_none());
    assert!(session.question().is_some());
    session.answer();
    let toast = session
        .toasts()
        .into_iter()
        .find(|toast| toast.text.starts_with("Unsubscribed"))
        .expect("its toast");
    assert_eq!(toast.message_window, Some(id));
}

#[test]
fn reply_from_a_window_opens_a_composer_window_not_the_main_one() {
    let mut session = Session::inbox();
    let id = session.row(1);
    open_window(&mut session, id);
    let out = session.apply(Intent::Message {
        id,
        action: MessageAction::Reply {
            mode: ReplyMode::Sender,
        },
    });
    assert_eq!(super::session::shown_windows(&out).len(), 1);
    assert!(session.state.snapshot(0, &base()).composer.is_none());
}

#[test]
fn compose_from_a_window_opens_a_composer_window() {
    let mut session = Session::inbox();
    let id = session.row(1);
    open_window(&mut session, id);
    let out = session.apply(Intent::Message {
        id,
        action: MessageAction::Compose,
    });
    assert_eq!(super::session::shown_windows(&out).len(), 1);
    assert!(session.state.snapshot(0, &base()).composer.is_none());
}

#[test]
fn copy_code_with_clean_up_from_a_window_trashes_the_message_and_closes_the_window() {
    let mut session = extras_session();
    session.apply(Intent::SetSetting {
        change: SettingChange::CleanupVerificationCodes(true),
    });
    let id = id_of(&session, CODE_MAIL_SUBJECT);
    open_window(&mut session, id);
    assert!(
        window(&session, id)
            .reader
            .and_then(|reader| reader.extras.code)
            .is_some()
    );

    let out = session.apply(Intent::Message {
        id,
        action: MessageAction::CopyCode,
    });
    assert!(
        out.commands
            .iter()
            .any(|command| matches!(command, UiCommand::DeleteMessages { ids } if ids == &[id]))
    );
    assert_eq!(closed(&out), [id]);
    assert!(windows(&session).is_empty());
    session.answer();
    // The delete's Undo shows in the main window.
    let toast = session.toasts().into_iter().next().expect("a toast");
    assert_eq!(toast.text, "Code copied. Moved to Trash.");
    assert!(toast.undo && toast.message_window.is_none());
}

#[test]
fn a_window_closes_when_its_account_is_removed_and_stays_for_another() {
    let mut session = Session::inbox();
    let id = session.row(1);
    let account = session.state.list.find(id).unwrap().account_id;
    let other = session
        .state
        .accounts
        .iter()
        .map(|account| account.id)
        .find(|other| *other != account)
        .expect("a second account");
    open_window(&mut session, id);

    let out = session
        .state
        .apply_event(SyncEvent::AccountRemoved(other), &base());
    assert!(closed(&out).is_empty());
    assert_eq!(windows(&session).len(), 1);

    let out = session
        .state
        .apply_event(SyncEvent::AccountRemoved(account), &base());
    assert_eq!(
        closed(&out),
        [id],
        "its mail left the store with the account"
    );
    assert!(windows(&session).is_empty());
}

#[test]
fn two_unsubscribe_questions_for_one_mail_send_one_request() {
    let mut session = extras_session();
    let id = id_of(&session, ONE_CLICK_MAIL_SUBJECT);
    session.apply(Intent::Select {
        ids: vec![id],
        mode: SelectMode::Replace,
    });
    session.answer();
    // One question waits in the main window, a second is asked in the mail's
    // own window; the person accepts both.
    session.apply(Intent::Message {
        id,
        action: MessageAction::Unsubscribe,
    });
    let main = session.question().expect("the main window asks").id;
    open_window(&mut session, id);
    session.apply(Intent::Message {
        id,
        action: MessageAction::Unsubscribe,
    });
    let in_window = window(&session, id).confirm.expect("the window asks").id;

    let mut requests = 0;
    for question in [in_window, main] {
        let out = session.apply(Intent::AnswerConfirm {
            id: question,
            accept: true,
            date: None,
            other: false,
        });
        requests += out
            .commands
            .iter()
            .filter(|command| matches!(command, UiCommand::OneClickUnsubscribe(_)))
            .count();
    }
    assert_eq!(requests, 1);
}

#[test]
fn a_web_unsubscribe_link_the_rules_refuse_tells_the_person_in_the_mails_window() {
    let mut session = Session::inbox();
    let id = session.row(1);
    open_window(&mut session, id);
    let mut list = ListUnsubscribe {
        https: Some("https://".into()),
        mailto: None,
        one_click: false,
    };
    session
        .state
        .window_readers
        .get_mut(&id)
        .and_then(|reader| reader.body.as_mut())
        .expect("the window's body arrived")
        .list_unsubscribe = Some(std::mem::replace(
        &mut list,
        ListUnsubscribe {
            https: None,
            mailto: None,
            one_click: false,
        },
    ));
    session.apply(Intent::Message {
        id,
        action: MessageAction::Unsubscribe,
    });
    let asked = window(&session, id).confirm.expect("the window asks");
    let out = session.apply(Intent::AnswerConfirm {
        id: asked.id,
        accept: true,
        date: None,
        other: false,
    });

    assert!(
        !out.effects
            .iter()
            .any(|effect| matches!(effect, Effect::OpenExternal { .. }))
    );
    let toast = session.toasts().into_iter().next().expect("a toast");
    assert_eq!(
        toast.text,
        "Could not unsubscribe. Try the link in the message."
    );
    assert_eq!(toast.message_window, Some(id));
}

#[test]
fn copy_code_in_a_window_says_so_there_with_the_main_window_closed() {
    let mut session = extras_session();
    let id = id_of(&session, CODE_MAIL_SUBJECT);
    open_window(&mut session, id);
    close_main_window(&mut session);
    session.apply(Intent::Message {
        id,
        action: MessageAction::CopyCode,
    });
    let toast = session.toasts().into_iter().next().expect("a toast");
    assert_eq!(toast.text, "Code copied");
    assert_eq!(toast.message_window, Some(id));
}
