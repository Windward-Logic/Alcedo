//! Messages written in windows of their own (GNOME's detached composers): Open
//! in New Window, each window's own changes, question and toasts, closing one,
//! sending from one and where Undo puts it back, and the replies "in New
//! Window".

use super::session::{Session, closed_windows, shown_windows};
use super::*;
use crate::contract::{BodyFormat, ComposerChange, ComposerDto, RecipientField, ReplyMode};

fn composer(session: &Session) -> Option<ComposerDto> {
    session.state.snapshot(0, &base()).composer
}

/// A new message in the main window, with `subject` and a line of text.
fn write(session: &mut Session, to: &str, subject: &str, text: &str) -> u32 {
    session.apply(Intent::ComposeNew { to: None });
    let id = composer(session).expect("a composer").id;
    if !to.is_empty() {
        session.apply(Intent::RecipientAdd {
            id,
            field: RecipientField::To,
            text: to.into(),
        });
    }
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::Subject {
            value: subject.into(),
        },
    });
    session.apply(Intent::ComposerBody {
        id,
        body: text.into(),
        format: BodyFormat::Plain,
    });
    id
}

/// `write`, then Open in New Window.
fn write_in_window(session: &mut Session, to: &str, subject: &str, text: &str) -> u32 {
    let id = write(session, to, subject, text);
    session.apply(Intent::PopOut { id });
    id
}

fn discard(session: &mut Session, id: u32) -> Outcome {
    session.apply(Intent::Discard { id })
}

fn window_patches(out: &Outcome) -> Vec<u32> {
    out.patches
        .iter()
        .filter_map(|kind| match kind {
            PatchKind::ComposerWindow { id, .. } => Some(*id),
            _ => None,
        })
        .collect()
}

fn main_composer_patched(out: &Outcome) -> bool {
    out.patches
        .iter()
        .any(|kind| matches!(kind, PatchKind::Composer { .. }))
}

#[test]
fn open_in_new_window_moves_the_message_as_it_is_and_the_reader_comes_back() {
    let mut session = Session::inbox();
    let id = write(&mut session, "pat@example.com", "Lunch", "See you at noon.");

    let out = session.apply(Intent::PopOut { id });

    assert!(
        composer(&session).is_none(),
        "the reader has its place back"
    );
    let window = session.window(id);
    assert_eq!(window.subject, "Lunch");
    assert_eq!(window.body, "See you at noon.");
    assert_eq!(window.to.chips[0].text, "pat@example.com");
    assert!(window.is_shown);
    assert_eq!(shown_windows(&out), [(id, "Lunch".to_string())]);
    assert!(main_composer_patched(&out) && window_patches(&out) == [id]);
}

#[test]
fn a_window_for_a_message_with_no_subject_is_named_compose() {
    let mut session = Session::inbox();
    let id = write(&mut session, "", "", "");

    let out = session.apply(Intent::PopOut { id });

    assert_eq!(shown_windows(&out), [(id, "Compose".to_string())]);
}

#[test]
fn open_in_new_window_twice_brings_the_window_forward() {
    let mut session = Session::inbox();
    let id = write_in_window(&mut session, "", "Lunch", "");

    let out = session.apply(Intent::PopOut { id });

    assert_eq!(shown_windows(&out).len(), 1);
    assert_eq!(session.windows().len(), 1);
}

#[test]
fn a_message_that_is_gone_cannot_be_popped_out() {
    let mut session = Session::inbox();
    let result = session
        .state
        .apply_intent(Intent::PopOut { id: 99 }, &base());
    assert!(matches!(result, Err(IntentError::UnknownComposer)));
}

#[test]
fn changes_in_a_window_reach_that_message_and_its_window_alone() {
    let mut session = Session::inbox();
    let popped = write_in_window(&mut session, "", "Lunch", "");
    let here = write(&mut session, "", "Budget", "");

    let out = session.apply(Intent::ComposerEdit {
        id: popped,
        change: ComposerChange::Subject {
            value: "Lunch on Friday".into(),
        },
    });
    session.apply(Intent::RecipientAdd {
        id: popped,
        field: RecipientField::To,
        text: "sam@example.com".into(),
    });

    assert_eq!(session.window(popped).subject, "Lunch on Friday");
    assert_eq!(session.window(popped).to.chips[0].text, "sam@example.com");
    let main = composer(&session).expect("the main window's message");
    assert_eq!((main.id, main.subject.as_str()), (here, "Budget"));
    assert!(main.to.chips.is_empty());
    assert!(!main_composer_patched(&out));
}

