//! Groups, select mode and "Save to contacts" in the Contacts pane (5.10),
//! with the demo engine answering: Alice (2) and Carol (5) in "Family" (3),
//! Bob (4) Unapproved (group 1), Daily Deals (8) Blocked.

use alcedo_core::{ContactDraft, ContactId, ContactStatus, GroupDraft, GroupId, UiCommand};

use super::session::Session;
use super::*;
use crate::contract::{
    ContactEditorChange, ContactFilterChoice, ContactsAction, ContactsPaneDto, GroupEditorDto,
};

const FAMILY: GroupId = GroupId(3);
const UNAPPROVED: GroupId = GroupId(1);
const ALICE: ContactId = ContactId(2);
const BOB: ContactId = ContactId(4);
const CAROL: ContactId = ContactId(5);
const DEALS: ContactId = ContactId(8);

fn contacts(action: ContactsAction) -> Intent {
    Intent::Contacts { action }
}

/// The demo engine and the pane open on the whole book.
fn open_pane() -> Session {
    let mut session = Session::inbox();
    // The engine's start-up events carry the address book.
    for event in session.engine.startup_events() {
        let out = session.state.apply_event(event, &base());
        session.unsent.extend(out.commands);
    }
    session.answer();
    session.apply(contacts(ContactsAction::Open));
    session
}

/// Do `action` and let the engine answer it.
fn act(session: &mut Session, action: ContactsAction) -> Outcome {
    let out = session.apply(contacts(action));
    session.answer();
    out
}

fn pane(session: &Session) -> ContactsPaneDto {
    session
        .state
        .snapshot(0, &base())
        .contacts
        .pane
        .map(|pane| *pane)
        .expect("the pane is open")
}

fn group_editor(session: &Session) -> GroupEditorDto {
    pane(session).group_editor.expect("a group editor is open")
}

fn titles(session: &Session) -> Vec<String> {
    pane(session)
        .rows
        .into_iter()
        .map(|row| row.title)
        .collect()
}

fn type_name(session: &mut Session, name: &str) {
    let editor = group_editor(session).id;
    act(
        session,
        ContactsAction::EditGroupName {
            editor,
            name: name.into(),
        },
    );
}

fn save_group(session: &mut Session) -> Outcome {
    let editor = group_editor(session).id;
    session.apply(contacts(ContactsAction::SaveGroup { editor }))
}

fn upserted_group(out: &Outcome) -> Option<GroupDraft> {
    out.commands.iter().find_map(|command| match command {
        UiCommand::UpsertGroup(draft) => Some(draft.clone()),
        _ => None,
    })
}

fn upserted_contact(out: &Outcome) -> Option<ContactDraft> {
    out.commands.iter().find_map(|command| match command {
        UiCommand::UpsertContact(draft) => Some(draft.clone()),
        _ => None,
    })
}

fn group_names(session: &Session) -> Vec<String> {
    session
        .state
        .groups
        .iter()
        .map(|g| g.name.clone())
        .collect()
}

fn has_toast(session: &Session, text: &str) -> bool {
    session.toast_texts().iter().any(|toast| toast == text)
}

fn engine_error(message: &str) -> SyncEvent {
    SyncEvent::Error {
        account: None,
        message: message.into(),
    }
}

fn select_on(session: &mut Session) {
    act(session, ContactsAction::SetSelecting { on: true });
}

fn tick(session: &mut Session, contact: ContactId) {
    act(session, ContactsAction::ToggleSelected { contact });
}

fn selected(session: &Session) -> Vec<ContactId> {
    pane(session).selected
}

// ---- Groups -------------------------------------------------------------

#[test]
fn group_rows_count_their_members() {
    let session = open_pane();
    let rows: Vec<(String, String)> = pane(&session)
        .groups
        .into_iter()
        .map(|group| (group.name, group.subtitle))
        .collect();
    assert_eq!(
        rows,
        [
            ("Unapproved".to_string(), "1 member".to_string()),
            ("Family".to_string(), "2 members".to_string())
        ]
    );
}

#[test]
fn a_group_row_opens_its_editor_with_the_members_to_read() {
    let mut session = open_pane();
    act(
        &mut session,
        ContactsAction::OpenGroup {
            group: Some(FAMILY),
        },
    );
    let editor = group_editor(&session);
    assert_eq!(editor.name, "Family");
    assert_eq!(editor.members, ["Alice", "Carol"]);
    assert_eq!(editor.group, Some(FAMILY));
    // GNOME's Save is on for a stored group.
    assert!(editor.can_save);
    assert_eq!(editor.message, None);
    assert_eq!(editor.labels.delete, "Delete group");
}

