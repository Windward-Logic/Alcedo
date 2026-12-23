//! Delete, permanent delete and undo, with the mock engine answering in the
//! real engine's order. The rules are those of the GNOME window
//! (`mail/delete.rs`); the ported unit tests sit beside the rules in
//! `pending_delete` and `delete_text`.

use alcedo_core::{AccountId, Envelope};

use super::session::{Session, select_rows, special_folder};
use super::*;

fn removed_of(out: &Outcome) -> Vec<MessageId> {
    out.commands
        .iter()
        .find_map(|command| match command {
            UiCommand::DeleteMessages { ids } | UiCommand::ExpungeMessages { ids } => {
                Some(ids.clone())
            }
            _ => None,
        })
        .unwrap_or_default()
}

#[test]
fn delete_takes_the_row_out_at_once_and_opens_the_next() {
    let mut session = Session::inbox();
    select_rows(&mut session, &[1]);
    let (gone, next) = (session.row(1), session.row(2));

    let out = session.apply(Intent::Delete);

    assert_eq!(removed_of(&out), [gone]);
    assert!(!session.ids().contains(&gone));
    assert_eq!(session.selected(), [next]);
    assert_eq!(session.state.open_id(), Some(next));
    assert!(sent(&out, UiCommand::OpenMessage(next)));
    let toasts = session.toasts();
    assert_eq!(toasts[0].text, "Moving to Trash…");
    assert!(toasts[0].undo);
    assert_eq!(toasts[0].timeout_ms, None, "stays until the engine answers");
}

#[test]
fn deleting_the_bottom_row_moves_up() {
    let mut session = Session::inbox();
    let last = session.ids().len() - 1;
    select_rows(&mut session, &[last]);
    let above = session.row(last - 1);

    session.apply(Intent::Delete);

    assert_eq!(session.selected(), [above]);
}

#[test]
fn deleting_every_row_leaves_nothing_open() {
    let mut session = Session::inbox();
    session.apply(Intent::SelectAll);

    session.apply(Intent::Delete);
    session.answer();

    assert!(session.ids().is_empty());
    assert_eq!(session.state.open_id(), None);
    let count = session.toast_texts();
    assert!(count[0].starts_with("Moved ") && count[0].ends_with(" messages to Trash."));
}

#[test]
fn the_engines_list_turns_the_toast_into_a_timed_result_with_undo() {
    let mut session = Session::inbox();
    let gone = session.row(0);
    session.apply(Intent::Delete);

    session.answer();

    assert!(!session.ids().contains(&gone));
    let toasts = session.toasts();
    assert_eq!(toasts.len(), 1);
    assert_eq!(toasts[0].text, "Moved to Trash.");
    assert!(toasts[0].undo);
    assert_eq!(toasts[0].timeout_ms, Some(8_000));
}

#[test]
fn a_list_still_holding_a_deleted_row_does_not_bring_it_back() {
    let mut session = Session::inbox();
    let gone = session.row(0);
    let ViewKey::Folder { id: inbox } = session.state.view else {
        panic!("a folder view");
    };
    let stale: Vec<Envelope> = session
        .ids()
        .iter()
        .filter_map(|id| session.state.list.find(*id).cloned())
        .collect();
    session.apply(Intent::Delete);

    session.state.apply_event(
        SyncEvent::EnvelopesAppended {
            folder: inbox,
            envelopes: stale,
        },
        &base(),
    );

    assert!(!session.ids().contains(&gone));
    assert_eq!(session.toast_texts(), ["Moving to Trash…"]);
}

#[test]
fn undo_brings_the_message_back_selected_and_open() {
    let mut session = Session::inbox();
    select_rows(&mut session, &[1]);
    let deleted = session.row(1);
    let before = session.ids();
    session.apply(Intent::Delete);
    session.answer();

    let out = session.apply(Intent::Undo);
    assert_eq!(session.selected(), [deleted]);
    session.answer();

    assert!(
        out.commands
            .iter()
            .any(|c| matches!(c, UiCommand::UndeleteMessage { id, .. } if *id == deleted))
    );
    assert_eq!(session.ids(), before);
    assert_eq!(session.selected(), [deleted]);
    assert_eq!(session.state.open_id(), Some(deleted));
    assert!(session.toasts().is_empty());
}

