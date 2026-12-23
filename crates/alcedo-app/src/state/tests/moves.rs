//! Archive, junk, move, copy, drag, the folder picker and the row menu, with
//! the mock engine answering in the real engine's order.

use alcedo_core::Envelope;

use super::session::{Session, select_rows, special_folder};
use super::*;
use crate::contract::{FolderPickerDto, MenuDto, PickerMode, SettingChange, ToastDto};

/// The demo account with an Archive folder.
const CAROL: usize = 2;
/// The demo account with Projects folders and no Archive.
const ALICE: usize = 0;

fn folder_of(account: usize, special: SpecialUse) -> FolderId {
    special_folder(&MockFixture::standard(base()), account, special)
}

fn projects() -> FolderId {
    MockFixture::standard(base()).folders[ALICE]
        .1
        .iter()
        .find(|folder| folder.imap_name == "Projects")
        .expect("Alice has Projects")
        .id
}

fn showing(folder: FolderId) -> Session {
    Session::new(
        MockFixture::standard(base()),
        ViewKey::Folder { id: folder },
    )
}

fn carols_inbox() -> Session {
    showing(folder_of(CAROL, SpecialUse::Inbox))
}

fn view(session: &mut Session, folder: FolderId) {
    session.apply(Intent::SelectView {
        view: ViewKey::Folder { id: folder },
    });
    session.answer();
}

fn picker(session: &Session) -> FolderPickerDto {
    session
        .state
        .snapshot(0, &base())
        .picker
        .expect("a folder picker")
}

fn menu(session: &Session) -> Option<MenuDto> {
    session.state.snapshot(0, &base()).menu
}

fn undo_flags(toasts: &[ToastDto]) -> Vec<bool> {
    toasts.iter().map(|toast| toast.undo).collect()
}

fn saved_recents(out: &Outcome) -> Option<Vec<FolderId>> {
    out.effects.iter().find_map(|effect| match effect {
        Effect::SaveSettings { settings } => Some(settings.recent_move_folders.clone()),
        _ => None,
    })
}

#[test]
fn archive_takes_the_row_out_at_once_and_offers_undo() {
    let mut session = carols_inbox();
    let (first, second) = (session.row(0), session.row(1));

    let out = session.apply(Intent::Archive);

    assert!(sent(
        &out,
        UiCommand::MoveMessages {
            ids: vec![first],
            dest: SpecialUse::Archive,
        }
    ));
    assert!(!session.ids().contains(&first));
    assert_eq!(session.selected(), [second]);
    assert_eq!(session.toast_texts(), ["Message archived"]);
    assert_eq!(undo_flags(&session.toasts()), [true]);
    session.answer();
    assert!(!session.ids().contains(&first));
}

#[test]
fn undoing_an_archive_moves_the_message_back_and_selects_it() {
    let mut session = carols_inbox();
    let inbox = folder_of(CAROL, SpecialUse::Inbox);
    let first = session.row(0);
    session.apply(Intent::Archive);
    session.answer();

    let out = session.apply(Intent::Undo);

    assert!(sent(
        &out,
        UiCommand::MoveMessagesToFolder {
            ids: vec![first],
            dest: inbox,
        }
    ));
    assert_eq!(session.row(0), first);
    assert_eq!(session.selected(), [first]);
    assert_eq!(session.toast_texts(), ["Message moved back"]);
    assert_eq!(undo_flags(&session.toasts()), [false]);
    session.answer();
    view(&mut session, inbox);
    assert!(session.ids().contains(&first));
}

/// Whether undoing `intent` on a whole inbox with unread mail asks the engine
/// to make mail unread.
fn undo_marks_unread(mark_trash_read: bool, intent: Intent) -> bool {
    let mut session = carols_inbox();
    session.apply(Intent::SetSetting {
        change: SettingChange::MarkTrashRead(mark_trash_read),
    });
    session.apply(Intent::SelectAll);
    session.apply(intent);
    session.answer();
    let out = session.apply(Intent::Undo);
    let marks = |c: &UiCommand| {
        matches!(
            c,
            UiCommand::SetFlags {
                seen: Some(false),
                ..
            }
        )
    };
    out.commands.iter().any(marks)
}