#[test]
fn the_unapproved_row_switches_the_filter_and_opens_no_editor() {
    let mut session = open_pane();
    act(
        &mut session,
        ContactsAction::OpenGroup {
            group: Some(UNAPPROVED),
        },
    );
    assert!(pane(&session).group_editor.is_none());
    assert_eq!(titles(&session), ["Bob"]);
    assert_eq!(
        pane(&session).filters[pane(&session).filter as usize].label,
        "Unapproved"
    );
}

#[test]
fn a_group_nobody_has_is_refused() {
    let mut session = open_pane();
    let refused = session.state.apply_intent(
        contacts(ContactsAction::OpenGroup {
            group: Some(GroupId(99)),
        }),
        &base(),
    );
    assert_eq!(refused.unwrap_err(), IntentError::UnknownGroup);
    let refused = session.state.apply_intent(
        contacts(ContactsAction::DeleteGroup { group: UNAPPROVED }),
        &base(),
    );
    assert_eq!(refused.unwrap_err(), IntentError::UnknownGroup);
    assert!(pane(&session).question.is_none());
}

#[test]
fn add_group_saves_a_valid_name_and_the_editor_then_edits_the_stored_group() {
    let mut session = open_pane();
    act(&mut session, ContactsAction::OpenGroup { group: None });
    let editor = group_editor(&session);
    // Nothing typed: Save is off, and nothing is said.
    assert!(!editor.can_save);
    assert_eq!(editor.message, None);
    assert_eq!(editor.group, None);
    assert!(editor.members.is_empty());

    type_name(&mut session, "  Friends ");
    assert!(group_editor(&session).can_save);
    let out = save_group(&mut session);
    let sent = upserted_group(&out).expect("the group is sent");
    assert_eq!(sent.id, None);
    assert_eq!(sent.name, "Friends", "the name is sent trimmed");
    assert!(sent.member_ids.is_empty());
    session.answer();

    assert!(group_names(&session).contains(&"Friends".to_string()));
    assert!(has_toast(&session, "Group saved"));
    let editor = group_editor(&session);
    assert!(
        editor.group.is_some(),
        "the editor now edits the stored group"
    );
    assert_eq!(editor.name, "Friends");
}

/// Review finding: a second Save before the answer sent the new group
/// twice; the store refused the second as a taken name.
#[test]
fn a_second_group_save_before_the_answer_sends_nothing() {
    let mut session = open_pane();
    act(&mut session, ContactsAction::OpenGroup { group: None });
    type_name(&mut session, "Friends");
    assert!(upserted_group(&save_group(&mut session)).is_some());

    assert!(
        upserted_group(&save_group(&mut session)).is_none(),
        "nothing sent twice"
    );
    session.answer();

    assert!(has_toast(&session, "Group saved"));
    assert_eq!(group_editor(&session).message, None);
}

/// After an engine error the save may have failed: Save sends it again.
#[test]
fn after_an_engine_error_the_same_group_save_is_sent_again() {
    let mut session = open_pane();
    act(&mut session, ContactsAction::OpenGroup { group: None });
    type_name(&mut session, "Friends");
    assert!(upserted_group(&save_group(&mut session)).is_some());
    session
        .state
        .apply_event(engine_error("store: database is locked"), &base());

    assert!(
        upserted_group(&save_group(&mut session)).is_some(),
        "sent again"
    );
}

#[test]
fn renaming_a_group_keeps_its_members_as_the_book_has_them_now() {
    let mut session = open_pane();
    act(
        &mut session,
        ContactsAction::OpenGroup {
            group: Some(FAMILY),
        },
    );
    // Carol is deleted while the editor is open; the store would refuse a
    // group that still lists her.
    act(
        &mut session,
        ContactsAction::DeleteContacts {
            contacts: vec![CAROL],
        },
    );
    let question = pane(&session).question.expect("asked").id;
    act(
        &mut session,
        ContactsAction::AnswerQuestion {
            question,
            accept: true,
        },
    );
    assert_eq!(group_editor(&session).members, ["Alice"]);

    type_name(&mut session, "Kin");
    let out = save_group(&mut session);
    let sent = upserted_group(&out).expect("sent");
    assert_eq!(sent.id, Some(FAMILY));
    assert_eq!(sent.member_ids, [ALICE]);
    session.answer();
    assert_eq!(group_names(&session), ["Unapproved", "Kin"]);
}

