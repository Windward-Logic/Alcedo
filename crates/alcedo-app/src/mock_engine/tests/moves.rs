//! The mock's move and copy answers, checked against what `alcedo-sync` sends.

use super::*;

/// The last demo account's folder with this role; it has an Archive folder.
fn folder_of_last_account(state: &EngineState, special: SpecialUse) -> FolderId {
    let (_, folders) = state.fixture.folders.last().expect("accounts");
    folders
        .iter()
        .find(|folder| folder.special == special)
        .expect("fixture folder")
        .id
}

fn mail_of_last_account(state: &EngineState, seen: bool) -> Envelope {
    let inbox = folder_of_last_account(state, SpecialUse::Inbox);
    state
        .sorted(|envelope| envelope.folder_id == inbox)
        .into_iter()
        .find(|envelope| envelope.seen == seen)
        .expect("a demo mail")
}

fn folder_now(state: &EngineState, id: MessageId) -> FolderId {
    state
        .fixture
        .envelopes
        .iter()
        .find(|envelope| envelope.id == id)
        .expect("still there")
        .folder_id
}

/// One word per event.
fn shape(events: &[SyncEvent]) -> Vec<&'static str> {
    events
        .iter()
        .map(|event| match event {
            SyncEvent::EnvelopesReplaced { .. } => "list",
            SyncEvent::ConversationsReplaced { .. } => "conversations",
            SyncEvent::EnvelopesAppended { .. } => "append",
            SyncEvent::FoldersUpdated { .. } => "folders",
            SyncEvent::UnreadCounts { .. } => "counts",
            SyncEvent::Status { .. } => "status",
            SyncEvent::Error { .. } => "error",
            _ => "other",
        })
        .collect()
}

#[test]
fn archiving_unread_mail_sends_both_folder_lists_and_counts_but_no_message_list() {
    let mut state = engine();
    let mail = mail_of_last_account(&state, false);
    let archive = folder_of_last_account(&state, SpecialUse::Archive);

    let events = state.handle(UiCommand::MoveMessages {
        ids: vec![mail.id],
        dest: SpecialUse::Archive,
    });

    assert_eq!(
        shape(&events),
        ["folders", "folders", "counts", "counts", "counts"]
    );
    assert_eq!(folder_now(&state, mail.id), archive);
}

#[test]
fn moving_read_mail_leaves_the_folder_lists_alone() {
    let mut state = engine();
    let mail = mail_of_last_account(&state, true);
    let trash = folder_of_last_account(&state, SpecialUse::Trash);

    let events = state.handle(UiCommand::MoveMessagesToFolder {
        ids: vec![mail.id],
        dest: trash,
    });

    assert_eq!(shape(&events), ["counts", "counts", "counts"]);
    assert_eq!(folder_now(&state, mail.id), trash);
}

#[test]
fn a_failing_move_lists_the_row_still_there_then_counts_then_the_error() {
    let mut state = engine();
    let mail = mail_of_last_account(&state, false);
    state.fail_moves_of(mail.id);

    let events = state.handle(UiCommand::MoveMessages {
        ids: vec![mail.id],
        dest: SpecialUse::Junk,
    });

    assert_eq!(
        shape(&events),
        ["append", "counts", "counts", "counts", "error"]
    );
    let SyncEvent::EnvelopesAppended { envelopes, .. } = &events[0] else {
        unreachable!("checked above");
    };
    assert!(envelopes.iter().any(|e| e.id == mail.id));
    assert_eq!(folder_now(&state, mail.id), mail.folder_id);
}

#[test]
fn a_failing_move_also_regroups_a_conversation_list() {
    let mut state = engine();
    let mail = mail_of_last_account(&state, false);
    state.fail_moves_of(mail.id);
    state.handle(UiCommand::SelectFolder {
        folder: mail.folder_id,
        mode: MessageListMode::Conversation,
        sync: true,
    });

    let events = state.handle(UiCommand::MoveMessages {
        ids: vec![mail.id],
        dest: SpecialUse::Junk,
    });

    assert_eq!(shape(&events)[..2], ["append", "conversations"]);
}

#[test]
fn moving_to_a_folder_of_another_account_only_reports_an_error() {
    let mut state = engine();
    let mail = mail_of_last_account(&state, false);
    let elsewhere = inbox_of_first_account(&state);

    let events = state.handle(UiCommand::MoveMessagesToFolder {
        ids: vec![mail.id],
        dest: elsewhere,
    });

    assert_eq!(shape(&events), ["error"]);
    assert_eq!(folder_now(&state, mail.id), mail.folder_id);
}

#[test]
fn archiving_without_an_archive_folder_reports_an_error_after_the_counts() {
    let mut state = engine();
    let inbox = inbox_of_first_account(&state);
    let id = state.sorted(|e| e.folder_id == inbox)[0].id;

    let events = state.handle(UiCommand::MoveMessages {
        ids: vec![id],
        dest: SpecialUse::Archive,
    });

    assert_eq!(shape(&events), ["counts", "counts", "counts", "error"]);
}

#[test]
fn moving_mail_already_there_only_sends_the_counts() {
    let mut state = engine();
    let mail = mail_of_last_account(&state, false);

    let events = state.handle(UiCommand::MoveMessagesToFolder {
        ids: vec![mail.id],
        dest: mail.folder_id,
    });

    assert_eq!(shape(&events), ["counts", "counts", "counts"]);
}

#[test]
fn copying_syncs_the_destination_and_ends_idle() {
    let mut state = engine();
    let mail = mail_of_last_account(&state, false);
    let archive = folder_of_last_account(&state, SpecialUse::Archive);

    let events = state.handle(UiCommand::CopyMessageToFolder {
        id: mail.id,
        dest: archive,
    });

    assert_eq!(
        shape(&events),
        [
            "status", "folders", "append", "counts", "counts", "counts", "status"
        ]
    );
    assert!(matches!(
        events.last(),
        Some(SyncEvent::Status { text, .. }) if text == "IDLE"
    ));
    assert_eq!(folder_now(&state, mail.id), mail.folder_id);
    let copies = state.sorted(|e| e.folder_id == archive);
    assert_eq!(copies.len(), 1);
    assert_ne!(copies[0].id, mail.id);
    assert_eq!(copies[0].subject, mail.subject);
}

#[test]
fn copying_mail_to_the_folder_it_is_in_does_nothing() {
    let mut state = engine();
    let mail = mail_of_last_account(&state, false);

    let events = state.handle(UiCommand::CopyMessageToFolder {
        id: mail.id,
        dest: mail.folder_id,
    });

    assert!(events.is_empty());
}

#[test]
fn a_failing_copy_only_reports_the_error() {
    let mut state = engine();
    let mail = mail_of_last_account(&state, false);
    let archive = folder_of_last_account(&state, SpecialUse::Archive);
    state.fail_moves_of(mail.id);

    let events = state.handle(UiCommand::CopyMessageToFolder {
        id: mail.id,
        dest: archive,
    });

    assert_eq!(shape(&events), ["error"]);
    assert!(state.sorted(|e| e.folder_id == archive).is_empty());
}
