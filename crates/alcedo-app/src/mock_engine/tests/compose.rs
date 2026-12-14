//! The mock's answers to writing mail, checked against what `alcedo-sync` sends
//! (see `compose.rs` for the order and what is not modelled).

use alcedo_core::{
    ComposeAttachment, ComposeDraft, ComposeFormat, ComposeInline, ImapDraftRef, QueuedSend,
    QueuedSendId, SendState, Snippet, SnippetId,
};
use uuid::Uuid;

use super::*;
use crate::mock_engine::compose::FAILING_RECIPIENT_DOMAIN;

fn account_id(state: &EngineState, index: usize) -> AccountId {
    state.fixture.accounts[index].id
}

pub(super) fn draft_for(account: AccountId, to: &str, subject: &str) -> ComposeDraft {
    serde_json::from_value(serde_json::json!({
        "account_id": account,
        "to": [to], "cc": [], "bcc": [],
        "subject": subject, "body_text": "Hello there",
        "request_mdn": false, "tracking_pixel_url": null,
    }))
    .unwrap()
}

/// A draft of the first account, to someone who is not in the address book.
fn draft(state: &EngineState) -> ComposeDraft {
    draft_for(account_id(state, 0), "Sam <sam@elsewhere.test>", "Plans")
}

/// The first account's Drafts folder, which the standard data has.
fn drafts_folder_of_first(state: &EngineState) -> FolderId {
    state
        .special_folder(account_id(state, 0), &SpecialUse::Drafts)
        .expect("Drafts")
}

fn folder_rows(state: &EngineState, folder: FolderId) -> Vec<Envelope> {
    state.sorted(|envelope| envelope.folder_id == folder)
}

fn sent_folder(state: &EngineState, account: AccountId) -> FolderId {
    state
        .special_folder(account, &SpecialUse::Sent)
        .expect("Sent")
}

/// One word per event.
fn shape(events: &[SyncEvent]) -> Vec<String> {
    events
        .iter()
        .map(|event| match event {
            SyncEvent::SendProgress { state, .. } => match state {
                SendState::Queued => "queued",
                SendState::Sending => "sending",
                SendState::Sent { .. } => "sent",
                SendState::Failed(_) => "failed",
            },
            SyncEvent::ContactsChanged { .. } => "contacts",
            SyncEvent::BodyReady { .. } => "body",
            SyncEvent::EnvelopesAppended { .. } => "append",
            SyncEvent::ConversationsReplaced { .. } => "conversations",
            SyncEvent::SentRecipientsChanged { .. } => "recipients",
            SyncEvent::FoldersUpdated { .. } => "folders",
            SyncEvent::Status { .. } => "status",
            SyncEvent::ImapDraftSaved { .. } => "draft-saved",
            SyncEvent::ImapDraftSaveFailed { .. } => "draft-save-failed",
            SyncEvent::SnippetsUpdated { .. } => "snippets",
            SyncEvent::QueuedSendsRecovered(_) => "queued-recovered",
            SyncEvent::Error { .. } => "error",
            _ => "other",
        })
        .map(str::to_string)
        .collect()
}

fn failure_text(events: &[SyncEvent]) -> String {
    events
        .iter()
        .find_map(|event| match event {
            SyncEvent::SendProgress {
                state: SendState::Failed(text),
                ..
            } => Some(text.clone()),
            SyncEvent::ImapDraftSaveFailed { message } => Some(message.clone()),
            SyncEvent::Error { message, .. } => Some(message.clone()),
            _ => None,
        })
        .expect("a failure")
}

fn saved_ref(events: &[SyncEvent]) -> ImapDraftRef {
    events
        .iter()
        .find_map(|event| match event {
            SyncEvent::ImapDraftSaved { draft, .. } => draft.imap_draft.clone(),
            _ => None,
        })
        .expect("a saved draft with its reference")
}

