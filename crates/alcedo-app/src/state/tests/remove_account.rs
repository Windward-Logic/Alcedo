//! Removing an account, through the demo engine's `RemoveAccount`: what goes
//! with it (folders, mail, the view, the reader, a search, a running sign-in),
//! what is kept (a message being written, a message waiting in its send
//! delay, its Drafts copy and its file), and what the window says. Phase 3's
//! lesson: each is tried where removal meets another feature.

use alcedo_core::{AccountId, ComposeDraft, ImapDraftRef};

use super::session::Session;
use super::*;
use crate::contract::{BodyFormat, ComposerChange, ComposerDto, LogOutcome, SearchScope};

const ALICE: usize = 0;
const BOB: usize = 1;

fn account(session: &Session, index: usize) -> AccountId {
    session.state.accounts[index].id
}

/// The engine removes `account`; every answer, in one outcome.
fn remove(session: &mut Session, account: AccountId) -> Outcome {
    session.unsent.push(UiCommand::RemoveAccount(account));
    let mut out = Outcome::default();
    for answer in session.answer() {
        out.append(answer);
    }
    out
}

fn composer(session: &Session) -> Option<ComposerDto> {
    session.state.snapshot(0, &base()).composer
}

fn open(session: &Session) -> ComposerDto {
    composer(session).expect("a composer")
}