#[test]
fn undo_makes_mail_unread_again_only_after_a_move_to_trash_marked_it_read() {
    let trash = folder_of(CAROL, SpecialUse::Trash);
    assert!(undo_marks_unread(true, Intent::MoveTo { folder: trash }));
    assert!(!undo_marks_unread(true, Intent::Archive));
    assert!(!undo_marks_unread(false, Intent::MoveTo { folder: trash }));
    assert!(!undo_marks_unread(false, Intent::Delete));
}

#[test]
fn undo_while_viewing_the_destination_takes_the_message_out_of_it() {
    let mut session = carols_inbox();
    let first = session.row(0);
    session.apply(Intent::Archive);
    session.answer();
    view(&mut session, folder_of(CAROL, SpecialUse::Archive));
    assert_eq!(session.ids(), [first]);

    session.apply(Intent::Undo);

    assert!(session.ids().is_empty());
    session.answer();
    assert!(session.ids().is_empty());
}

#[test]
fn a_move_that_fails_brings_the_row_back_and_withdraws_undo() {
    let mut session = carols_inbox();
    let first = session.row(0);
    session.engine.fail_moves_of(first);

    session.apply(Intent::Archive);
    let outcomes = session.answer();

    assert!(session.ids().contains(&first));
    assert!(session.toasts().iter().all(|toast| !toast.undo));
    assert!(
        session
            .toast_texts()
            .iter()
            .any(|text| text.starts_with("carol@yahoo.com: imap: UID MOVE")),
        "the error is said in a toast: {:?}",
        session.toast_texts()
    );
    assert!(
        outcomes
            .iter()
            .flat_map(|out| &out.patches)
            .any(|patch| matches!(patch, PatchKind::Toasts { .. }))
    );
}

#[test]
fn a_stale_list_without_an_error_keeps_undo() {
    let mut session = carols_inbox();
    let inbox = folder_of(CAROL, SpecialUse::Inbox);
    let before = folder_list(&MockFixture::standard(base()), inbox);
    session.apply(Intent::Archive);

    session.state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: before,
            kind: EnvelopeListKind::Folder(inbox),
        },
        &base(),
    );

    assert_eq!(undo_flags(&session.toasts()), [true]);
}

#[test]
fn archive_without_an_archive_folder_says_so_and_keeps_the_row() {
    let mut session = showing(folder_of(ALICE, SpecialUse::Inbox));
    let first = session.row(0);

    let out = session.apply(Intent::Archive);

    assert!(out.commands.is_empty());
    assert!(session.ids().contains(&first));
    assert_eq!(session.toast_texts(), ["No Archive folder on this account"]);
}

#[test]
fn mail_marked_as_spam_and_then_not_spam_goes_to_junk_and_back_to_the_inbox() {
    let mut session = showing(folder_of(ALICE, SpecialUse::Inbox));
    let first = session.row(0);

    session.apply(Intent::MarkJunk { junk: true });
    assert_eq!(session.toast_texts(), ["Message marked as spam"]);
    session.answer();
    view(&mut session, folder_of(ALICE, SpecialUse::Junk));
    assert_eq!(session.ids(), [first]);

    let out = session.apply(Intent::MarkJunk { junk: false });

    assert!(sent(
        &out,
        UiCommand::MoveMessages {
            ids: vec![first],
            dest: SpecialUse::Inbox,
        }
    ));
    assert_eq!(session.toast_texts(), ["Message moved to Inbox"]);
}

#[test]
fn moving_to_a_folder_says_where_and_remembers_it() {
    let mut session = showing(folder_of(ALICE, SpecialUse::Inbox));
    let first = session.row(0);

    let out = session.apply(Intent::MoveTo { folder: projects() });

    assert!(sent(
        &out,
        UiCommand::MoveMessagesToFolder {
            ids: vec![first],
            dest: projects(),
        }
    ));
    assert_eq!(saved_recents(&out), Some(vec![projects()]));
    assert_eq!(session.toast_texts(), ["Message moved to Projects"]);
    session.answer();
    assert!(!session.ids().contains(&first));
}

