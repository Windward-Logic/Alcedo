//! The mock's answers to the contact commands, checked against what
//! `alcedo-sync` and its store send and refuse (see `contacts.rs`), and the
//! demo's blocked contact seen from every place the app offers contacts.

use alcedo_core::{
    Contact, ContactDraft, ContactGroup, ContactId, ContactStatus, GroupDraft, GroupId,
    UNAPPROVED_GROUP_ID,
};

use super::*;
use crate::contract::{Intent, LabelPartDto, RecipientPickerTab, SettingsDto};
use crate::mock::{BLOCKED_CONTACT_EMAIL, BLOCKED_CONTACT_ID, BLOCKED_CONTACT_NAME};
use crate::state::{AppConfig, AppState};

const ALICE: ContactId = ContactId(2);
const BOB: ContactId = ContactId(4);
const CAROL: ContactId = ContactId(5);
const FAMILY: GroupId = GroupId(3);

fn later() -> chrono::DateTime<Utc> {
    base() + chrono::Duration::hours(1)
}

/// The standard demo with a fixed clock, its address book made.
fn contacts_engine() -> EngineState {
    let mut state = engine();
    state.clock = base;
    state.startup_events();
    state.clock = later;
    state
}

fn book(state: &mut EngineState) -> (Vec<Contact>, Vec<ContactGroup>) {
    state.address_book().clone()
}

fn contact(state: &mut EngineState, id: ContactId) -> Option<Contact> {
    book(state).0.into_iter().find(|contact| contact.id == id)
}

fn group(state: &mut EngineState, id: GroupId) -> Option<ContactGroup> {
    book(state).1.into_iter().find(|group| group.id == id)
}

/// One word per event.
fn shape(events: &[SyncEvent]) -> Vec<&'static str> {
    events
        .iter()
        .map(|event| match event {
            SyncEvent::ContactsChanged { .. } => "contacts",
            SyncEvent::UnreadCounts { .. } => "counts",
            SyncEvent::EnvelopesReplaced {
                kind: EnvelopeListKind::UnifiedInbox,
                ..
            }
            | SyncEvent::ConversationsReplaced {
                kind: EnvelopeListKind::UnifiedInbox,
                ..
            } => "unified inbox",
            SyncEvent::Error { account: None, .. } => "error",
            other => panic!("unexpected {other:?}"),
        })
        .collect()
}

/// What the engine sends after a contact changes: the book, the three
/// accounts' counts, the unified inbox.
const CONTACT_CHANGED: [&str; 5] = ["contacts", "counts", "counts", "counts", "unified inbox"];

fn refusal(events: &[SyncEvent]) -> String {
    match events {
        [
            SyncEvent::Error {
                account: None,
                message,
            },
        ] => message.clone(),
        other => panic!("expected one refusal, got {other:?}"),
    }
}

fn new_contact(email: &str, name: &str) -> ContactDraft {
    ContactDraft {
        id: None,
        email: email.into(),
        display_name: name.into(),
        nickname: String::new(),
        organization: String::new(),
        notes: String::new(),
        status: ContactStatus::Approved,
        group_ids: Vec::new(),
    }
}

fn edit_of(contact: &Contact) -> ContactDraft {
    ContactDraft {
        id: Some(contact.id),
        email: contact.email.clone(),
        display_name: contact.display_name.clone(),
        nickname: contact.nickname.clone(),
        organization: contact.organization.clone(),
        notes: contact.notes.clone(),
        status: contact.status,
        group_ids: contact.group_ids.clone(),
    }
}

// --- UpsertContact ---

