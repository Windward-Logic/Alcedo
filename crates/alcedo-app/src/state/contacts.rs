//! The address book on screen: GNOME's Contacts pane, which takes the place
//! of the mail (`ContentPane::Contacts`), its contact editor and the
//! reader's sender popover with its "Add contact" dialog.
//!
//! - "Contacts" opens the pane and closes Preferences, as GNOME's
//!   `OpenContacts` does; Back shows the mail again, and so does anything
//!   that shows mail (Compose, a folder, a reply: [`shows_mail`]).
//! - The engine's `ContactsChanged` is the address book's only source. A
//!   delete takes the contacts away at once (GNOME's
//!   `pending_deleted_contacts`): the engine's last book is kept here beside
//!   the deletes it has not answered, and `AppState::contacts` is the book
//!   less those, so autocomplete, search suggestions, the palette and the
//!   recipient picker follow at once. A book the engine sent before it saw
//!   the delete cannot bring them back; an engine error puts them back.
//! - A save waits for its own answer without blocking anything: the saved
//!   address showing up in a new book is the success, the store's duplicate
//!   text in an engine error is the refusal. Anything else leaves it waiting,
//!   and the editor stays usable.
//! - The popover acts only on the open message's own addresses, and the
//!   remote-images switch only on the popover's address or the editor's.
//! - The group editor and group delete are in [`groups`], select mode in
//!   [`selecting`]; "Save to contacts" (promote) is here. Group members are
//!   shown, not edited (plan decision 13).
//!
//! The pane is redrawn after every event and intent ([`refresh`]); a patch
//! goes out only when what it shows changed. The list's rows are built only
//! when the book, the search or the filter changed. Nothing here is logged
//! but ids and counts.

mod groups;
mod selecting;

use std::collections::HashSet;

use alcedo_core::{
    Address, Contact, ContactDraft, ContactGroup, ContactId, ContactStatus, GroupId, UiCommand,
    normalize_sender_email, remove_contacts_in_memory,
};
use alcedo_i18n::{ntr, tr};
use chrono::{DateTime, TimeZone};

use super::account_page::Leave;
use super::{AppState, Effect, IntentError, Outcome, extensions, notices, preferences, spaces};
use crate::contact_rules::{
    ContactFilter, GroupNames, already_in_contacts, avatar_colour, avatar_initials,
    contact_subtitle, contact_title, contacts_deleted_toast, delete_contacts_heading,
    editor_address, empty_list_text, filter_choices, filter_in_book, find_by_email,
    is_duplicate_refusal, is_taken_by_another, visible_contacts,
};
use crate::contract::{
    AddSenderDto, ConfirmDto, ContactEditorChange, ContactEditorDto, ContactEditorLabels,
    ContactEditorValues, ContactFilterChoice, ContactFilterOptionDto, ContactRowDto,
    ContactsAction, ContactsDto, ContactsPaneDto, ContactsPaneLabels, GroupRowDto, Intent,
    PatchKind, SenderPopoverDto,
};

/// Longest search the pane takes, as the mail search.
const MAX_QUERY_CHARS: usize = 1000;

#[derive(Debug, Default)]
pub(super) struct ContactsScreen {
    /// Number of the last pane, editor, question, popover or dialog made.
    last: u32,
    /// The open pane's number.
    pane: Option<u32>,
    /// The search and the filter stay for the session, as GNOME's widgets.
    query: String,
    filter: ContactFilter,
    editor: Option<Editor>,
    group_editor: Option<groups::GroupEditor>,
    question: Option<Question>,
    sender: Option<Popover>,
    add_sender: Option<Popover>,
    /// The save sent last, until its answer.
    awaited: Option<AwaitedSave>,
    /// The group save, delete and promote sent last, until their answers.
    /// Nothing blocks on them: each only decides which words the answer
    /// gets.
    awaited_group: Option<groups::AwaitedGroup>,
    awaited_group_delete: Option<GroupId>,
    awaited_promote: Option<ContactId>,
    /// Select mode, and the contacts ticked (always among the rows shown).
    selecting: bool,
    selected: HashSet<ContactId>,
    /// The book as the engine last sent it.
    engine_contacts: Vec<Contact>,
    engine_groups: Vec<ContactGroup>,
    /// Deleted here, not yet gone from a book the engine sent.
    pending_deleted: HashSet<ContactId>,
    /// Grows whenever the visible book changes.
    book_revision: u64,
    rows: RowsCache,
    /// What was last sent, without the rows (they go with `rows`).
    shown: ContactsDto,
}

#[derive(Debug)]
struct Editor {
    id: u32,
    revision: u32,
    /// The stored contact, or `None` for a new one.
    contact: Option<ContactId>,
    /// What the editor started from, to tell whether anything changed.
    stored: ContactDraft,
    draft: ContactDraft,
    message: Option<String>,
}

#[derive(Debug)]
struct Question {
    id: u32,
    what: Asked,
}

/// What the pane's question is about.
#[derive(Debug)]
enum Asked {
    DeleteContacts(Vec<ContactId>),
    DeleteGroup(GroupId),
}