#[test]
fn moving_to_another_accounts_folder_is_refused() {
    let mut session = carols_inbox();
    let first = session.row(0);

    let out = session.apply(Intent::MoveTo { folder: projects() });

    assert!(out.commands.is_empty());
    assert!(session.ids().contains(&first));
    assert_eq!(
        session.toast_texts(),
        ["Cannot move messages from another account"]
    );
}

#[test]
fn copying_keeps_the_row_and_leaves_an_earlier_undo_in_place() {
    let mut session = carols_inbox();
    session.apply(Intent::Archive);
    session.answer();
    let selected = session.selected();
    let trash = folder_of(CAROL, SpecialUse::Trash);

    let out = session.apply(Intent::CopyTo { folder: trash });

    assert!(sent_exactly(
        &out,
        vec![UiCommand::CopyMessageToFolder {
            id: selected[0],
            dest: trash,
        }]
    ));
    assert!(session.ids().contains(&selected[0]));
    assert_eq!(
        session.toast_texts(),
        ["Message archived", "Message copied to Trash"]
    );
    assert_eq!(undo_flags(&session.toasts()), [true, false]);
}

#[test]
fn a_move_takes_undo_from_a_delete_still_running() {
    let mut session = carols_inbox();
    session.apply(Intent::Delete);
    let second = session.selected()[0];

    session.apply(Intent::Archive);
    session.answer();

    assert_eq!(session.toast_texts(), ["Message archived"]);
    let out = session.apply(Intent::Undo);
    assert!(sent(
        &out,
        UiCommand::MoveMessagesToFolder {
            ids: vec![second],
            dest: folder_of(CAROL, SpecialUse::Inbox),
        }
    ));
}

#[test]
fn a_delete_overtaken_by_a_move_still_reports_its_failure() {
    let mut session = carols_inbox();
    let first = session.row(0);
    session.engine.fail_deletes_of(first);
    session.apply(Intent::Delete);

    session.apply(Intent::Archive);
    session.answer();

    assert!(session.ids().contains(&first));
    let texts = session.toast_texts();
    assert_eq!(texts.len(), 2, "{texts:?}");
    assert_eq!(texts[0], "Message archived");
    assert_eq!(undo_flags(&session.toasts()), [true, false]);
}

#[test]
fn the_archive_key_and_undo_action_work() {
    let mut session = carols_inbox();
    let first = session.row(0);
    let key = crate::actions::find("win.mail-archive").expect("archive action");
    assert_eq!(key.bindings[0].keys, ["e"]);

    session.apply(Intent::RunAction {
        id: "win.mail-archive".into(),
    });
    session.answer();
    assert!(!session.ids().contains(&first));

    session.apply(Intent::RunAction {
        id: "win.mail-undo".into(),
    });
    assert!(session.ids().contains(&first));
}

#[test]
fn the_picker_cannot_choose_the_folder_the_mail_is_in() {
    let mut session = showing(folder_of(ALICE, SpecialUse::Inbox));

    session.apply(Intent::OpenFolderPicker {
        mode: PickerMode::Move,
    });

    let shown = picker(&session);
    assert_eq!(shown.title, "Move to Folder");
    assert_eq!(shown.accept_label, "Move");
    let enabled = |label: &str| {
        shown
            .rows
            .iter()
            .find(|row| row.label == label)
            .expect("a row")
            .enabled
    };
    assert!(!enabled("Inbox"));
    assert!(enabled("Projects"));
}

#[test]
fn choosing_a_folder_in_the_picker_moves_the_selection_and_closes_it() {
    let mut session = showing(folder_of(ALICE, SpecialUse::Inbox));
    select_rows(&mut session, &[0, 1]);
    let chosen = session.selected();
    session.apply(Intent::OpenFolderPicker {
        mode: PickerMode::Move,
    });
    let id = picker(&session).id;

    let out = session.apply(Intent::AnswerPicker {
        id,
        folder: Some(projects()),
    });

    assert!(sent(
        &out,
        UiCommand::MoveMessagesToFolder {
            ids: chosen,
            dest: projects(),
        }
    ));
    assert!(session.state.snapshot(0, &base()).picker.is_none());
    assert_eq!(session.toast_texts(), ["2 messages moved to Projects"]);
}