fn snippet(name: &str, position: i32) -> Snippet {
    Snippet {
        id: SnippetId(Uuid::new_v4()),
        name: name.into(),
        format: ComposeFormat::Plain,
        body: "Body".into(),
        position,
    }
}

// --- start-up ---

#[test]
fn start_up_gives_each_account_its_signature_and_from_addresses() {
    let mut state = engine();
    let events = state.startup_events();
    let first = account_id(&state, 0);
    let second = account_id(&state, 1);

    let signature = |account| {
        events.iter().find_map(|event| match event {
            SyncEvent::SignaturesUpdated {
                account: a,
                signature,
            } if *a == account => Some(signature.clone()),
            _ => None,
        })
    };
    let identities = |account| {
        events.iter().find_map(|event| match event {
            SyncEvent::IdentitiesUpdated {
                account: a,
                identities,
            } if *a == account => Some(identities.clone()),
            _ => None,
        })
    };
    assert!(signature(first).expect("sent for every account").is_some());
    // Sent even when there is none, as the engine does.
    assert_eq!(signature(second), Some(None));
    assert_eq!(identities(first).expect("sent").len(), 2);
    assert_eq!(identities(second), Some(Vec::new()));
}

#[test]
fn a_queued_send_left_by_an_earlier_run_is_recovered_after_the_counts_and_before_the_contacts() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("queued.json");
    let mut fixture = MockFixture::standard(base());
    fixture.compose.queued_sends_file = Some(file.clone());
    let mut first_run = EngineState::new(fixture.clone());
    let id = QueuedSendId(Uuid::new_v4());
    let queued = draft(&first_run);
    first_run.handle(UiCommand::PersistQueuedSend { id, draft: queued });

    // The app was killed; the next run starts from the same file.
    let mut second_run = EngineState::new(fixture);
    let events = second_run.startup_events();

    let kinds = shape(&events);
    let at = kinds
        .iter()
        .position(|kind| kind == "queued-recovered")
        .expect("recovered");
    assert_eq!(kinds[at - 1], "other", "after the unread counts");
    assert_eq!(kinds[at + 1], "contacts", "before the address book");
    let SyncEvent::QueuedSendsRecovered(sends) = &events[at] else {
        unreachable!()
    };
    assert_eq!(sends.len(), 1);
    assert_eq!(sends[0].id, id);
    assert_eq!(sends[0].draft.subject, "Plans");
}

#[test]
fn start_up_says_nothing_about_queued_sends_when_there_are_none() {
    let events = engine().startup_events();
    assert!(!shape(&events).contains(&"queued-recovered".to_string()));
}

// --- queued sends ---

#[test]
fn a_forgotten_queued_send_is_not_recovered_and_one_that_stays_is() {
    let dir = tempfile::tempdir().unwrap();
    let mut fixture = MockFixture::standard(base());
    fixture.compose.queued_sends_file = Some(dir.path().join("queued.json"));
    let mut state = EngineState::new(fixture.clone());
    let (kept, forgotten) = (QueuedSendId(Uuid::new_v4()), QueuedSendId(Uuid::new_v4()));
    for id in [kept, forgotten] {
        assert!(
            state
                .handle(UiCommand::PersistQueuedSend {
                    id,
                    draft: draft(&state)
                })
                .is_empty(),
            "the engine sends nothing back when it queues"
        );
    }
    assert!(
        state
            .handle(UiCommand::ForgetQueuedSend { id: forgotten })
            .is_empty()
    );

    let ids: Vec<QueuedSendId> = EngineState::new(fixture)
        .queued_sends_recovered()
        .into_iter()
        .flat_map(|event| match event {
            SyncEvent::QueuedSendsRecovered(sends) => sends,
            _ => Vec::new(),
        })
        .map(|queued: QueuedSend| queued.id)
        .collect();
    assert_eq!(ids, [kept]);
}

