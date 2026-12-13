//! The address book's seam (5.4a): the Contacts pane opens in place of the
//! mail and closes, Preferences closes with it, the engine's address book
//! arrives through `contacts::contacts_changed`, and every action not built
//! yet is refused as such. 5.9 and 5.10 grow this file.

use super::preferences::session;
use super::*;
use crate::contract::{ContactFilterChoice, ContactsAction, ContactsDto};
use crate::mock::mock_contacts;

fn contacts(action: ContactsAction) -> Intent {
    Intent::Contacts { action }
}

fn pane_open(state: &AppState) -> bool {
    state.snapshot(0, &base()).contacts.pane.is_some()
}

fn contacts_patch(out: &Outcome) -> Option<&ContactsDto> {
    out.patches.iter().find_map(|patch| match patch {
        PatchKind::Contacts { contacts } => Some(contacts.as_ref()),
        _ => None,
    })
}

#[test]
fn contacts_opens_the_pane_and_back_shows_the_mail() {
    let (_, mut state, _) = inbox_state();
    assert!(!pane_open(&state));

    let opened = state
        .apply_intent(contacts(ContactsAction::Open), &base())
        .unwrap();
    let pane = contacts_patch(&opened)
        .and_then(|dto| dto.pane.clone())
        .expect("the pane is sent");
    assert_eq!(pane.title, "Contacts");
    assert!(pane_open(&state));

    let closed = state
        .apply_intent(contacts(ContactsAction::Close), &base())
        .unwrap();
    assert_eq!(contacts_patch(&closed), Some(&ContactsDto::default()));
    assert!(!pane_open(&state));
}

#[test]
fn opening_contacts_again_keeps_the_pane_and_sends_nothing() {
    let (_, mut state, _) = inbox_state();
    state
        .apply_intent(contacts(ContactsAction::Open), &base())
        .unwrap();
    let first = state.snapshot(0, &base()).contacts.pane.unwrap().id;

    let again = state
        .apply_intent(contacts(ContactsAction::Open), &base())
        .unwrap();
    assert!(contacts_patch(&again).is_none());
    assert_eq!(state.snapshot(0, &base()).contacts.pane.unwrap().id, first);
}

#[test]
fn a_new_opening_gets_a_new_number() {
    let (_, mut state, _) = inbox_state();
    for action in [
        ContactsAction::Open,
        ContactsAction::Close,
        ContactsAction::Open,
    ] {
        state.apply_intent(contacts(action), &base()).unwrap();
    }
    assert_eq!(state.snapshot(0, &base()).contacts.pane.unwrap().id, 2);
}

#[test]
fn opening_contacts_closes_preferences_as_in_gnome() {
    let mut session = session();
    session.apply(Intent::OpenPreferences);
    assert!(session.state.snapshot(0, &base()).preferences.is_some());

    session.apply(contacts(ContactsAction::Open));
    let snapshot = session.state.snapshot(0, &base());
    assert!(snapshot.preferences.is_none());
    assert!(snapshot.contacts.pane.is_some());
}

#[test]
fn the_engines_address_book_reaches_the_screen_state() {
    let (_, mut state, _) = inbox_state();
    let (book, groups) = mock_contacts(base());
    state.apply_event(
        SyncEvent::ContactsChanged {
            contacts: book.clone(),
            groups: groups.clone(),
        },
        &base(),
    );
    assert_eq!(state.contacts, book);
    assert_eq!(state.groups, groups);
}

#[test]
fn contacts_actions_not_built_yet_are_refused_as_such() {
    let (_, mut state, _) = inbox_state();
    state
        .apply_intent(contacts(ContactsAction::Open), &base())
        .unwrap();
    for action in [
        ContactsAction::Search {
            query: "alice".into(),
        },
        ContactsAction::Filter {
            filter: ContactFilterChoice::Unapproved,
        },
        ContactsAction::OpenContact { contact: None },
        ContactsAction::SelectAll,
        ContactsAction::AddSender {
            email: "new@example.com".into(),
            name: String::new(),
        },
    ] {
        let refused = state.apply_intent(contacts(action.clone()), &base());
        assert!(
            matches!(refused, Err(IntentError::NotYet { .. })),
            "{action:?}: {refused:?}"
        );
    }
    // A refusal changes nothing: the pane is still open.
    assert!(pane_open(&state));
}

#[test]
fn a_contacts_action_travels_as_its_kind() {
    let action = ContactsAction::Filter {
        filter: ContactFilterChoice::Group {
            group: alcedo_core::GroupId(3),
        },
    };
    let wire = serde_json::to_value(contacts(action.clone())).unwrap();
    assert_eq!(
        wire,
        serde_json::json!({
            "type": "Contacts",
            "action": { "kind": "filter", "filter": { "kind": "group", "group": 3 } }
        })
    );
    assert_eq!(
        serde_json::from_value::<Intent>(wire).unwrap(),
        contacts(action)
    );
}