fn write(session: &mut Session, subject: &str, text: &str) -> u32 {
    session.apply(Intent::ComposeNew { to: None });
    let id = open(session).id;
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

/// A message written, then popped out into a window of its own.
fn write_in_window(session: &mut Session, subject: &str, text: &str) -> u32 {
    let id = write(session, subject, text);
    session.apply(Intent::PopOut { id });
    id
}

fn list_accounts(session: &Session) -> Vec<AccountId> {
    session
        .state
        .list
        .messages()
        .map(|envelope| envelope.account_id)
        .collect()
}

fn reader_account(session: &Session) -> Option<AccountId> {
    let open = session.state.reader.as_ref()?.id;
    session
        .state
        .list
        .find(open)
        .map(|envelope| envelope.account_id)
}

fn log_titles(session: &mut Session) -> Vec<(String, LogOutcome)> {
    session.apply(Intent::OpenActivityLog);
    let entries = session
        .state
        .snapshot(0, &base())
        .activity
        .expect("the log is open")
        .entries;
    session.apply(Intent::CloseActivityLog);
    entries
        .into_iter()
        .map(|entry| (entry.title, entry.outcome))
        .collect()
}

fn writes_file(out: &Outcome, id: u32) -> bool {
    out.effects
        .iter()
        .any(|e| matches!(e, Effect::SaveLocalDraft { composer, .. } if *composer == id))
}

fn clears_file(out: &Outcome, id: u32) -> bool {
    out.effects
        .iter()
        .any(|e| matches!(e, Effect::ClearLocalDraft { composer } if *composer == id))
}

fn saves_to_drafts(out: &Outcome) -> usize {
    out.commands
        .iter()
        .filter(|command| matches!(command, UiCommand::SaveImapDraft(_)))
        .count()
}

fn restarts_pauses(out: &Outcome) -> bool {
    out.effects
        .iter()
        .any(|e| matches!(e, Effect::AutosaveSoon { .. }))
}

// --- what goes with the account ---

#[test]
fn removing_the_account_on_screen_goes_to_everything_with_none_of_its_mail() {
    let mut session = Session::inbox();
    let alice = account(&session, ALICE);
    assert_eq!(reader_account(&session), Some(alice));

    let out = remove(&mut session, alice);

    assert_eq!(session.state.view, ViewKey::Everything);
    assert!(
        out.patches
            .iter()
            .any(|p| matches!(p, PatchKind::FolderTreeRemoved { account } if *account == alice))
    );
    assert!(!session.state.folders.contains_key(&alice));
    assert!(!list_accounts(&session).is_empty(), "the others' mail");
    assert!(!list_accounts(&session).contains(&alice));
    assert!(reader_account(&session).is_some_and(|open| open != alice));
    assert!(
        session
            .state
            .selected_rows()
            .iter()
            .all(|row| row.account_id != alice)
    );
    assert_eq!(session.state.accounts.len(), 2);
}

#[test]
fn the_reader_of_everything_lets_go_of_the_removed_accounts_message() {
    let fixture = MockFixture::standard(base());
    let mut session = Session::new(fixture, ViewKey::Everything);
    let bob = account(&session, BOB);
    let bobs = session
        .state
        .list
        .messages()
        .find(|envelope| envelope.account_id == bob)
        .expect("a message of Bob's")
        .id;
    session.apply(Intent::Select {
        ids: vec![bobs],
        mode: SelectMode::Replace,
    });
    session.answer();
    assert_eq!(reader_account(&session), Some(bob));

    remove(&mut session, bob);

    assert_eq!(session.state.view, ViewKey::Everything, "the view stays");
    assert!(!list_accounts(&session).contains(&bob));
    assert!(reader_account(&session).is_some_and(|open| open != bob));
    assert!(session.state.list.find(bobs).is_none());
}

#[test]
fn a_search_begun_in_the_removed_accounts_folder_goes_to_everything() {
    let mut session = Session::inbox();
    let alice = account(&session, ALICE);
    session.apply(Intent::Search {
        query: "a".into(),
        scope: SearchScope::Current,
        filter: None,
    });
    session.answer();
    assert_eq!(session.state.view, ViewKey::Search);

    remove(&mut session, alice);

    assert_eq!(session.state.view, ViewKey::Everything);
    assert!(session.state.search_origin().is_none(), "the search ended");
    assert!(!list_accounts(&session).contains(&alice));
}

#[test]
fn a_search_of_everything_goes_on_without_the_removed_accounts_mail() {
    let fixture = MockFixture::standard(base());
    let mut session = Session::new(fixture, ViewKey::Everything);
    let bob = account(&session, BOB);
    session.apply(Intent::Search {
        query: "a".into(),
        scope: SearchScope::All,
        filter: None,
    });
    session.answer();
    assert!(list_accounts(&session).contains(&bob));

    remove(&mut session, bob);

    assert_eq!(session.state.view, ViewKey::Search);
    assert!(!list_accounts(&session).is_empty());
    assert!(!list_accounts(&session).contains(&bob));
}

// --- what the window says ---

#[test]
fn the_window_says_the_account_was_removed_and_the_log_keeps_it() {
    let mut session = Session::inbox();
    let bob = account(&session, BOB);

    remove(&mut session, bob);

    assert!(
        session
            .toast_texts()
            .contains(&"Account removed".to_string())
    );
    assert!(
        log_titles(&mut session)
            .iter()
            .any(|(title, outcome)| title.ends_with("Account removed")
                && *outcome == LogOutcome::Success)
    );
}

#[test]
fn an_account_removed_twice_is_said_once() {
    let mut session = Session::inbox();
    let bob = account(&session, BOB);
    remove(&mut session, bob);
    session.apply(Intent::DismissToast {
        id: session.toasts()[0].id,
    });

    // The engine answers a second remove too, for an account it no longer has.
    remove(&mut session, bob);

    assert!(session.toast_texts().is_empty());
    let removed = log_titles(&mut session)
        .into_iter()
        .filter(|(title, _)| title.ends_with("Account removed"))
        .count();
    assert_eq!(removed, 1);
}

// --- a message being written ---

#[test]
fn a_message_of_the_removed_account_moves_to_another_and_keeps_its_words() {
    let mut session = Session::inbox();
    let alice = account(&session, ALICE);
    let id = write(&mut session, "Plan", "Last words");

    let out = remove(&mut session, alice);

    let moved = open(&session);
    assert_ne!(moved.account, alice);
    assert_eq!(moved.subject, "Plan");
    assert!(moved.body.starts_with("Last words"), "{:?}", moved.body);
    assert!(restarts_pauses(&out), "its next pause writes it down");
    assert!(!clears_file(&out, id));
}

#[test]
fn a_drafts_save_unanswered_when_the_account_goes_loses_nothing_and_is_not_tried_again() {
    let mut session = Session::inbox();
    let alice = account(&session, ALICE);
    let id = write(&mut session, "Plan", "Last words");
    let local = session.state.autosave_local(id);
    assert!(writes_file(&local, id));
    // The long pause sends the save; the engine has not answered it when the
    // account goes (its worker answers after `AccountRemoved`, or never).
    let save = session.state.autosave_imap(id);
    assert_eq!(saves_to_drafts(&save), 1);
    let held = save.commands.clone();
    let saved: ComposeDraft = match &held[0] {
        UiCommand::SaveImapDraft(draft) => draft.clone(),
        other => panic!("not a save: {other:?}"),
    };

    let out = remove(&mut session, alice);
    assert!(!clears_file(&out, id));
    // The engine has no worker for the account any more: the save is dropped.
    session.unsent.extend(held);
    session.answer();

    // Or the worker still saved it, in the removed account's Drafts folder.
    let mut late = saved.clone();
    let placeholder = late.imap_draft.take().expect("named by its Message-ID");
    late.imap_draft = Some(ImapDraftRef {
        uid: 7,
        uidvalidity: 1,
        ..placeholder
    });
    let answered = session.state.apply_event(
        SyncEvent::ImapDraftSaved {
            account: alice,
            draft: late,
            replaced_newer: false,
            removed_missing: false,
            kept_newer: false,
            save_detail: String::new(),
        },
        &base(),
    );
    assert!(
        !clears_file(&answered, id),
        "the file is not given up for that copy"
    );
    assert_eq!(saves_to_drafts(&answered), 0);
    assert!(!restarts_pauses(&answered));

    // Or it failed: said once, written down once, not tried again by itself.
    let failed = session.state.apply_event(
        SyncEvent::ImapDraftSaveFailed {
            message: "store: account not found".into(),
        },
        &base(),
    );
    assert_eq!(saves_to_drafts(&failed), 0);
    assert!(!restarts_pauses(&failed), "no pause, so no new save");
    assert!(writes_file(&failed, id), "the file holds what is on screen");

    let kept = open(&session);
    assert_ne!(kept.account, alice);
    assert_eq!(kept.subject, "Plan");

    // Not "never saved again": the next change starts the pauses, and the
    // long pause saves to the new account's Drafts once.
    let edited = session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::Subject {
            value: "Plan B".into(),
        },
    });
    assert!(restarts_pauses(&edited));
    let again = session.state.autosave_imap(id);
    let to: Vec<AccountId> = again
        .commands
        .iter()
        .filter_map(|c| match c {
            UiCommand::SaveImapDraft(draft) => Some(draft.account_id),
            _ => None,
        })
        .collect();
    assert_eq!(to, [kept.account]);
}