#[test]
fn a_new_contact_takes_the_next_id_in_lower_case_and_the_book_is_sent_in_name_order() {
    let mut state = contacts_engine();
    let mut draft = new_contact("  Ann@Example.COM ", "Ann");
    draft.group_ids = vec![FAMILY];

    let events = state.handle(UiCommand::UpsertContact(draft));

    assert_eq!(shape(&events), CONTACT_CHANGED);
    let SyncEvent::ContactsChanged { contacts, groups } = &events[0] else {
        unreachable!()
    };
    let ann = contacts.iter().find(|c| c.display_name == "Ann").unwrap();
    assert_eq!(ann.id, ContactId(BLOCKED_CONTACT_ID.0 + 1));
    assert_eq!(ann.email, "ann@example.com");
    assert_eq!((ann.created_at, ann.updated_at), (later(), later()));
    assert_eq!(ann.group_ids, [FAMILY]);
    let family = groups.iter().find(|g| g.id == FAMILY).unwrap();
    assert_eq!(family.member_ids, [ALICE, CAROL, ann.id]);
    let names: Vec<&str> = contacts.iter().map(|c| c.display_name.as_str()).collect();
    assert_eq!(
        names,
        ["Alice", "Ann", "Bob", "Carol", BLOCKED_CONTACT_NAME]
    );
}

#[test]
fn an_edit_keeps_the_id_and_replaces_the_groups_on_both_sides() {
    let mut state = contacts_engine();
    let carol = contact(&mut state, CAROL).unwrap();
    let mut draft = edit_of(&carol);
    draft.display_name = "Carol Jones".into();
    draft.group_ids = Vec::new();

    let events = state.handle(UiCommand::UpsertContact(draft));

    assert_eq!(shape(&events), CONTACT_CHANGED);
    let carol = contact(&mut state, CAROL).unwrap();
    assert_eq!(carol.display_name, "Carol Jones");
    assert_eq!((carol.created_at, carol.updated_at), (base(), later()));
    assert!(carol.group_ids.is_empty());
    assert_eq!(group(&mut state, FAMILY).unwrap().member_ids, [ALICE]);
}

#[test]
fn an_empty_address_is_refused_as_the_store_words_it() {
    let mut state = contacts_engine();
    let before = book(&mut state);

    let events = state.handle(UiCommand::UpsertContact(new_contact("   ", "Nobody")));

    assert_eq!(refusal(&events), "store: email is required");
    assert_eq!(book(&mut state), before);
}

#[test]
fn an_address_another_contact_has_is_refused_whatever_its_case() {
    let mut state = contacts_engine();
    let before = book(&mut state);

    let events = state.handle(UiCommand::UpsertContact(new_contact(
        "BOB@example.com",
        "B",
    )));

    assert_eq!(refusal(&events), "store: email already exists");
    assert_eq!(book(&mut state), before);
}

#[test]
fn a_contact_may_keep_its_own_address() {
    let mut state = contacts_engine();
    let bob = contact(&mut state, BOB).unwrap();

    let events = state.handle(UiCommand::UpsertContact(edit_of(&bob)));

    assert_eq!(shape(&events), CONTACT_CHANGED);
}

#[test]
fn the_duplicate_check_is_on_the_address_as_typed_not_its_canonical_form() {
    let mut state = contacts_engine();

    let events = state.handle(UiCommand::UpsertContact(new_contact(
        "bob+lists@example.com",
        "Bob again",
    )));

    assert_eq!(shape(&events), CONTACT_CHANGED);
}

#[test]
fn an_edit_of_an_unknown_contact_is_refused() {
    let mut state = contacts_engine();
    let mut draft = new_contact("ghost@example.com", "Ghost");
    draft.id = Some(ContactId(99));
    let before = book(&mut state);

    let events = state.handle(UiCommand::UpsertContact(draft.clone()));
    assert_eq!(refusal(&events), "store: contact not found after upsert");

    draft.group_ids = vec![FAMILY];
    let events = state.handle(UiCommand::UpsertContact(draft));
    assert_eq!(
        refusal(&events),
        "store: sqlite: FOREIGN KEY constraint failed"
    );
    assert_eq!(book(&mut state), before);
}

#[test]
fn a_contact_in_an_unknown_group_is_refused_and_nothing_is_written() {
    let mut state = contacts_engine();
    let mut draft = new_contact("ann@example.com", "Ann");
    draft.group_ids = vec![GroupId(42)];
    let before = book(&mut state);

    let events = state.handle(UiCommand::UpsertContact(draft));

    assert_eq!(
        refusal(&events),
        "store: sqlite: FOREIGN KEY constraint failed"
    );
    assert_eq!(book(&mut state), before);
}

