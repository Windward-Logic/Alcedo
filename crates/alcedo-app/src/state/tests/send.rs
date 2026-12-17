//! Sending: the checks first, the delay with its Undo, the engine's answer,
//! and the sends a crash left. Phase 2's lesson: each is tried where two
//! features meet (another account's error, a second send, a delete with its
//! own Undo, a view or search change, an Undo that comes too late).

use alcedo_core::{ComposeDraft, QueuedSend, QueuedSendId, SendState, SpecialUse};

use super::session::{Session, select_rows, shown_windows};
use super::*;
use crate::attachment_reader::{FileRead, ReadFile};
use crate::contract::{
    BodyFormat, ComposerChange, ComposerDto, LogEntryDto, LogOutcome, RecipientField, ToastDto,
};

const ADA: usize = 0;
const BEA: usize = 1;

fn composer(session: &Session) -> Option<ComposerDto> {
    session.state.snapshot(0, &base()).composer
}

fn open(session: &Session) -> ComposerDto {
    composer(session).expect("a composer")
}

fn with_delay(seconds: u8) -> Session {
    let mut session = Session::inbox();
    session.state.settings.send_delay_seconds = seconds;
    session
}

/// A new message to `to`, with a subject and a line of text.
fn write(session: &mut Session, to: &str, subject: &str, text: &str) -> u32 {
    session.apply(Intent::ComposeNew { to: None });
    let id = open(session).id;
    session.apply(Intent::RecipientAdd {
        id,
        field: RecipientField::To,
        text: to.into(),
    });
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

fn attach(session: &mut Session, id: u32, name: &str, bytes: &[u8]) {
    let files: Vec<FileRead> = vec![Ok(ReadFile {
        name: name.into(),
        bytes: bytes.to_vec(),
    })];
    let out = session.state.files_read(id, false, files);
    session.unsent.extend(out.commands.iter().cloned());
}

/// The delay the state asked its owner for.
fn hold(out: &Outcome) -> Option<(u32, u32)> {
    out.effects.iter().find_map(|effect| match effect {
        Effect::HoldSend { send, seconds } => Some((*send, *seconds)),
        _ => None,
    })
}

fn sends(out: &Outcome) -> Vec<ComposeDraft> {
    out.commands
        .iter()
        .filter_map(|command| match command {
            UiCommand::Send(draft) => Some(draft.clone()),
            _ => None,
        })
        .collect()
}

fn persisted(out: &Outcome) -> Option<QueuedSendId> {
    out.commands.iter().find_map(|command| match command {
        UiCommand::PersistQueuedSend { id, .. } => Some(*id),
        _ => None,
    })
}

fn forgets(out: &Outcome) -> Vec<QueuedSendId> {
    out.commands
        .iter()
        .filter_map(|command| match command {
            UiCommand::ForgetQueuedSend { id } => Some(*id),
            _ => None,
        })
        .collect()
}

/// The countdown, or the "Sending…" that follows it.
fn send_toast(session: &Session) -> Option<ToastDto> {
    session
        .toasts()
        .into_iter()
        .find(|toast| toast.text.starts_with("Sending in") || toast.text == "Sending…")
}

/// Press Send on `id` and hand the result's commands to the engine (which
/// answers at the next `answer`).
fn press_send(session: &mut Session, id: u32) -> Outcome {
    session.apply(Intent::Send { id })
}

/// End the delay of the send `token`, as the owner's timer does.
fn delay_over(session: &mut Session, token: u32) -> Outcome {
    let out = session.state.send_delay_elapsed(token);
    session.unsent.extend(out.commands.iter().cloned());
    out
}

fn undo_toast(session: &mut Session, toast: &ToastDto) -> Outcome {
    session.apply(Intent::UndoToast { id: toast.id })
}

fn log(session: &mut Session) -> Vec<LogEntryDto> {
    session.apply(Intent::OpenActivityLog);
    session
        .state
        .snapshot(0, &base())
        .activity
        .expect("the log is open")
        .entries
}

fn account_email(session: &Session, index: usize) -> String {
    session.state.accounts[index].email.clone()
}

// --- the delay and its Undo ---

#[test]
fn a_send_with_a_delay_is_held_with_undo_then_goes_when_the_delay_ends() {
    let mut session = with_delay(5);
    let id = write(&mut session, "pat@example.com", "Lunch", "See you at noon.");

    let out = press_send(&mut session, id);

    assert!(
        composer(&session).is_none(),
        "the message leaves the screen"
    );
    assert!(persisted(&out).is_some(), "kept for a crash");
    assert!(sends(&out).is_empty(), "nothing goes during the delay");
    assert!(
        out.effects
            .iter()
            .any(|e| matches!(e, Effect::ClearLocalDraft { composer } if *composer == id))
    );
    let (token, seconds) = hold(&out).expect("a delay");
    assert_eq!(seconds, 5);
    let toast = send_toast(&session).expect("the countdown");
    assert_eq!(toast.text, "Sending in 5 seconds");
    assert!(toast.undo);
    assert_eq!(toast.undo_label, "Undo");
    assert_eq!(toast.timeout_ms, None, "it stays while Undo is possible");
    session.answer();

    let out = delay_over(&mut session, token);
    let sent = sends(&out);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].subject, "Lunch");
    assert_eq!(sent[0].to, ["pat@example.com"]);
    let toast = send_toast(&session).expect("progress");
    assert_eq!(toast.text, "Sending…");
    assert!(!toast.undo);

    let answers = session.answer();
    let forgot: Vec<QueuedSendId> = answers.iter().flat_map(forgets).collect();
    assert_eq!(forgot.len(), 1, "the queued copy is forgotten once sent");
    let email = account_email(&session, ADA);
    assert!(
        session
            .toast_texts()
            .contains(&format!("Message sent from {email}"))
    );
    assert!(send_toast(&session).is_none());
    assert!(
        log(&mut session)
            .iter()
            .any(|entry| entry.title.ends_with("Message sent")
                && entry.outcome == LogOutcome::Success
                && entry.detail.contains("Lunch"))
    );
}