#[test]
fn an_answer_to_a_closed_picker_does_nothing() {
    let mut session = showing(folder_of(ALICE, SpecialUse::Inbox));
    session.apply(Intent::OpenFolderPicker {
        mode: PickerMode::Move,
    });
    let id = picker(&session).id;
    session.apply(Intent::AnswerPicker { id, folder: None });

    let out = session.apply(Intent::AnswerPicker {
        id,
        folder: Some(projects()),
    });

    assert!(out.commands.is_empty() && out.patches.is_empty());
}

#[test]
fn filtering_the_picker_with_no_match_says_so() {
    let mut session = showing(folder_of(ALICE, SpecialUse::Inbox));
    session.apply(Intent::OpenFolderPicker {
        mode: PickerMode::Copy,
    });
    let id = picker(&session).id;

    session.apply(Intent::FilterPicker {
        id,
        query: "no such folder".into(),
    });

    let shown = picker(&session);
    assert!(shown.rows.is_empty());
    assert_eq!(shown.empty_title, "No matching folders");
    assert_eq!(shown.query, "no such folder");
}

/// A row of each of two accounts, selected in "All Inboxes".
fn two_accounts_selected() -> (Session, Vec<Envelope>) {
    let mut session = Session::new(MockFixture::standard(base()), ViewKey::Everything);
    let rows: Vec<Envelope> = session
        .ids()
        .iter()
        .filter_map(|id| session.state.list.find(*id).cloned())
        .collect();
    let other = rows
        .iter()
        .position(|row| row.account_id != rows[0].account_id)
        .expect("two accounts in All Inboxes");
    select_rows(&mut session, &[0, other]);
    let selected = vec![rows[0].clone(), rows[other].clone()];
    (session, selected)
}

#[test]
fn a_selection_spanning_accounts_gets_one_picker_each() {
    let (mut session, selected) = two_accounts_selected();
    session.apply(Intent::OpenFolderPicker {
        mode: PickerMode::Move,
    });
    let first = picker(&session).id;
    let trash = MockFixture::standard(base())
        .folders
        .iter()
        .find(|(account, _)| *account == selected[0].account_id)
        .and_then(|(_, folders)| folders.iter().find(|f| f.special == SpecialUse::Trash))
        .expect("trash")
        .id;

    let out = session.apply(Intent::AnswerPicker {
        id: first,
        folder: Some(trash),
    });

    assert!(sent(
        &out,
        UiCommand::MoveMessagesToFolder {
            ids: vec![selected[0].id],
            dest: trash,
        }
    ));
    assert_ne!(picker(&session).id, first);
}

#[test]
fn cancelling_a_picker_drops_the_accounts_still_waiting() {
    let (mut session, _) = two_accounts_selected();
    session.apply(Intent::OpenFolderPicker {
        mode: PickerMode::Move,
    });
    let id = picker(&session).id;

    let out = session.apply(Intent::AnswerPicker { id, folder: None });

    assert!(out.commands.is_empty());
    assert!(session.state.snapshot(0, &base()).picker.is_none());
}

#[test]
fn dragging_a_row_outside_the_selection_moves_only_that_row() {
    let mut session = showing(folder_of(ALICE, SpecialUse::Inbox));
    let (selected, dragged) = (session.row(0), session.row(2));

    let out = session.apply(Intent::DropOnFolder {
        folder: projects(),
        id: dragged,
        copy: false,
    });

    assert!(sent(
        &out,
        UiCommand::MoveMessagesToFolder {
            ids: vec![dragged],
            dest: projects(),
        }
    ));
    assert_eq!(session.selected(), [selected]);
}

#[test]
fn dragging_a_selected_row_takes_the_whole_selection() {
    let mut session = showing(folder_of(ALICE, SpecialUse::Inbox));
    select_rows(&mut session, &[0, 1]);
    let chosen = session.selected();

    let out = session.apply(Intent::DropOnFolder {
        folder: projects(),
        id: chosen[1],
        copy: true,
    });

    assert!(sent_exactly(
        &out,
        chosen
            .iter()
            .map(|&id| UiCommand::CopyMessageToFolder {
                id,
                dest: projects(),
            })
            .collect()
    ));
}