#[test]
fn removing_an_account_takes_its_queued_sends_and_leaves_the_others() {
    // The store's `ON DELETE CASCADE`, in memory and in the kill check's file.
    let dir = tempfile::tempdir().unwrap();
    let mut on_file = MockFixture::standard(base());
    on_file.compose.queued_sends_file = Some(dir.path().join("queued.json"));
    for fixture in [MockFixture::standard(base()), on_file] {
        let mut state = EngineState::new(fixture);
        let (gone, kept) = (QueuedSendId(Uuid::new_v4()), QueuedSendId(Uuid::new_v4()));
        let second = account_id(&state, 1);
        state.handle(UiCommand::PersistQueuedSend {
            id: gone,
            draft: draft(&state),
        });
        state.handle(UiCommand::PersistQueuedSend {
            id: kept,
            draft: draft_for(second, "sam@elsewhere.test", "Stays"),
        });

        let events = state.handle(UiCommand::RemoveAccount(account_id(&state, 0)));

        assert_eq!(events.len(), 1, "only the removal is said");
        let SyncEvent::QueuedSendsRecovered(sends) = state.queued_sends_recovered().remove(0)
        else {
            panic!("expected the queued sends");
        };
        assert_eq!(
            sends.iter().map(|queued| queued.id).collect::<Vec<_>>(),
            [kept]
        );
    }
}

#[test]
fn queued_sends_come_back_oldest_first() {
    let mut state = engine();
    let (early, late) = (QueuedSendId(Uuid::new_v4()), QueuedSendId(Uuid::new_v4()));
    state.clock = || Utc.with_ymd_and_hms(2026, 9, 9, 13, 0, 0).unwrap();
    state.handle(UiCommand::PersistQueuedSend {
        id: late,
        draft: draft(&state),
    });
    state.clock = || Utc.with_ymd_and_hms(2026, 9, 9, 12, 0, 0).unwrap();
    state.handle(UiCommand::PersistQueuedSend {
        id: early,
        draft: draft(&state),
    });

    let SyncEvent::QueuedSendsRecovered(sends) = state.queued_sends_recovered().remove(0) else {
        panic!("expected the queued sends");
    };
    assert_eq!(
        sends.iter().map(|queued| queued.id).collect::<Vec<_>>(),
        [early, late]
    );
}

#[test]
fn queueing_the_same_send_twice_is_an_error_like_the_store() {
    let mut state = engine();
    let id = QueuedSendId(Uuid::new_v4());
    state.handle(UiCommand::PersistQueuedSend {
        id,
        draft: draft(&state),
    });
    let events = state.handle(UiCommand::PersistQueuedSend {
        id,
        draft: draft(&state),
    });
    assert_eq!(shape(&events), ["error"]);
}

#[test]
fn a_queued_send_file_that_cannot_be_read_is_an_error_not_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("queued.json");
    std::fs::write(&file, b"{not json").unwrap();
    let mut fixture = MockFixture::standard(base());
    fixture.compose.queued_sends_file = Some(file);
    let events = EngineState::new(fixture).queued_sends_recovered();
    assert_eq!(shape(&events), ["error"]);
}

#[test]
fn compose_is_ignored_like_the_real_engine_does() {
    let mut state = engine();
    assert!(state.handle(UiCommand::Compose(draft(&state))).is_empty());
}

// --- send ---

#[test]
fn a_send_goes_sending_sent_then_shows_the_copy_in_sent() {
    let mut state = engine();
    let events = state.handle(UiCommand::Send(draft(&state)));

    assert_eq!(
        shape(&events),
        [
            "sending",
            "sent",
            "contacts",   // the recipients join the address book
            "body",       // the sent copy, shown before the server has it
            "append",     // the Sent list
            "recipients", // Sent changed, so the people written to
            "status",     // Saving to Sent…
            "folders",
            "append", // a sync of Sent
            "recipients",
            "status", // idle
        ]
    );
    let SyncEvent::SendProgress { id, state: sent } = &events[1] else {
        panic!("expected progress");
    };
    assert_eq!(*id, MessageId(0), "the placeholder, as the engine uses");
    assert!(matches!(sent, SendState::Sent { message_id_hdr } if !message_id_hdr.is_empty()));
}

