//! The mock's folder answers, checked against what `alcedo-sync` sends.

use alcedo_core::Folder;

use super::*;

/// One word per event, with a status's text.
fn shape(events: &[SyncEvent]) -> Vec<String> {
    events
        .iter()
        .map(|event| match event {
            SyncEvent::Status { text, .. } => text.clone(),
            SyncEvent::Error { message, .. } => format!("error: {message}"),
            SyncEvent::EnvelopesReplaced { .. } => "list".into(),
            SyncEvent::EnvelopesAppended { .. } => "append".into(),
            SyncEvent::FoldersUpdated { .. } => "folders".into(),
            SyncEvent::UnreadCounts { .. } => "counts".into(),
            SyncEvent::FolderDeleteFinished {
                removed,
                moved_to_trash,
                ..
            } => format!("finished {removed} {moved_to_trash}"),
            _ => "other".into(),
        })
        .collect()
}

fn first_account(state: &EngineState) -> AccountId {
    state.fixture.accounts[0].id
}

fn folders(state: &EngineState) -> &[Folder] {
    &state.fixture.folders[0].1
}

fn special(state: &EngineState, special: SpecialUse) -> Folder {
    folders(state)
        .iter()
        .find(|folder| folder.special == special)
        .expect("fixture folder")
        .clone()
}

fn named(state: &EngineState, imap_name: &str) -> Option<Folder> {
    folders(state)
        .iter()
        .find(|folder| folder.imap_name == imap_name)
        .cloned()
}

fn create(state: &mut EngineState, parent: Option<FolderId>, name: &str) -> Vec<SyncEvent> {
    let account = first_account(state);
    state.handle(UiCommand::CreateFolder {
        account,
        parent,
        name: name.into(),
    })
}

fn mail_in(state: &EngineState, folder: FolderId) -> usize {
    state.sorted(|envelope| envelope.folder_id == folder).len()
}

#[test]
fn a_new_folder_is_listed_then_synced() {
    let mut state = engine();

    let events = create(&mut state, None, "Receipts");

    assert_eq!(
        shape(&events),
        [
            "Creating Receipts…",
            "folders",
            "Syncing Receipts…",
            "append",
            "IDLE"
        ]
    );
    let folder = named(&state, "Receipts").expect("created");
    assert_eq!(folder.special, SpecialUse::Other);
    assert!(folder.selectable);
}

#[test]
fn a_folder_name_already_in_use_is_refused() {
    let mut state = engine();
    create(&mut state, None, "Receipts");

    let events = create(&mut state, None, "Receipts");

    assert_eq!(
        shape(&events),
        ["error: A folder with this name already exists", "IDLE"]
    );
}

#[test]
fn renaming_keeps_the_folder_id_and_renames_its_subfolders() {
    let mut state = engine();
    create(&mut state, None, "Receipts");
    let parent = named(&state, "Receipts").expect("created");
    create(&mut state, Some(parent.id), "2026");

    let events = state.handle(UiCommand::RenameFolder {
        id: parent.id,
        parent: None,
        name: "Bills".into(),
    });

    assert_eq!(shape(&events), ["Renaming Receipts…", "folders", "IDLE"]);
    assert_eq!(named(&state, "Bills").expect("renamed").id, parent.id);
    assert!(named(&state, "Bills/2026").is_some());
    assert!(named(&state, "Receipts/2026").is_none());
}

#[test]
fn a_system_folder_cannot_be_renamed_or_deleted() {
    let mut state = engine();
    let inbox = special(&state, SpecialUse::Inbox);

    let renamed = state.handle(UiCommand::RenameFolder {
        id: inbox.id,
        parent: None,
        name: "Mail".into(),
    });
    let deleted = state.handle(UiCommand::DeleteFolder(inbox.id));

    for events in [renamed, deleted] {
        assert_eq!(shape(&events), ["error: This folder cannot be modified"]);
    }
}

#[test]
fn deleting_a_folder_removes_its_subfolders_with_no_finished_event() {
    let mut state = engine();
    create(&mut state, None, "Receipts");
    let parent = named(&state, "Receipts").expect("created");
    create(&mut state, Some(parent.id), "2026");

    let events = state.handle(UiCommand::DeleteFolder(parent.id));

    assert_eq!(shape(&events), ["Deleting Receipts…", "folders", "IDLE"]);
    assert!(named(&state, "Receipts").is_none());
    assert!(named(&state, "Receipts/2026").is_none());
}

#[test]
fn a_failing_folder_delete_lists_the_folder_still_there_then_the_error() {
    let mut state = engine();
    create(&mut state, None, "Receipts");
    let folder = named(&state, "Receipts").expect("created");
    state.fail_folder_deletes_of(folder.id);

    let events = state.handle(UiCommand::DeleteFolder(folder.id));

    assert_eq!(
        shape(&events),
        [
            "Deleting Receipts…",
            "folders",
            "error: imap: DELETE failed",
            "IDLE"
        ]
    );
    assert!(named(&state, "Receipts").is_some());
}

