//! The address book on screen (5.4a's seam, 5.9's pane): the pane opens in
//! place of the mail and closes, Preferences closes with it; the list, its
//! search and filter; the contact editor, its check and its save; the delete
//! question; the reader's sender popover and its add dialog; and the other
//! places that read the book (autocomplete, search suggestions, the picker,
//! the palette) following each change at once.

use alcedo_core::{Address, Contact, ContactId, ContactStatus, GroupId};

use super::preferences::session;
use super::session::Session;
use super::*;
use crate::contract::{
    ContactEditorChange, ContactEditorDto, ContactFilterChoice, ContactsAction, ContactsDto,
    ContactsPaneDto, LabelPartDto, RecipientPickerTab,
};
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

/// The inbox with the demo's address book, and the pane open.
fn pane_state() -> AppState {
    let (_, mut state, _) = inbox_state();
    hear_book(&mut state, mock_contacts(base()).0);
    state
        .apply_intent(contacts(ContactsAction::Open), &base())
        .unwrap();
    state
}

fn hear_book(state: &mut AppState, book: Vec<Contact>) -> Outcome {
    let (_, groups) = mock_contacts(base());
    state.apply_event(
        SyncEvent::ContactsChanged {
            contacts: book,
            groups,
        },
        &base(),
    )
}

fn pane(state: &AppState) -> ContactsPaneDto {
    state
        .snapshot(0, &base())
        .contacts
        .pane
        .map(|pane| *pane)
        .expect("the pane is open")
}

fn editor(state: &AppState) -> ContactEditorDto {
    pane(state).editor.expect("an editor is open")
}

fn titles(state: &AppState) -> Vec<String> {
    pane(state).rows.into_iter().map(|row| row.title).collect()
}

fn act(state: &mut AppState, action: ContactsAction) -> Outcome {
    state.apply_intent(contacts(action), &base()).unwrap()
}

fn type_in(state: &mut AppState, change: ContactEditorChange) -> Outcome {
    let id = editor(state).id;
    act(state, ContactsAction::EditContact { editor: id, change })
}

fn save(state: &mut AppState) -> Outcome {
    let id = editor(state).id;
    act(state, ContactsAction::SaveContact { editor: id })
}

fn toasts(state: &AppState) -> Vec<String> {
    state
        .snapshot(0, &base())
        .toasts
        .into_iter()
        .map(|toast| toast.text)
        .collect()
}

fn upserted(out: &Outcome) -> Option<alcedo_core::ContactDraft> {
    out.commands.iter().find_map(|command| match command {
        UiCommand::UpsertContact(draft) => Some(draft.clone()),
        _ => None,
    })
}

fn stored(id: i64, email: &str, name: &str, status: ContactStatus) -> Contact {
    Contact {
        id: ContactId(id),
        email: email.into(),
        display_name: name.into(),
        nickname: String::new(),
        organization: String::new(),
        notes: String::new(),
        status,
        group_ids: Vec::new(),
        created_at: base(),
        updated_at: base(),
        last_used_at: None,
    }
}

