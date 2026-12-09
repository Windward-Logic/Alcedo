use super::*;
use chrono::{TimeZone, Utc};

fn base() -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 9, 9, 12, 0, 0).unwrap()
}

fn engine() -> EngineState {
    EngineState::new(MockFixture::standard(base()))
}

fn inbox_of_first_account(state: &EngineState) -> alcedo_core::FolderId {
    state.fixture.folders[0]
        .1
        .iter()
        .find(|folder| folder.special == SpecialUse::Inbox)
        .expect("inbox")
        .id
}

fn select_inbox(state: &mut EngineState, mode: MessageListMode) -> SyncEvent {
    let folder = inbox_of_first_account(state);
    let mut events = state.handle(UiCommand::SelectFolder {
        folder,
        mode,
        sync: true,
    });
    assert_eq!(events.len(), 1);
    events.remove(0)
}

fn unread_of(events: &[SyncEvent], account: AccountId) -> (u32, u32) {
    events
        .iter()
        .find_map(|event| match event {
            SyncEvent::UnreadCounts {
                account: a,
                inbox,
                total,
            } if *a == account => Some((*inbox, *total)),
            _ => None,
        })
        .expect("unread counts for the account")
}

#[test]
fn startup_announces_every_account_before_any_folder() {
    let events = engine().startup_events();
    let accounts = events
        .iter()
        .take_while(|e| matches!(e, SyncEvent::AccountAdded(_)))
        .count();
    assert_eq!(accounts, 3);
    let (folders, counts) = events[accounts..].split_at(3);
    assert!(
        folders
            .iter()
            .all(|e| matches!(e, SyncEvent::FoldersUpdated { .. }))
    );
    assert!(
        counts
            .iter()
            .all(|e| matches!(e, SyncEvent::UnreadCounts { .. }))
    );
    assert_eq!(counts.len(), 3);
}

#[test]
fn select_folder_replies_with_its_envelopes() {
    let mut state = engine();
    let folder = inbox_of_first_account(&state);
    let SyncEvent::EnvelopesReplaced { envelopes, kind } =
        select_inbox(&mut state, MessageListMode::Flat)
    else {
        panic!("flat mode answers with envelopes");
    };
    assert_eq!(kind, EnvelopeListKind::Folder(folder));
    assert!(!envelopes.is_empty());
    assert!(envelopes.iter().all(|e| e.folder_id == folder));
    assert!(
        envelopes
            .windows(2)
            .all(|pair| pair[0].date >= pair[1].date)
    );
}

#[test]
fn conversation_mode_answers_with_conversations() {
    let mut state = engine();
    let event = select_inbox(&mut state, MessageListMode::Conversation);
    assert!(matches!(event, SyncEvent::ConversationsReplaced { .. }));
}

#[test]
fn unified_inbox_holds_only_inbox_mail_of_every_account() {
    let mut state = engine();
    let events = state.handle(UiCommand::SelectUnifiedInbox {
        mode: MessageListMode::Flat,
    });
    let SyncEvent::EnvelopesReplaced { envelopes, kind } = &events[0] else {
        panic!("expected envelopes");
    };
    assert_eq!(*kind, EnvelopeListKind::UnifiedInbox);
    let accounts: HashSet<_> = envelopes.iter().map(|e| e.account_id).collect();
    assert_eq!(accounts.len(), 3);
    assert!(envelopes.iter().all(|e| state.is_in_inbox(e)));
}

#[test]
fn open_message_replies_with_body() {
    let mut state = engine();
    let newsletter = state
        .fixture
        .envelopes
        .iter()
        .find(|e| e.subject.starts_with("Spring sale"))
        .expect("newsletter")
        .id;
    let events = state.handle(UiCommand::OpenMessage(newsletter));
    let [
        SyncEvent::BodyReady {
            id,
            html,
            allow_remote_images,
            ..
        },
    ] = events.as_slice()
    else {
        panic!("one BodyReady expected");
    };
    assert_eq!(*id, newsletter);
    assert!(html.contains("images.newsletter.invalid"));
    assert!(!allow_remote_images, "remote images start blocked");
}