#[test]
fn the_sent_copy_is_a_read_message_from_the_chosen_identity() {
    let mut state = engine();
    let account = account_id(&state, 0);
    let identity = state.fixture.compose.identities[0].clone();
    let mut chosen = draft(&state);
    chosen.identity_id = Some(identity.id);

    state.handle(UiCommand::Send(chosen));

    let sent = folder_rows(&state, sent_folder(&state, account));
    let copy = sent
        .iter()
        .find(|row| row.subject == "Plans")
        .expect("the copy");
    assert!(copy.seen && !copy.draft);
    assert_eq!(copy.from[0].email, identity.email);
    assert_eq!(copy.to[0].email, "sam@elsewhere.test");
    // And it opens with the text that was typed.
    let SyncEvent::BodyReady { text, .. } = state.body_ready(copy.id).unwrap() else {
        unreachable!()
    };
    assert_eq!(text, "Hello there");
}

#[test]
fn the_recipients_join_the_address_book_unless_the_draft_says_not_to() {
    let mut state = engine();
    let mut quiet = draft(&state);
    quiet.collect_outgoing_contacts = false;
    assert!(!shape(&state.handle(UiCommand::Send(quiet))).contains(&"contacts".to_string()));

    let events = state.handle(UiCommand::Send(draft(&state)));
    let book = events
        .iter()
        .find_map(|event| match event {
            SyncEvent::ContactsChanged { contacts, .. } => Some(contacts.clone()),
            _ => None,
        })
        .expect("the address book");
    assert!(book.iter().any(|c| c.email == "sam@elsewhere.test"));
}

#[test]
fn a_send_for_an_account_the_engine_does_not_have_only_fails() {
    let mut state = engine();
    let events = state.handle(UiCommand::Send(draft_for(
        AccountId(Uuid::nil()),
        "a@b.test",
        "x",
    )));
    assert_eq!(shape(&events), ["failed"]);
    assert_eq!(failure_text(&events), "Could not queue message for sending");
}

#[test]
fn a_rejected_recipient_fails_the_send_and_a_good_one_still_goes_in_the_same_run() {
    let mut state = engine();
    let account = account_id(&state, 0);
    let bad = draft_for(account, &format!("x@{FAILING_RECIPIENT_DOMAIN}"), "Bad");
    let sent = sent_folder(&state, account);
    let before = folder_rows(&state, sent).len();

    let events = state.handle(UiCommand::Send(bad));

    // No error event: the engine's SMTP loop drops it, and nothing is filed.
    assert_eq!(shape(&events), ["sending", "failed"]);
    assert_eq!(
        failure_text(&events),
        "smtp: the server refused the message"
    );
    assert_eq!(folder_rows(&state, sent).len(), before);

    let good = state.handle(UiCommand::Send(draft(&state)));
    assert!(shape(&good).contains(&"sent".to_string()));
    assert_eq!(folder_rows(&state, sent).len(), before + 1);
}

#[test]
fn a_server_that_refuses_every_send_fails_them_all() {
    let mut fixture = MockFixture::standard(base());
    fixture.compose.refuse_sends = true;
    let mut state = EngineState::new(fixture);
    let events = state.handle(UiCommand::Send(draft(&state)));
    assert_eq!(shape(&events), ["sending", "failed"]);
}

#[test]
fn a_send_with_an_unsafe_file_name_fails_before_anything_goes_out() {
    let mut state = engine();
    let mut bad = draft(&state);
    bad.attachments.push(ComposeAttachment {
        filename: "a/b.txt".into(),
        mime: "text/plain".into(),
        bytes: vec![1],
    });
    let events = state.handle(UiCommand::Send(bad));
    assert_eq!(shape(&events), ["sending", "failed"]);
    assert_eq!(failure_text(&events), "store: filename not allowed");
}