#[test]
fn a_drafts_copy_in_the_removed_account_brings_no_error_when_it_is_let_go() {
    let mut session = Session::inbox();
    let alice = account(&session, ALICE);
    let id = write(&mut session, "Plan", "Last words");
    let save = session.state.autosave_imap(id);
    session.unsent.extend(save.commands);
    session.answer();
    let copy = &session.state.composing.get(id).expect("the message").copy;
    assert_eq!(copy.saved_to, Some(alice));
    assert!(
        copy.imap.as_ref().is_some_and(|imap| imap.uid != 0),
        "the copy is in Alice's Drafts"
    );

    // The message moves; the copy in the removed account is let go. The engine
    // has no worker for that account and says nothing about it.
    let out = remove(&mut session, alice);

    assert!(
        !out.patches.iter().any(|p| matches!(p, PatchKind::Toasts { toasts } if toasts.iter().any(|t| t.text.contains("draft folder not found")))),
        "{:?}",
        session.toast_texts()
    );
    assert_eq!(session.toast_texts(), ["Account removed"]);
    assert_ne!(open(&session).account, alice);
    assert!(!clears_file(&out, id));
}

// --- a message waiting in its send delay ---

/// Alice's message to Pat, sent with a delay of 5 seconds: its id and the
/// delay's token.
fn hold_send(session: &mut Session) -> (u32, u32) {
    session.state.settings.send_delay_seconds = 5;
    let id = write(session, "Lunch", "See you.");
    session.apply(Intent::RecipientAdd {
        id,
        field: crate::contract::RecipientField::To,
        text: "pat@example.com".into(),
    });
    let sent = session.apply(Intent::Send { id });
    let token = sent
        .effects
        .iter()
        .find_map(|effect| match effect {
            Effect::HoldSend { send, .. } => Some(*send),
            _ => None,
        })
        .expect("held for the delay");
    session.answer();
    (id, token)
}