#[test]
fn without_a_delay_the_message_goes_at_once() {
    let mut session = with_delay(0);
    let id = write(&mut session, "pat@example.com", "Lunch", "See you.");

    let out = press_send(&mut session, id);

    assert!(hold(&out).is_none());
    assert_eq!(sends(&out).len(), 1);
    let queued = persisted(&out).expect("kept for a crash");
    let answers = session.answer();
    // The state forgets the queued copy when the engine says it is sent.
    let forgot: Vec<QueuedSendId> = answers.iter().flat_map(forgets).collect();
    assert_eq!(forgot, [queued]);
}

#[test]
fn undo_within_the_delay_brings_the_message_back_intact_and_sends_nothing() {
    let mut session = with_delay(10);
    let id = write(
        &mut session,
        "Pat <pat@example.com>",
        "Lunch",
        "See you at noon.",
    );
    session.apply(Intent::RecipientAdd {
        id,
        field: RecipientField::Cc,
        text: "sam@example.com".into(),
    });
    attach(&mut session, id, "report.pdf", b"%PDF-1.4 notes");
    let before = open(&session);

    let out = press_send(&mut session, id);
    let queued = persisted(&out).unwrap();
    let (token, _) = hold(&out).unwrap();
    let toast = send_toast(&session).unwrap();
    let out = undo_toast(&mut session, &toast);

    assert_eq!(forgets(&out), [queued]);
    let back = open(&session);
    assert!(back.is_shown);
    assert_eq!(back.id, before.id, "the same message, not a copy");
    assert_eq!(back.to, before.to);
    assert_eq!(back.cc, before.cc);
    assert_eq!(back.subject, before.subject);
    assert_eq!(back.body, before.body);
    assert_eq!(back.format, before.format);
    assert_eq!(back.attachments, before.attachments);
    assert_eq!(back.from, before.from);
    assert!(
        session
            .toast_texts()
            .contains(&"Sending canceled — message kept as a draft".to_string())
    );
    assert!(send_toast(&session).is_none());
    // Its file on this computer is written again.
    assert!(
        out.effects
            .iter()
            .any(|e| matches!(e, Effect::AutosaveSoon { composer } if *composer == id))
    );

    // The delay's end, arriving late, sends nothing.
    let out = delay_over(&mut session, token);
    assert!(sends(&out).is_empty());
    assert!(composer(&session).is_some_and(|c| c.is_shown));
}

/// Whether `out` hands the file of message `id` to the store now.
fn writes_file_now(out: &Outcome, id: u32) -> bool {
    out.effects
        .iter()
        .any(|e| matches!(e, Effect::SaveLocalDraft { composer, .. } if *composer == id))
}

#[test]
fn a_message_taken_back_or_refused_is_on_this_computer_again_at_once() {
    // Its queued copy is forgotten at that moment, and its file went when it
    // was queued: a crash before the next pause must not lose it.
    let mut session = with_delay(10);
    let id = write(&mut session, "pat@example.com", "Lunch", "See you.");
    press_send(&mut session, id);
    let toast = send_toast(&session).unwrap();

    let out = undo_toast(&mut session, &toast);

    assert!(!forgets(&out).is_empty());
    assert!(
        writes_file_now(&out, id),
        "the file comes back with the Undo"
    );

    let mut session = with_delay(0);
    let id = write(&mut session, "pat@fail.example", "Lunch", "See you.");
    press_send(&mut session, id);

    let answers = session.answer();

    assert!(
        answers.iter().any(|out| writes_file_now(out, id)),
        "the file comes back with the refusal"
    );
}

#[test]
fn undo_after_the_delay_has_run_out_does_nothing() {
    let mut session = with_delay(5);
    let id = write(&mut session, "pat@example.com", "Lunch", "See you.");
    let out = press_send(&mut session, id);
    let (token, _) = hold(&out).unwrap();
    let countdown = send_toast(&session).unwrap();
    delay_over(&mut session, token);

    // A click on the countdown's Undo that reaches Rust after the delay.
    let out = undo_toast(&mut session, &countdown);

    assert!(forgets(&out).is_empty());
    assert!(composer(&session).is_none());
    assert_eq!(send_toast(&session).unwrap().text, "Sending…");
    // And the keyboard's Undo is about deletes and moves, not this.
    let out = session.apply(Intent::Undo);
    assert!(out.commands.is_empty());
    assert!(composer(&session).is_none());
    session.answer();
    assert!(composer(&session).is_none(), "the message went");
}