/// The sender popover, or the add dialog opened from it.
#[derive(Debug)]
struct Popover {
    id: u32,
    address: Address,
}

#[derive(Debug)]
struct AwaitedSave {
    /// What was sent (`id` is the contact edited, `None` for a new one).
    draft: ContactDraft,
    /// The editor that saved it; `None` for the popover's dialog.
    editor: Option<u32>,
    /// An engine error came since it was sent: it may have failed, so the
    /// same draft may be sent again (the wait itself goes on).
    may_resend: bool,
}

impl AwaitedSave {
    /// Whether `stored` is this save carried out: the store keeps every
    /// field as sent but the address, which it trims and lower-cases.
    fn is_carried_out_in(&self, stored: &Contact) -> bool {
        let draft = &self.draft;
        draft.id.is_none_or(|id| id == stored.id)
            && stored.email.trim().eq_ignore_ascii_case(draft.email.trim())
            && stored.display_name == draft.display_name
            && stored.nickname == draft.nickname
            && stored.organization == draft.organization
            && stored.notes == draft.notes
    }
}

/// The list's rows for one (book, search, filter).
#[derive(Debug, Default)]
struct RowsCache {
    key: Option<(u64, String, ContactFilter)>,
    rows: Vec<ContactRowDto>,
    empty: Option<String>,
}

impl ContactsScreen {
    fn next_id(&mut self) -> u32 {
        self.last = self.last.wrapping_add(1);
        self.last
    }
}

#[expect(clippy::too_many_lines)]
pub(super) fn act<Tz: TimeZone>(
    state: &mut AppState,
    action: ContactsAction,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    match action {
        ContactsAction::Open => open(state, out),
        ContactsAction::Close => close(state),
        ContactsAction::Search { query } => {
            pane_open(state)?;
            if query.chars().count() > MAX_QUERY_CHARS {
                return Err(IntentError::QueryTooLong);
            }
            state.contacts_screen.query = query;
        }
        ContactsAction::Filter { filter } => {
            pane_open(state)?;
            let filter = filter_of(filter);
            if filter_in_book(filter, &state.groups) != filter {
                return Err(IntentError::UnknownGroup);
            }
            state.contacts_screen.filter = filter;
        }
        ContactsAction::OpenContact { contact } => {
            pane_open(state)?;
            open_editor(state, contact)?;
        }
        ContactsAction::EditContact { editor, change } => edit(state, editor, change)?,
        ContactsAction::SaveContact { editor } => save(state, editor, out)?,
        ContactsAction::CloseContact { editor } => {
            editor_of(state, editor)?;
            state.contacts_screen.editor = None;
        }
        ContactsAction::DeleteContacts { contacts } => ask_delete(state, contacts)?,
        ContactsAction::AnswerQuestion { question, accept } => {
            answer(state, question, accept, out)?;
        }
        ContactsAction::OpenSender { email } => open_sender(state, &email)?,
        ContactsAction::CloseSender => close_sender(state),
        ContactsAction::CopySenderEmail => {
            let email = popover_email(state)?;
            out.effects.push(Effect::CopyText { text: email });
            notices::say(state, tr!("Email copied"), out);
        }
        ContactsAction::ViewSender { email } => {
            popover_address(state, &email)?;
            view_sender(state, &email, out)?;
        }
        ContactsAction::AddSender { email } => add_sender(state, &email, out)?,
        ContactsAction::SaveSender { dialog, name } => save_sender(state, dialog, name, out)?,
        ContactsAction::CloseAddSender { dialog } => {
            dialog_of(state, dialog)?;
            state.contacts_screen.add_sender = None;
        }
        ContactsAction::SetSenderRemoteImages { email, allow } => {
            set_remote_images(state, &email, allow, now, out)?;
        }
        ContactsAction::PromoteContact { contact } => promote(state, contact, out)?,
        ContactsAction::OpenGroup { group } => groups::open(state, group)?,
        ContactsAction::EditGroupName { editor, name } => groups::edit_name(state, editor, name)?,
        ContactsAction::SaveGroup { editor } => groups::save(state, editor, out)?,
        ContactsAction::CloseGroup { editor } => groups::close_editor(state, editor)?,
        ContactsAction::DeleteGroup { group } => groups::ask_delete(state, group)?,
        ContactsAction::SetSelecting { on } => selecting::set(state, on)?,
        ContactsAction::ToggleSelected { contact } => selecting::toggle(state, contact)?,
        ContactsAction::SelectAll => selecting::select_all(state)?,
        ContactsAction::DeleteSelected => selecting::ask_delete(state)?,
    }
    Ok(())
}

/// Whether `intent` shows the mail, which the pane (or an extension's space)
/// covers: GNOME switches panes for Compose, a folder or a reply, and Back
/// (the rail's Mail) shows the mail. Read before the intent is carried out;
/// [`mail_shown`] after it succeeded.
pub(super) fn shows_mail(intent: &Intent) -> bool {
    matches!(
        intent,
        Intent::ComposeNew { .. }
            | Intent::Reply { .. }
            | Intent::Forward { .. }
            | Intent::SelectView { .. }
            | Intent::FocusSearch { .. }
            | Intent::Contacts {
                action: ContactsAction::Close
            }
    )
}