/// Whether each message of the list is read.
fn read_states(session: &Session) -> Vec<(MessageId, bool)> {
    let rows = session.state.list.window(0, session.state.list.len());
    rows.iter().map(|e| (e.id, e.seen)).collect()
}

#[test]
fn undo_makes_mail_unread_again_that_the_move_to_trash_marked_read() {
    for engine_answers_first in [true, false] {
        let mut session = Session::inbox();
        session.apply(Intent::SelectAll);
        let before = read_states(&session);
        let unread: Vec<MessageId> = before
            .iter()
            .filter_map(|(id, seen)| (!seen).then_some(*id))
            .collect();
        assert!(unread.len() > 1, "unread demo mail");
        session.apply(Intent::Delete);
        if engine_answers_first {
            session.answer();
        }

        let out = session.apply(Intent::Undo);
        session.answer();

        let last_move = out
            .commands
            .iter()
            .rposition(|c| matches!(c, UiCommand::UndeleteMessage { .. }));
        let marked = out.commands.iter().position(|c| {
            matches!(c, UiCommand::SetFlags { ids, seen: Some(false), .. }
                if ids.iter().collect::<HashSet<_>>() == unread.iter().collect())
        });
        assert!(last_move < marked, "{:?}", out.commands);
        assert_eq!(read_states(&session), before);
    }
}

#[test]
fn undo_before_the_engine_answered_never_loses_the_restored_row() {
    let mut session = Session::inbox();
    let deleted = session.row(0);
    session.apply(Intent::Delete);
    session.apply(Intent::Undo);

    // The delete's own lists arrive first, without the message.
    let outcomes = session.answer();

    assert_eq!(session.selected(), [deleted]);
    assert_eq!(session.state.open_id(), Some(deleted));
    // No neighbour was opened on the way, which would have marked it read.
    let opened_another = outcomes
        .iter()
        .flat_map(|out| &out.commands)
        .any(|command| matches!(command, UiCommand::OpenMessage(id) if *id != deleted));
    assert!(!opened_another);
}

#[test]
fn a_restored_message_removed_later_by_someone_else_goes() {
    let mut session = Session::inbox();
    let deleted = session.row(0);
    session.apply(Intent::Delete);
    session.apply(Intent::Undo);
    session.answer();

    session
        .state
        .apply_event(SyncEvent::EnvelopeRemoved { id: deleted }, &base());

    assert!(!session.ids().contains(&deleted));
}

/// GNOME offers Undo only for the part confirmed last; see
/// `Removals::released`.
#[test]
fn undo_after_a_delete_across_accounts_restores_every_message() {
    let mut session = Session::new(MockFixture::standard(base()), ViewKey::Everything);
    let accounts: HashSet<AccountId> = session
        .state
        .list
        .window(0, session.state.list.len())
        .iter()
        .map(|e| e.account_id)
        .collect();
    assert_eq!(accounts.len(), 3);
    let before: HashSet<MessageId> = session.ids().into_iter().collect();
    session.apply(Intent::SelectAll);
    session.apply(Intent::Delete);
    session.answer();
    assert!(session.ids().is_empty());

    session.apply(Intent::Undo);
    session.answer();

    assert_eq!(session.ids().into_iter().collect::<HashSet<_>>(), before);
}

#[test]
fn a_refused_delete_brings_the_row_back_with_an_error() {
    let mut session = Session::inbox();
    let kept = session.row(0);
    let before = session.ids();
    session.engine.fail_deletes_of(kept);
    session.apply(Intent::Delete);

    session.answer();

    assert_eq!(session.ids(), before);
    let toasts = session.toasts();
    assert_eq!(toasts.len(), 1);
    assert_eq!(toasts[0].text, "Couldn't move to Trash.");
    assert!(!toasts[0].undo);
    assert_eq!(toasts[0].timeout_ms, Some(8_000));
}