#[test]
fn closing_the_countdown_only_hides_it() {
    let mut session = with_delay(5);
    let id = write(&mut session, "pat@example.com", "Lunch", "See you.");
    let out = press_send(&mut session, id);
    let (token, _) = hold(&out).unwrap();
    let toast = send_toast(&session).unwrap();

    session.apply(Intent::DismissToast { id: toast.id });

    assert!(send_toast(&session).is_none());
    assert_eq!(sends(&delay_over(&mut session, token)).len(), 1);
}

// --- where two features meet ---

#[test]
fn another_accounts_error_during_the_delay_leaves_the_send_alone() {
    let mut session = with_delay(5);
    let id = write(&mut session, "pat@example.com", "Lunch", "See you.");
    let out = press_send(&mut session, id);
    let (token, _) = hold(&out).unwrap();
    session.answer();
    let other = session.state.accounts[BEA].id;

    session.state.apply_event(
        SyncEvent::Error {
            account: Some(other),
            message: "connection refused".into(),
        },
        &base(),
    );
    // Progress that is not about a send of ours (nothing is with the engine).
    session.state.apply_event(
        SyncEvent::SendProgress {
            id: MessageId(0),
            state: SendState::Failed("not ours".into()),
        },
        &base(),
    );

    assert!(composer(&session).is_none(), "nothing was put back");
    assert!(send_toast(&session).is_some_and(|toast| toast.undo));
    assert!(
        !session
            .toast_texts()
            .iter()
            .any(|text| text.contains("not ours"))
    );
    assert_eq!(sends(&delay_over(&mut session, token)).len(), 1);
    session.answer();
    let email = account_email(&session, ADA);
    assert!(
        session
            .toast_texts()
            .contains(&format!("Message sent from {email}"))
    );
}

#[test]
fn a_second_send_during_the_delay_is_refused_and_each_undo_keeps_to_its_own() {
    let mut session = with_delay(10);
    let first = write(&mut session, "pat@example.com", "Lunch", "See you.");
    let out = press_send(&mut session, first);
    let (token, _) = hold(&out).unwrap();
    let countdown = send_toast(&session).unwrap();
    let second = write(
        &mut session,
        "sam@example.com",
        "Budget",
        "Numbers attached below.",
    );

    let out = press_send(&mut session, second);

    assert!(persisted(&out).is_none() && sends(&out).is_empty());
    assert!(
        session
            .toast_texts()
            .contains(&"A message is already sending".to_string())
    );
    assert_eq!(open(&session).id, second, "the second stays open");
    assert_eq!(open(&session).subject, "Budget");

    // As in GNOME, the first's Undo brings it back in a window of its own,
    // beside the second, which stays where it is.
    let out = undo_toast(&mut session, &countdown);
    assert_eq!(open(&session).id, second);
    assert_eq!(open(&session).subject, "Budget");
    assert_eq!(shown_windows(&out), [(first, "Lunch".to_string())]);
    assert_eq!(session.window(first).subject, "Lunch");
    assert_eq!(session.window(first).body, "See you.");
    assert!(sends(&delay_over(&mut session, token)).is_empty());
}

#[test]
fn a_delete_during_the_delay_has_its_own_undo() {
    let mut session = with_delay(10);
    let id = write(&mut session, "pat@example.com", "Lunch", "See you.");
    let out = press_send(&mut session, id);
    let (token, _) = hold(&out).unwrap();
    session.answer();
    select_rows(&mut session, &[1]);
    let deleted = session.row(1);
    session.apply(Intent::Delete);
    session.answer();
    let delete_toast = session
        .toasts()
        .into_iter()
        .find(|toast| toast.undo && !toast.text.starts_with("Sending in"))
        .expect("the delete's toast");
    let countdown = send_toast(&session).expect("the send's toast");
    assert_ne!(delete_toast.id, countdown.id);

    // The delete's Undo brings the mail back and leaves the send held.
    let out = undo_toast(&mut session, &delete_toast);
    assert!(
        out.commands
            .iter()
            .any(|c| matches!(c, UiCommand::UndeleteMessage { id, .. } if *id == deleted))
    );
    assert!(forgets(&out).is_empty());
    assert!(composer(&session).is_none());
    assert!(send_toast(&session).is_some_and(|toast| toast.undo));
    session.answer();

    // The send's Undo brings the message back and deletes nothing again.
    let out = undo_toast(&mut session, &countdown);
    assert_eq!(open(&session).id, id);
    assert!(!out.commands.iter().any(|c| matches!(
        c,
        UiCommand::DeleteMessages { .. } | UiCommand::UndeleteMessage { .. }
    )));
    assert!(session.ids().contains(&deleted));
    assert!(sends(&delay_over(&mut session, token)).is_empty());
}

#[test]
fn the_keyboards_undo_during_the_delay_takes_back_the_delete_not_the_send() {
    let mut session = with_delay(10);
    let id = write(&mut session, "pat@example.com", "Lunch", "See you.");
    let out = press_send(&mut session, id);
    let (token, _) = hold(&out).unwrap();
    session.answer();
    select_rows(&mut session, &[1]);
    let deleted = session.row(1);
    session.apply(Intent::Delete);
    session.answer();

    let out = session.apply(Intent::Undo);

    assert!(
        out.commands
            .iter()
            .any(|c| matches!(c, UiCommand::UndeleteMessage { id, .. } if *id == deleted))
    );
    assert!(composer(&session).is_none());
    assert_eq!(sends(&delay_over(&mut session, token)).len(), 1);
}