/// Something showed the mail: the pane goes, and so does a space.
pub(super) fn mail_shown(state: &mut AppState) {
    close(state);
    spaces::hide(state);
}

/// The pane, in place of the mail or a space; an open one stays as it is.
fn open(state: &mut AppState, out: &mut Outcome) {
    spaces::hide(state);
    if preferences::is_open(state) {
        // A changed account page asks first, as when the window is closed.
        preferences::leave(state, Leave::Close, out);
    }
    let screen = &mut state.contacts_screen;
    if screen.pane.is_none() {
        let id = screen.next_id();
        screen.pane = Some(id);
        tracing::info!(pane = id, "contacts opened");
    }
}

/// Back to the mail. The search and filter stay; the editor and a question
/// go, as GNOME's pane shows its list when it comes back.
fn close(state: &mut AppState) {
    let screen = &mut state.contacts_screen;
    screen.editor = None;
    screen.group_editor = None;
    screen.question = None;
    screen.selecting = false;
    screen.selected.clear();
    if screen.pane.take().is_some() {
        tracing::info!("contacts closed");
    }
}

fn pane_open(state: &AppState) -> Result<(), IntentError> {
    state
        .contacts_screen
        .pane
        .map(|_| ())
        .ok_or(IntentError::NoContactsPane)
}

fn filter_of(choice: ContactFilterChoice) -> ContactFilter {
    match choice {
        ContactFilterChoice::All => ContactFilter::All,
        ContactFilterChoice::Approved => ContactFilter::Approved,
        ContactFilterChoice::Unapproved => ContactFilter::Unapproved,
        ContactFilterChoice::Blocked => ContactFilter::Blocked,
        ContactFilterChoice::Group { group } => ContactFilter::Group(group),
    }
}

fn choice_of(filter: ContactFilter) -> ContactFilterChoice {
    match filter {
        ContactFilter::All => ContactFilterChoice::All,
        ContactFilter::Approved => ContactFilterChoice::Approved,
        ContactFilter::Unapproved => ContactFilterChoice::Unapproved,
        ContactFilter::Blocked => ContactFilterChoice::Blocked,
        ContactFilter::Group(group) => ContactFilterChoice::Group { group },
    }
}

fn draft_of(contact: Option<&Contact>) -> ContactDraft {
    ContactDraft {
        id: contact.map(|c| c.id),
        email: contact.map(|c| c.email.clone()).unwrap_or_default(),
        display_name: contact.map(|c| c.display_name.clone()).unwrap_or_default(),
        nickname: contact.map(|c| c.nickname.clone()).unwrap_or_default(),
        organization: contact.map(|c| c.organization.clone()).unwrap_or_default(),
        notes: contact.map(|c| c.notes.clone()).unwrap_or_default(),
        status: contact.map_or(ContactStatus::Approved, |c| c.status),
        group_ids: contact.map(|c| c.group_ids.clone()).unwrap_or_default(),
    }
}

/// The editor on a stored contact, or on a new one.
fn open_editor(state: &mut AppState, contact: Option<ContactId>) -> Result<(), IntentError> {
    let stored = match contact {
        Some(id) => Some(
            state
                .contacts
                .iter()
                .find(|c| c.id == id)
                .ok_or(IntentError::UnknownContact)?,
        ),
        None => None,
    };
    let draft = draft_of(stored);
    let screen = &mut state.contacts_screen;
    let id = screen.next_id();
    screen.group_editor = None;
    screen.selecting = false;
    screen.selected.clear();
    screen.editor = Some(Editor {
        id,
        revision: 0,
        contact,
        stored: draft.clone(),
        draft,
        message: None,
    });
    tracing::debug!(
        editor = id,
        stored = contact.is_some(),
        "contact editor opened"
    );
    Ok(())
}

fn editor_of(state: &mut AppState, editor: u32) -> Result<&mut Editor, IntentError> {
    state
        .contacts_screen
        .editor
        .as_mut()
        .filter(|open| open.id == editor)
        .ok_or(IntentError::NoContactsPane)
}

fn edit(state: &mut AppState, editor: u32, change: ContactEditorChange) -> Result<(), IntentError> {
    let editor = editor_of(state, editor)?;
    let draft = &mut editor.draft;
    match change {
        ContactEditorChange::Name { value } => draft.display_name = value,
        ContactEditorChange::Email { value } => draft.email = value,
        ContactEditorChange::Nickname { value } => draft.nickname = value,
        ContactEditorChange::Organization { value } => draft.organization = value,
        ContactEditorChange::Notes { value } => draft.notes = value,
    }
    editor.message = None;
    Ok(())
}

impl Editor {
    /// GNOME's Save: on once something changed, while the address parses.
    fn can_save(&self) -> bool {
        self.draft != self.stored && editor_address(&self.draft.email).is_some()
    }
}