#[test]
fn an_account_removed_during_the_delay_fails_the_send_at_once_and_writes_the_message_down() {
    let mut session = Session::inbox();
    let (id, token) = hold_send(&mut session);
    let alice = account(&session, ALICE);

    // The store drops the account's queued sends with it: the queued copy
    // that would bring the message back after a crash is gone now.
    let out = remove(&mut session, alice);

    assert!(
        session
            .toast_texts()
            .contains(&"Send failed: Could not queue message for sending".to_string()),
        "{:?}",
        session.toast_texts()
    );
    let back = open(&session);
    assert_eq!(back.id, id);
    assert_eq!(back.subject, "Lunch");
    assert_ne!(back.account, alice, "on an account that exists");
    assert!(writes_file(&out, id), "written down at once");
    assert!(
        session.engine.queued_send_count() == 0,
        "nothing left in the queue"
    );

    // The delay runs out later: nothing is sent.
    let late = session.state.send_delay_elapsed(token);
    assert!(late.commands.is_empty());
    assert!(composer(&session).is_some_and(|c| c.is_shown));
}

#[test]
fn another_accounts_removal_leaves_the_held_send_alone() {
    let mut session = Session::inbox();
    let (_, token) = hold_send(&mut session);
    let bob = account(&session, BOB);

    remove(&mut session, bob);

    assert!(composer(&session).is_none(), "still waiting to go");
    let out = session.state.send_delay_elapsed(token);
    assert_eq!(
        out.commands
            .iter()
            .filter(|c| matches!(c, UiCommand::Send(_)))
            .count(),
        1
    );
    session.unsent.extend(out.commands);
    session.answer();
    assert!(
        session
            .toast_texts()
            .iter()
            .any(|text| text.starts_with("Message sent from"))
    );
}

// --- an Undo that is still offered ---

#[test]
fn undo_of_a_delete_in_the_removed_account_brings_back_nothing_and_no_error() {
    let mut session = Session::inbox();
    let alice = account(&session, ALICE);
    session.apply(Intent::Delete);
    session.answer();
    assert!(
        session.toasts().iter().any(|toast| toast.undo),
        "Undo offered"
    );

    remove(&mut session, alice);
    let offered = session.toasts().into_iter().find(|toast| toast.undo);
    let out = match offered {
        Some(toast) => session.apply(Intent::UndoToast { id: toast.id }),
        None => session.apply(Intent::Undo),
    };
    session.answer();

    assert!(
        !out.commands
            .iter()
            .any(|c| matches!(c, UiCommand::UndeleteMessage { .. })),
        "{:?}",
        out.commands
    );
    assert!(!list_accounts(&session).contains(&alice));
    assert_eq!(session.toast_texts(), ["Account removed"], "no error");
}