#[test]
fn open_message_with_attachments_lists_them_and_inline_image_carries_bytes() {
    let mut state = engine();
    let find = |state: &EngineState, subject: &str| {
        state
            .fixture
            .envelopes
            .iter()
            .find(|e| e.subject.starts_with(subject))
            .expect("mail")
            .id
    };
    let attached = find(&state, "Contract");
    let inline = find(&state, "Photos");
    let events = state.handle(UiCommand::OpenMessage(attached));
    let SyncEvent::BodyReady { attachments, .. } = &events[0] else {
        panic!("body expected");
    };
    let names: Vec<_> = attachments.iter().map(|a| a.filename.as_str()).collect();
    assert_eq!(names, ["contract.pdf", "brief.docx"]);
    let events = state.handle(UiCommand::PrefetchMessage(inline));
    let SyncEvent::BodyReady { cids, .. } = &events[0] else {
        panic!("body expected");
    };
    assert_eq!(cids.len(), 1);
    assert!(cids[0].bytes.starts_with(b"\x89PNG"));
}

#[test]
fn open_unknown_message_is_ignored() {
    let mut state = engine();
    assert!(
        state
            .handle(UiCommand::OpenMessage(MessageId(999_999)))
            .is_empty()
    );
}

#[test]
fn set_seen_updates_unread_count() {
    let mut state = engine();
    let unread = state
        .fixture
        .envelopes
        .iter()
        .find(|e| !e.seen && state.is_in_inbox(e))
        .expect("an unread inbox mail")
        .clone();
    let before = state.startup_events();
    let (inbox_before, total_before) = unread_of(&before, unread.account_id);

    let events = state.handle(UiCommand::SetFlag {
        id: unread.id,
        seen: Some(true),
        flagged: None,
    });

    assert!(matches!(&events[0], SyncEvent::EnvelopeUpdated(e) if e.id == unread.id && e.seen));
    assert_eq!(
        unread_of(&events, unread.account_id),
        (inbox_before - 1, total_before - 1)
    );
    assert!(
        matches!(events.last(), Some(SyncEvent::UnreadCounts { .. })),
        "counts come last, like the real engine"
    );
}

#[test]
fn set_flags_reports_each_message_then_one_count_per_account() {
    let mut state = engine();
    let ids: Vec<MessageId> = state
        .fixture
        .envelopes
        .iter()
        .take(4)
        .map(|e| e.id)
        .collect();
    let events = state.handle(UiCommand::SetFlags {
        ids: ids.clone(),
        seen: Some(true),
        flagged: Some(true),
    });
    let updated = events
        .iter()
        .filter(|e| matches!(e, SyncEvent::EnvelopeUpdated(env) if env.flagged && env.seen))
        .count();
    assert_eq!(updated, ids.len());
    let accounts: HashSet<_> = state
        .fixture
        .envelopes
        .iter()
        .filter(|e| ids.contains(&e.id))
        .map(|e| e.account_id)
        .collect();
    let kinds: Vec<&str> = events
        .iter()
        .map(|e| match e {
            SyncEvent::EnvelopeUpdated(_) => "envelope",
            SyncEvent::FoldersUpdated { .. } => "folders",
            SyncEvent::UnreadCounts { .. } => "counts",
            _ => "other",
        })
        .collect();
    // Messages, then one folder list per touched account, then counts for all.
    let expected: Vec<&str> = std::iter::repeat_n("envelope", ids.len())
        .chain(std::iter::repeat_n("folders", accounts.len()))
        .chain(std::iter::repeat_n("counts", 3))
        .collect();
    assert_eq!(kinds, expected);
}

#[test]
fn ignored_command_name_stops_at_the_first_non_word_character() {
    use std::fmt::Write as _;
    let mut name = super::VariantName::default();
    let _ = write!(name, "Login {{ password: \"secret\" }}");
    assert_eq!(name.0, "Login");
}

#[test]
fn load_remote_images_sends_nothing_but_later_opens_allow_them() {
    let mut state = engine();
    let id = state.fixture.envelopes[0].id;
    let before = state.handle(UiCommand::OpenMessage(id));
    assert!(matches!(
        &before[0],
        SyncEvent::BodyReady {
            allow_remote_images: false,
            ..
        }
    ));
    assert!(state.handle(UiCommand::LoadRemoteImages(id)).is_empty());
    // The choice sticks for later opens.
    let reopened = state.handle(UiCommand::OpenMessage(id));
    assert!(matches!(
        &reopened[0],
        SyncEvent::BodyReady {
            allow_remote_images: true,
            ..
        }
    ));
}

