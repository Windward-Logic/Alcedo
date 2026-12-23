//! The mock's delete answers, checked against what `alcedo-sync` sends.

use super::*;

/// An engine whose deletes are stamped at a fixed time.
fn engine_at_base() -> EngineState {
    let mut state = engine();
    state.clock = base;
    state
}

fn folder_of_first_account(state: &EngineState, special: SpecialUse) -> FolderId {
    state.fixture.folders[0]
        .1
        .iter()
        .find(|folder| folder.special == special)
        .expect("fixture folder")
        .id
}

/// Messages of one folder, in the order the engine lists them.
fn in_folder(state: &EngineState, folder: FolderId) -> Vec<Envelope> {
    state.sorted(|envelope| envelope.folder_id == folder)
}

fn unread_inbox_mail(state: &EngineState) -> Envelope {
    in_folder(state, inbox_of_first_account(state))
        .into_iter()
        .find(|envelope| !envelope.seen)
        .expect("an unread demo mail")
}

fn read_inbox_mail(state: &EngineState) -> Envelope {
    in_folder(state, inbox_of_first_account(state))
        .into_iter()
        .find(|envelope| envelope.seen)
        .expect("a read demo mail")
}

/// One word per event, with the folder or ids it is about.
fn shape(state: &EngineState, events: &[SyncEvent]) -> Vec<String> {
    let name = |folder: FolderId| {
        let special = state.folder_special(folder).expect("a known folder");
        format!("{special:?}").to_lowercase()
    };
    let kind = |kind: &EnvelopeListKind| match kind {
        EnvelopeListKind::Folder(folder) => name(*folder),
        EnvelopeListKind::UnifiedInbox => "everything".into(),
        _ => "other".into(),
    };
    let raw = |ids: &[MessageId]| ids.iter().map(|id| id.0).collect::<Vec<_>>();
    events
        .iter()
        .map(|event| match event {
            SyncEvent::EnvelopesReplaced { kind: k, .. }
            | SyncEvent::ConversationsReplaced { kind: k, .. } => format!("list {}", kind(k)),
            SyncEvent::EnvelopesAppended { folder, .. } => format!("append {}", name(*folder)),
            SyncEvent::FoldersUpdated { .. } => "folders".into(),
            SyncEvent::UnreadCounts { .. } => "counts".into(),
            SyncEvent::EnvelopeRemoved { id } => format!("removed {}", id.0),
            SyncEvent::MessageDeleteFailed { ids, .. } => format!("failed {:?}", raw(ids)),
            SyncEvent::Error { .. } => "error".into(),
            _ => "other".into(),
        })
        .collect()
}

fn listed(events: &[SyncEvent], wanted: EnvelopeListKind) -> Vec<MessageId> {
    events
        .iter()
        .find_map(|event| match event {
            SyncEvent::EnvelopesReplaced { envelopes, kind } if *kind == wanted => {
                Some(envelopes.iter().map(|e| e.id).collect())
            }
            _ => None,
        })
        .expect("that list")
}

#[test]
fn delete_moves_to_trash_and_sends_new_lists_and_no_removal() {
    let mut state = engine_at_base();
    let mail = unread_inbox_mail(&state);
    let inbox = mail.folder_id;
    let trash = folder_of_first_account(&state, SpecialUse::Trash);

    let events = state.handle(UiCommand::DeleteMessages { ids: vec![mail.id] });

    assert_eq!(
        shape(&state, &events),
        [
            "folders",
            "list inbox",
            "list everything",
            "folders",
            "list trash",
            "counts",
            "counts",
            "counts",
        ]
    );
    assert!(!listed(&events, EnvelopeListKind::Folder(inbox)).contains(&mail.id));
    assert_eq!(listed(&events, EnvelopeListKind::Folder(trash))[0], mail.id);
    let moved = in_folder(&state, trash).remove(0);
    assert_eq!(moved.deleted_at, Some(base()));
    assert!(moved.seen, "mail in Trash is read");
}

#[test]
fn mail_sent_to_trash_stays_unread_while_the_setting_is_off() {
    let mut state = engine_at_base();
    let mail = unread_inbox_mail(&state);
    let trash = folder_of_first_account(&state, SpecialUse::Trash);

    assert!(state.handle(UiCommand::SetMarkTrashRead(false)).is_empty());
    state.handle(UiCommand::DeleteMessages { ids: vec![mail.id] });

    let moved = in_folder(&state, trash).remove(0);
    assert_eq!((moved.id, moved.seen), (mail.id, false));
}

#[test]
fn deleting_a_read_message_leaves_the_source_folder_counts_alone() {
    let mut state = engine_at_base();
    let mail = read_inbox_mail(&state);

    let events = state.handle(UiCommand::DeleteMessages { ids: vec![mail.id] });

    // Only the Trash grew, so only its folders are sent again.
    assert_eq!(
        &shape(&state, &events)[..4],
        ["list inbox", "list everything", "folders", "list trash"]
    );
}