#[test]
fn switching_folder_or_searching_during_the_delay_keeps_the_send_and_its_undo() {
    let mut session = with_delay(10);
    let id = write(&mut session, "pat@example.com", "Lunch", "See you.");
    let ada = session.state.accounts[ADA].id;
    press_send(&mut session, id);
    session.answer();

    let fixture = MockFixture::standard(base());
    let other_inbox = inbox_of(&fixture, BEA).id;
    session.apply(Intent::SelectView {
        view: ViewKey::Folder { id: other_inbox },
    });
    session.answer();
    session.apply(Intent::Search {
        query: "invoice".into(),
        scope: crate::contract::SearchScope::All,
        filter: None,
    });
    session.answer();

    let countdown = send_toast(&session).expect("still offered");
    assert!(countdown.undo);
    undo_toast(&mut session, &countdown);
    let back = open(&session);
    assert_eq!(back.id, id);
    assert_eq!(back.account, ada, "it keeps its account, not the folder's");
}

#[test]
fn a_drafts_save_answered_during_the_delay_is_the_copy_the_send_removes() {
    let mut session = with_delay(5);
    let id = write(&mut session, "pat@example.com", "Lunch", "See you.");
    // The pause saves to Drafts; the engine has not answered when Send is pressed.
    let save = session.state.autosave_imap(id);
    session.unsent.extend(save.commands.iter().cloned());
    let out = press_send(&mut session, id);
    let (token, _) = hold(&out).unwrap();
    session.answer();
    let drafts = special_folder_id(&session, ADA, SpecialUse::Drafts);
    assert_eq!(
        drafts_rows(&mut session, drafts),
        1,
        "the copy is in Drafts"
    );

    let out = delay_over(&mut session, token);
    let sent = sends(&out);
    let copy = sent[0].imap_draft.as_ref().expect("names its copy");
    assert_ne!(copy.uid, 0, "the saved copy, not the placeholder");
    session.answer();

    assert_eq!(drafts_rows(&mut session, drafts), 0, "the copy left Drafts");
}

#[test]
fn a_drafts_save_still_unanswered_when_the_message_goes_is_removed_too() {
    let mut session = with_delay(0);
    let id = write(&mut session, "pat@example.com", "Lunch", "See you.");
    let save = session.state.autosave_imap(id);
    session.unsent.extend(save.commands.iter().cloned());
    // No delay: the message goes before the engine answers the save.
    let out = press_send(&mut session, id);
    let copy = sends(&out)[0].imap_draft.clone().expect("names its copy");
    assert!(!copy.message_id.is_empty(), "found by its Message-ID");
    session.answer();

    let drafts = special_folder_id(&session, ADA, SpecialUse::Drafts);
    assert_eq!(drafts_rows(&mut session, drafts), 0, "the copy left Drafts");
}

fn special_folder_id(session: &Session, index: usize, special: SpecialUse) -> FolderId {
    let account = session.state.accounts[index].id;
    session.state.folders[&account]
        .iter()
        .find(|folder| folder.special == special)
        .expect("the folder")
        .id
}

/// How many rows the folder lists, once it is on screen.
fn drafts_rows(session: &mut Session, folder: FolderId) -> usize {
    session.apply(Intent::SelectView {
        view: ViewKey::Folder { id: folder },
    });
    session.answer();
    session.ids().len()
}

#[test]
fn an_account_gone_during_the_delay_fails_the_send_and_keeps_the_message() {
    let mut session = with_delay(5);
    let id = write(&mut session, "pat@example.com", "Lunch", "See you.");
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::Account {
            account: session.state.accounts[BEA].id,
        },
    });
    press_send(&mut session, id);
    // Not the account on screen: asked first.
    let out = session.reply(true);
    let (token, _) = hold(&out).unwrap();
    let bea = session.state.accounts[BEA].id;
    // It fails at once: the store dropped its queued copy with the account.
    let removed = session
        .state
        .apply_event(SyncEvent::AccountRemoved(bea), &base());

    assert_eq!(forgets(&removed).len(), 1);
    assert!(writes_file_now(&removed, id));
    assert!(
        session
            .toast_texts()
            .iter()
            .any(|text| text == "Send failed: Could not queue message for sending")
    );
    let back = open(&session);
    assert_eq!(back.subject, "Lunch");
    assert_ne!(back.account, bea, "moved to an account that exists");
    let out = delay_over(&mut session, token);
    assert!(sends(&out).is_empty());
    assert!(forgets(&out).is_empty());
}

// --- failures ---