// --- DeleteContacts ---

#[test]
fn deleted_contacts_leave_their_groups() {
    let mut state = contacts_engine();

    let events = state.handle(UiCommand::DeleteContacts(vec![ALICE, BOB]));

    assert_eq!(shape(&events), CONTACT_CHANGED);
    assert!(contact(&mut state, ALICE).is_none());
    assert!(contact(&mut state, BOB).is_none());
    assert_eq!(group(&mut state, FAMILY).unwrap().member_ids, [CAROL]);
    assert!(
        group(&mut state, UNAPPROVED_GROUP_ID)
            .unwrap()
            .member_ids
            .is_empty()
    );
}

#[test]
fn deleting_no_contacts_sends_only_the_unified_inbox() {
    let mut state = contacts_engine();

    let events = state.handle(UiCommand::DeleteContacts(Vec::new()));

    assert_eq!(shape(&events), ["unified inbox"]);
}

// --- Groups ---

fn group_draft(id: Option<GroupId>, name: &str, member_ids: Vec<ContactId>) -> GroupDraft {
    GroupDraft {
        id,
        name: name.into(),
        member_ids,
    }
}

#[test]
fn a_new_group_takes_the_next_id_and_its_members_learn_of_it() {
    let mut state = contacts_engine();

    let events = state.handle(UiCommand::UpsertGroup(group_draft(
        None,
        " Book club ",
        vec![CAROL, BOB],
    )));

    assert_eq!(shape(&events), ["contacts"]);
    let club = group(&mut state, GroupId(4)).unwrap();
    assert_eq!(club.name, "Book club");
    assert!(!club.is_system);
    assert_eq!(club.member_ids, [BOB, CAROL]);
    assert_eq!(club.created_at, later());
    assert_eq!(
        contact(&mut state, CAROL).unwrap().group_ids,
        [FAMILY, club.id]
    );
    let SyncEvent::ContactsChanged { groups, .. } = &events[0] else {
        unreachable!()
    };
    let order: Vec<&str> = groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(order, ["Unapproved", "Book club", "Family"], "system first");
}

#[test]
fn a_renamed_group_keeps_its_id_and_its_members_are_replaced() {
    let mut state = contacts_engine();

    let events = state.handle(UiCommand::UpsertGroup(group_draft(
        Some(FAMILY),
        "Relatives",
        vec![ALICE],
    )));

    assert_eq!(shape(&events), ["contacts"]);
    let family = group(&mut state, FAMILY).unwrap();
    assert_eq!(
        (family.name.as_str(), family.member_ids),
        ("Relatives", vec![ALICE])
    );
    assert!(contact(&mut state, CAROL).unwrap().group_ids.is_empty());
}

#[test]
fn the_group_checks_refuse_as_the_core_and_the_store_word_them() {
    let cases = [
        (
            group_draft(None, "  ", vec![]),
            "store: Group name is required",
        ),
        (
            group_draft(None, "unapproved", vec![]),
            "store: Cannot use the name Unapproved",
        ),
        (
            group_draft(None, "FAMILY", vec![]),
            "store: group name already exists",
        ),
        (
            group_draft(Some(UNAPPROVED_GROUP_ID), "Waiting", vec![]),
            "store: cannot modify system group",
        ),
        (
            group_draft(Some(GroupId(42)), "Lost", vec![]),
            "store: sqlite: Query returned no rows",
        ),
        (
            group_draft(None, "Club", vec![ContactId(99)]),
            "store: sqlite: FOREIGN KEY constraint failed",
        ),
    ];
    for (draft, words) in cases {
        let mut state = contacts_engine();
        let before = book(&mut state);
        let events = state.handle(UiCommand::UpsertGroup(draft));
        assert_eq!(refusal(&events), words);
        assert_eq!(book(&mut state), before, "{words}");
    }
}