#[test]
fn undo_of_a_delete_over_two_accounts_brings_back_the_others_mail_only() {
    let fixture = MockFixture::standard(base());
    let mut session = Session::new(fixture, ViewKey::Everything);
    let (alice, bob) = (account(&session, ALICE), account(&session, BOB));
    let first_of = |session: &Session, owner: AccountId| {
        session
            .state
            .list
            .messages()
            .find(|envelope| envelope.account_id == owner)
            .unwrap()
            .id
    };
    let (alices, bobs) = (first_of(&session, alice), first_of(&session, bob));
    session.apply(Intent::Select {
        ids: vec![alices],
        mode: SelectMode::Replace,
    });
    session.apply(Intent::Select {
        ids: vec![bobs],
        mode: SelectMode::Toggle,
    });
    session.apply(Intent::Delete);
    session.answer();

    remove(&mut session, bob);
    let out = session.apply(Intent::Undo);

    let undeleted: Vec<MessageId> = out
        .commands
        .iter()
        .filter_map(|c| match c {
            UiCommand::UndeleteMessage { id, .. } => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(undeleted, [alices]);
}

/// Remove every account, Alice's last.
fn remove_all_but_alice_then_alice(session: &mut Session) -> Outcome {
    let (alice, bob, carol) = (
        account(session, ALICE),
        account(session, BOB),
        account(session, 2),
    );
    remove(session, bob);
    remove(session, carol);
    remove(session, alice)
}

#[test]
fn removing_the_last_account_during_the_delay_keeps_the_message_open_and_written_down() {
    // GNOME keeps the message: its send fails (at the delay's end there) and
    // it comes back on the account it was written for. Here it fails at once,
    // as for any removed account, since its queued copy went with the account.
    let mut session = Session::inbox();
    let (id, token) = hold_send(&mut session);
    let alice = account(&session, ALICE);

    let out = remove_all_but_alice_then_alice(&mut session);

    assert!(
        session
            .toast_texts()
            .contains(&"Send failed: Could not queue message for sending".to_string())
    );
    let back = open(&session);
    assert_eq!(back.id, id);
    assert_eq!(back.subject, "Lunch");
    assert!(back.is_shown);
    assert_eq!(back.account, alice, "on the account it was written for");
    assert!(writes_file(&out, id), "written down at once");
    assert_eq!(session.engine.queued_send_count(), 0);
    assert!(session.state.send_delay_elapsed(token).commands.is_empty());
}

#[test]
fn messages_being_written_stay_open_when_the_last_account_goes() {
    let mut session = Session::inbox();
    let alice = account(&session, ALICE);
    let other = write_in_window(&mut session, "Notes", "Keep these");
    let id = write(&mut session, "Plan", "Last words");

    let out = remove_all_but_alice_then_alice(&mut session);

    let inline = open(&session);
    assert_eq!(inline.id, id);
    assert_eq!(inline.subject, "Plan");
    assert!(inline.body.starts_with("Last words"), "{:?}", inline.body);
    assert_eq!(inline.account, alice);
    assert!(inline.from_choices.is_empty(), "no account to send from");
    let [window] = session.windows().try_into().expect("its window stays");
    assert_eq!((window.id, window.subject.as_str()), (other, "Notes"));
    assert!(!clears_file(&out, id) && !clears_file(&out, other));
}

#[test]
fn a_message_with_no_account_left_is_kept_in_its_file_and_not_sent() {
    let mut session = Session::inbox();
    let id = write(&mut session, "Plan", "Last words");
    remove_all_but_alice_then_alice(&mut session);
    session.apply(Intent::ComposerBody {
        id,
        body: "Last words, and more".into(),
        format: BodyFormat::Plain,
    });

    let local = session.state.autosave_local(id);
    assert!(writes_file(&local, id), "its file keeps it");
    assert_eq!(
        saves_to_drafts(&session.state.autosave_imap(id)),
        0,
        "no Drafts folder"
    );

    session.apply(Intent::RecipientAdd {
        id,
        field: crate::contract::RecipientField::To,
        text: "pat@example.com".into(),
    });
    let sent = session.apply(Intent::Send { id });
    assert!(sent.commands.is_empty(), "{:?}", sent.commands);
    assert!(
        !sent
            .effects
            .iter()
            .any(|e| matches!(e, Effect::HoldSend { .. }))
    );
    assert!(
        session
            .toast_texts()
            .contains(&"Could not queue message for sending".to_string()),
        "{:?}",
        session.toast_texts()
    );
    assert!(open(&session).is_shown);
}

#[test]
fn a_message_with_no_account_left_moves_to_the_next_account_added() {
    let mut session = Session::inbox();
    let mut ada = session.state.accounts[ALICE].clone();
    let id = write(&mut session, "Plan", "Last words");
    remove_all_but_alice_then_alice(&mut session);

    ada.id = AccountId(uuid::Uuid::from_u128(0xada));
    ada.email = "ada@mail.example".into();
    session
        .state
        .apply_event(alcedo_core::SyncEvent::AccountAdded(ada.clone()), &base());

    let moved = open(&session);
    assert_eq!(moved.id, id);
    assert_eq!(moved.account, ada.id);
    assert!(moved.body.starts_with("Last words"), "{:?}", moved.body);
    assert!(!moved.from_choices.is_empty());
}