#[test]
fn a_send_with_a_tracking_pixel_that_is_not_https_fails() {
    let mut state = engine();
    let mut tracked = draft(&state);
    tracked.tracking_pixel_url = Some("http://example.test/p.png".into());
    let events = state.handle(UiCommand::Send(tracked));
    assert_eq!(
        failure_text(&events),
        "smtp: tracking pixel URL must use https"
    );
}

#[test]
fn an_account_without_a_sent_folder_still_sends_but_files_no_copy() {
    let mut state = engine();
    let account = account_id(&state, 0);
    state.fixture.folders[0]
        .1
        .retain(|folder| folder.special != SpecialUse::Sent);
    state.fixture.envelopes.retain(|row| {
        row.account_id != account
            || state.fixture.folders[0]
                .1
                .iter()
                .any(|f| f.id == row.folder_id)
    });

    let events = state.handle(UiCommand::Send(draft(&state)));

    assert_eq!(shape(&events), ["sending", "sent", "contacts", "status"]);
}

#[test]
fn sending_a_saved_draft_removes_it_from_drafts_and_a_late_autosave_does_not_bring_it_back() {
    let mut state = engine();
    let drafts = drafts_folder_of_first(&state);
    let saved = saved_ref(&state.handle(UiCommand::SaveImapDraft(draft(&state))));
    assert_eq!(folder_rows(&state, drafts).len(), 1);
    let mut with_ref = draft(&state);
    with_ref.imap_draft = Some(saved);

    state.handle(UiCommand::Send(with_ref.clone()));
    assert!(folder_rows(&state, drafts).is_empty());

    // The autosave that was already on its way when Send was pressed.
    let late = state.handle(UiCommand::SaveImapDraft(with_ref));
    assert!(late.is_empty());
    assert!(folder_rows(&state, drafts).is_empty());
}

// --- IMAP drafts ---

#[test]
fn an_account_without_a_drafts_folder_answers_that_it_cannot_save() {
    let mut state = engine();
    let first = account_id(&state, 0);
    state.fixture.folders[0]
        .1
        .retain(|folder| folder.special != SpecialUse::Drafts);
    assert!(state.special_folder(first, &SpecialUse::Drafts).is_none());
    let events = state.handle(UiCommand::SaveImapDraft(draft(&state)));
    assert_eq!(shape(&events), ["draft-save-failed"]);
    assert_eq!(failure_text(&events), "This account has no Drafts folder");
}

#[test]
fn a_saved_draft_comes_back_with_its_reference_and_is_listed_in_drafts() {
    let mut state = engine();
    let drafts = drafts_folder_of_first(&state);
    let events = state.handle(UiCommand::SaveImapDraft(draft(&state)));

    assert_eq!(
        shape(&events),
        ["draft-saved", "append", "folders", "append"]
    );
    let reference = saved_ref(&events);
    assert_eq!(reference.folder_id, drafts);
    assert_eq!(reference.uid, 1);
    assert!(reference.message_id.starts_with("<mock-draft-"));
    let rows = folder_rows(&state, drafts);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].draft && rows[0].seen);
    assert_eq!(rows[0].subject, "Plans");
    let SyncEvent::ImapDraftSaved {
        removed_missing,
        replaced_newer,
        kept_newer,
        ..
    } = &events[0]
    else {
        unreachable!()
    };
    assert!(!removed_missing && !replaced_newer && !kept_newer);
}

#[test]
fn saving_again_with_the_reference_replaces_the_copy_and_keeps_the_message_id() {
    let mut state = engine();
    let drafts = drafts_folder_of_first(&state);
    let first = saved_ref(&state.handle(UiCommand::SaveImapDraft(draft(&state))));
    let mut edited = draft(&state);
    edited.subject = "Plans, edited".into();
    edited.imap_draft = Some(first.clone());

    let second = saved_ref(&state.handle(UiCommand::SaveImapDraft(edited)));

    assert_eq!(second.message_id, first.message_id);
    assert!(second.uid > first.uid);
    let rows = folder_rows(&state, drafts);
    assert_eq!(rows.len(), 1, "never two copies of one draft");
    assert_eq!(rows[0].subject, "Plans, edited");
}