#[test]
fn a_deleted_group_leaves_its_members_in_the_book() {
    let mut state = contacts_engine();

    let events = state.handle(UiCommand::DeleteGroup(FAMILY));

    assert_eq!(shape(&events), ["contacts"]);
    assert!(group(&mut state, FAMILY).is_none());
    let alice = contact(&mut state, ALICE).unwrap();
    assert!(alice.group_ids.is_empty());
}

#[test]
fn the_unapproved_group_cannot_be_deleted() {
    let mut state = contacts_engine();
    let before = book(&mut state);

    let events = state.handle(UiCommand::DeleteGroup(UNAPPROVED_GROUP_ID));

    assert_eq!(refusal(&events), "Cannot delete the Unapproved group");
    assert_eq!(book(&mut state), before);
}

#[test]
fn deleting_an_unknown_group_changes_nothing_and_still_sends_the_book() {
    let mut state = contacts_engine();
    let before = book(&mut state);

    let events = state.handle(UiCommand::DeleteGroup(GroupId(42)));

    assert_eq!(shape(&events), ["contacts"]);
    assert_eq!(book(&mut state), before);
}

// --- Promote, block, allow ---

#[test]
fn a_promoted_contact_is_approved_and_leaves_unapproved() {
    let mut state = contacts_engine();

    let events = state.handle(UiCommand::PromoteContact(BOB));

    assert_eq!(shape(&events), CONTACT_CHANGED);
    let bob = contact(&mut state, BOB).unwrap();
    assert_eq!(bob.status, ContactStatus::Approved);
    assert!(bob.group_ids.is_empty());
    assert_eq!(bob.updated_at, later());
    assert!(
        group(&mut state, UNAPPROVED_GROUP_ID)
            .unwrap()
            .member_ids
            .is_empty()
    );
}

#[test]
fn a_blocked_contact_leaves_unapproved() {
    let mut state = contacts_engine();

    let events = state.handle(UiCommand::BlockContact { id: BOB });

    assert_eq!(shape(&events), CONTACT_CHANGED);
    let bob = contact(&mut state, BOB).unwrap();
    assert_eq!(bob.status, ContactStatus::Blocked);
    assert!(bob.group_ids.is_empty());
}

#[test]
fn promoting_or_blocking_an_unknown_contact_is_refused() {
    let mut state = contacts_engine();
    let before = book(&mut state);

    let promoted = state.handle(UiCommand::PromoteContact(ContactId(99)));
    let blocked = state.handle(UiCommand::BlockContact { id: ContactId(99) });

    assert_eq!(refusal(&promoted), "store: contact not found");
    assert_eq!(refusal(&blocked), "store: contact not found");
    assert_eq!(book(&mut state), before);
}

#[test]
fn allowing_a_known_sender_approves_that_contact_by_its_canonical_address() {
    let mut state = contacts_engine();

    let events = state.handle(UiCommand::AllowSender {
        email: "Deals+Spring@Offers.Example".into(),
        display_name: "New name".into(),
    });

    assert_eq!(shape(&events), CONTACT_CHANGED);
    let deals = contact(&mut state, BLOCKED_CONTACT_ID).unwrap();
    assert_eq!(deals.status, ContactStatus::Approved);
    assert_eq!(deals.display_name, BLOCKED_CONTACT_NAME, "the name stays");
    assert_eq!(book(&mut state).0.len(), 4, "no new contact");
}

#[test]
fn allowing_an_unknown_sender_adds_an_approved_contact_in_no_group() {
    let mut state = contacts_engine();

    let events = state.handle(UiCommand::AllowSender {
        email: "Zed@Example.com".into(),
        display_name: "Zed".into(),
    });

    assert_eq!(shape(&events), CONTACT_CHANGED);
    let (contacts, _) = book(&mut state);
    let zed = contacts
        .iter()
        .find(|c| c.email == "zed@example.com")
        .unwrap();
    assert_eq!(zed.status, ContactStatus::Approved);
    assert!(zed.group_ids.is_empty());
}