#[test]
fn a_failed_send_keeps_the_message_and_says_why() {
    let mut session = with_delay(0);
    let id = write(&mut session, "pat@fail.example", "Lunch", "See you.");
    let out = press_send(&mut session, id);
    let queued = persisted(&out).unwrap();
    assert_eq!(sends(&out).len(), 1);
    assert!(composer(&session).is_none());

    let answers = session.answer();

    let forgot: Vec<QueuedSendId> = answers.iter().flat_map(forgets).collect();
    assert_eq!(forgot, [queued]);
    let back = open(&session);
    assert_eq!(back.id, id);
    assert!(back.is_shown);
    assert_eq!(back.subject, "Lunch");
    assert!(
        session
            .toast_texts()
            .contains(&"Send failed: smtp: the server refused the message".to_string())
    );
    assert!(send_toast(&session).is_none());
    assert!(
        log(&mut session)
            .iter()
            .any(|entry| entry.title.ends_with("Send failed")
                && entry.outcome == LogOutcome::Failure
                && entry.detail.contains("the server refused"))
    );
    session.apply(Intent::CloseActivityLog);
    // It can be sent again once fixed.
    session.apply(Intent::RecipientRemove {
        id,
        field: RecipientField::To,
        text: "pat@fail.example".into(),
    });
    session.apply(Intent::RecipientAdd {
        id,
        field: RecipientField::To,
        text: "pat@example.com".into(),
    });
    assert_eq!(sends(&press_send(&mut session, id)).len(), 1);
}

#[test]
fn progress_while_nothing_is_with_the_engine_is_ignored() {
    let mut session = with_delay(5);
    let id = write(&mut session, "pat@example.com", "Lunch", "See you.");
    press_send(&mut session, id);

    let out = session.state.apply_event(
        SyncEvent::SendProgress {
            id: MessageId(0),
            state: SendState::Sent {
                message_id_hdr: String::new(),
            },
        },
        &base(),
    );

    assert!(forgets(&out).is_empty());
    assert!(send_toast(&session).is_some_and(|toast| toast.undo));
}

// --- the checks before a send ---

#[test]
fn a_message_with_no_recipient_is_not_sent() {
    let mut session = with_delay(0);
    session.apply(Intent::ComposeNew { to: None });
    let id = open(&session).id;
    let out = press_send(&mut session, id);
    assert!(out.commands.is_empty());
    assert!(
        session
            .toast_texts()
            .contains(&"Add at least one recipient".to_string())
    );
    assert!(open(&session).is_shown);
}

#[test]
fn typed_recipients_become_chips_and_a_bad_one_stops_the_send() {
    let mut session = with_delay(0);
    session.apply(Intent::ComposeNew { to: None });
    let id = open(&session).id;
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::To {
            value: "pat@example.com, not an address".into(),
        },
    });
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::Subject { value: "Hi".into() },
    });

    let out = press_send(&mut session, id);

    assert!(out.commands.is_empty());
    let chips: Vec<String> = open(&session)
        .to
        .chips
        .iter()
        .map(|c| c.text.clone())
        .collect();
    assert_eq!(chips, ["pat@example.com", "not an address"]);
    assert!(
        session
            .toast_texts()
            .contains(&"Not an email address: not an address".to_string())
    );
}

#[test]
fn a_typed_recipient_is_sent() {
    let mut session = with_delay(0);
    session.apply(Intent::ComposeNew { to: None });
    let id = open(&session).id;
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::To {
            value: "pat@example.com".into(),
        },
    });
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::Subject { value: "Hi".into() },
    });
    let sent = sends(&press_send(&mut session, id));
    assert_eq!(sent[0].to, ["pat@example.com"]);
}

#[test]
fn a_from_address_that_is_not_one_stops_the_send() {
    let mut session = with_delay(0);
    let id = write(&mut session, "pat@example.com", "Hi", "Hello");
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::From {
            value: "nobody".into(),
        },
    });
    let out = press_send(&mut session, id);
    assert!(out.commands.is_empty());
    assert!(
        session
            .toast_texts()
            .contains(&"Email is invalid".to_string())
    );
}

#[test]
fn files_still_being_read_stop_the_send() {
    let mut session = with_delay(0);
    let id = write(&mut session, "pat@example.com", "Hi", "Hello");
    session.apply(Intent::AttachPaths {
        id,
        paths: vec!["/tmp/report.pdf".into()],
        over_body: false,
    });
    let out = press_send(&mut session, id);
    assert!(sends(&out).is_empty());
    assert!(
        session
            .toast_texts()
            .contains(&"Still attaching files. Try again in a moment.".to_string())
    );
}

#[test]
fn no_subject_is_asked_about_and_keep_editing_sends_nothing() {
    let mut session = with_delay(0);
    let id = write(&mut session, "pat@example.com", "", "Hello");

    let out = press_send(&mut session, id);
    assert!(out.commands.is_empty());
    let question = session.question().expect("a question");
    assert_eq!(question.title, "Send Without a Subject?");
    assert_eq!(question.accept_label, "Send Anyway");
    assert_eq!(question.cancel_label, "Keep Editing");
    assert!(!question.is_destructive);

    let out = session.reply(false);
    assert!(out.commands.is_empty());
    assert!(open(&session).is_shown);

    press_send(&mut session, id);
    let out = session.reply(true);
    assert_eq!(sends(&out).len(), 1);
}

#[test]
fn an_attachment_mentioned_but_missing_is_asked_about() {
    let mut session = with_delay(0);
    let id = write(
        &mut session,
        "pat@example.com",
        "Report",
        "The report is attached.",
    );
    press_send(&mut session, id);
    let question = session.question().expect("a question");
    assert_eq!(question.title, "Send Without an Attachment?");
    session.reply(false);

    attach(&mut session, id, "report.pdf", b"%PDF-1.4");
    let out = press_send(&mut session, id);
    assert!(session.question().is_none());
    assert_eq!(sends(&out).len(), 1);
}