#[test]
fn a_reference_whose_copy_is_gone_is_reported_as_removed() {
    let mut state = engine();
    let drafts = drafts_folder_of_first(&state);
    let gone = ImapDraftRef {
        folder_id: drafts,
        uid: 77,
        uidvalidity: 1,
        message_id: "<old@alcedo.mock>".into(),
        last_internaldate: None,
    };
    let mut edited = draft(&state);
    edited.imap_draft = Some(gone);
    let events = state.handle(UiCommand::SaveImapDraft(edited));
    assert!(matches!(
        &events[0],
        SyncEvent::ImapDraftSaved { removed_missing: true, save_detail, .. } if !save_detail.is_empty()
    ));
}

#[test]
fn a_reference_into_another_accounts_drafts_keeps_only_the_message_id() {
    let mut state = engine();
    let drafts = drafts_folder_of_first(&state);
    // The composer's From changed to the second account, which has Drafts too.
    let second_account = account_id(&state, 1);
    let second_drafts = state
        .special_folder(second_account, &SpecialUse::Drafts)
        .expect("Drafts");
    let mut moved = draft_for(second_account, "a@b.test", "Moved");
    moved.imap_draft = Some(ImapDraftRef {
        folder_id: drafts,
        uid: 5,
        uidvalidity: 1,
        message_id: "<keep@alcedo.mock>".into(),
        last_internaldate: None,
    });

    let reference = saved_ref(&state.handle(UiCommand::SaveImapDraft(moved)));

    assert_eq!(reference.folder_id, second_drafts);
    assert_eq!(reference.message_id, "<keep@alcedo.mock>");
}

#[test]
fn a_draft_the_server_refuses_fails_to_save_and_leaves_nothing_in_drafts() {
    let mut state = engine();
    let drafts = drafts_folder_of_first(&state);
    let bad = draft_for(
        account_id(&state, 0),
        &format!("x@{FAILING_RECIPIENT_DOMAIN}"),
        "Bad",
    );
    let events = state.handle(UiCommand::SaveImapDraft(bad));
    assert_eq!(shape(&events), ["draft-save-failed"]);
    assert!(folder_rows(&state, drafts).is_empty());

    state.fixture.compose.refuse_draft_saves = true;
    let events = state.handle(UiCommand::SaveImapDraft(draft(&state)));
    assert_eq!(shape(&events), ["draft-save-failed"]);
}

#[test]
fn a_draft_with_too_many_inline_images_is_refused() {
    let mut state = engine();
    let mut crowded = draft(&state);
    crowded.inlines = (0..11)
        .map(|n| ComposeInline {
            content_id: format!("img{n}@alcedo.mail"),
            filename: format!("img{n}.png"),
            mime: "image/png".into(),
            bytes: vec![1],
        })
        .collect();
    let events = state.handle(UiCommand::SaveImapDraft(crowded));
    assert_eq!(failure_text(&events), "Too many inline images (max 10)");
}

#[test]
fn deleting_a_draft_removes_it_and_syncs_drafts() {
    let mut state = engine();
    let drafts = drafts_folder_of_first(&state);
    let reference = saved_ref(&state.handle(UiCommand::SaveImapDraft(draft(&state))));

    let events = state.handle(UiCommand::DeleteImapDraft {
        account: account_id(&state, 0),
        folder: reference.folder_id,
        uid: reference.uid,
        message_id: reference.message_id.clone(),
    });

    assert_eq!(shape(&events), ["folders", "append"]);
    assert!(folder_rows(&state, drafts).is_empty());
}