#[test]
fn unapproved_is_refused_with_a_reason_whatever_the_case_or_spaces() {
    let mut session = open_pane();
    act(&mut session, ContactsAction::OpenGroup { group: None });
    for typed in ["Unapproved", "unapproved", "  UNAPPROVED "] {
        type_name(&mut session, typed);
        let editor = group_editor(&session);
        assert!(!editor.can_save, "{typed:?}");
        assert_eq!(
            editor.message.as_deref(),
            Some("Cannot use the name Unapproved"),
            "{typed:?}"
        );
        // Even a Save that gets through sends nothing.
        assert!(upserted_group(&save_group(&mut session)).is_none());
    }
    type_name(&mut session, "Unapproved2");
    assert!(group_editor(&session).can_save);
    assert_eq!(group_editor(&session).message, None);
}

#[test]
fn a_name_another_group_has_is_refused_but_a_group_may_keep_its_own() {
    let mut session = open_pane();
    act(&mut session, ContactsAction::OpenGroup { group: None });
    type_name(&mut session, "FAMILY");
    let editor = group_editor(&session);
    assert!(!editor.can_save);
    assert_eq!(
        editor.message.as_deref(),
        Some("A group with this name already exists")
    );
    assert!(upserted_group(&save_group(&mut session)).is_none());

    // Family itself may change case.
    act(
        &mut session,
        ContactsAction::CloseGroup { editor: editor.id },
    );
    act(
        &mut session,
        ContactsAction::OpenGroup {
            group: Some(FAMILY),
        },
    );
    type_name(&mut session, "family");
    assert!(group_editor(&session).can_save);
    assert_eq!(group_editor(&session).message, None);
}

#[test]
fn the_engines_group_refusals_are_shown_on_the_editor() {
    // The engine can still refuse what the book let through (another
    // window made the group meanwhile). Each of its texts has its reason.
    let invalid = GroupDraft {
        id: None,
        name: "Unapproved".into(),
        member_ids: Vec::new(),
    }
    .validate()
    .unwrap_err();
    let cases = [
        (
            "store: group name already exists",
            "A group with this name already exists",
        ),
        (
            "store: cannot modify system group",
            "This group cannot be changed",
        ),
        (
            &format!("store: {invalid}") as &str,
            "Cannot use the name Unapproved",
        ),
    ];
    for (engine_text, shown) in cases {
        let mut session = open_pane();
        act(&mut session, ContactsAction::OpenGroup { group: None });
        type_name(&mut session, "Friends");
        let out = save_group(&mut session);
        assert!(upserted_group(&out).is_some());
        // The engine answers with a refusal instead of a book.
        session
            .state
            .apply_event(engine_error(engine_text), &base());
        assert_eq!(
            group_editor(&session).message.as_deref(),
            Some(shown),
            "{engine_text}"
        );
        assert!(
            has_toast(&session, engine_text) || !session.toast_texts().is_empty(),
            "the engine's own error toast shows too"
        );
        // The editor is usable: a new name clears the reason.
        type_name(&mut session, "Friends 2");
        assert_eq!(group_editor(&session).message, None);
    }
}

#[test]
fn an_unrelated_engine_error_neither_blames_the_group_nor_ends_the_wait() {
    let mut session = open_pane();
    act(&mut session, ContactsAction::OpenGroup { group: None });
    type_name(&mut session, "Friends");
    let out = save_group(&mut session);
    assert!(upserted_group(&out).is_some());
    session
        .state
        .apply_event(engine_error("store: email already exists"), &base());
    assert_eq!(group_editor(&session).message, None);
    // The save is still awaited: its book says so.
    session.answer();
    assert!(has_toast(&session, "Group saved"));
}