#[test]
fn a_message_from_another_account_than_the_folder_on_screen_is_asked_about_then_checked_on() {
    let mut session = with_delay(0);
    let id = write(&mut session, "pat@example.com", "", "Hello");
    // Ada's inbox is on screen; the message is switched to Bea's account.
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::Account {
            account: session.state.accounts[BEA].id,
        },
    });

    press_send(&mut session, id);
    let question = session.question().expect("a question");
    assert_eq!(question.title, "Send from a different account?");
    let bea = account_email(&session, BEA);
    let ada = account_email(&session, ADA);
    assert_eq!(
        question.body,
        format!("This will send from {bea}. You're viewing {ada}.")
    );
    assert_eq!(question.accept_label, "Send anyway");

    // Yes: the next check (no subject) is asked; then it goes.
    session.reply(true);
    assert_eq!(session.question().unwrap().title, "Send Without a Subject?");
    let out = session.reply(true);
    assert_eq!(sends(&out).len(), 1);
}

/// Answer the question over the window of `id`.
fn reply_in_window(session: &mut Session, id: u32, accept: bool) -> Outcome {
    let asked = session.window(id).confirm.expect("a question").id;
    session.apply(Intent::AnswerConfirm {
        id: asked,
        accept,
        date: None,
        other: false,
    })
}

#[test]
fn a_popped_out_message_is_asked_about_in_its_window_before_it_goes() {
    let mut session = with_delay(0);
    let id = write(&mut session, "pat@example.com", "", "Hello");
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::Account {
            account: session.state.accounts[BEA].id,
        },
    });
    session.apply(Intent::PopOut { id });

    // Each question shows over its window, and nothing goes before the yes.
    let out = press_send(&mut session, id);
    assert!(sends(&out).is_empty() && persisted(&out).is_none());
    assert!(session.question().is_none(), "not in the main window");
    let asked = session
        .window(id)
        .confirm
        .expect("a question in its window");
    assert_eq!(asked.title, "Send from a different account?");
    let bea = account_email(&session, BEA);
    assert!(
        asked
            .body
            .starts_with(&format!("This will send from {bea}."))
    );
    let out = reply_in_window(&mut session, id, true);
    assert!(sends(&out).is_empty());
    let asked = session.window(id).confirm.expect("the next question");
    assert_eq!(asked.title, "Send Without a Subject?");

    // No keeps it open; yes sends it.
    reply_in_window(&mut session, id, false);
    assert!(session.window(id).confirm.is_none());
    press_send(&mut session, id);
    reply_in_window(&mut session, id, true);
    let out = reply_in_window(&mut session, id, true);
    assert_eq!(sends(&out).len(), 1);
    assert!(session.windows().is_empty());
}

#[test]
fn a_message_discarded_while_asked_about_is_not_sent() {
    let mut session = with_delay(0);
    let id = write(&mut session, "pat@example.com", "", "Hello");
    press_send(&mut session, id);
    let asked = session.question().unwrap().id;
    session.state.composing.composer = None;
    let out = session.apply(Intent::AnswerConfirm {
        id: asked,
        accept: true,
        date: None,
        other: false,
    });
    assert!(sends(&out).is_empty());
}

// --- the sends a crash left ---

fn queued(session: &Session, index: usize, subject: &str) -> QueuedSend {
    let draft: ComposeDraft = serde_json::from_value(serde_json::json!({
        "account_id": session.state.accounts[index].id,
        "to": ["sam@client.org"], "cc": [], "bcc": [], "subject": subject,
        "body_text": "Hello Sam", "request_mdn": false, "tracking_pixel_url": null
    }))
    .unwrap();
    QueuedSend {
        id: QueuedSendId(uuid::Uuid::new_v4()),
        draft,
        queued_at: base(),
    }
}

fn recovered(session: &mut Session, sends: Vec<QueuedSend>) -> Outcome {
    let out = session
        .state
        .apply_event(SyncEvent::QueuedSendsRecovered(sends), &base());
    session.unsent.extend(out.commands.iter().cloned());
    out
}

#[test]
fn a_send_a_crash_left_is_offered_and_restore_opens_it_to_check() {
    let mut session = Session::inbox();
    let one = queued(&session, ADA, "Lunch");
    let two = queued(&session, BEA, "Budget");
    recovered(&mut session, vec![one.clone(), two.clone()]);

    let question = session.question().expect("asked");
    assert_eq!(question.title, "Finish sending 2 messages?");
    assert_eq!(question.accept_label, "Restore");
    assert_eq!(question.other_label.as_deref(), Some("Discard"));
    assert_eq!(question.cancel_label, "");

    let out = session.reply(true);

    // As in GNOME, each in a window of its own; the main window's place is
    // left alone.
    assert!(composer(&session).is_none());
    let windows = session.windows();
    let subjects: Vec<&str> = windows.iter().map(|w| w.subject.as_str()).collect();
    assert_eq!(subjects, ["Lunch", "Budget"]);
    let titles: Vec<String> = shown_windows(&out).into_iter().map(|(_, t)| t).collect();
    assert_eq!(titles, ["Lunch", "Budget"], "named after their subjects");
    assert!(sends(&out).is_empty(), "restored to check, not sent");
    assert_eq!(forgets(&out), [one.id, two.id]);
    // Each is kept on this computer before the queue lets it go.
    let saved: Vec<u32> = out
        .effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::SaveLocalDraft { composer, .. } => Some(*composer),
            _ => None,
        })
        .collect();
    assert_eq!(saved, windows.iter().map(|w| w.id).collect::<Vec<_>>());
    assert!(session.toast_texts().is_empty());
}