#[test]
fn a_draft_deleted_before_its_first_save_answered_is_found_in_drafts_by_message_id() {
    let mut state = engine();
    let drafts = drafts_folder_of_first(&state);
    let reference = saved_ref(&state.handle(UiCommand::SaveImapDraft(draft(&state))));

    // The composer only knows the Message-ID: folder 0 and no UID.
    state.handle(UiCommand::DeleteImapDraft {
        account: account_id(&state, 0),
        folder: FolderId(0),
        uid: 0,
        message_id: reference.message_id,
    });

    assert!(folder_rows(&state, drafts).is_empty());
}

#[test]
fn deleting_a_draft_that_is_not_there_sends_nothing() {
    let mut state = engine();
    let events = state.handle(UiCommand::DeleteImapDraft {
        account: account_id(&state, 0),
        folder: FolderId(0),
        uid: 0,
        message_id: "<nobody@alcedo.mock>".into(),
    });
    assert!(events.is_empty());
}

#[test]
fn deleting_a_draft_of_a_removed_account_says_nothing() {
    // The engine hands it to the account's worker, and has none any more.
    let mut state = engine();
    let account = account_id(&state, 0);
    let reference = saved_ref(&state.handle(UiCommand::SaveImapDraft(draft(&state))));
    state.handle(UiCommand::RemoveAccount(account));

    let events = state.handle(UiCommand::DeleteImapDraft {
        account,
        folder: reference.folder_id,
        uid: reference.uid,
        message_id: reference.message_id,
    });

    assert!(events.is_empty(), "{events:?}");
}

#[test]
fn deleting_in_a_folder_the_engine_does_not_have_is_an_error_of_that_account() {
    let mut state = engine();
    let account = account_id(&state, 0);
    let events = state.handle(UiCommand::DeleteImapDraft {
        account,
        folder: FolderId(4242),
        uid: 1,
        message_id: "<x@alcedo.mock>".into(),
    });
    assert!(matches!(
        &events[..],
        [SyncEvent::Error { account: Some(a), message }] if *a == account && message == "store: draft folder not found"
    ));
}

#[test]
fn a_save_that_arrives_after_the_draft_was_deleted_is_dropped_without_a_word() {
    let mut state = engine();
    let drafts = drafts_folder_of_first(&state);
    let reference = saved_ref(&state.handle(UiCommand::SaveImapDraft(draft(&state))));
    state.handle(UiCommand::DeleteImapDraft {
        account: account_id(&state, 0),
        folder: reference.folder_id,
        uid: reference.uid,
        message_id: reference.message_id.clone(),
    });
    let mut late = draft(&state);
    late.imap_draft = Some(reference);

    assert!(state.handle(UiCommand::SaveImapDraft(late)).is_empty());
    assert!(folder_rows(&state, drafts).is_empty());
}

// --- snippets ---

fn snippets_of(events: &[SyncEvent]) -> Vec<Snippet> {
    events
        .iter()
        .find_map(|event| match event {
            SyncEvent::SnippetsUpdated { snippets } => Some(snippets.clone()),
            _ => None,
        })
        .expect("the snippet list")
}

#[test]
fn a_new_snippet_goes_last_and_the_whole_list_comes_back() {
    let mut state = engine();
    let before = snippets_of(&[state.snippets_changed()]).len();
    let events = state.handle(UiCommand::UpsertSnippet(snippet("Regards", -1)));
    let list = snippets_of(&events);
    assert_eq!(list.len(), before + 1);
    assert_eq!(list.last().unwrap().name, "Regards");
    assert_eq!(
        list.last().unwrap().position,
        list[list.len() - 2].position + 1
    );
}

#[test]
fn changing_a_snippet_keeps_its_place() {
    let mut state = engine();
    let mut first = snippets_of(&[state.snippets_changed()]).remove(0);
    first.body = "New words".into();
    let list = snippets_of(&state.handle(UiCommand::UpsertSnippet(first.clone())));
    assert_eq!(list[0].id, first.id);
    assert_eq!(list[0].body, "New words");
}