#[test]
fn dropping_mail_on_the_folder_it_is_in_does_nothing() {
    let inbox = folder_of(ALICE, SpecialUse::Inbox);
    let mut session = showing(inbox);
    let dragged = session.row(0);

    let out = session.apply(Intent::DropOnFolder {
        folder: inbox,
        id: dragged,
        copy: false,
    });

    assert!(out.commands.is_empty() && out.patches.is_empty());
}

#[test]
fn right_click_outside_the_selection_selects_that_row_first() {
    let mut session = carols_inbox();
    select_rows(&mut session, &[0, 1]);
    let target = session.row(3);

    session.apply(Intent::OpenRowMenu { id: target });

    assert_eq!(session.selected(), [target]);
    assert!(menu(&session).is_some());
}

#[test]
fn right_click_inside_the_selection_keeps_it() {
    let mut session = carols_inbox();
    select_rows(&mut session, &[0, 1]);
    let chosen = session.selected();

    session.apply(Intent::OpenRowMenu { id: chosen[1] });

    assert_eq!(session.selected(), chosen);
}

#[test]
fn the_row_menu_offers_what_applies_and_closes_when_used() {
    let mut session = carols_inbox();
    session.apply(Intent::OpenRowMenu { id: session.row(0) });
    let items: Vec<(String, bool)> = menu(&session)
        .expect("menu")
        .items()
        .map(|item| (item.label.clone(), item.enabled))
        .collect();
    let enabled = |label: &str| {
        items
            .iter()
            .find(|(name, _)| name == label)
            .expect("menu item")
            .1
    };
    assert!(enabled("Archive") && enabled("Delete") && enabled("Move to Folder…"));
    assert!(enabled("Mark as Spam") && !enabled("Mark as Not Spam"));
    assert!(enabled("Reply") && enabled("Reply All") && enabled("Forward"));
    // One message selected: a rule can be made from it (5.13).
    assert!(enabled("Create Rule…"));

    session.apply(Intent::RunAction {
        id: "win.mail-archive".into(),
    });

    assert!(menu(&session).is_none());
}

#[test]
fn the_picker_lists_recent_folders_first_under_their_heading() {
    let mut session = showing(folder_of(ALICE, SpecialUse::Inbox));
    session.apply(Intent::MoveTo { folder: projects() });
    session.answer();

    session.apply(Intent::OpenFolderPicker {
        mode: PickerMode::Move,
    });

    let rows = picker(&session).rows;
    assert_eq!((rows[0].id, rows[0].label.as_str()), (None, "Recent"));
    assert_eq!(rows[1].id, Some(projects()));
    assert!(rows[1].enabled);
    assert!(rows.iter().all(|row| !row.label.is_empty()));
}

#[test]
fn another_accounts_error_keeps_undo_for_a_move_that_worked() {
    let fixture = MockFixture::standard(base());
    let inbox = folder_of(ALICE, SpecialUse::Inbox);
    let other = fixture.accounts[CAROL].id;
    let mut session = showing(inbox);
    session.apply(Intent::MoveTo { folder: projects() });
    session.answer();
    // A list of the inbox made before the move, then an unrelated error.
    session.state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: folder_list(&fixture, inbox),
            kind: EnvelopeListKind::Folder(inbox),
        },
        &base(),
    );
    session.state.apply_event(
        SyncEvent::Error {
            account: Some(other),
            message: "connection refused".into(),
        },
        &base(),
    );

    assert_eq!(undo_flags(&session.toasts()), [true], "Undo stays");
}

#[test]
fn a_picker_filter_longer_than_any_folder_name_is_refused() {
    let mut session = showing(folder_of(ALICE, SpecialUse::Inbox));
    session.apply(Intent::OpenFolderPicker {
        mode: PickerMode::Copy,
    });
    let id = picker(&session).id;

    let refused = session.state.apply_intent(
        Intent::FilterPicker {
            id,
            query: "x".repeat(201),
        },
        &base(),
    );

    assert_eq!(refused.err(), Some(IntentError::QueryTooLong));
    assert_eq!(picker(&session).query, "");
}