#[test]
fn delete_in_trash_removes_the_message_for_good() {
    let mut state = engine_at_base();
    let mail = unread_inbox_mail(&state);
    state.handle(UiCommand::DeleteMessages { ids: vec![mail.id] });

    let events = state.handle(UiCommand::DeleteMessages { ids: vec![mail.id] });

    assert!(state.fixture.envelopes.iter().all(|e| e.id != mail.id));
    assert!(shape(&state, &events).contains(&"list trash".to_string()));
}

#[test]
fn permanent_delete_outside_gmail_sends_new_lists() {
    let mut state = engine_at_base();
    let account = state.fixture.accounts[1].id;
    let mail = state
        .sorted(|e| e.account_id == account && state.is_in_inbox(e))
        .remove(0);

    let events = state.handle(UiCommand::ExpungeMessages { ids: vec![mail.id] });

    let shape = shape(&state, &events);
    assert!(shape.contains(&"list inbox".to_string()), "{shape:?}");
    assert!(shape.contains(&"list everything".to_string()), "{shape:?}");
    assert!(!shape.iter().any(|event| event.starts_with("removed")));
    assert!(state.fixture.envelopes.iter().all(|e| e.id != mail.id));
}

#[test]
fn gmail_permanent_delete_reports_each_message_removed() {
    let mut state = engine_at_base();
    let mail = unread_inbox_mail(&state);

    let events = state.handle(UiCommand::ExpungeMessages { ids: vec![mail.id] });

    assert_eq!(
        shape(&state, &events),
        [
            format!("removed {}", mail.id.0).as_str(),
            "folders",
            "counts",
            "counts",
            "counts",
        ]
    );
    assert!(state.fixture.envelopes.iter().all(|e| e.id != mail.id));
}

#[test]
fn undelete_reports_the_removal_before_the_lists_that_hold_the_message() {
    let mut state = engine_at_base();
    let mail = unread_inbox_mail(&state);
    state.handle(UiCommand::DeleteMessages { ids: vec![mail.id] });

    let events = state.handle(UiCommand::UndeleteMessage {
        id: mail.id,
        dest: mail.folder_id,
    });

    assert_eq!(
        shape(&state, &events)[..4],
        [
            format!("removed {}", mail.id.0).as_str(),
            "list inbox",
            "list everything",
            "list trash",
        ]
    );
    assert!(listed(&events, EnvelopeListKind::Folder(mail.folder_id)).contains(&mail.id));
    let back = in_folder(&state, mail.folder_id);
    assert!(
        back.iter()
            .any(|e| e.id == mail.id && e.deleted_at.is_none())
    );
}

#[test]
fn undelete_of_a_message_that_never_moved_sends_nothing() {
    let mut state = engine_at_base();
    let mail = unread_inbox_mail(&state);

    let events = state.handle(UiCommand::UndeleteMessage {
        id: mail.id,
        dest: mail.folder_id,
    });

    assert!(events.is_empty());
}

#[test]
fn failing_delete_lists_the_row_still_there_then_reports_the_failure() {
    let mut state = engine_at_base();
    let mail = unread_inbox_mail(&state);
    state.fixture.failing_deletes.insert(mail.id);

    let events = state.handle(UiCommand::DeleteMessages { ids: vec![mail.id] });

    assert!(listed(&events, EnvelopeListKind::Folder(mail.folder_id)).contains(&mail.id));
    assert_eq!(
        shape(&state, &events).last(),
        Some(&format!("failed [{}]", mail.id.0))
    );
}

#[test]
fn failing_gmail_permanent_delete_also_regroups_a_conversation_list() {
    let mut state = engine_at_base();
    let mail = unread_inbox_mail(&state);
    state.fixture.failing_deletes.insert(mail.id);
    select_inbox(&mut state, MessageListMode::Conversation);

    let events = state.handle(UiCommand::ExpungeMessages { ids: vec![mail.id] });

    assert_eq!(
        shape(&state, &events),
        [
            "append inbox",
            "list inbox",
            format!("failed [{}]", mail.id.0).as_str(),
        ]
    );
}

#[test]
fn delete_of_unknown_messages_is_reported_without_lists() {
    let mut state = engine_at_base();

    let events = state.handle(UiCommand::DeleteMessages {
        ids: vec![MessageId(999_999)],
    });

    assert_eq!(shape(&state, &events), ["failed [999999]"]);
}

#[test]
fn trash_lists_the_latest_deleted_first_whatever_its_date() {
    let mut state = engine_at_base();
    let inbox = in_folder(&state, inbox_of_first_account(&state));
    let (newer, older) = (inbox[0].id, inbox[1].id);
    state.handle(UiCommand::DeleteMessages { ids: vec![newer] });
    state.clock = || base() + chrono::Duration::minutes(1);

    state.handle(UiCommand::DeleteMessages { ids: vec![older] });

    let trash = folder_of_first_account(&state, SpecialUse::Trash);
    let order: Vec<_> = in_folder(&state, trash).iter().map(|e| e.id).collect();
    assert_eq!(order[..2], [older, newer]);
}