#[test]
fn discarding_an_empty_window_closes_it() {
    let mut session = Session::inbox();
    let id = write_in_window(&mut session, "", "", "");

    let out = discard(&mut session, id);

    assert_eq!(closed_windows(&out), [id]);
    assert!(session.windows().is_empty());
    assert!(session.question().is_none());
}

#[test]
fn a_window_asks_its_own_question_and_the_main_window_keeps_its_own() {
    let mut session = Session::inbox();
    let popped = write_in_window(&mut session, "", "Lunch", "See you.");
    let here = write(&mut session, "", "Budget", "Numbers.");
    discard(&mut session, here);
    let main_question = session.question().expect("the main window asks");

    discard(&mut session, popped);

    assert_eq!(
        session.question(),
        Some(main_question.clone()),
        "not replaced"
    );
    let asked = session.window(popped).confirm.expect("the window asks");
    assert_eq!(asked.title, "Discard draft?");
    assert_ne!(asked.id, main_question.id);
    assert!(composer(&session).unwrap().confirm.is_none());

    let out = session.apply(Intent::AnswerConfirm {
        id: asked.id,
        accept: true,
        date: None,
        other: false,
    });

    assert_eq!(closed_windows(&out), [popped]);
    assert!(session.windows().is_empty());
    assert_eq!(session.question(), Some(main_question), "still asked");
    assert_eq!(composer(&session).unwrap().id, here);
}

#[test]
fn keep_editing_leaves_the_window_open() {
    let mut session = Session::inbox();
    let id = write_in_window(&mut session, "", "Lunch", "See you.");
    discard(&mut session, id);
    let asked = session.window(id).confirm.unwrap();

    let out = session.apply(Intent::AnswerConfirm {
        id: asked.id,
        accept: false,
        date: None,
        other: false,
    });

    assert!(closed_windows(&out).is_empty());
    assert!(session.window(id).confirm.is_none());
}

#[test]
fn the_close_button_asks_the_page_to_discard_first() {
    let mut session = Session::inbox();
    let id = write_in_window(&mut session, "", "Lunch", "See you.");
    let before = session.window(id).close_request;

    let out = session.state.composer_window_closing(id);

    // The page sends what was just typed, then Discard, which asks.
    assert!(closed_windows(&out).is_empty());
    assert_eq!(session.window(id).close_request, before + 1);
    assert_eq!(window_patches(&out), [id]);
}

#[test]
fn a_window_with_no_message_behind_it_closes_at_once() {
    let mut session = Session::inbox();
    let out = session.state.composer_window_closing(7);
    assert_eq!(closed_windows(&out), [7]);
}

#[test]
fn a_refusal_shows_in_the_window_of_the_message() {
    let mut session = Session::inbox();
    let id = write_in_window(&mut session, "", "Lunch", "See you.");

    session.apply(Intent::Send { id });

    let toast = session
        .toasts()
        .into_iter()
        .find(|toast| toast.text == "Add at least one recipient")
        .expect("said why");
    assert_eq!(toast.window, Some(id));
}

#[test]
fn a_refusal_for_the_main_windows_message_shows_there() {
    let mut session = Session::inbox();
    let id = write(&mut session, "", "Lunch", "See you.");
    session.apply(Intent::Send { id });
    let toast = session.toasts().pop().expect("said why");
    assert_eq!(toast.window, None);
}

#[test]
fn a_windows_toasts_go_when_it_closes() {
    let mut session = Session::inbox();
    let id = write_in_window(&mut session, "", "", "");
    session.apply(Intent::Send { id });
    assert!(!session.toasts().is_empty());

    discard(&mut session, id);

    assert!(
        session
            .toasts()
            .iter()
            .all(|toast| toast.window != Some(id))
    );
}

#[test]
fn sending_from_a_window_closes_it_and_undo_brings_it_back_in_a_window() {
    let mut session = Session::inbox();
    session.state.settings.send_delay_seconds = 10;
    let id = write_in_window(&mut session, "pat@example.com", "Lunch", "See you.");

    let out = session.apply(Intent::Send { id });

    assert_eq!(closed_windows(&out), [id], "closed once queued, as GNOME's");
    assert!(session.windows().is_empty());
    let countdown = session
        .toasts()
        .into_iter()
        .find(|toast| toast.undo)
        .expect("the countdown, in the main window");
    assert_eq!(countdown.window, None);

    let out = session.apply(Intent::UndoToast { id: countdown.id });

    assert_eq!(shown_windows(&out), [(id, "Lunch".to_string())]);
    assert_eq!(session.window(id).body, "See you.");
    assert!(
        composer(&session).is_none(),
        "the main window's place stays free"
    );
}