#[test]
fn delete_group_asks_first_and_the_contacts_stay() {
    let mut session = open_pane();
    act(
        &mut session,
        ContactsAction::OpenGroup {
            group: Some(FAMILY),
        },
    );
    act(&mut session, ContactsAction::DeleteGroup { group: FAMILY });
    let question = pane(&session).question.expect("a question");
    assert_eq!(question.title, "Delete group?");
    assert_eq!(question.body, "Contacts are not deleted.");
    assert!(question.is_destructive);

    // Cancel: nothing happens, the editor is still there.
    let out = act(
        &mut session,
        ContactsAction::AnswerQuestion {
            question: question.id,
            accept: false,
        },
    );
    assert!(out.commands.is_empty());
    assert!(group_names(&session).contains(&"Family".to_string()));
    assert!(pane(&session).group_editor.is_some());

    act(&mut session, ContactsAction::DeleteGroup { group: FAMILY });
    let question = pane(&session).question.expect("asked again").id;
    let out = session.apply(contacts(ContactsAction::AnswerQuestion {
        question,
        accept: true,
    }));
    assert!(
        out.commands
            .iter()
            .any(|c| matches!(c, UiCommand::DeleteGroup(id) if *id == FAMILY))
    );
    session.answer();

    assert_eq!(group_names(&session), ["Unapproved"]);
    assert!(
        pane(&session).group_editor.is_none(),
        "the editor went with its group"
    );
    assert!(has_toast(&session, "Group deleted"));
    // Alice and Carol are still contacts, now outside the group.
    assert_eq!(titles(&session), ["Alice", "Bob", "Carol", "Daily Deals"]);
    let alice = pane(&session)
        .rows
        .into_iter()
        .find(|row| row.title == "Alice")
        .unwrap();
    assert_eq!(alice.subtitle, "alice@example.com");
}

#[test]
fn deleting_the_group_on_show_returns_the_list_to_all() {
    let mut session = open_pane();
    act(
        &mut session,
        ContactsAction::Filter {
            filter: ContactFilterChoice::Group { group: FAMILY },
        },
    );
    assert_eq!(titles(&session), ["Alice", "Carol"]);
    act(&mut session, ContactsAction::DeleteGroup { group: FAMILY });
    let question = pane(&session).question.expect("asked").id;
    act(
        &mut session,
        ContactsAction::AnswerQuestion {
            question,
            accept: true,
        },
    );
    assert_eq!(titles(&session), ["Alice", "Bob", "Carol", "Daily Deals"]);
}

#[test]
fn a_refused_group_delete_shows_the_engines_error_and_waits_for_nothing() {
    let mut session = open_pane();
    act(&mut session, ContactsAction::DeleteGroup { group: FAMILY });
    let question = pane(&session).question.expect("asked").id;
    session.apply(contacts(ContactsAction::AnswerQuestion {
        question,
        accept: true,
    }));
    // The engine refuses instead of sending a book.
    session
        .state
        .apply_event(engine_error("store: cannot delete system group"), &base());
    assert!(has_toast(&session, "store: cannot delete system group"));
    assert!(!has_toast(&session, "Group deleted"));
    // The group is still listed, and the pane still works.
    assert!(group_names(&session).contains(&"Family".to_string()));
    act(
        &mut session,
        ContactsAction::Search {
            query: "bob".into(),
        },
    );
    assert_eq!(titles(&session), ["Bob"]);
}

#[test]
fn a_group_deleted_elsewhere_closes_its_editor_and_its_question() {
    let mut session = open_pane();
    act(
        &mut session,
        ContactsAction::OpenGroup {
            group: Some(FAMILY),
        },
    );
    act(&mut session, ContactsAction::DeleteGroup { group: FAMILY });
    let (contacts_now, mut groups_now) =
        (session.state.contacts.clone(), session.state.groups.clone());
    groups_now.retain(|g| g.id != FAMILY);
    session.state.apply_event(
        SyncEvent::ContactsChanged {
            contacts: contacts_now,
            groups: groups_now,
        },
        &base(),
    );
    let pane = pane(&session);
    assert!(pane.group_editor.is_none());
    assert!(pane.question.is_none());
}

// ---- Select mode --------------------------------------------------------