#[test]
fn allowing_an_empty_sender_is_refused() {
    let mut state = contacts_engine();

    let events = state.handle(UiCommand::AllowSender {
        email: " ".into(),
        display_name: String::new(),
    });

    assert_eq!(refusal(&events), "store: email is required");
}

// --- The blocked demo contact, where the app offers contacts ---

/// An app that heard the standard demo engine start.
fn app_on_the_demo() -> AppState {
    let config = AppConfig {
        mail_origin: "alcedo-mail://localhost".into(),
        mock: true,
        had_accounts: true,
        pro_installed: false,
        version: "1.2.3".into(),
        has_third_party_licenses: false,
        avatar_key: crate::avatar_key::AvatarKey::from_bytes([7; 16]),
        time_zone: None,
        ui_language: crate::contract::UiLanguage::En,
    };
    let mut app = AppState::new(config, SettingsDto::default());
    let events = contacts_engine().startup_events();
    let blocked = events.iter().find_map(|event| match event {
        SyncEvent::ContactsChanged { contacts, .. } => contacts
            .iter()
            .find(|c| c.id == BLOCKED_CONTACT_ID)
            .cloned(),
        _ => None,
    });
    assert_eq!(
        blocked.map(|contact| contact.status),
        Some(ContactStatus::Blocked),
        "the app hears of the blocked contact"
    );
    for event in events {
        app.apply_event(event, &base());
    }
    app
}

fn text(label: &[LabelPartDto]) -> String {
    label.iter().map(|part| part.text.as_str()).collect()
}

/// Everything each place shows for `typed`, as one text per row.
fn offered(app: &mut AppState, typed: &str) -> Vec<String> {
    let mut rows: Vec<String> = app
        .recipient_suggestions(typed)
        .iter()
        .map(|row| text(&row.label))
        .collect();
    rows.extend(
        app.search_suggestions(&format!("from:{typed}"), u32::MAX, &base())
            .iter()
            .map(|row| format!("{} {:?}", text(&row.label), row.subtitle)),
    );
    for tab in [
        RecipientPickerTab::All,
        RecipientPickerTab::Contacts,
        RecipientPickerTab::Sent,
    ] {
        rows.extend(
            app.recipient_picker_page(tab, typed, 0, 100)
                .items
                .iter()
                .map(|item| format!("{} {}", item.title, item.subtitle)),
        );
    }
    app.apply_intent(
        Intent::RunAction {
            id: "app.command-palette".into(),
        },
        &base(),
    )
    .unwrap();
    let palette = app.snapshot(0, &base()).palette.expect("the palette");
    app.apply_intent(
        Intent::FilterPalette {
            id: palette.id,
            query: typed.into(),
        },
        &base(),
    )
    .unwrap();
    let palette = app.snapshot(0, &base()).palette.expect("the palette");
    rows.extend(
        palette
            .rows
            .iter()
            .map(|row| format!("{} {}", row.label, row.subtitle)),
    );
    app.apply_intent(Intent::ClosePalette { id: palette.id }, &base())
        .unwrap();
    rows
}

#[test]
fn the_blocked_demo_contact_is_in_the_book_but_offered_nowhere() {
    let mut app = app_on_the_demo();

    // An approved contact shows in each place (autocomplete, a search
    // suggestion, two picker tabs, the palette), so the places are looked at.
    let for_carol = offered(&mut app, "carol");
    let carol_rows = for_carol
        .iter()
        .filter(|row| row.contains("carol@example.com"))
        .count();
    assert_eq!(carol_rows, 5, "{for_carol:?}");

    for typed in ["deals", "daily", "offers.example"] {
        let rows = offered(&mut app, typed);
        assert!(
            rows.iter().all(|row| {
                let row = row.to_lowercase();
                !row.contains(&BLOCKED_CONTACT_NAME.to_lowercase())
                    && !row.contains(BLOCKED_CONTACT_EMAIL)
            }),
            "{typed}: {rows:?}"
        );
    }
}