#[test]
fn undo_puts_a_message_back_in_a_window_when_another_is_being_written_here() {
    let mut session = Session::inbox();
    session.state.settings.send_delay_seconds = 10;
    let sent = write(&mut session, "pat@example.com", "Lunch", "See you.");
    session.apply(Intent::Send { id: sent });
    let countdown = session.toasts().into_iter().find(|t| t.undo).unwrap();
    let meanwhile = write(&mut session, "", "Budget", "Numbers.");

    let out = session.apply(Intent::UndoToast { id: countdown.id });

    assert_eq!(composer(&session).unwrap().id, meanwhile, "left as it is");
    assert_eq!(shown_windows(&out), [(sent, "Lunch".to_string())]);
    assert!(
        !session
            .toast_texts()
            .iter()
            .any(|text| text.contains("saved to Drafts")),
        "nothing had to be put away"
    );
}

#[test]
fn undo_puts_a_message_back_here_when_the_place_is_free() {
    let mut session = Session::inbox();
    session.state.settings.send_delay_seconds = 10;
    let sent = write(&mut session, "pat@example.com", "Lunch", "See you.");
    session.apply(Intent::Send { id: sent });
    let countdown = session.toasts().into_iter().find(|t| t.undo).unwrap();

    let out = session.apply(Intent::UndoToast { id: countdown.id });

    assert!(shown_windows(&out).is_empty());
    assert_eq!(composer(&session).unwrap().id, sent);
}

#[test]
fn a_failed_send_from_a_window_comes_back_in_a_window() {
    let mut session = Session::inbox();
    let id = write_in_window(&mut session, "pat@fail.example", "Lunch", "See you.");
    session.apply(Intent::Send { id });

    let answers = session.answer();

    let reopened: Vec<(u32, String)> = answers.iter().flat_map(shown_windows).collect();
    assert_eq!(reopened, [(id, "Lunch".to_string())]);
    assert!(composer(&session).is_none());
}

/// The first row's body, which a reply quotes, has come.
fn reading(session: &mut Session) -> MessageId {
    session.answer();
    session.row(0)
}

#[test]
fn reply_in_new_window_leaves_the_message_being_written_alone() {
    let mut session = Session::inbox();
    let message = reading(&mut session);
    let here = write(&mut session, "", "Budget", "Numbers.");

    let out = session.apply(Intent::ReplyInWindow {
        id: message,
        mode: ReplyMode::Sender,
    });

    assert!(session.question().is_none(), "nothing to ask about");
    assert_eq!(composer(&session).unwrap().id, here);
    let [reply] = session.windows().try_into().expect("one window");
    assert!(reply.subject.starts_with("Re: "));
    assert_eq!(shown_windows(&out), [(reply.id, reply.subject.clone())]);
}

#[test]
fn reply_over_the_message_being_written_still_asks() {
    let mut session = Session::inbox();
    let message = reading(&mut session);
    write(&mut session, "", "Budget", "Numbers.");

    session.apply(Intent::Reply {
        id: message,
        mode: ReplyMode::Sender,
    });

    assert_eq!(session.question().unwrap().title, "Discard draft?");
    assert!(session.windows().is_empty());
}

#[test]
fn forward_in_new_window_opens_one() {
    let mut session = Session::inbox();
    let message = reading(&mut session);

    let out = session.apply(Intent::ForwardInWindow { id: message });

    let [forward] = session.windows().try_into().expect("one window");
    assert!(forward.subject.starts_with("Fwd: "));
    assert_eq!(shown_windows(&out).len(), 1);
    assert!(composer(&session).is_none());
}

#[test]
fn a_reply_in_a_window_asked_before_the_body_came_opens_when_it_does() {
    let mut session = Session::inbox();
    // A different row: its body is still to come.
    let message = session.row(1);
    session.apply(click(message));
    session.apply(Intent::ReplyInWindow {
        id: message,
        mode: ReplyMode::All,
    });
    assert!(session.windows().is_empty());

    let answers = session.answer();

    assert_eq!(answers.iter().flat_map(shown_windows).count(), 1);
    let [reply] = session.windows().try_into().expect("one window");
    assert!(reply.body.contains("> "), "quoted: {}", reply.body);
}

fn menu_items(session: &Session) -> Vec<(String, String)> {
    session
        .state
        .snapshot(0, &base())
        .menu
        .expect("a menu")
        .items()
        .map(|item| (item.action.clone(), item.label.clone()))
        .collect()
}