#[test]
fn a_delete_that_could_not_be_sent_asks_for_the_list_again() {
    let mut session = Session::inbox();
    let kept = session.row(0);
    let before = session.ids();
    session.apply(Intent::Delete);
    // The router answers for an account that is not connected: no lists.
    session.unsent.clear();

    let out = session.state.apply_event(
        SyncEvent::MessageDeleteFailed {
            ids: vec![kept],
            reason: "broken pipe".into(),
        },
        &base(),
    );
    session.unsent.extend(out.commands);
    session.answer();

    assert_eq!(session.ids(), before);
    assert_eq!(
        session.toast_texts(),
        ["Couldn't move to Trash — connection lost"]
    );
}

#[test]
fn delete_permanently_asks_first_and_cancel_keeps_everything() {
    let mut session = Session::inbox();
    let before = session.ids();

    let asked = session.apply(Intent::DeletePermanently);

    assert!(asked.commands.is_empty());
    let question = session.question().unwrap();
    assert_eq!(question.title, "Delete this message permanently?");
    assert_eq!(question.accept_label, "Delete Permanently");
    assert_eq!(question.cancel_label, "Cancel");

    let cancelled = session.reply(false);

    assert!(cancelled.commands.is_empty());
    assert_eq!(session.question(), None);
    assert_eq!(session.ids(), before);
}

#[test]
fn an_accepted_permanent_delete_erases_and_offers_no_undo() {
    let mut session = Session::inbox();
    let gone = session.row(0);
    session.apply(Intent::DeletePermanently);

    let out = session.reply(true);

    assert!(matches!(
        out.commands.first(),
        Some(UiCommand::ExpungeMessages { ids }) if *ids == [gone]
    ));
    assert_eq!(session.toast_texts(), ["Deleting permanently…"]);
    session.answer();
    assert!(!session.ids().contains(&gone));
    let toasts = session.toasts();
    assert_eq!(toasts[0].text, "Permanently deleted.");
    assert!(!toasts[0].undo);
}

#[test]
fn an_answer_to_an_old_question_does_nothing() {
    let mut session = Session::inbox();
    session.apply(Intent::DeletePermanently);
    let old = session.question().unwrap().id;
    session.reply(false);
    session.apply(Intent::DeletePermanently);

    let out = session.apply(Intent::AnswerConfirm {
        id: old,
        accept: true,
        date: None,
        other: false,
    });

    assert!(out.commands.is_empty());
    assert!(session.question().is_some());
}

#[test]
fn deleting_twice_before_the_question_shows_asks_once() {
    let mut session = Session::inbox();
    session.apply(Intent::DeletePermanently);
    session.apply(Intent::DeletePermanently);

    let out = session.reply(false);

    assert!(out.commands.is_empty());
    assert!(session.question().is_none(), "{:?}", session.question());
}

#[test]
fn delete_in_trash_asks_first() {
    let mut session = Session::inbox();
    session.apply(Intent::Delete);
    session.answer();
    let fixture = MockFixture::standard(base());
    let trash = special_folder(&fixture, 0, SpecialUse::Trash);
    session.apply(Intent::SelectView {
        view: ViewKey::Folder { id: trash },
    });
    session.answer();

    let out = session.apply(Intent::Delete);

    assert!(removed_of(&out).is_empty());
    assert!(session.question().is_some());
}

/// The demo's second account has no Trash folder. One mail of it and one of
/// the first account are selected: the first can only be deleted for good, the
/// second goes to Trash. Returns the session, the mail that is erased and the
/// mail that moves.
fn mixed_delete_session() -> (Session, MessageId, MessageId) {
    let mut fixture = MockFixture::standard(base());
    fixture.folders[1]
        .1
        .retain(|folder| folder.special != SpecialUse::Trash);
    let without_trash = fixture.accounts[1].id;
    let mut session = Session::new(fixture, ViewKey::Everything);
    let ids = session.ids();
    let account_of = |session: &Session, id| session.state.list.find(id).unwrap().account_id;
    let erased = *ids
        .iter()
        .find(|id| account_of(&session, **id) == without_trash)
        .unwrap();
    let moved = *ids
        .iter()
        .find(|id| account_of(&session, **id) != without_trash)
        .unwrap();
    let row_of = |id| ids.iter().position(|other| *other == id).unwrap();
    select_rows(&mut session, &[row_of(erased), row_of(moved)]);
    (session, erased, moved)
}