#[test]
fn a_crashed_send_of_an_account_that_is_gone_waits_for_the_next_start() {
    let mut session = Session::inbox();
    let mut lost = queued(&session, ADA, "Lost");
    lost.draft.account_id = alcedo_core::AccountId(uuid::Uuid::new_v4());
    let lunch = queued(&session, ADA, "Lunch");
    recovered(&mut session, vec![lost.clone(), lunch.clone()]);

    let out = session.reply(true);

    assert_eq!(forgets(&out), [lunch.id], "the lost one stays in the queue");
    assert_eq!(session.windows().len(), 1);
    assert!(
        session
            .toast_texts()
            .iter()
            .any(|text| text.starts_with("1 more saved draft"))
    );
}

#[test]
fn escape_keeps_the_crashed_sends_and_discard_forgets_them() {
    let mut session = Session::inbox();
    let one = queued(&session, ADA, "Lunch");
    recovered(&mut session, vec![one.clone()]);
    assert_eq!(
        session.question().unwrap().title,
        "Finish sending this message?"
    );
    let out = session.reply(false);
    assert!(forgets(&out).is_empty());
    assert!(composer(&session).is_none());

    let mut session = Session::inbox();
    recovered(&mut session, vec![one.clone()]);
    let id = session.question().unwrap().id;
    let out = session.apply(Intent::AnswerConfirm {
        id,
        accept: false,
        date: None,
        other: true,
    });
    assert_eq!(forgets(&out), [one.id]);
    assert!(composer(&session).is_none());
}

#[test]
fn the_crashed_sends_question_waits_for_the_drafts_question() {
    let mut session = Session::inbox();
    let draft: ComposeDraft = serde_json::from_value(serde_json::json!({
        "account_id": session.state.accounts[ADA].id,
        "to": ["sam@client.org"], "cc": [], "bcc": [], "subject": "Saved",
        "body_text": "Hello", "request_mdn": false, "tracking_pixel_url": null
    }))
    .unwrap();
    session.state.recovered_drafts(vec![
        crate::compose_draft_store::RecoveredDraft::without_file(draft, Vec::new()),
    ]);
    assert_eq!(session.question().unwrap().title, "Restore unsent message?");

    let lunch = queued(&session, ADA, "Lunch");
    recovered(&mut session, vec![lunch]);
    assert_eq!(
        session.question().unwrap().title,
        "Restore unsent message?",
        "not replaced"
    );

    session.reply(false);
    assert_eq!(
        session.question().unwrap().title,
        "Finish sending this message?"
    );
}

#[test]
fn a_held_send_survives_a_kill_and_is_offered_at_the_next_start() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("mock-queued-sends.json");
    let mut fixture = MockFixture::standard(base());
    fixture.compose.queued_sends_file = Some(file.clone());
    let inbox = inbox_of(&fixture, ADA).id;
    let mut session = Session::new(fixture, ViewKey::Folder { id: inbox });
    session.state.settings.send_delay_seconds = 30;
    let id = write(&mut session, "pat@example.com", "Lunch", "See you at noon.");
    press_send(&mut session, id);
    session.answer();
    // Killed during the delay: the state and the engine are gone; the file stays.
    drop(session);

    let mut fixture = MockFixture::standard(base());
    fixture.compose.queued_sends_file = Some(file);
    let mut session = restart(fixture, inbox);

    assert_eq!(
        session.question().expect("asked").title,
        "Finish sending this message?"
    );
    let out = session.reply(true);
    let [back] = session.windows().try_into().expect("one window");
    assert_eq!(back.subject, "Lunch");
    assert_eq!(back.to.chips[0].text, "pat@example.com");
    assert_eq!(forgets(&out).len(), 1);
    session.answer();
    // Forgotten: a third start asks nothing.
    let mut fixture = MockFixture::standard(base());
    fixture.compose.queued_sends_file = Some(folder.path().join("mock-queued-sends.json"));
    let session = restart(fixture, inbox);
    assert!(session.question().is_none());
}

/// A new start on `fixture`, with what the engine says at start.
fn restart(fixture: MockFixture, inbox: FolderId) -> Session {
    let mut session = Session::new(fixture, ViewKey::Folder { id: inbox });
    for event in session.engine.startup_events() {
        let out = session.state.apply_event(event, &base());
        session.unsent.extend(out.commands);
    }
    session.answer();
    session
}