#[test]
fn a_snippet_name_that_is_taken_is_refused_without_regard_to_case() {
    let mut state = engine();
    let events = state.handle(UiCommand::UpsertSnippet(snippet("THANKS", -1)));
    assert!(matches!(
        &events[..],
        [SyncEvent::Error { account: None, message }] if message == "store: snippet name already exists"
    ));
}

#[test]
fn a_snippet_with_no_name_is_refused() {
    let mut state = engine();
    let events = state.handle(UiCommand::UpsertSnippet(snippet("  ", -1)));
    assert_eq!(shape(&events), ["error"]);
}

#[test]
fn deleting_a_snippet_sends_the_list_without_it() {
    let mut state = engine();
    let first = snippets_of(&[state.snippets_changed()]).remove(0);
    let list = snippets_of(&state.handle(UiCommand::DeleteSnippet(first.id)));
    assert!(list.iter().all(|snippet| snippet.id != first.id));
    // Deleting what is not there still answers, as the engine's DELETE does.
    let again = state.handle(UiCommand::DeleteSnippet(first.id));
    assert_eq!(shape(&again), ["snippets"]);
}

// --- opening a saved draft ---

fn draft_ready(events: &[SyncEvent]) -> Option<(MessageId, ComposeDraft)> {
    events.iter().find_map(|event| match event {
        SyncEvent::ImapDraftReady { message_id, draft } => Some((*message_id, draft.clone())),
        _ => None,
    })
}

#[test]
fn opening_a_saved_draft_gives_the_message_back_with_its_files() {
    let mut state = engine();
    let drafts = drafts_folder_of_first(&state);
    let mut saved = draft(&state);
    saved.attachments = vec![ComposeAttachment {
        filename: "notes.txt".into(),
        mime: "text/plain".into(),
        bytes: b"hello".to_vec(),
    }];
    let reference = saved_ref(&state.handle(UiCommand::SaveImapDraft(saved)));
    let row = folder_rows(&state, drafts)[0].id;

    let events = state.handle(UiCommand::OpenMessage(row));

    let (id, opened) = draft_ready(&events).expect("the draft");
    assert_eq!(id, row);
    assert_eq!(opened.subject, "Plans");
    assert_eq!(opened.to, ["Sam <sam@elsewhere.test>"]);
    assert_eq!(opened.attachments[0].bytes, b"hello");
    assert_eq!(opened.imap_draft, Some(reference));
    assert!(
        events
            .iter()
            .all(|event| !matches!(event, SyncEvent::BodyReady { .. })),
        "a draft is opened to be written, not read"
    );
}

#[test]
fn a_prefetch_of_a_draft_answers_nothing() {
    let mut state = engine();
    let drafts = drafts_folder_of_first(&state);
    state.handle(UiCommand::SaveImapDraft(draft(&state)));
    let row = folder_rows(&state, drafts)[0].id;
    assert!(state.handle(UiCommand::PrefetchMessage(row)).is_empty());
}

#[test]
fn a_draft_saved_again_opens_as_it_was_saved_last_and_a_deleted_one_not_at_all() {
    let mut state = engine();
    let drafts = drafts_folder_of_first(&state);
    let first = saved_ref(&state.handle(UiCommand::SaveImapDraft(draft(&state))));
    let mut edited = draft(&state);
    edited.subject = "Plans, edited".into();
    edited.imap_draft = Some(first.clone());
    let second = saved_ref(&state.handle(UiCommand::SaveImapDraft(edited)));
    let row = folder_rows(&state, drafts)[0].id;

    let (_, opened) = draft_ready(&state.handle(UiCommand::OpenMessage(row))).expect("the draft");
    assert_eq!(opened.subject, "Plans, edited");

    state.handle(UiCommand::DeleteImapDraft {
        account: account_id(&state, 0),
        folder: second.folder_id,
        uid: second.uid,
        message_id: second.message_id,
    });
    assert!(draft_ready(&state.handle(UiCommand::OpenMessage(row))).is_none());
}