/// Save the editor: refused here, with the store's words, when another
/// contact has the address; else sent, and its answer awaited.
fn save(state: &mut AppState, editor: u32, out: &mut Outcome) -> Result<(), IntentError> {
    let open = editor_of(state, editor)?;
    // Save is off then, as GNOME's insensitive button: nothing to say.
    if !open.can_save() {
        return Ok(());
    }
    let Some(email) = editor_address(&open.draft.email) else {
        return Ok(());
    };
    let contact = open.contact;
    let mut draft = open.draft.clone();
    if is_taken_by_another(&state.contacts, &email, contact) {
        if let Some(open) = state.contacts_screen.editor.as_mut() {
            open.message = Some(already_in_contacts());
        }
        return Ok(());
    }
    draft.email = email;
    // What the editor opened with may be old: the contact may since have
    // been promoted, or lost a group. Saving it back would undo that.
    if let Some(current) = contact.and_then(|id| state.contacts.iter().find(|c| c.id == id)) {
        draft.status = current.status;
        draft.group_ids.clone_from(&current.group_ids);
    }
    // A second press before the answer (Enter twice) has nothing new to
    // send; sent again, a new contact would be refused as a duplicate.
    let already_sent = state
        .contacts_screen
        .awaited
        .as_ref()
        .is_some_and(|awaited| {
            awaited.editor == Some(editor) && awaited.draft == draft && !awaited.may_resend
        });
    if already_sent {
        return Ok(());
    }
    state.contacts_screen.awaited = Some(AwaitedSave {
        draft: draft.clone(),
        editor: Some(editor),
        may_resend: false,
    });
    tracing::info!(editor, stored = contact.is_some(), "contact save sent");
    out.commands.push(UiCommand::UpsertContact(draft));
    Ok(())
}

/// "Save to contacts": an Unapproved contact becomes Approved. Nothing waits
/// on the answer; the book that shows it Approved says so with a toast, and
/// a refusal reaches the user through the engine's error toast.
fn promote(state: &mut AppState, contact: ContactId, out: &mut Outcome) -> Result<(), IntentError> {
    pane_open(state)?;
    let status = state
        .contacts
        .iter()
        .find(|c| c.id == contact)
        .map(|c| c.status)
        .ok_or(IntentError::UnknownContact)?;
    // A second click before the book changes, or a stale screen: nothing to do.
    if status != ContactStatus::Suggested {
        return Ok(());
    }
    state.contacts_screen.awaited_promote = Some(contact);
    tracing::info!(contact = contact.0, "contact promote sent");
    out.commands.push(UiCommand::PromoteContact(contact));
    Ok(())
}

/// The awaited promote is in the book: say so.
fn settle_promote(state: &mut AppState, out: &mut Outcome) {
    let Some(id) = state.contacts_screen.awaited_promote else {
        return;
    };
    match state.contacts.iter().find(|c| c.id == id) {
        Some(c) if c.status == ContactStatus::Suggested => return,
        Some(_) => notices::say(state, tr!("Contact saved"), out),
        None => {}
    }
    state.contacts_screen.awaited_promote = None;
}

/// A row's trash button or the editor's Delete: GNOME asks first.
fn ask_delete(state: &mut AppState, contacts: Vec<ContactId>) -> Result<(), IntentError> {
    pane_open(state)?;
    let known: HashSet<ContactId> = state.contacts.iter().map(|c| c.id).collect();
    if contacts.is_empty() || contacts.iter().any(|id| !known.contains(id)) {
        return Err(IntentError::UnknownContact);
    }
    ask(state, Asked::DeleteContacts(contacts));
    Ok(())
}

/// Put the question on screen; one question at a time, the last asked.
fn ask(state: &mut AppState, what: Asked) {
    let screen = &mut state.contacts_screen;
    let id = screen.next_id();
    screen.question = Some(Question { id, what });
}

fn answer(
    state: &mut AppState,
    question: u32,
    accept: bool,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let screen = &mut state.contacts_screen;
    if screen
        .question
        .as_ref()
        .is_none_or(|asked| asked.id != question)
    {
        return Err(IntentError::NoContactsPane);
    }
    let Some(asked) = screen.question.take() else {
        return Ok(());
    };
    if accept {
        match asked.what {
            Asked::DeleteContacts(ids) => delete_now(state, ids, out),
            Asked::DeleteGroup(group) => groups::delete_now(state, group, out),
        }
    }
    Ok(())
}

/// The contacts leave at once, with GNOME's toast; the engine is told.
fn delete_now(state: &mut AppState, ids: Vec<ContactId>, out: &mut Outcome) {
    let known: HashSet<ContactId> = state.contacts.iter().map(|c| c.id).collect();
    let ids: Vec<ContactId> = ids.into_iter().filter(|id| known.contains(id)).collect();
    if ids.is_empty() {
        return;
    }
    let screen = &mut state.contacts_screen;
    screen.pending_deleted.extend(ids.iter().copied());
    if screen
        .editor
        .as_ref()
        .is_some_and(|editor| editor.contact.is_some_and(|id| ids.contains(&id)))
    {
        screen.editor = None;
    }
    remove_contacts_in_memory(&mut state.contacts, &mut state.groups, &ids);
    state.contacts_screen.book_revision += 1;
    tracing::info!(count = ids.len(), "contacts deleted");
    notices::say(state, contacts_deleted_toast(ids.len()), out);
    out.commands.push(UiCommand::DeleteContacts(ids));
}