#[test]
fn select_mode_ticks_contacts_and_counts_them() {
    let mut session = open_pane();
    let before = pane(&session);
    assert_eq!(before.title, "Contacts");
    assert!(before.selection.is_none());
    assert!(before.select_enabled);

    select_on(&mut session);
    let pane_now = pane(&session);
    assert_eq!(pane_now.title, "0 selected");
    let bar = pane_now.selection.expect("the bar is shown");
    assert!(!bar.can_delete);
    assert!(bar.can_select_all);

    tick(&mut session, ALICE);
    tick(&mut session, BOB);
    assert_eq!(pane(&session).title, "2 selected");
    assert_eq!(selected(&session), [ALICE, BOB]);
    assert!(pane(&session).selection.unwrap().can_delete);
    // Ticking again un-ticks.
    tick(&mut session, ALICE);
    assert_eq!(selected(&session), [BOB]);
    assert_eq!(pane(&session).title, "1 selected");
}

#[test]
fn delete_selected_asks_one_question_and_cancel_keeps_everything() {
    let mut session = open_pane();
    select_on(&mut session);
    for id in [ALICE, BOB, CAROL] {
        tick(&mut session, id);
    }
    act(&mut session, ContactsAction::DeleteSelected);
    let question = pane(&session).question.expect("one question");
    assert_eq!(question.title, "Delete 3 contacts?");

    let out = act(
        &mut session,
        ContactsAction::AnswerQuestion {
            question: question.id,
            accept: false,
        },
    );
    assert!(out.commands.is_empty());
    assert_eq!(titles(&session), ["Alice", "Bob", "Carol", "Daily Deals"]);
    assert_eq!(
        selected(&session),
        [ALICE, BOB, CAROL],
        "Cancel keeps the ticks"
    );

    act(&mut session, ContactsAction::DeleteSelected);
    let question = pane(&session).question.expect("asked again").id;
    let out = session.apply(contacts(ContactsAction::AnswerQuestion {
        question,
        accept: true,
    }));
    assert!(
        out.commands
            .iter()
            .any(|c| matches!(c, UiCommand::DeleteContacts(ids) if ids == &[ALICE, BOB, CAROL]))
    );
    // Gone at once, with the count in the toast.
    assert_eq!(titles(&session), ["Daily Deals"]);
    assert!(has_toast(&session, "3 contacts deleted"));
    session.answer();
    assert_eq!(titles(&session), ["Daily Deals"]);
    // Select mode stays, as GNOME's, with nothing ticked.
    assert_eq!(pane(&session).title, "0 selected");
}

#[test]
fn delete_with_nothing_ticked_asks_nothing() {
    let mut session = open_pane();
    select_on(&mut session);
    act(&mut session, ContactsAction::DeleteSelected);
    assert!(pane(&session).question.is_none());
}

#[test]
fn select_all_takes_what_the_filter_and_search_show_and_goes_off_when_all_ticked() {
    let mut session = open_pane();
    act(
        &mut session,
        ContactsAction::Filter {
            filter: ContactFilterChoice::Group { group: FAMILY },
        },
    );
    select_on(&mut session);
    act(&mut session, ContactsAction::SelectAll);
    assert_eq!(selected(&session), [ALICE, CAROL]);
    assert!(!pane(&session).selection.unwrap().can_select_all);

    // Another filter: what no longer shows is no longer ticked.
    act(
        &mut session,
        ContactsAction::Filter {
            filter: ContactFilterChoice::Blocked,
        },
    );
    assert!(selected(&session).is_empty());
    assert!(pane(&session).selection.unwrap().can_select_all);
    act(&mut session, ContactsAction::SelectAll);
    assert_eq!(selected(&session), [DEALS]);

    // A search narrows the same way.
    act(
        &mut session,
        ContactsAction::Filter {
            filter: ContactFilterChoice::All,
        },
    );
    act(&mut session, ContactsAction::SelectAll);
    assert_eq!(selected(&session), [ALICE, BOB, CAROL, DEALS]);
    act(
        &mut session,
        ContactsAction::Search {
            query: "carol".into(),
        },
    );
    assert_eq!(selected(&session), [CAROL]);
    assert_eq!(pane(&session).title, "1 selected");
}

#[test]
fn a_contact_that_leaves_the_book_is_no_longer_ticked() {
    let mut session = open_pane();
    select_on(&mut session);
    tick(&mut session, ALICE);
    tick(&mut session, CAROL);
    let contacts_now: Vec<_> = session
        .state
        .contacts
        .iter()
        .filter(|c| c.id != CAROL)
        .cloned()
        .collect();
    let groups_now = session.state.groups.clone();
    session.state.apply_event(
        SyncEvent::ContactsChanged {
            contacts: contacts_now,
            groups: groups_now,
        },
        &base(),
    );
    assert_eq!(selected(&session), [ALICE]);
}