#[test]
fn the_end_of_a_taken_back_delay_does_not_send_the_next_message_early() {
    let mut session = with_delay(10);
    let id = write(&mut session, "pat@example.com", "Lunch", "See you.");
    let out = press_send(&mut session, id);
    let (first, _) = hold(&out).unwrap();
    let countdown = send_toast(&session).unwrap();
    undo_toast(&mut session, &countdown);
    let out = press_send(&mut session, id);
    let (second, _) = hold(&out).unwrap();
    assert_ne!(first, second);

    assert!(sends(&delay_over(&mut session, first)).is_empty());
    assert!(send_toast(&session).is_some_and(|toast| toast.undo));
    assert_eq!(sends(&delay_over(&mut session, second)).len(), 1);
}

// --- what a send takes from the settings (5.15) ---

fn set(session: &mut Session, change: crate::contract::SettingChange) {
    session.apply(Intent::SetSetting { change });
}

/// The copy of the message the engine keeps for a crash.
fn queued_copy(out: &Outcome) -> ComposeDraft {
    out.commands
        .iter()
        .find_map(|command| match command {
            UiCommand::PersistQueuedSend { draft, .. } => Some(draft.clone()),
            _ => None,
        })
        .expect("a queued copy")
}

/// Send a message to `to` now and return the copy kept for a crash and the
/// copy the engine was given.
fn send_now(session: &mut Session, to: &str) -> (ComposeDraft, ComposeDraft) {
    let id = write(session, to, "Hello", "Some words.");
    let out = press_send(session, id);
    let sent = sends(&out).pop().expect("a send");
    // The engine's answer, so the next message is not held back by this one.
    session.answer();
    (queued_copy(&out), sent)
}

#[test]
fn a_sent_message_asks_for_a_receipt_only_when_set() {
    use crate::contract::SettingChange;
    let mut session = with_delay(0);
    let (queued, sent) = send_now(&mut session, "pat@example.com");
    assert!(!queued.request_mdn && !sent.request_mdn, "off by default");

    set(&mut session, SettingChange::RequestMdn(true));
    let (queued, sent) = send_now(&mut session, "pat@example.com");
    assert!(queued.request_mdn && sent.request_mdn);

    set(&mut session, SettingChange::RequestMdn(false));
    let (queued, sent) = send_now(&mut session, "pat@example.com");
    assert!(!queued.request_mdn && !sent.request_mdn);
}

#[test]
fn an_http_tracking_url_is_never_inserted() {
    use crate::contract::SettingChange;
    let mut session = with_delay(0);
    let url = |text: &str| SettingChange::TrackingPixelUrl(text.into());

    // The address alone does nothing while the switch is off.
    set(&mut session, url("https://track.example/p.gif"));
    let (queued, sent) = send_now(&mut session, "pat@example.com");
    assert_eq!(
        (queued.tracking_pixel_url, sent.tracking_pixel_url),
        (None, None)
    );

    set(&mut session, SettingChange::InsertTrackingPixel(true));
    let (queued, sent) = send_now(&mut session, "pat@example.com");
    assert_eq!(
        queued.tracking_pixel_url.as_deref(),
        Some("https://track.example/p.gif")
    );
    assert_eq!(
        sent.tracking_pixel_url.as_deref(),
        Some("https://track.example/p.gif")
    );

    // Plain http, no host and a space in the host are left out, and the
    // message still goes.
    for bad in [
        "http://track.example/p.gif",
        "https://",
        "https://a b.example/p.gif",
    ] {
        set(&mut session, url(bad));
        let (queued, sent) = send_now(&mut session, "pat@example.com");
        assert_eq!(queued.tracking_pixel_url, None, "{bad}");
        assert_eq!(sent.tracking_pixel_url, None, "{bad}");
    }
}

#[test]
fn outgoing_addresses_are_not_collected_when_off() {
    use crate::contract::SettingChange;
    let known = |session: &Session, email: &str| {
        session
            .state
            .contacts
            .iter()
            .any(|contact| contact.email == email)
    };
    let mut session = with_delay(0);
    set(&mut session, SettingChange::CollectOutgoingContacts(false));
    let (queued, sent) = send_now(&mut session, "stranger@example.org");
    assert!(!queued.collect_outgoing_contacts && !sent.collect_outgoing_contacts);
    assert!(
        !known(&session, "stranger@example.org"),
        "not added while off"
    );

    set(&mut session, SettingChange::CollectOutgoingContacts(true));
    let (queued, sent) = send_now(&mut session, "newcomer@example.org");
    assert!(queued.collect_outgoing_contacts && sent.collect_outgoing_contacts);
    assert!(known(&session, "newcomer@example.org"), "added while on");
}

#[test]
fn a_setting_changed_during_the_delay_does_not_change_the_message() {
    use crate::contract::SettingChange;
    let mut session = with_delay(5);
    let id = write(&mut session, "pat@example.com", "Hello", "Some words.");
    let out = press_send(&mut session, id);
    let (token, _) = hold(&out).expect("a delay");
    let queued = queued_copy(&out);
    assert!(!queued.request_mdn);

    set(&mut session, SettingChange::RequestMdn(true));
    set(&mut session, SettingChange::CollectOutgoingContacts(false));
    let sent = sends(&delay_over(&mut session, token))
        .pop()
        .expect("a send");

    assert_eq!(sent.request_mdn, queued.request_mdn);
    assert_eq!(
        sent.collect_outgoing_contacts,
        queued.collect_outgoing_contacts
    );
    assert_eq!(sent.tracking_pixel_url, queued.tracking_pixel_url);
}