/// The open message's addresses, wherever GNOME's reader shows a chip:
/// From, Sender, Reply-To, To and Cc.
fn message_address(state: &AppState, email: &str) -> Option<Address> {
    let wanted = normalize_sender_email(email)?;
    let envelope = state
        .reader
        .as_ref()
        .and_then(|reader| state.list.find(reader.id))?;
    envelope
        .from
        .iter()
        .chain(&envelope.sender)
        .chain(&envelope.reply_to)
        .chain(&envelope.to)
        .chain(&envelope.cc)
        .find(|address| normalize_sender_email(&address.email).as_deref() == Some(&wanted))
        .cloned()
}

fn open_sender(state: &mut AppState, email: &str) -> Result<(), IntentError> {
    let address = message_address(state, email).ok_or(IntentError::NoSenderAddress)?;
    let screen = &mut state.contacts_screen;
    let id = screen.next_id();
    screen.sender = Some(Popover { id, address });
    screen.add_sender = None;
    Ok(())
}

/// The popover goes (Escape, a click elsewhere, or one of its buttons).
pub(super) fn close_sender(state: &mut AppState) {
    state.contacts_screen.sender = None;
}

pub(super) fn popover_email(state: &AppState) -> Result<String, IntentError> {
    state
        .contacts_screen
        .sender
        .as_ref()
        .map(|popover| popover.address.email.clone())
        .ok_or(IntentError::NoSenderAddress)
}

/// The popover's address, when `email` is it.
fn popover_address(state: &AppState, email: &str) -> Result<Address, IntentError> {
    let popover = state
        .contacts_screen
        .sender
        .as_ref()
        .ok_or(IntentError::NoSenderAddress)?;
    let same = normalize_sender_email(email).is_some()
        && normalize_sender_email(email) == normalize_sender_email(&popover.address.email);
    if !same {
        return Err(IntentError::NoSenderAddress);
    }
    Ok(popover.address.clone())
}

/// The pane at the stored contact for `email`.
fn view_sender(state: &mut AppState, email: &str, out: &mut Outcome) -> Result<(), IntentError> {
    let contact = find_by_email(&state.contacts, email)
        .map(|c| c.id)
        .ok_or(IntentError::UnknownContact)?;
    state.contacts_screen.sender = None;
    open(state, out);
    open_editor(state, Some(contact))
}

/// "Add to Contacts": the add dialog; for an address already stored (as
/// Unapproved or Blocked) that contact instead, so no duplicate is sent.
fn add_sender(state: &mut AppState, email: &str, out: &mut Outcome) -> Result<(), IntentError> {
    let address = popover_address(state, email)?;
    if find_by_email(&state.contacts, &address.email).is_some() {
        return view_sender(state, &address.email, out);
    }
    let screen = &mut state.contacts_screen;
    let id = screen.next_id();
    screen.sender = None;
    screen.add_sender = Some(Popover { id, address });
    Ok(())
}

fn dialog_of(state: &AppState, dialog: u32) -> Result<&Popover, IntentError> {
    state
        .contacts_screen
        .add_sender
        .as_ref()
        .filter(|open| open.id == dialog)
        .ok_or(IntentError::NoSenderAddress)
}

/// The add dialog's Add: an Approved contact with the name typed (GNOME's
/// `prompt_add_contact`).
fn save_sender(
    state: &mut AppState,
    dialog: u32,
    name: String,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let email = dialog_of(state, dialog)?.address.email.clone();
    state.contacts_screen.add_sender = None;
    // Stored meanwhile: say so instead of sending a duplicate.
    if find_by_email(&state.contacts, &email).is_some() {
        notices::say(state, already_in_contacts(), out);
        return Ok(());
    }
    let draft = ContactDraft {
        id: None,
        email,
        display_name: name.trim().to_string(),
        nickname: String::new(),
        organization: String::new(),
        notes: String::new(),
        status: ContactStatus::Approved,
        group_ids: Vec::new(),
    };
    state.contacts_screen.awaited = Some(AwaitedSave {
        draft: draft.clone(),
        editor: None,
        may_resend: false,
    });
    tracing::info!("contact save sent from the reader");
    out.commands.push(UiCommand::UpsertContact(draft));
    Ok(())
}