#[test]
fn select_mode_ends_with_cancel_back_and_an_editor() {
    let mut session = open_pane();
    select_on(&mut session);
    tick(&mut session, ALICE);
    act(&mut session, ContactsAction::SetSelecting { on: false });
    assert!(pane(&session).selection.is_none());
    assert!(selected(&session).is_empty());
    assert_eq!(pane(&session).title, "Contacts");

    // Back to the mail, and the pane again: not selecting.
    select_on(&mut session);
    tick(&mut session, BOB);
    act(&mut session, ContactsAction::Close);
    act(&mut session, ContactsAction::Open);
    assert!(pane(&session).selection.is_none());
    assert!(selected(&session).is_empty());

    // Add contact opens an editor: select mode is over.
    select_on(&mut session);
    act(&mut session, ContactsAction::OpenContact { contact: None });
    assert!(pane(&session).editor.is_some());
    assert!(pane(&session).selection.is_none());
    // And Select shows the list first.
    act(&mut session, ContactsAction::OpenGroup { group: None });
    select_on(&mut session);
    assert!(pane(&session).group_editor.is_none());
    assert!(pane(&session).selection.is_some());
}

#[test]
fn ticking_what_is_not_shown_or_outside_select_mode_is_refused() {
    let mut session = open_pane();
    let outside = session.state.apply_intent(
        contacts(ContactsAction::ToggleSelected { contact: ALICE }),
        &base(),
    );
    assert_eq!(outside.unwrap_err(), IntentError::UnknownContact);
    select_on(&mut session);
    act(
        &mut session,
        ContactsAction::Filter {
            filter: ContactFilterChoice::Blocked,
        },
    );
    let hidden = session.state.apply_intent(
        contacts(ContactsAction::ToggleSelected { contact: ALICE }),
        &base(),
    );
    assert_eq!(hidden.unwrap_err(), IntentError::UnknownContact);
    assert!(selected(&session).is_empty());
}

#[test]
fn select_does_nothing_while_no_contact_is_shown() {
    let mut session = open_pane();
    act(
        &mut session,
        ContactsAction::Search {
            query: "zzzz".into(),
        },
    );
    assert!(!pane(&session).select_enabled);
    select_on(&mut session);
    assert!(pane(&session).selection.is_none());
}

#[test]
fn ten_thousand_contacts_select_all_in_one_step() {
    let mut session = open_pane();
    let (mut book, groups) = (session.state.contacts.clone(), session.state.groups.clone());
    let template = book[0].clone();
    for n in 0..10_000_i64 {
        let mut contact = template.clone();
        contact.id = ContactId(1_000 + n);
        contact.email = format!("person{n}@example.org");
        contact.display_name = format!("Person {n}");
        contact.group_ids = Vec::new();
        book.push(contact);
    }
    session.state.apply_event(
        SyncEvent::ContactsChanged {
            contacts: book,
            groups,
        },
        &base(),
    );
    select_on(&mut session);
    act(&mut session, ContactsAction::SelectAll);
    assert_eq!(selected(&session).len(), 10_004);
    assert_eq!(pane(&session).title, "10004 selected");
}

// ---- Unapproved: "Save to contacts"; Blocked: shown only ---------------

#[test]
fn save_to_contacts_makes_bob_an_approved_contact() {
    let mut session = open_pane();
    act(
        &mut session,
        ContactsAction::OpenContact { contact: Some(BOB) },
    );
    let editor = pane(&session).editor.expect("editor");
    assert!(editor.can_promote);
    assert_eq!(editor.labels.promote, "Save to contacts");

    let out = session.apply(contacts(ContactsAction::PromoteContact { contact: BOB }));
    assert!(matches!(out.commands.as_slice(), [UiCommand::PromoteContact(id)] if *id == BOB));
    session.answer();

    assert!(has_toast(&session, "Contact saved"));
    assert!(!pane(&session).editor.unwrap().can_promote);
    let bob = pane(&session)
        .rows
        .into_iter()
        .find(|row| row.title == "Bob")
        .unwrap();
    assert_eq!(bob.subtitle, "bob@example.com");
    act(
        &mut session,
        ContactsAction::Filter {
            filter: ContactFilterChoice::Unapproved,
        },
    );
    assert!(titles(&session).is_empty());
}