fn refused(message: &str) -> SyncEvent {
    SyncEvent::Error {
        account: None,
        message: message.into(),
    }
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

// The list.

#[test]
fn the_pane_lists_the_book_with_gnomes_rows_and_groups() {
    let state = pane_state();
    let pane = pane(&state);
    let rows: Vec<(&str, &str)> = pane
        .rows
        .iter()
        .map(|row| (row.title.as_str(), row.subtitle.as_str()))
        .collect();
    assert_eq!(
        rows,
        [
            ("Alice", "alice@example.com, Family"),
            ("Bob", "Unapproved, bob@example.com"),
            ("Carol", "carol@example.com, Family"),
            ("Daily Deals", "Blocked, deals@offers.example"),
        ]
    );
    assert_eq!(
        (pane.rows[0].initials.as_str(), pane.rows[0].colour),
        ("A", 4)
    );
    let groups: Vec<(&str, &str)> = pane
        .groups
        .iter()
        .map(|group| (group.name.as_str(), group.subtitle.as_str()))
        .collect();
    assert_eq!(
        groups,
        [("Unapproved", "1 member"), ("Family", "2 members")]
    );
    let filters: Vec<&str> = pane.filters.iter().map(|f| f.label.as_str()).collect();
    assert_eq!(
        filters,
        ["All", "Approved", "Unapproved", "Blocked", "Family"]
    );
    assert_eq!(pane.filter, 0);
    assert_eq!(pane.empty, None);
}

#[test]
fn search_and_filter_narrow_the_list_and_say_when_nothing_matches() {
    let mut state = pane_state();
    act(
        &mut state,
        ContactsAction::Search {
            query: "FAM".into(),
        },
    );
    assert_eq!(titles(&state), ["Alice", "Carol"]);

    act(
        &mut state,
        ContactsAction::Filter {
            filter: ContactFilterChoice::Unapproved,
        },
    );
    assert_eq!(pane(&state).filter, 2);
    assert!(titles(&state).is_empty());
    assert_eq!(pane(&state).empty.as_deref(), Some("No matching contacts"));

    act(
        &mut state,
        ContactsAction::Search {
            query: String::new(),
        },
    );
    assert_eq!(titles(&state), ["Bob"]);
    act(
        &mut state,
        ContactsAction::Filter {
            filter: ContactFilterChoice::Group { group: GroupId(3) },
        },
    );
    assert_eq!(titles(&state), ["Alice", "Carol"]);
    assert_eq!(pane(&state).filter, 4);
}

#[test]
fn an_empty_book_says_how_to_fill_it() {
    let mut state = pane_state();
    hear_book(&mut state, Vec::new());
    assert_eq!(
        pane(&state).empty.as_deref(),
        Some("No contacts yet. Add someone or send a message.")
    );
}

#[test]
fn a_filter_on_a_group_that_is_gone_shows_all_and_an_unknown_one_is_refused() {
    let mut state = pane_state();
    act(
        &mut state,
        ContactsAction::Filter {
            filter: ContactFilterChoice::Group { group: GroupId(3) },
        },
    );
    // The engine's book loses the group.
    let (book, mut groups) = mock_contacts(base());
    groups.retain(|group| group.id != GroupId(3));
    state.apply_event(
        SyncEvent::ContactsChanged {
            contacts: book,
            groups,
        },
        &base(),
    );
    assert_eq!(pane(&state).filter, 0);
    assert_eq!(titles(&state).len(), 4);

    let refused = state.apply_intent(
        contacts(ContactsAction::Filter {
            filter: ContactFilterChoice::Group { group: GroupId(99) },
        }),
        &base(),
    );
    assert_eq!(refused.unwrap_err(), IntentError::UnknownGroup);
    let too_long = state.apply_intent(
        contacts(ContactsAction::Search {
            query: "x".repeat(1001),
        }),
        &base(),
    );
    assert_eq!(too_long.unwrap_err(), IntentError::QueryTooLong);
}

#[test]
fn the_list_is_sent_again_only_when_it_changed() {
    let mut state = pane_state();
    let same = act(
        &mut state,
        ContactsAction::Search {
            query: String::new(),
        },
    );
    assert!(contacts_patch(&same).is_none());
    let narrower = act(
        &mut state,
        ContactsAction::Search {
            query: "bob".into(),
        },
    );
    let sent = contacts_patch(&narrower)
        .and_then(|dto| dto.pane.clone())
        .unwrap();
    assert_eq!(sent.rows.len(), 1);
}

#[test]
fn ten_thousand_contacts_are_listed_and_searched_quickly() {
    let (_, mut state, _) = inbox_state();
    let book: Vec<Contact> = (0..10_000)
        .map(|n| {
            let mut contact = stored(
                n + 100,
                &format!("person{n}@example.com"),
                &format!("Person {n}"),
                ContactStatus::Approved,
            );
            contact.group_ids = vec![GroupId(3)];
            contact
        })
        .collect();
    hear_book(&mut state, book);

    let started = Instant::now();
    let opened = act(&mut state, ContactsAction::Open);
    let open_took = started.elapsed();
    let rows = contacts_patch(&opened)
        .and_then(|dto| dto.pane.clone())
        .unwrap()
        .rows;
    assert_eq!(rows.len(), 10_000);

    let started = Instant::now();
    act(
        &mut state,
        ContactsAction::Search {
            query: "person 99".into(),
        },
    );
    let search_took = started.elapsed();
    assert_eq!(titles(&state).len(), 111);

    // An editor keystroke builds no rows and sends no list.
    act(&mut state, ContactsAction::OpenContact { contact: None });
    let id = editor(&state).id;
    let started = Instant::now();
    let typed = act(
        &mut state,
        ContactsAction::EditContact {
            editor: id,
            change: ContactEditorChange::Notes { value: "x".into() },
        },
    );
    let keystroke_took = started.elapsed();
    let sent_rows = contacts_patch(&typed)
        .and_then(|dto| dto.pane.clone())
        .map(|p| p.rows.len());
    eprintln!(
        "10,000 contacts: open {open_took:?}, search {search_took:?}, keystroke {keystroke_took:?}"
    );
    // Generous bounds for a debug build on a busy machine.
    assert!(open_took.as_millis() < 2_000, "{open_took:?}");
    assert!(search_took.as_millis() < 2_000, "{search_took:?}");
    assert!(sent_rows.is_none_or(|rows| rows == 111));
}

// The editor.

#[test]
fn a_stored_contact_opens_with_its_values_and_save_waits_for_a_change() {
    let mut state = pane_state();
    act(
        &mut state,
        ContactsAction::OpenContact {
            contact: Some(ContactId(2)),
        },
    );
    let open = editor(&state);
    assert_eq!(open.values.name, "Alice");
    assert_eq!(open.values.email, "alice@example.com");
    assert!(open.contact.is_some());
    assert!(!open.can_save);
    assert!(!open.email_error);

    type_in(
        &mut state,
        ContactEditorChange::Nickname { value: "Al".into() },
    );
    assert!(editor(&state).can_save);
    // Back to what was stored: nothing to save.
    type_in(
        &mut state,
        ContactEditorChange::Nickname {
            value: String::new(),
        },
    );
    assert!(!editor(&state).can_save);
}

#[test]
fn an_address_that_does_not_parse_marks_the_field_and_keeps_save_off() {
    let mut state = pane_state();
    act(&mut state, ContactsAction::OpenContact { contact: None });
    assert!(editor(&state).contact.is_none());
    type_in(
        &mut state,
        ContactEditorChange::Email {
            value: "not an address".into(),
        },
    );
    let open = editor(&state);
    assert!(open.email_error);
    assert!(!open.can_save);
    assert!(!open.remote_images_enabled);
    // A Save sent anyway does nothing.
    let out = save(&mut state);
    assert!(upserted(&out).is_none());
}

#[test]
fn a_new_contact_is_saved_with_its_bare_address_and_the_editor_then_edits_it() {
    let mut session = Session::inbox();
    session.apply(contacts(ContactsAction::Open));
    session.apply(contacts(ContactsAction::OpenContact { contact: None }));
    let id = editor(&session.state).id;
    for change in [
        ContactEditorChange::Name {
            value: "Dora".into(),
        },
        ContactEditorChange::Email {
            value: "Dora <Dora@Example.org>".into(),
        },
    ] {
        session.apply(contacts(ContactsAction::EditContact { editor: id, change }));
    }
    let out = session.apply(contacts(ContactsAction::SaveContact { editor: id }));
    let draft = upserted(&out).expect("the save is sent");
    assert_eq!(draft.email, "dora@example.org");
    assert_eq!(draft.status, ContactStatus::Approved);
    assert_eq!(draft.id, None);
    // Nothing waits: the editor still takes typing.
    assert!(editor(&session.state).message.is_none());

    session.answer();
    let open = editor(&session.state);
    assert!(
        open.contact.is_some(),
        "the editor now edits the stored contact"
    );
    assert_eq!(open.revision, 1);
    assert_eq!(open.values.email, "dora@example.org");
    assert!(!open.can_save);
    assert!(session.toast_texts().contains(&"Contact saved".to_string()));
    assert!(titles(&session.state).contains(&"Dora".to_string()));
}

/// Review finding: a second press of Save (Enter twice) before the answer
/// sent the new contact twice; the store refused the second with its raw
/// words in a toast. Save stays on (nothing is held), but the same draft is
/// not sent again.
#[test]
fn a_second_save_before_the_answer_sends_nothing() {
    let mut session = Session::inbox();
    session.apply(contacts(ContactsAction::Open));
    session.apply(contacts(ContactsAction::OpenContact { contact: None }));
    let id = editor(&session.state).id;
    session.apply(contacts(ContactsAction::EditContact {
        editor: id,
        change: ContactEditorChange::Email {
            value: "dora@example.org".into(),
        },
    }));
    assert!(
        upserted(&session.apply(contacts(ContactsAction::SaveContact { editor: id }))).is_some()
    );

    let again = session.apply(contacts(ContactsAction::SaveContact { editor: id }));
    assert!(upserted(&again).is_none(), "nothing sent twice");
    session.answer();

    let toasts = session.toast_texts();
    assert!(toasts.contains(&"Contact saved".to_string()), "{toasts:?}");
    assert!(
        !toasts.iter().any(|text| text.contains("already exists")),
        "{toasts:?}"
    );
}

/// The other side of the rule above: after an engine error the save may
/// have failed, so pressing Save again sends it again.
#[test]
fn after_an_engine_error_the_same_save_is_sent_again() {
    let mut state = pane_state();
    act(&mut state, ContactsAction::OpenContact { contact: None });
    type_in(
        &mut state,
        ContactEditorChange::Email {
            value: "new@example.com".into(),
        },
    );
    assert!(upserted(&save(&mut state)).is_some());
    state.apply_event(refused("store: database is locked"), &base());

    assert!(upserted(&save(&mut state)).is_some(), "sent again");
}

#[test]
fn a_taken_address_is_refused_on_the_editor_before_anything_is_sent() {
    let mut state = pane_state();
    act(&mut state, ContactsAction::OpenContact { contact: None });
    type_in(
        &mut state,
        ContactEditorChange::Email {
            value: " CAROL@example.com".into(),
        },
    );
    let out = save(&mut state);
    assert!(upserted(&out).is_none());
    assert_eq!(
        editor(&state).message.as_deref(),
        Some("Already in contacts")
    );
    // Typing again clears the message.
    type_in(
        &mut state,
        ContactEditorChange::Email {
            value: "carol2@example.com".into(),
        },
    );
    assert_eq!(editor(&state).message, None);
}

#[test]
fn the_engines_duplicate_refusal_shows_on_the_editor() {
    let mut state = pane_state();
    act(&mut state, ContactsAction::OpenContact { contact: None });
    type_in(
        &mut state,
        ContactEditorChange::Email {
            value: "new@example.com".into(),
        },
    );
    assert!(upserted(&save(&mut state)).is_some());

    // Another app stored the address meanwhile; the store refuses.
    state.apply_event(refused("store: email already exists"), &base());
    assert_eq!(
        editor(&state).message.as_deref(),
        Some("Already in contacts")
    );
    assert!(editor(&state).contact.is_none());
}

#[test]
fn an_error_that_is_not_the_saves_leaves_the_editor_as_it_is() {
    let mut state = pane_state();
    act(&mut state, ContactsAction::OpenContact { contact: None });
    type_in(
        &mut state,
        ContactEditorChange::Email {
            value: "new@example.com".into(),
        },
    );
    save(&mut state);
    for message in ["store: identity email already exists", "connection reset"] {
        state.apply_event(refused(message), &base());
    }
    state.apply_event(
        SyncEvent::Error {
            account: Some(state.accounts[0].id),
            message: "store: email already exists".into(),
        },
        &base(),
    );
    let open = editor(&state);
    assert_eq!(open.message, None);
    assert!(open.can_save, "nothing is held while the answer is awaited");

    // The save's own answer still counts afterwards.
    let mut book = mock_contacts(base()).0;
    book.push(stored(30, "new@example.com", "", ContactStatus::Approved));
    hear_book(&mut state, book);
    assert!(editor(&state).contact.is_some());
    assert!(toasts(&state).contains(&"Contact saved".to_string()));
}

#[test]
fn a_book_sent_before_the_save_was_seen_is_not_its_answer() {
    let mut state = pane_state();
    act(
        &mut state,
        ContactsAction::OpenContact {
            contact: Some(ContactId(2)),
        },
    );
    type_in(
        &mut state,
        ContactEditorChange::Nickname { value: "Al".into() },
    );
    save(&mut state);
    // A send's book, Alice still without her nickname.
    hear_book(&mut state, mock_contacts(base()).0);
    let open = editor(&state);
    assert_eq!(open.revision, 0);
    assert!(!toasts(&state).contains(&"Contact saved".to_string()));
}

// Delete.

fn ask_to_delete(state: &mut AppState, ids: &[i64]) -> crate::contract::ConfirmDto {
    act(
        state,
        ContactsAction::DeleteContacts {
            contacts: ids.iter().copied().map(ContactId).collect(),
        },
    );
    pane(state).question.expect("the question")
}

#[test]
fn delete_asks_first_and_cancel_keeps_the_contact() {
    let mut state = pane_state();
    let question = ask_to_delete(&mut state, &[5]);
    assert_eq!(question.title, "Delete contact?");
    assert_eq!(question.body, "This cannot be undone.");
    assert!(question.is_destructive);
    let out = act(
        &mut state,
        ContactsAction::AnswerQuestion {
            question: question.id,
            accept: false,
        },
    );
    assert!(out.commands.is_empty());
    assert!(pane(&state).question.is_none());
    assert!(titles(&state).contains(&"Carol".to_string()));
    // The question is gone: answering it again is refused.
    let again = state.apply_intent(
        contacts(ContactsAction::AnswerQuestion {
            question: question.id,
            accept: true,
        }),
        &base(),
    );
    assert_eq!(again.unwrap_err(), IntentError::NoContactsPane);
}

#[test]
fn deleting_an_unknown_contact_is_refused() {
    let mut state = pane_state();
    for ids in [vec![], vec![ContactId(99)]] {
        let refused = state.apply_intent(
            contacts(ContactsAction::DeleteContacts { contacts: ids }),
            &base(),
        );
        assert_eq!(refused.unwrap_err(), IntentError::UnknownContact);
    }
}

#[test]
fn a_deleted_contact_leaves_at_once_and_a_stale_book_does_not_bring_it_back() {
    let mut state = pane_state();
    act(
        &mut state,
        ContactsAction::OpenContact {
            contact: Some(ContactId(5)),
        },
    );
    let question = ask_to_delete(&mut state, &[5]);
    let out = act(
        &mut state,
        ContactsAction::AnswerQuestion {
            question: question.id,
            accept: true,
        },
    );
    assert!(sent(&out, UiCommand::DeleteContacts(vec![ContactId(5)])));
    assert!(!titles(&state).contains(&"Carol".to_string()));
    assert!(pane(&state).editor.is_none(), "the editor on Carol closes");
    assert!(toasts(&state).contains(&"Contact deleted".to_string()));
    // Family lost a member at once.
    assert_eq!(pane(&state).groups[1].subtitle, "1 member");

    // A book the engine sent before it saw the delete.
    hear_book(&mut state, mock_contacts(base()).0);
    assert!(!titles(&state).contains(&"Carol".to_string()));
    // The delete's own book ends the wait; a later Carol is a new one.
    let mut without = mock_contacts(base()).0;
    without.retain(|c| c.id != ContactId(5));
    hear_book(&mut state, without);
    hear_book(&mut state, mock_contacts(base()).0);
    assert!(titles(&state).contains(&"Carol".to_string()));
}

#[test]
fn an_engine_error_after_a_delete_puts_the_contact_back() {
    let mut state = pane_state();
    let question = ask_to_delete(&mut state, &[5]);
    act(
        &mut state,
        ContactsAction::AnswerQuestion {
            question: question.id,
            accept: true,
        },
    );
    let out = state.apply_event(refused("store: sqlite: database is locked"), &base());
    assert!(titles(&state).contains(&"Carol".to_string()));
    // The engine's words are shown, as for every engine error.
    assert!(
        toasts(&state)
            .iter()
            .any(|t| t.contains("database is locked")),
        "{out:?}"
    );
}

#[test]
fn several_contacts_are_asked_about_once() {
    let mut state = pane_state();
    let question = ask_to_delete(&mut state, &[2, 5]);
    assert_eq!(question.title, "Delete 2 contacts?");
    act(
        &mut state,
        ContactsAction::AnswerQuestion {
            question: question.id,
            accept: true,
        },
    );
    assert!(toasts(&state).contains(&"2 contacts deleted".to_string()));
    assert_eq!(titles(&state), ["Bob", "Daily Deals"]);
}

// The other places that read the book.

fn label(parts: &[LabelPartDto]) -> String {
    parts.iter().map(|part| part.text.as_str()).collect()
}

/// Whether autocomplete, a search suggestion, the picker and the palette
/// each offer `email`.
fn offered_everywhere(state: &mut AppState, typed: &str, email: &str) -> [bool; 4] {
    let autocomplete = state
        .recipient_suggestions(typed)
        .iter()
        .any(|row| label(&row.label).contains(email));
    let suggestion = state
        .search_suggestions(&format!("from:{typed}"), u32::MAX, &base())
        .iter()
        .any(|row| format!("{} {:?}", label(&row.label), row.subtitle).contains(email));
    let picker = state
        .recipient_picker_page(RecipientPickerTab::Contacts, typed, 0, 100)
        .items
        .iter()
        .any(|item| format!("{} {}", item.title, item.subtitle).contains(email));
    state
        .apply_intent(
            Intent::RunAction {
                id: "app.command-palette".into(),
            },
            &base(),
        )
        .unwrap();
    let id = state.snapshot(0, &base()).palette.expect("the palette").id;
    state
        .apply_intent(
            Intent::FilterPalette {
                id,
                query: typed.into(),
            },
            &base(),
        )
        .unwrap();
    let palette = state
        .snapshot(0, &base())
        .palette
        .expect("the palette")
        .rows
        .iter()
        .any(|row| format!("{} {}", row.label, row.subtitle).contains(email));
    state
        .apply_intent(Intent::ClosePalette { id }, &base())
        .unwrap();
    [autocomplete, suggestion, picker, palette]
}

#[test]
fn a_delete_and_a_save_reach_autocomplete_suggestions_picker_and_palette_at_once() {
    let mut state = pane_state();
    assert_eq!(
        offered_everywhere(&mut state, "carol", "carol@example.com"),
        [true; 4]
    );
    let question = ask_to_delete(&mut state, &[5]);
    act(
        &mut state,
        ContactsAction::AnswerQuestion {
            question: question.id,
            accept: true,
        },
    );
    assert_eq!(
        offered_everywhere(&mut state, "carol", "carol@example.com"),
        [false; 4]
    );

    let mut book = mock_contacts(base()).0;
    book.retain(|c| c.id != ContactId(5));
    book.push(stored(
        40,
        "erin@example.net",
        "Erin",
        ContactStatus::Approved,
    ));
    hear_book(&mut state, book);
    assert_eq!(
        offered_everywhere(&mut state, "erin", "erin@example.net"),
        [true; 4]
    );
}

// The pane and the mail.

#[test]
fn something_that_shows_the_mail_closes_the_pane() {
    let mut state = pane_state();
    run(&mut state, "app.compose");
    assert!(
        !pane_open(&state),
        "Compose shows the mail, as GNOME's pane switch"
    );

    act(&mut state, ContactsAction::Open);
    run(&mut state, "app.show-mail");
    assert!(!pane_open(&state));

    run(&mut state, "app.contacts");
    assert!(pane_open(&state));
    let inbox = state.view;
    state
        .apply_intent(Intent::SelectView { view: inbox }, &base())
        .unwrap();
    assert!(!pane_open(&state));
}

#[test]
fn back_from_the_editor_shows_the_list_and_closing_the_pane_drops_it() {
    let mut state = pane_state();
    act(&mut state, ContactsAction::Search { query: "a".into() });
    act(&mut state, ContactsAction::OpenContact { contact: None });
    let id = editor(&state).id;
    act(&mut state, ContactsAction::CloseContact { editor: id });
    assert!(pane(&state).editor.is_none());
    let stale = state.apply_intent(
        contacts(ContactsAction::SaveContact { editor: id }),
        &base(),
    );
    assert_eq!(stale.unwrap_err(), IntentError::NoContactsPane);

    act(&mut state, ContactsAction::OpenContact { contact: None });
    act(&mut state, ContactsAction::Close);
    act(&mut state, ContactsAction::Open);
    assert!(pane(&state).editor.is_none());
    // The search stays for the session, as GNOME's field.
    assert_eq!(pane(&state).query, "a");
}

// The sender popover.

/// The open message's first sender, kept in the book as `status` (or not at
/// all), with the pane closed.
fn reader_with_sender(status: Option<ContactStatus>) -> (AppState, Address) {
    let (_, mut state, _) = inbox_state();
    let open = state.open_id().expect("a message is open");
    let from = state.list.find(open).unwrap().from[0].clone();
    let mut book = mock_contacts(base()).0;
    book.retain(|c| !c.email.eq_ignore_ascii_case(&from.email));
    if let Some(status) = status {
        book.push(stored(
            50,
            &from.email.to_uppercase(),
            "Stored name",
            status,
        ));
    }
    hear_book(&mut state, book);
    (state, from)
}

fn popover(state: &AppState) -> crate::contract::SenderPopoverDto {
    state
        .snapshot(0, &base())
        .contacts
        .sender
        .map(|popover| *popover)
        .expect("the popover")
}

#[test]
fn only_an_address_of_the_open_message_opens_a_popover() {
    let (mut state, from) = reader_with_sender(None);
    let refused = state.apply_intent(
        contacts(ContactsAction::OpenSender {
            email: "stranger@elsewhere.invalid".into(),
        }),
        &base(),
    );
    assert_eq!(refused.unwrap_err(), IntentError::NoSenderAddress);

    act(
        &mut state,
        ContactsAction::OpenSender {
            email: format!(" {} ", from.email),
        },
    );
    let shown = popover(&state);
    assert_eq!(shown.heading, from.display_name());
    assert_eq!(shown.email, from.email);
    assert_eq!(shown.send, "Send message");
    assert_eq!(shown.remote_images, "Always load remote images");
    assert!(shown.allow_remote_images);
    assert_eq!(shown.contact, "Add to Contacts");
    assert!(!shown.opens_contact);
}

#[test]
fn the_popover_closes_when_its_message_is_no_longer_shown() {
    let (mut state, from) = reader_with_sender(None);
    act(
        &mut state,
        ContactsAction::OpenSender {
            email: from.email.clone(),
        },
    );
    assert!(state.snapshot(0, &base()).contacts.sender.is_some());

    let out = state
        .apply_intent(
            Intent::Select {
                ids: Vec::new(),
                mode: SelectMode::Replace,
            },
            &base(),
        )
        .unwrap();

    assert!(state.snapshot(0, &base()).contacts.sender.is_none());
    assert!(out.patches.iter().any(|patch| matches!(
        patch,
        PatchKind::Contacts { contacts } if contacts.sender.is_none()
    )));
}

#[test]
fn an_approved_sender_is_viewed_in_the_pane() {
    let (mut state, from) = reader_with_sender(Some(ContactStatus::Approved));
    act(
        &mut state,
        ContactsAction::OpenSender {
            email: from.email.clone(),
        },
    );
    let shown = popover(&state);
    assert_eq!(shown.contact, "View contact");
    assert!(shown.opens_contact);

    act(
        &mut state,
        ContactsAction::ViewSender {
            email: from.email.clone(),
        },
    );
    let snapshot = state.snapshot(0, &base());
    assert!(snapshot.contacts.sender.is_none());
    let open = snapshot.contacts.pane.and_then(|pane| pane.editor).unwrap();
    assert_eq!(open.values.name, "Stored name");
}

#[test]
fn an_unapproved_or_blocked_sender_opens_that_contact_instead_of_adding_it_twice() {
    for status in [ContactStatus::Suggested, ContactStatus::Blocked] {
        let (mut state, from) = reader_with_sender(Some(status));
        act(
            &mut state,
            ContactsAction::OpenSender {
                email: from.email.clone(),
            },
        );
        let shown = popover(&state);
        assert_eq!(shown.contact, "Add to Contacts", "GNOME's words");
        assert!(shown.opens_contact);

        let out = act(
            &mut state,
            ContactsAction::AddSender {
                email: from.email.clone(),
            },
        );
        assert!(out.commands.is_empty(), "{status:?}: no duplicate is sent");
        let snapshot = state.snapshot(0, &base());
        assert!(snapshot.contacts.add_sender.is_none());
        let open = snapshot.contacts.pane.and_then(|pane| pane.editor).unwrap();
        assert_eq!(open.values.name, "Stored name");
    }
}

#[test]
fn add_to_contacts_asks_for_the_name_and_saves_an_approved_contact() {
    let mut session = Session::inbox();
    let open = session.state.open_id().unwrap();
    let envelope = session.state.list.find(open).unwrap();
    // An address of the open message the demo book does not hold.
    let from = envelope
        .from
        .iter()
        .chain(&envelope.to)
        .chain(&envelope.cc)
        .find(|address| {
            !session
                .state
                .contacts
                .iter()
                .any(|c| c.email.eq_ignore_ascii_case(&address.email))
        })
        .cloned()
        .expect("an address not in the demo book");

    session.apply(contacts(ContactsAction::OpenSender {
        email: from.email.clone(),
    }));
    session.apply(contacts(ContactsAction::AddSender {
        email: from.email.clone(),
    }));
    let dialog = session
        .state
        .snapshot(0, &base())
        .contacts
        .add_sender
        .expect("the add dialog");
    assert_eq!(dialog.title, "Add contact");
    assert_eq!(dialog.email, from.email);
    assert_eq!(dialog.name, from.name.clone().unwrap_or_default());

    let out = session.apply(contacts(ContactsAction::SaveSender {
        dialog: dialog.id,
        name: "  Picked Name ".into(),
    }));
    let draft = upserted(&out).expect("the save is sent");
    assert_eq!(draft.display_name, "Picked Name");
    assert_eq!(draft.status, ContactStatus::Approved);
    assert!(
        session
            .state
            .snapshot(0, &base())
            .contacts
            .add_sender
            .is_none()
    );
    session.answer();
    assert!(session.toast_texts().contains(&"Contact saved".to_string()));
    // Autocomplete offers the new contact at once.
    assert!(
        session
            .state
            .recipient_suggestions("Picked")
            .iter()
            .any(|row| label(&row.label).contains("Picked Name"))
    );
}

#[test]
fn the_add_dialog_closes_on_cancel_and_a_stale_one_is_refused() {
    let (mut state, from) = reader_with_sender(None);
    act(
        &mut state,
        ContactsAction::OpenSender {
            email: from.email.clone(),
        },
    );
    act(
        &mut state,
        ContactsAction::AddSender {
            email: from.email.clone(),
        },
    );
    let dialog = state.snapshot(0, &base()).contacts.add_sender.unwrap().id;
    act(&mut state, ContactsAction::CloseAddSender { dialog });
    let stale = state.apply_intent(
        contacts(ContactsAction::SaveSender {
            dialog,
            name: String::new(),
        }),
        &base(),
    );
    assert_eq!(stale.unwrap_err(), IntentError::NoSenderAddress);
}

#[test]
fn the_popovers_remote_images_button_sets_its_address_only() {
    let (mut state, from) = reader_with_sender(None);
    act(
        &mut state,
        ContactsAction::OpenSender {
            email: from.email.clone(),
        },
    );
    let out = act(
        &mut state,
        ContactsAction::SetSenderRemoteImages {
            email: from.email.clone(),
            allow: true,
        },
    );
    assert!(sent(
        &out,
        UiCommand::SetSenderRemoteImages {
            emails: vec![from.email.to_ascii_lowercase()],
            allow: true,
        }
    ));
    assert!(
        state.snapshot(0, &base()).contacts.sender.is_none(),
        "it closes"
    );
    act(
        &mut state,
        ContactsAction::OpenSender {
            email: from.email.clone(),
        },
    );
    assert_eq!(popover(&state).remote_images, "Stop loading remote images");

    let refused = state.apply_intent(
        contacts(ContactsAction::SetSenderRemoteImages {
            email: "stranger@elsewhere.invalid".into(),
            allow: true,
        }),
        &base(),
    );
    assert_eq!(refused.unwrap_err(), IntentError::NoSenderAddress);
}

#[test]
fn the_editors_switch_follows_the_address_typed() {
    let mut state = pane_state();
    act(
        &mut state,
        ContactsAction::OpenContact {
            contact: Some(ContactId(2)),
        },
    );
    assert!(!editor(&state).remote_images);
    let out = act(
        &mut state,
        ContactsAction::SetSenderRemoteImages {
            email: "Alice@Example.com".into(),
            allow: true,
        },
    );
    assert!(sent(
        &out,
        UiCommand::SetSenderRemoteImages {
            emails: vec!["alice@example.com".into()],
            allow: true,
        }
    ));
    assert!(editor(&state).remote_images);
    type_in(
        &mut state,
        ContactEditorChange::Email {
            value: "carol@example.com".into(),
        },
    );
    assert!(!editor(&state).remote_images);
    // Alice is no longer the editor's address.
    let refused = state.apply_intent(
        contacts(ContactsAction::SetSenderRemoteImages {
            email: "alice@example.com".into(),
            allow: false,
        }),
        &base(),
    );
    assert_eq!(refused.unwrap_err(), IntentError::NoSenderAddress);
}

#[test]
fn the_popovers_copy_button_puts_the_address_on_the_clipboard() {
    let (mut state, from) = reader_with_sender(None);
    let refused = state.apply_intent(contacts(ContactsAction::CopySenderEmail), &base());
    assert_eq!(refused.unwrap_err(), IntentError::NoSenderAddress);
    act(
        &mut state,
        ContactsAction::OpenSender {
            email: from.email.clone(),
        },
    );
    let out = act(&mut state, ContactsAction::CopySenderEmail);
    assert!(
        out.effects
            .iter()
            .any(|effect| matches!(effect, Effect::CopyText { text } if *text == from.email))
    );
    assert!(toasts(&state).contains(&"Email copied".to_string()));
}