/// The remote-images choice for the popover's address or the editor's;
/// shown at once, the engine's `RemoteImageSendersChanged` confirms. The
/// choice is kept in the mail store for good, so no other address may slip
/// in (as `AlwaysLoadFrom`).
fn set_remote_images<Tz: TimeZone>(
    state: &mut AppState,
    email: &str,
    allow: bool,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let normalized = normalize_sender_email(email).ok_or(IntentError::NoSenderAddress)?;
    let screen = &state.contacts_screen;
    let from_popover = screen
        .sender
        .as_ref()
        .and_then(|popover| normalize_sender_email(&popover.address.email))
        .is_some_and(|known| known == normalized);
    let from_editor = screen
        .editor
        .as_ref()
        .and_then(|editor| editor_address(&editor.draft.email))
        .and_then(|typed| normalize_sender_email(&typed))
        .is_some_and(|known| known == normalized);
    if !from_popover && !from_editor {
        return Err(IntentError::NoSenderAddress);
    }
    if from_popover {
        // GNOME's popover closes on any of its buttons.
        state.contacts_screen.sender = None;
    }
    if allow {
        state.remote_senders.insert(normalized.clone());
    } else {
        state.remote_senders.remove(&normalized);
    }
    out.commands.push(UiCommand::SetSenderRemoteImages {
        emails: vec![normalized],
        allow,
    });
    state.refresh_document(now, out);
    Ok(())
}

/// The engine's address book, new or changed.
pub(super) fn contacts_changed(
    state: &mut AppState,
    contacts: Vec<Contact>,
    groups: Vec<ContactGroup>,
    out: &mut Outcome,
) {
    let screen = &mut state.contacts_screen;
    let present: HashSet<ContactId> = contacts.iter().map(|c| c.id).collect();
    // A delete the engine carried out is over; one it has not seen yet
    // stays hidden.
    screen.pending_deleted.retain(|id| present.contains(id));
    screen.engine_contacts = contacts;
    screen.engine_groups = groups;
    show_engine_book(state, out);
    settle_awaited_save(state, out);
    settle_promote(state, out);
    groups::settle(state, out);
    drop_what_went(state);
}

/// `AppState::contacts` is the engine's book less the deletes not answered.
/// The extensions are told of each new one.
fn show_engine_book(state: &mut AppState, out: &mut Outcome) {
    let screen = &state.contacts_screen;
    let mut contacts = screen.engine_contacts.clone();
    let mut groups = screen.engine_groups.clone();
    if !screen.pending_deleted.is_empty() {
        let pending: Vec<ContactId> = screen.pending_deleted.iter().copied().collect();
        remove_contacts_in_memory(&mut contacts, &mut groups, &pending);
    }
    state.contacts = contacts;
    state.groups = groups;
    state.contacts_screen.book_revision += 1;
    extensions::contacts_changed(state, out);
}

/// The awaited save is in the new book: say so, and an editor that saved a
/// new contact now edits the stored one (a second Save changes it rather
/// than adding it again).
fn settle_awaited_save(state: &mut AppState, out: &mut Outcome) {
    let Some(awaited) = state.contacts_screen.awaited.as_ref() else {
        return;
    };
    // A book sent before the save was seen (after a send): keep waiting.
    let Some(saved) = state
        .contacts
        .iter()
        .find(|stored| awaited.is_carried_out_in(stored))
    else {
        return;
    };
    let draft = draft_of(Some(saved));
    let saved_id = saved.id;
    let editor = awaited.editor;
    state.contacts_screen.awaited = None;
    if let Some(open) = state
        .contacts_screen
        .editor
        .as_mut()
        .filter(|open| Some(open.id) == editor)
    {
        open.contact = Some(saved_id);
        open.stored = draft.clone();
        open.draft = draft;
        open.revision += 1;
        open.message = None;
    }
    tracing::info!("contact saved");
    notices::say(state, tr!("Contact saved"), out);
}

/// An editor or a question about a contact that is gone closes.
fn drop_what_went(state: &mut AppState) {
    let present: HashSet<ContactId> = state.contacts.iter().map(|c| c.id).collect();
    let screen = &mut state.contacts_screen;
    if screen
        .editor
        .as_ref()
        .is_some_and(|editor| editor.contact.is_some_and(|id| !present.contains(&id)))
    {
        screen.editor = None;
    }
    if let Some(question) = screen.question.as_mut() {
        let gone = match &mut question.what {
            Asked::DeleteContacts(ids) => {
                ids.retain(|id| present.contains(id));
                ids.is_empty()
            }
            Asked::DeleteGroup(group) => !state.groups.iter().any(|g| g.id == *group),
        };
        if gone {
            screen.question = None;
        }
    }
}

/// The engine refused something not tied to an account. The store's
/// duplicate text answers the awaited save: the editor says why (the
/// popover's dialog is gone, so a toast does). Any such error also puts
/// back contacts deleted here, since a refused delete sends no book; a
/// delete that went through takes them again with its own book.
pub(super) fn engine_refused(
    state: &mut AppState,
    account: Option<alcedo_core::AccountId>,
    message: &str,
    out: &mut Outcome,
) {
    if account.is_some() {
        return;
    }
    if is_duplicate_refusal(message)
        && let Some(awaited) = state.contacts_screen.awaited.take()
    {
        tracing::info!("contact save refused as a duplicate");
        match state
            .contacts_screen
            .editor
            .as_mut()
            .filter(|open| Some(open.id) == awaited.editor)
        {
            Some(open) => open.message = Some(already_in_contacts()),
            None => notices::say(state, already_in_contacts(), out),
        }
    }
    if let Some(awaited) = state.contacts_screen.awaited.as_mut() {
        awaited.may_resend = true;
    }
    groups::refused(state, message, out);
    state.contacts_screen.awaited_promote = None;
    if !state.contacts_screen.pending_deleted.is_empty() {
        tracing::info!(
            count = state.contacts_screen.pending_deleted.len(),
            "deleted contacts shown again after an engine error"
        );
        state.contacts_screen.pending_deleted.clear();
        show_engine_book(state, out);
    }
}