#[test]
fn sender_remote_image_choice_is_reported_sorted_and_can_be_undone() {
    let mut state = engine();
    let events = state.handle(UiCommand::SetSenderRemoteImages {
        emails: vec!["Zed@Example.com".into(), "amy@example.com".into()],
        allow: true,
    });
    let SyncEvent::RemoteImageSendersChanged { emails } = &events[0] else {
        panic!("expected the sender list");
    };
    assert_eq!(emails, &["amy@example.com", "zed@example.com"]);
    let events = state.handle(UiCommand::SetSenderRemoteImages {
        emails: vec!["zed@example.com".into()],
        allow: false,
    });
    let SyncEvent::RemoteImageSendersChanged { emails } = &events[0] else {
        panic!("expected the sender list");
    };
    assert_eq!(emails, &["amy@example.com"]);
}

#[test]
fn other_commands_are_ignored() {
    let mut state = engine();
    assert!(
        state
            .handle(UiCommand::SyncFolder(alcedo_core::FolderId(1)))
            .is_empty()
    );
}

#[test]
fn large_fixture_has_requested_count() {
    let fixture = MockFixture::large(2_500, base());
    assert_eq!(fixture.envelopes.len(), 2_500);
    let inbox_total = fixture.folders[0]
        .1
        .iter()
        .find(|f| f.special == SpecialUse::Inbox)
        .map(|f| f.total)
        .unwrap();
    assert_eq!(inbox_total, 2_500);
    let ids: HashSet<_> = fixture.envelopes.iter().map(|e| e.id).collect();
    assert_eq!(ids.len(), 2_500, "ids are unique");
    // A message without a stored body still opens, with its snippet.
    let mut state = EngineState::new(fixture);
    let events = state.handle(UiCommand::OpenMessage(MessageId(7)));
    assert!(
        matches!(&events[0], SyncEvent::BodyReady { text, .. } if text.contains("generated message 7"))
    );
}

#[test]
fn fixtures_are_deterministic() {
    let a = MockFixture::standard(base());
    let b = MockFixture::standard(base());
    let key = |f: &MockFixture| -> Vec<_> {
        f.envelopes
            .iter()
            .map(|e| (e.id, e.thread_id, e.date))
            .collect()
    };
    assert_eq!(key(&a), key(&b));
    let later = MockFixture::standard(base() + chrono::Duration::days(1));
    assert_ne!(key(&a), key(&later), "dates follow the base time");
}

#[test]
fn hostile_mails_are_not_in_the_standard_set() {
    let standard = MockFixture::standard(base());
    assert!(
        !standard
            .envelopes
            .iter()
            .any(|e| e.subject.starts_with("Hostile:"))
    );
    let hostile = MockFixture::hostile(base());
    assert_eq!(
        hostile.envelopes.len(),
        crate::mock_rich::HOSTILE_CASES.len()
    );
    assert!(
        hostile
            .envelopes
            .iter()
            .all(|e| e.subject.starts_with("Hostile:"))
    );
}

#[test]
fn engine_answers_over_channels_after_the_startup_events() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let (event_tx, event_rx) = flume::unbounded();
    let (command_tx, command_rx) = flume::unbounded();
    let _engine = MockEngine::start(
        runtime.handle().clone(),
        event_tx,
        command_rx,
        MockFixture::standard(base()),
    );
    command_tx
        .send(UiCommand::SelectUnifiedInbox {
            mode: MessageListMode::Flat,
        })
        .unwrap();
    runtime.block_on(async {
        let mut seen = Vec::new();
        loop {
            let event =
                tokio::time::timeout(std::time::Duration::from_secs(5), event_rx.recv_async())
                    .await
                    .expect("engine replies in time")
                    .expect("channel open");
            let done = matches!(event, SyncEvent::EnvelopesReplaced { .. });
            seen.push(event);
            if done {
                break;
            }
        }
        assert!(matches!(seen[0], SyncEvent::AccountAdded(_)));
        assert!(matches!(
            seen.last(),
            Some(SyncEvent::EnvelopesReplaced { .. })
        ));
    });
}