#[test]
fn a_rows_menu_answers_in_a_window_under_gnomes_names() {
    let mut session = Session::inbox();
    let row = session.row(3);
    session.apply(Intent::OpenRowMenu { id: row });

    let items = menu_items(&session);
    let replies: Vec<(&str, &str)> = items[..3]
        .iter()
        .map(|(action, label)| (action.as_str(), label.as_str()))
        .collect();
    assert_eq!(
        replies,
        [
            ("win.mail-reply-window", "Reply"),
            ("win.mail-reply-all-window", "Reply All"),
            ("win.mail-forward-window", "Forward"),
        ]
    );
    session.answer();

    session.apply(Intent::RunAction {
        id: "win.mail-forward-window".into(),
    });

    let subject = session.state.list.find(row).unwrap().subject.clone();
    let [forward] = session.windows().try_into().expect("a window");
    assert_eq!(forward.subject, format!("Fwd: {subject}"));
}

#[test]
fn the_forward_buttons_menu_offers_a_new_window() {
    let mut session = Session::inbox();
    session.apply(Intent::OpenForwardMenu);
    assert_eq!(
        menu_items(&session),
        [(
            "win.mail-forward-window".to_string(),
            "Forward in New Window".to_string()
        )]
    );
}

#[test]
fn a_window_whose_account_goes_moves_to_another() {
    let mut session = Session::inbox();
    let id = write_in_window(&mut session, "", "Lunch", "See you.");
    let bea = session.state.accounts[1].id;
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::Account { account: bea },
    });
    assert_eq!(session.window(id).account, bea);

    let out = session
        .state
        .apply_event(SyncEvent::AccountRemoved(bea), &base());

    assert_ne!(
        session.window(id).account,
        bea,
        "moved to an account that exists"
    );
    assert_eq!(session.window(id).subject, "Lunch");
    assert!(window_patches(&out).contains(&id));
}

#[test]
fn a_warning_about_a_windows_attachment_shows_in_that_window() {
    let mut session = Session::inbox();
    let id = write_in_window(&mut session, "", "Lunch", "");

    session.apply(Intent::PastedImageTooLarge { id });

    let warning = session.toasts().pop().expect("a warning");
    assert_eq!(warning.window, Some(id));
}

// --- the notice while read receipts or the tracking pixel are on (5.15) ---

fn notice_in_window(session: &Session, id: u32) -> Option<String> {
    session
        .state
        .snapshot(0, &base())
        .windows
        .into_iter()
        .find(|window| window.id == id)
        .and_then(|window| window.disclosure)
}

fn change(session: &mut Session, change: crate::contract::SettingChange) -> Outcome {
    session.apply(Intent::SetSetting { change })
}

#[test]
fn the_notice_follows_the_two_switches_in_the_message_and_in_a_window() {
    use crate::contract::SettingChange;
    const RECEIPT: &str = "Recipients may be notified when this is read.";
    const PIXEL: &str = "A tracking image will be inserted.";
    let mut session = Session::inbox();
    let in_window = write_in_window(&mut session, "sam@example.com", "Dinner", "Eight.");
    // A message in the main window too, beside the one in its own window.
    write(&mut session, "kim@example.com", "Coffee", "Nine.");
    let notice_inline = |session: &Session| composer(session).and_then(|c| c.disclosure);

    assert_eq!(notice_inline(&session), None);
    assert_eq!(notice_in_window(&session, in_window), None);

    let out = change(&mut session, SettingChange::RequestMdn(true));
    assert!(main_composer_patched(&out) && window_patches(&out) == [in_window]);
    assert_eq!(notice_inline(&session).as_deref(), Some(RECEIPT));
    assert_eq!(
        notice_in_window(&session, in_window).as_deref(),
        Some(RECEIPT)
    );

    change(&mut session, SettingChange::InsertTrackingPixel(true));
    let both = format!("{RECEIPT} {PIXEL}");
    assert_eq!(notice_inline(&session).as_deref(), Some(both.as_str()));
    assert_eq!(
        notice_in_window(&session, in_window).as_deref(),
        Some(both.as_str())
    );

    change(&mut session, SettingChange::RequestMdn(false));
    assert_eq!(notice_inline(&session).as_deref(), Some(PIXEL));
    change(&mut session, SettingChange::InsertTrackingPixel(false));
    assert_eq!(notice_inline(&session), None);
    assert_eq!(notice_in_window(&session, in_window), None);
}