/// Send the address book's screens if what they show changed.
pub(super) fn refresh(state: &mut AppState, out: &mut Outcome) {
    drop_left_popover(state);
    let rows_changed = update_rows(state);
    let head = state.contacts_head();
    if !rows_changed && state.contacts_screen.shown == head {
        return;
    }
    let mut dto = head.clone();
    state.contacts_screen.shown = head;
    if let Some(pane) = dto.pane.as_mut() {
        pane.rows = state.contacts_screen.rows.rows.clone();
    }
    out.patch(PatchKind::Contacts {
        contacts: Box::new(dto),
    });
}

/// GNOME's popover hangs on a chip of the reader: when another message (or
/// none) is shown, it goes with that chip.
fn drop_left_popover(state: &mut AppState) {
    let left = state
        .contacts_screen
        .sender
        .as_ref()
        .is_some_and(|popover| message_address(state, &popover.address.email).is_none());
    if left {
        state.contacts_screen.sender = None;
    }
}

/// Build the list's rows again when the book, the search or the filter
/// changed. Returns whether they did. O(contacts × groups per contact).
fn update_rows(state: &mut AppState) -> bool {
    let screen = &state.contacts_screen;
    if screen.pane.is_none() {
        let had = screen.rows.key.is_some();
        state.contacts_screen.rows = RowsCache::default();
        state.contacts_screen.selected.clear();
        return had;
    }
    let filter = filter_in_book(screen.filter, &state.groups);
    let key = (screen.book_revision, screen.query.clone(), filter);
    if screen.rows.key.as_ref() == Some(&key) {
        return false;
    }
    let (rows, empty) = list_rows(&state.contacts, &state.groups, filter, &screen.query);
    state.contacts_screen.rows = RowsCache {
        key: Some(key),
        rows,
        empty,
    };
    selecting::keep_shown(&mut state.contacts_screen);
    true
}

/// The rows the search and the filter show, and the list's line when there
/// are none. O(contacts × groups per contact).
fn list_rows(
    contacts: &[Contact],
    groups: &[ContactGroup],
    filter: ContactFilter,
    query: &str,
) -> (Vec<ContactRowDto>, Option<String>) {
    let names = GroupNames::new(groups);
    let rows: Vec<ContactRowDto> = visible_contacts(contacts, groups, filter, query)
        .iter()
        .map(|contact| {
            let title = contact_title(contact);
            ContactRowDto {
                id: contact.id,
                title: title.to_string(),
                subtitle: contact_subtitle(contact, &names),
                initials: avatar_initials(title),
                colour: avatar_colour(title),
            }
        })
        .collect();
    let empty = rows.is_empty().then(|| empty_list_text(!query.is_empty()));
    (rows, empty)
}

impl AppState {
    /// The address book's screens, rows included.
    pub(super) fn contacts_dto(&self) -> ContactsDto {
        let mut dto = self.contacts_head();
        if let Some(pane) = dto.pane.as_mut() {
            let screen = &self.contacts_screen;
            let filter = filter_in_book(screen.filter, &self.groups);
            (pane.rows, pane.empty) =
                list_rows(&self.contacts, &self.groups, filter, &screen.query);
        }
        dto
    }

    /// Everything but the list's rows (sent with them, from the cache).
    fn contacts_head(&self) -> ContactsDto {
        let screen = &self.contacts_screen;
        ContactsDto {
            pane: screen.pane.map(|id| Box::new(self.contacts_pane_dto(id))),
            sender: screen
                .sender
                .as_ref()
                .map(|popover| Box::new(self.sender_dto(popover))),
            add_sender: screen
                .add_sender
                .as_ref()
                .map(|popover| Box::new(add_sender_dto(popover))),
        }
    }