#[test]
fn emptying_the_inbox_moves_its_mail_to_the_trash_as_read() {
    let mut state = engine();
    let inbox = special(&state, SpecialUse::Inbox);
    let trash = special(&state, SpecialUse::Trash);
    let moved = mail_in(&state, inbox.id);
    let trashed = mail_in(&state, trash.id);

    let events = state.handle(UiCommand::EmptyFolder(inbox.id));

    assert_eq!(shape(&events)[0], "Emptying Inbox…");
    assert_eq!(mail_in(&state, inbox.id), 0);
    assert_eq!(mail_in(&state, trash.id), trashed + moved);
    assert!(
        state
            .sorted(|e| e.folder_id == trash.id)
            .iter()
            .filter(|e| e.deleted_at.is_some())
            .all(|e| e.seen)
    );
}

#[test]
fn emptying_the_trash_erases_its_mail() {
    let mut state = engine();
    let inbox = special(&state, SpecialUse::Inbox);
    let trash = special(&state, SpecialUse::Trash);
    state.handle(UiCommand::EmptyFolder(inbox.id));
    let total = state.fixture.envelopes.len();
    let in_trash = mail_in(&state, trash.id);

    let events = state.handle(UiCommand::EmptyFolder(trash.id));

    assert_eq!(
        shape(&events),
        [
            "Emptying Trash…",
            "folders",
            "list",
            "counts",
            "counts",
            "counts",
            "IDLE"
        ]
    );
    assert_eq!(state.fixture.envelopes.len(), total - in_trash);
}

#[test]
fn a_date_delete_takes_only_mail_up_to_that_day_and_says_how_much() {
    let mut state = engine();
    let inbox = special(&state, SpecialUse::Inbox);
    let through = base().date_naive() - chrono::Days::new(1);
    let old = state
        .sorted(|e| e.folder_id == inbox.id && e.date.date_naive() <= through)
        .len();
    let all = mail_in(&state, inbox.id);
    assert!(old > 0 && old < all, "the fixture has mail on both sides");

    let events = state.handle(UiCommand::DeleteFolderOnOrBefore {
        folder: inbox.id,
        through,
    });

    let shape = shape(&events);
    assert_eq!(shape[0], "Deleting older mail…");
    assert_eq!(shape[shape.len() - 2], format!("finished {old} true"));
    assert_eq!(mail_in(&state, inbox.id), all - old);
}

#[test]
fn a_date_delete_that_finds_nothing_still_finishes() {
    let mut state = engine();
    let inbox = special(&state, SpecialUse::Inbox);

    let events = state.handle(UiCommand::DeleteFolderOnOrBefore {
        folder: inbox.id,
        through: chrono::NaiveDate::from_ymd_opt(2000, 1, 3).expect("date"),
    });

    assert_eq!(
        shape(&events),
        [
            "Deleting older mail…",
            "No messages on or before Monday 3 January 2000.",
            "finished 0 true",
            "IDLE"
        ]
    );
}

#[test]
fn marking_a_folder_read_clears_its_unread_count() {
    let mut state = engine();
    let inbox = special(&state, SpecialUse::Inbox);
    assert!(inbox.unread > 0);

    let events = state.handle(UiCommand::MarkFolderRead(inbox.id));

    assert_eq!(
        shape(&events),
        [
            "Marking INBOX read…",
            "folders",
            "list",
            "list",
            "counts",
            "counts",
            "counts",
            "IDLE"
        ]
    );
    assert_eq!(special(&state, SpecialUse::Inbox).unread, 0);
}

#[test]
fn a_refused_sync_is_a_network_failure_only_when_the_connection_dropped() {
    for (refusal, is_network) in [(SyncRefusal::Server, false), (SyncRefusal::Network, true)] {
        let mut state = engine();
        state.fixture.refuse_sync = Some(refusal);
        let inbox = special(&state, SpecialUse::Inbox);

        let events = state.handle(UiCommand::SyncFolder(inbox.id));

        let message = events
            .iter()
            .find_map(|event| match event {
                SyncEvent::Error { message, .. } => Some(message.clone()),
                _ => None,
            })
            .expect("the sync is refused");
        assert_eq!(
            alcedo_core::looks_like_network_failure(&message),
            is_network,
            "{refusal:?}: {message}"
        );
    }
}

#[test]
fn syncing_a_folder_sends_its_messages_again() {
    let mut state = engine();
    let inbox = special(&state, SpecialUse::Inbox);

    let events = state.handle(UiCommand::SyncFolder(inbox.id));

    assert_eq!(
        shape(&events),
        [
            "Syncing Inbox…",
            "append",
            "counts",
            "counts",
            "counts",
            "IDLE"
        ]
    );
}

#[test]
fn refreshing_an_account_sends_its_folders_and_inbox() {
    let mut state = engine();
    let account = first_account(&state);

    let events = state.handle(UiCommand::RefreshAccount(account));

    assert_eq!(
        shape(&events),
        [
            "folders",
            "Syncing Inbox…",
            "append",
            "counts",
            "counts",
            "counts",
            "IDLE"
        ]
    );
}