fn expunged_of(out: &Outcome) -> Vec<MessageId> {
    out.commands
        .iter()
        .find_map(|command| match command {
            UiCommand::ExpungeMessages { ids } => Some(ids.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// Phase 2 review finding 6, owner's choice B: nothing moves until the whole
/// selection has been asked about.
#[test]
fn a_delete_of_mail_that_goes_to_trash_and_mail_that_does_not_asks_before_anything_moves() {
    let (mut session, erased, moved) = mixed_delete_session();
    let before = session.ids();

    let out = session.apply(Intent::Delete);

    assert!(out.commands.is_empty(), "{:?}", out.commands);
    assert_eq!(session.ids(), before, "no row is taken out yet");
    assert!(session.selected().contains(&erased) && session.selected().contains(&moved));
    assert!(session.toasts().is_empty());
    let question = session.question().expect("a question");
    assert_eq!(question.title, "Delete 2 messages?");
    assert_eq!(question.accept_label, "Delete");
}

#[test]
fn answering_no_to_a_mixed_delete_moves_nothing() {
    let (mut session, _, _) = mixed_delete_session();
    let before = session.ids();
    session.apply(Intent::Delete);

    let out = session.reply(false);

    assert!(out.commands.is_empty());
    assert_eq!(session.ids(), before);
    assert!(session.toasts().is_empty());
    assert_eq!(session.question(), None);
}

#[test]
fn answering_yes_to_a_mixed_delete_moves_one_part_erases_the_other_and_undo_brings_back_the_moved_part()
 {
    let (mut session, erased, moved) = mixed_delete_session();
    session.apply(Intent::Delete);

    let out = session.reply(true);

    assert_eq!(removed_of(&out), [moved]);
    assert_eq!(expunged_of(&out), [erased]);
    let toasts = session.toasts();
    assert_eq!(toasts.len(), 1);
    assert_eq!(toasts[0].text, "Deleting 2 messages…");
    assert!(toasts[0].undo, "the Trash part can still be undone");

    session.answer();

    let toasts = session.toasts();
    assert_eq!(toasts[0].text, "Deleted 2 messages.");
    assert!(toasts[0].undo, "Undo is kept once the engine has answered");
    assert!(!session.ids().contains(&erased) && !session.ids().contains(&moved));

    let undo = session.apply(Intent::Undo);

    let undeleted: Vec<MessageId> = undo
        .commands
        .iter()
        .filter_map(|command| match command {
            UiCommand::UndeleteMessage { id, .. } => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(undeleted, [moved], "only the Trash part comes back");
    session.answer();
    assert!(session.ids().contains(&moved));
    assert!(!session.ids().contains(&erased));
}

/// Undo takes the delete's bookkeeping with it; the part that was erased can
/// still fail, and that must be said.
#[test]
fn a_mixed_delete_whose_erased_part_fails_after_undo_still_says_so() {
    let (mut session, erased, moved) = mixed_delete_session();
    session.engine.fail_deletes_of(erased);
    session.apply(Intent::Delete);
    session.reply(true);
    assert_eq!(session.toasts()[0].text, "Deleting 2 messages…");

    session.apply(Intent::Undo);
    session.answer();

    assert!(session.ids().contains(&moved));
    assert!(session.ids().contains(&erased), "the row came back");
    let texts = session.toast_texts();
    assert!(
        texts.iter().any(|text| text.starts_with("Couldn't")),
        "{texts:?}"
    );
}

#[test]
fn trash_is_listed_by_when_each_message_was_deleted() {
    let fixture = MockFixture::standard(base());
    let trash = special_folder(&fixture, 0, SpecialUse::Trash);
    let inbox = inbox_of(&fixture, 0).id;
    let mut state = state_with(&fixture, ViewKey::Folder { id: trash });
    let mut envelopes: Vec<Envelope> = folder_list(&fixture, inbox).into_iter().take(3).collect();
    envelopes.sort_by(|a, b| b.date.cmp(&a.date));
    let ids: Vec<MessageId> = envelopes.iter().map(|e| e.id).collect();
    for envelope in &mut envelopes {
        envelope.folder_id = trash;
    }
    // The oldest mail was deleted last; the newest has no deletion time.
    envelopes[2].deleted_at = Some(base());
    envelopes[1].deleted_at = Some(base() - chrono::Duration::hours(1));

    state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes,
            kind: EnvelopeListKind::Folder(trash),
        },
        &base(),
    );

    assert_eq!(
        state.list.ids().collect::<Vec<_>>(),
        [ids[2], ids[1], ids[0]]
    );
}

#[test]
fn delete_and_undo_keys_do_nothing_when_they_do_not_apply() {
    let mut session = Session::inbox();
    session.apply(Intent::Delete);
    session.answer();
    let toast = session.toasts()[0].id;
    session.apply(Intent::DismissToast { id: toast });

    let undo = run(&mut session.state, "win.mail-undo");

    assert!(undo.commands.is_empty());
    assert!(session.toasts().is_empty());
    session.apply(Intent::Select {
        ids: Vec::new(),
        mode: SelectMode::Replace,
    });
    let delete = run(&mut session.state, "win.mail-delete");
    assert!(delete.commands.is_empty());
    assert!(delete.patches.is_empty());
}

#[test]
fn delete_keys_run_from_the_action_table() {
    let mut session = Session::inbox();
    let gone = session.row(0);

    let out = run(&mut session.state, "win.mail-delete");

    assert_eq!(removed_of(&out), [gone]);
    run(&mut session.state, "win.mail-delete-permanently");
    assert!(session.state.snapshot(0, &base()).confirm.is_some());
}

/// Phase 1 review note 9: as in GNOME, losing the open mail to another client
/// opens the next one, which marks it read.
#[test]
fn a_message_removed_elsewhere_while_open_opens_the_next() {
    let mut session = Session::inbox();
    let (open, next) = (session.row(0), session.row(1));

    let out = session
        .state
        .apply_event(SyncEvent::EnvelopeRemoved { id: open }, &base());

    assert_eq!(session.state.open_id(), Some(next));
    assert!(sent(&out, UiCommand::OpenMessage(next)));
}

#[test]
fn another_folders_empty_first_list_does_not_finish_a_delete() {
    let mut session = Session::inbox();
    session.apply(Intent::Delete);
    session.unsent.clear();
    let fixture = MockFixture::standard(base());
    let sent_folder = special_folder(&fixture, 0, SpecialUse::Sent);
    session.apply(Intent::SelectView {
        view: ViewKey::Folder { id: sent_folder },
    });

    session.state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: Vec::new(),
            kind: EnvelopeListKind::Folder(sent_folder),
        },
        &base(),
    );

    assert_eq!(session.toast_texts(), ["Moving to Trash…"]);
}

#[test]
fn a_delete_that_fails_after_a_later_delete_began_still_says_so() {
    let mut session = Session::inbox();
    let first = session.row(0);
    session.engine.fail_deletes_of(first);
    session.apply(Intent::Delete);
    // Delete again before the engine has answered the first one.
    session.apply(Intent::Delete);

    session.answer();

    assert!(session.ids().contains(&first), "the row came back");
    let texts = session.toast_texts();
    assert!(
        texts.contains(&"Couldn't move to Trash.".to_string()),
        "{texts:?}"
    );
    assert!(texts.contains(&"Moved to Trash.".to_string()), "{texts:?}");
}

#[test]
fn another_accounts_error_does_not_let_an_old_list_take_back_an_undone_delete() {
    let fixture = MockFixture::standard(base());
    let other = fixture.accounts[1].id;
    let inbox = inbox_of(&fixture, 0).id;
    let mut session = Session::inbox();
    let gone = session.row(0);
    session.apply(Intent::Delete);
    session.answer();
    session.apply(Intent::Undo);
    // Before the engine has moved it back: another account fails, then a
    // list made before the Undo arrives.
    session.state.apply_event(
        SyncEvent::Error {
            account: Some(other),
            message: "connection refused".into(),
        },
        &base(),
    );
    let old_list: Vec<Envelope> = folder_list(&fixture, inbox)
        .into_iter()
        .filter(|envelope| envelope.id != gone)
        .collect();
    session.state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: old_list,
            kind: EnvelopeListKind::Folder(inbox),
        },
        &base(),
    );

    assert!(session.ids().contains(&gone));
    assert_eq!(session.selected(), [gone]);
}