    #[expect(clippy::too_many_lines)]
    fn contacts_pane_dto(&self, id: u32) -> ContactsPaneDto {
        let screen = &self.contacts_screen;
        let current = filter_in_book(screen.filter, &self.groups);
        let choices = filter_choices(&self.groups);
        let filter = choices
            .iter()
            .position(|(filter, _)| *filter == current)
            .unwrap_or(0);
        ContactsPaneDto {
            id,
            title: selecting::title(screen),
            back: tr!("Back"),
            labels: ContactsPaneLabels {
                help: tr!("Help"),
                select: tr!("Select"),
                select_tooltip: tr!("Select contacts"),
                search: tr!("Search contacts"),
                show: tr!("Show"),
                contacts: tr!("Contacts"),
                groups: tr!("Groups"),
                add: tr!("Add"),
                add_contact: tr!("Add contact"),
                add_group: tr!("Add group"),
                delete_contact: tr!("Delete contact"),
                cancel_selection: tr!("Cancel"),
                cancel_selection_tooltip: tr!("Cancel selection"),
                select_all: tr!("Select All"),
                delete_selected: tr!("Delete"),
            },
            query: screen.query.clone(),
            filters: choices
                .into_iter()
                .map(|(filter, label)| ContactFilterOptionDto {
                    label,
                    filter: choice_of(filter),
                })
                .collect(),
            filter: u32::try_from(filter).unwrap_or(0),
            rows: Vec::new(),
            empty: screen.rows.empty.clone(),
            groups: self
                .groups
                .iter()
                .map(|group| GroupRowDto {
                    id: group.id,
                    name: group.name.clone(),
                    subtitle: ntr!("{n} member", "{n} members", group.member_ids.len()),
                })
                .collect(),
            editor: screen.editor.as_ref().map(|editor| self.editor_dto(editor)),
            group_editor: screen
                .group_editor
                .as_ref()
                .map(|editor| self.group_editor_dto(editor)),
            select_enabled: screen.selecting || !screen.rows.rows.is_empty(),
            selection: selecting::bar(screen),
            selected: selecting::ticked(screen),
            question: screen
                .question
                .as_ref()
                .map(|question| self.contacts_question_dto(question)),
        }
    }

    fn editor_dto(&self, editor: &Editor) -> ContactEditorDto {
        let typed = editor_address(&editor.draft.email);
        let stored = &editor.stored;
        ContactEditorDto {
            id: editor.id,
            revision: editor.revision,
            labels: ContactEditorLabels {
                name: tr!("Name"),
                email: tr!("Email"),
                nickname: tr!("Nickname"),
                organization: tr!("Organization"),
                notes: tr!("Notes"),
                remote_images: tr!("Load remote images"),
                remote_images_detail: tr!(
                    "HTML mail from this address loads remote images automatically."
                ),
                save: tr!("Save"),
                delete: tr!("Delete contact"),
                promote: tr!("Save to contacts"),
            },
            values: ContactEditorValues {
                name: stored.display_name.clone(),
                email: stored.email.clone(),
                nickname: stored.nickname.clone(),
                organization: stored.organization.clone(),
                notes: stored.notes.clone(),
            },
            // GNOME marks the field once something was typed in it.
            email_error: typed.is_none() && editor.draft != editor.stored,
            can_save: editor.can_save(),
            contact: editor.contact,
            message: editor.message.clone(),
            remote_images: typed
                .as_deref()
                .and_then(normalize_sender_email)
                .is_some_and(|email| self.remote_senders.contains(&email)),
            remote_images_enabled: typed.is_some(),
            can_promote: editor
                .contact
                .and_then(|id| self.contacts.iter().find(|c| c.id == id))
                .is_some_and(|c| c.status == ContactStatus::Suggested),
        }
    }

    fn sender_dto(&self, popover: &Popover) -> SenderPopoverDto {
        let address = &popover.address;
        let allowed = normalize_sender_email(&address.email)
            .is_some_and(|email| self.remote_senders.contains(&email));
        let stored = find_by_email(&self.contacts, &address.email);
        let approved = stored.is_some_and(|c| c.status == ContactStatus::Approved);
        SenderPopoverDto {
            id: popover.id,
            heading: address.display_name(),
            email: address.email.clone(),
            copy: tr!("Copy email address"),
            send: tr!("Send message"),
            remote_images: if allowed {
                tr!("Stop loading remote images")
            } else {
                tr!("Always load remote images")
            },
            allow_remote_images: !allowed,
            contact: if approved {
                tr!("View contact")
            } else {
                tr!("Add to Contacts")
            },
            opens_contact: stored.is_some(),
            extension_actions: self.extension_address_items(),
        }
    }
}

fn confirm(id: u32, title: String, body: String) -> ConfirmDto {
    ConfirmDto {
        id,
        title,
        body,
        accept_label: tr!("Delete"),
        cancel_label: tr!("Cancel"),
        other_label: None,
        date: None,
        detail: None,
        is_destructive: true,
    }
}

impl AppState {
    fn contacts_question_dto(&self, question: &Question) -> ConfirmDto {
        match &question.what {
            Asked::DeleteContacts(ids) => confirm(
                question.id,
                delete_contacts_heading(ids.len()),
                tr!("This cannot be undone."),
            ),
            Asked::DeleteGroup(_) => confirm(
                question.id,
                tr!("Delete group?"),
                tr!("Contacts are not deleted."),
            ),
        }
    }
}

fn add_sender_dto(dialog: &Popover) -> AddSenderDto {
    AddSenderDto {
        id: dialog.id,
        title: tr!("Add contact"),
        name_label: tr!("Name"),
        email_label: tr!("Email"),
        name: dialog.address.name.clone().unwrap_or_default(),
        email: dialog.address.email.clone(),
        cancel: tr!("Cancel"),
        add: tr!("Add"),
    }
}
