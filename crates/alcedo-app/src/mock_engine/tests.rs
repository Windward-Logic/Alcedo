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
    // As the real engine does: each account's folders, then its signature,
    // From addresses and catch-all domains, before the next account's.
    let (per_account, rest) = events[accounts..].split_at(3 * 4);
    for chunk in per_account.chunks(4) {
        assert!(matches!(chunk[0], SyncEvent::FoldersUpdated { .. }));
        assert!(matches!(chunk[1], SyncEvent::SignaturesUpdated { .. }));
        assert!(matches!(chunk[2], SyncEvent::IdentitiesUpdated { .. }));
        assert!(matches!(chunk[3], SyncEvent::CatchAllDomainsUpdated { .. }));
    }
    let (counts, address_book) = rest.split_at(3);
    assert!(
        counts
            .iter()
            .all(|e| matches!(e, SyncEvent::UnreadCounts { .. }))
    );
    // Then the address book, the snippets and the people written to; last,
    // each account's rules, as its worker sends them once connected.
    let (address_book, rules) = address_book.split_at(3);
    assert!(matches!(
        address_book,
        [
            SyncEvent::ContactsChanged { contacts, .. },
            SyncEvent::SnippetsUpdated { snippets },
            SyncEvent::SentRecipientsChanged { addresses },
        ] if !contacts.is_empty() && !snippets.is_empty() && !addresses.is_empty()
    ));
    let ruled: Vec<AccountId> = rules
        .iter()
        .map(|event| match event {
            SyncEvent::RulesUpdated { account, .. } => *account,
            other => panic!("expected the rules last, got {other:?}"),
        })
        .collect();
    let accounts: Vec<AccountId> = events[..accounts]
        .iter()
        .map(|event| match event {
            SyncEvent::AccountAdded(account) => account.id,
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(ruled, accounts);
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

/// `envelope`, `folders` or `counts`, with the account each event is about.
fn kinds(events: &[SyncEvent]) -> Vec<(&'static str, Option<AccountId>)> {
    events
        .iter()
        .map(|event| match event {
            SyncEvent::EnvelopeUpdated(envelope) => ("envelope", Some(envelope.account_id)),
            SyncEvent::FoldersUpdated { account, .. } => ("folders", Some(*account)),
            SyncEvent::UnreadCounts { .. } => ("counts", None),
            _ => ("other", None),
        })
        .collect()
}

/// Two unread inbox mails of each of the first two accounts, interleaved.
fn unread_of_two_accounts(state: &EngineState) -> Vec<Envelope> {
    let of = |index: usize| {
        let account = state.fixture.accounts[index].id;
        state
            .fixture
            .envelopes
            .iter()
            .filter(move |e| e.account_id == account && !e.seen && state.is_in_inbox(e))
            .take(2)
            .cloned()
            .collect::<Vec<_>>()
    };
    let (first, second) = (of(0), of(1));
    assert_eq!((first.len(), second.len()), (2, 2), "demo data");
    vec![
        first[0].clone(),
        second[0].clone(),
        first[1].clone(),
        second[1].clone(),
    ]
}

#[test]
fn set_flags_reports_account_by_account_like_the_real_engine() {
    let mut state = engine();
    let mails = unread_of_two_accounts(&state);

    let events = state.handle(UiCommand::SetFlags {
        ids: mails.iter().map(|e| e.id).collect(),
        seen: Some(true),
        flagged: Some(true),
    });

    // Per account: its rows, its folder list, then every account's counts.
    let per_account = |account| {
        let mut expected = vec![("envelope", Some(account)); 2];
        expected.push(("folders", Some(account)));
        expected.extend([("counts", None); 3]);
        expected
    };
    let expected: Vec<_> = [mails[0].account_id, mails[1].account_id]
        .into_iter()
        .flat_map(per_account)
        .collect();
    assert_eq!(kinds(&events), expected);
}

#[test]
fn star_only_change_sends_no_folder_list() {
    let mut state = engine();
    let mail = state.fixture.envelopes[0].clone();

    let events = state.handle(UiCommand::SetFlag {
        id: mail.id,
        seen: None,
        flagged: Some(!mail.flagged),
    });

    let mut expected = vec![("envelope", Some(mail.account_id))];
    expected.extend([("counts", None); 3]);
    assert_eq!(kinds(&events), expected);
}

#[test]
fn flags_for_unknown_or_erased_messages_send_nothing() {
    let mut state = engine();
    let erased = state.fixture.envelopes.remove(0).id;

    let events = state.handle(UiCommand::SetFlags {
        ids: vec![erased, MessageId(999_999)],
        seen: Some(false),
        flagged: None,
    });

    assert!(events.is_empty());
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
    let message = alcedo_core::ExtensionMessage::new("none", &serde_json::Value::Null);
    assert!(state.handle(UiCommand::Extension(message)).is_empty());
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

/// The next event that `keep` picks, within five seconds.
async fn next_matching(
    events: &flume::Receiver<SyncEvent>,
    keep: impl Fn(&SyncEvent) -> bool,
) -> SyncEvent {
    loop {
        let event = tokio::time::timeout(std::time::Duration::from_secs(5), events.recv_async())
            .await
            .expect("engine replies in time")
            .expect("channel open");
        if keep(&event) {
            return event;
        }
    }
}

#[test]
fn engine_delivers_new_mail_when_asked_and_answers_on_after_the_asking_ends() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let (event_tx, event_rx) = flume::unbounded();
    let (command_tx, command_rx) = flume::unbounded();
    let (delivery_tx, delivery_rx) = flume::unbounded();
    let fixture = MockFixture::standard(base());
    let known: HashSet<MessageId> = fixture.envelopes.iter().map(|e| e.id).collect();
    let _engine = MockEngine::start_with_deliveries(
        runtime.handle().clone(),
        event_tx,
        command_rx,
        Some(delivery_rx),
        fixture,
    );
    runtime.block_on(async {
        delivery_tx.send(MockDelivery::Contact).unwrap();
        let appended = next_matching(&event_rx, |event| {
            matches!(event, SyncEvent::EnvelopesAppended { envelopes, .. }
                if envelopes.iter().any(|e| !known.contains(&e.id)))
        })
        .await;
        let SyncEvent::EnvelopesAppended { envelopes, .. } = appended else {
            unreachable!()
        };
        let new: Vec<_> = envelopes
            .iter()
            .filter(|e| !known.contains(&e.id))
            .collect();
        assert_eq!(new.len(), 1);
        assert!(!new[0].seen);

        drop(delivery_tx);
        command_tx
            .send(UiCommand::SelectUnifiedInbox {
                mode: MessageListMode::Flat,
            })
            .unwrap();
        next_matching(&event_rx, |event| {
            matches!(event, SyncEvent::EnvelopesReplaced { .. })
        })
        .await;
    });
}

/// Two listed messages of the standard data.
fn two_messages() -> (MessageId, MessageId) {
    let fixture = MockFixture::standard(base());
    (fixture.envelopes[0].id, fixture.envelopes[1].id)
}

#[test]
fn the_probe_answers_only_after_the_events_of_every_command_sent_before() {
    let (open, next) = two_messages();
    // The engine's `select!` picks at random, so one engine could pass by
    // luck; twenty in a row cannot.
    for _ in 0..20 {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (event_tx, event_rx) = flume::unbounded();
        let (command_tx, command_rx) = flume::unbounded();
        let (_engine, probe) = MockEngine::start_with_probe(
            runtime.handle().clone(),
            event_tx,
            command_rx,
            MockFixture::standard(base()),
        );
        for command in [
            UiCommand::OpenMessage(open),
            UiCommand::PrefetchMessage(next),
            UiCommand::SetFlag {
                id: open,
                seen: Some(true),
                flagged: None,
            },
        ] {
            command_tx.send(command).unwrap();
        }
        let answered = runtime.block_on(probe.caught_up());
        assert_eq!(answered, Some(3));
        let bodies: Vec<MessageId> = event_rx
            .try_iter()
            .filter_map(|event| match event {
                SyncEvent::BodyReady { id, .. } => Some(id),
                _ => None,
            })
            .collect();
        assert_eq!(bodies, [open, next], "both bodies were sent first");

        command_tx.send(UiCommand::PrefetchMessage(next)).unwrap();
        assert_eq!(runtime.block_on(probe.caught_up()), Some(4));
        assert!(
            event_rx
                .try_iter()
                .any(|event| matches!(event, SyncEvent::BodyReady { id, .. } if id == next))
        );
    }
}

#[test]
fn the_probe_answers_none_once_the_engine_has_stopped() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let (event_tx, event_rx) = flume::unbounded();
    let (command_tx, command_rx) = flume::unbounded::<UiCommand>();
    let (_engine, probe) = MockEngine::start_with_probe(
        runtime.handle().clone(),
        event_tx,
        command_rx,
        MockFixture::standard(base()),
    );
    drop(command_tx);
    runtime.block_on(async {
        // The engine drops its event sender when it stops.
        while event_rx.recv_async().await.is_ok() {}
        assert_eq!(probe.caught_up().await, None);
    });
}

#[test]
fn conversation_mode_answers_a_select_with_grouped_mail() {
    let mut state = engine();
    let SyncEvent::EnvelopesReplaced { envelopes, .. } =
        select_inbox(&mut state, MessageListMode::Flat)
    else {
        panic!("a flat list");
    };

    let SyncEvent::ConversationsReplaced { conversations, .. } =
        select_inbox(&mut state, MessageListMode::Conversation)
    else {
        panic!("a grouped list");
    };

    let grouped: usize = conversations.iter().map(|c| c.members.len()).sum();
    assert_eq!(grouped, envelopes.len());
}

/// The real engine sends a synced folder's messages, then groups them again.
#[test]
fn a_sync_in_conversation_mode_sends_the_messages_then_the_grouped_list() {
    let mut state = engine();
    select_inbox(&mut state, MessageListMode::Conversation);
    let inbox = inbox_of_first_account(&state);

    let events = state.handle(UiCommand::SyncFolder(inbox));

    let lists: Vec<&str> = events
        .iter()
        .filter_map(|event| match event {
            SyncEvent::EnvelopesAppended { .. } => Some("appended"),
            SyncEvent::ConversationsReplaced { .. } => Some("grouped"),
            SyncEvent::EnvelopesReplaced { .. } => Some("flat"),
            _ => None,
        })
        .collect();
    assert_eq!(lists, ["appended", "grouped"]);
}

mod accounts;
mod compose;
mod contacts;
mod delete;
mod extras;
mod folders;
mod moves;
mod rules;

fn search(
    state: &mut EngineState,
    query: &str,
    folder_ids: Option<Vec<alcedo_core::FolderId>>,
    mode: MessageListMode,
) -> SyncEvent {
    let mut events = state.handle(UiCommand::Search {
        query: query.into(),
        folder_ids,
        mode,
    });
    assert_eq!(events.len(), 1);
    events.remove(0)
}

#[test]
fn search_answers_with_the_matches_newest_first() {
    let mut state = engine();

    let SyncEvent::EnvelopesReplaced { envelopes, kind } =
        search(&mut state, "invoice", None, MessageListMode::Flat)
    else {
        panic!("flat mode answers with envelopes");
    };

    assert_eq!(kind, EnvelopeListKind::Search);
    assert_eq!(envelopes.len(), 3);
    assert!(
        envelopes
            .windows(2)
            .all(|pair| pair[0].date >= pair[1].date)
    );
}

#[test]
fn search_in_conversation_mode_groups_the_matches() {
    let mut state = engine();

    let SyncEvent::ConversationsReplaced {
        conversations,
        kind,
    } = search(&mut state, "lunch", None, MessageListMode::Conversation)
    else {
        panic!("conversation mode answers with conversations");
    };

    assert_eq!(kind, EnvelopeListKind::Search);
    assert!(conversations.iter().any(|c| c.message_count == 3));
}

#[test]
fn search_stays_within_the_folders_asked_for() {
    let mut state = engine();
    let inbox = inbox_of_first_account(&state);

    let SyncEvent::EnvelopesReplaced { envelopes, .. } =
        search(&mut state, "", Some(vec![inbox]), MessageListMode::Flat)
    else {
        panic!("flat mode answers with envelopes");
    };

    assert!(!envelopes.is_empty());
    assert!(envelopes.iter().all(|e| e.folder_id == inbox));
}