#[test]
fn an_editor_opened_before_a_promote_does_not_undo_it_on_save() {
    let mut session = open_pane();
    act(
        &mut session,
        ContactsAction::OpenContact { contact: Some(BOB) },
    );
    act(
        &mut session,
        ContactsAction::PromoteContact { contact: BOB },
    );
    let editor = pane(&session).editor.unwrap();
    act(
        &mut session,
        ContactsAction::EditContact {
            editor: editor.id,
            change: ContactEditorChange::Nickname { value: "B".into() },
        },
    );
    let editor = pane(&session).editor.unwrap().id;
    let out = session.apply(contacts(ContactsAction::SaveContact { editor }));
    let sent = upserted_contact(&out).expect("saved");
    assert_eq!(sent.status, ContactStatus::Approved);
    assert!(
        sent.group_ids.is_empty(),
        "no longer in Unapproved: {:?}",
        sent.group_ids
    );
}

#[test]
fn an_editor_opened_before_a_group_was_deleted_does_not_send_the_dead_group() {
    let mut session = open_pane();
    act(
        &mut session,
        ContactsAction::OpenContact {
            contact: Some(ALICE),
        },
    );
    // The group goes (deleted from another window): Alice is in no group.
    let (contacts_now, mut groups_now) =
        (session.state.contacts.clone(), session.state.groups.clone());
    groups_now.retain(|g| g.id != FAMILY);
    let contacts_now: Vec<_> = contacts_now
        .into_iter()
        .map(|mut c| {
            c.group_ids.retain(|g| *g != FAMILY);
            c
        })
        .collect();
    session.state.apply_event(
        SyncEvent::ContactsChanged {
            contacts: contacts_now,
            groups: groups_now,
        },
        &base(),
    );
    let editor = pane(&session).editor.unwrap();
    act(
        &mut session,
        ContactsAction::EditContact {
            editor: editor.id,
            change: ContactEditorChange::Nickname { value: "Al".into() },
        },
    );
    let out = session.apply(contacts(ContactsAction::SaveContact { editor: editor.id }));
    assert!(upserted_contact(&out).expect("saved").group_ids.is_empty());
}

#[test]
fn promote_offers_nothing_for_an_approved_or_blocked_contact() {
    let mut session = open_pane();
    for id in [ALICE, DEALS] {
        act(
            &mut session,
            ContactsAction::OpenContact { contact: Some(id) },
        );
        assert!(!pane(&session).editor.unwrap().can_promote, "{id:?}");
        let out = session.apply(contacts(ContactsAction::PromoteContact { contact: id }));
        assert!(out.commands.is_empty(), "{id:?} stays as it is");
        let editor = pane(&session).editor.unwrap().id;
        act(&mut session, ContactsAction::CloseContact { editor });
    }
    let unknown = session.state.apply_intent(
        contacts(ContactsAction::PromoteContact {
            contact: ContactId(99),
        }),
        &base(),
    );
    assert_eq!(unknown.unwrap_err(), IntentError::UnknownContact);
}

#[test]
fn a_refused_promote_shows_the_engines_error_and_no_saved_toast() {
    let mut session = open_pane();
    session.apply(contacts(ContactsAction::PromoteContact { contact: BOB }));
    session
        .state
        .apply_event(engine_error("store: contact not found"), &base());
    assert!(has_toast(&session, "store: contact not found"));
    // A later book that still has Bob Unapproved does not claim success.
    let (contacts_now, groups_now) = (session.state.contacts.clone(), session.state.groups.clone());
    session.state.apply_event(
        SyncEvent::ContactsChanged {
            contacts: contacts_now,
            groups: groups_now,
        },
        &base(),
    );
    assert!(!has_toast(&session, "Contact saved"));
}

#[test]
fn the_blocked_filter_shows_the_blocked_contact_and_offers_to_delete_it() {
    let mut session = open_pane();
    act(
        &mut session,
        ContactsAction::Filter {
            filter: ContactFilterChoice::Blocked,
        },
    );
    let rows = pane(&session).rows;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Daily Deals");
    assert_eq!(rows[0].subtitle, "Blocked, deals@offers.example");
    act(
        &mut session,
        ContactsAction::DeleteContacts {
            contacts: vec![DEALS],
        },
    );
    assert_eq!(pane(&session).question.unwrap().title, "Delete contact?");
}
