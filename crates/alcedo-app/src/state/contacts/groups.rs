//! The group editor and group delete (GNOME's `push_group_editor`).
//!
//! - A group row is opened by Rust's rule, not the page's: a user group
//!   opens its editor, the Unapproved group switches the "Show" filter to
//!   Unapproved (as GNOME's system row does), any other system group
//!   refuses.
//! - The editor holds only the name. Save is on while the name is one a
//!   group may have ([`check_group_name`]); a name that is not shows its
//!   reason under the field, so Save being off is never silent. Members are
//!   shown, not edited (plan decision 13), and the save sends the members
//!   the book has *now*, because the store replaces them.
//! - A save and a delete wait for their own answer without blocking: the
//!   group in a new book is the success; the store's refusal text arriving
//!   while a save is awaited puts its reason on the editor.
//!
//! Nothing here logs a group name; ids and counts only.

use std::collections::HashMap;

use alcedo_core::{ContactId, GroupDraft, GroupId, UNAPPROVED_GROUP_ID, UiCommand};
use alcedo_i18n::tr;

use super::{Asked, ask, pane_open};
use crate::contact_rules::{
    ContactFilter, GroupNameProblem, check_group_name, contact_title, group_refusal,
};
use crate::contract::{GroupEditorDto, GroupEditorLabels};
use crate::state::{AppState, IntentError, Outcome, notices};

/// Longest group name the pane takes, as the search.
const MAX_NAME_CHARS: usize = 1000;

#[derive(Debug)]
pub(super) struct GroupEditor {
    pub(super) id: u32,
    pub(super) revision: u32,
    /// The stored group, or `None` for a new one.
    pub(super) group: Option<GroupId>,
    /// What the editor started from.
    stored_name: String,
    /// What is typed now.
    typed: String,
    /// Why the last Save was refused by the store.
    message: Option<String>,
}

/// The group save sent last.
#[derive(Debug)]
pub(super) struct AwaitedGroup {
    /// The group edited, or `None` for a new one.
    group: Option<GroupId>,
    /// The name as sent (trimmed).
    name: String,
    editor: u32,
    /// An engine error came since it was sent: the same save may go again.
    may_resend: bool,
}

fn editor_of(state: &mut AppState, editor: u32) -> Result<&mut GroupEditor, IntentError> {
    state
        .contacts_screen
        .group_editor
        .as_mut()
        .filter(|open| open.id == editor)
        .ok_or(IntentError::NoContactsPane)
}

/// A group row, or "Add group" (`None`).
pub(super) fn open(state: &mut AppState, group: Option<GroupId>) -> Result<(), IntentError> {
    pane_open(state)?;
    let stored_name = match group {
        Some(id) => {
            let found = state
                .groups
                .iter()
                .find(|g| g.id == id)
                .ok_or(IntentError::UnknownGroup)?;
            if found.is_system {
                if id != UNAPPROVED_GROUP_ID {
                    return Err(IntentError::UnknownGroup);
                }
                state.contacts_screen.filter = ContactFilter::Unapproved;
                return Ok(());
            }
            found.name.clone()
        }
        None => String::new(),
    };
    let screen = &mut state.contacts_screen;
    let id = screen.next_id();
    screen.editor = None;
    screen.selecting = false;
    screen.selected.clear();
    screen.group_editor = Some(GroupEditor {
        id,
        revision: 0,
        group,
        typed: stored_name.clone(),
        stored_name,
        message: None,
    });
    tracing::debug!(editor = id, stored = group.is_some(), "group editor opened");
    Ok(())
}

pub(super) fn edit_name(
    state: &mut AppState,
    editor: u32,
    name: String,
) -> Result<(), IntentError> {
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(IntentError::QueryTooLong);
    }
    let open = editor_of(state, editor)?;
    open.typed = name;
    open.message = None;
    Ok(())
}

pub(super) fn close_editor(state: &mut AppState, editor: u32) -> Result<(), IntentError> {
    editor_of(state, editor)?;
    state.contacts_screen.group_editor = None;
    Ok(())
}

/// Save: refused here, with the reason on the editor, when the name is not
/// one a group may have; else sent, and its answer awaited.
pub(super) fn save(
    state: &mut AppState,
    editor: u32,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let open = editor_of(state, editor)?;
    let (group, typed) = (open.group, open.typed.clone());
    let name = match check_group_name(&typed, &state.groups, group) {
        Ok(name) => name,
        // Save is off then; the field already says why.
        Err(GroupNameProblem::Empty | GroupNameProblem::Refused(_)) => return Ok(()),
    };
    // The members now, not when the editor opened: a contact deleted since
    // would make the store refuse the whole group.
    let member_ids = match group {
        Some(id) => state
            .groups
            .iter()
            .find(|g| g.id == id)
            .ok_or(IntentError::UnknownGroup)?
            .member_ids
            .clone(),
        None => Vec::new(),
    };
    let draft = GroupDraft {
        id: group,
        name: name.clone(),
        member_ids,
    };
    // A second press before the answer has nothing new to send; sent again,
    // a new group would be refused as a taken name.
    let already_sent = state
        .contacts_screen
        .awaited_group
        .as_ref()
        .is_some_and(|awaited| {
            awaited.editor == editor
                && awaited.group == group
                && awaited.name == name
                && !awaited.may_resend
        });
    if already_sent {
        return Ok(());
    }
    state.contacts_screen.awaited_group = Some(AwaitedGroup {
        group,
        name,
        editor,
        may_resend: false,
    });
    tracing::info!(editor, stored = group.is_some(), "group save sent");
    out.commands.push(UiCommand::UpsertGroup(draft));
    Ok(())
}

/// The editor's Delete: asks first. Only a user group can be deleted.
pub(super) fn ask_delete(state: &mut AppState, group: GroupId) -> Result<(), IntentError> {
    pane_open(state)?;
    let found = state
        .groups
        .iter()
        .find(|g| g.id == group)
        .ok_or(IntentError::UnknownGroup)?;
    if found.is_system {
        return Err(IntentError::UnknownGroup);
    }
    ask(state, Asked::DeleteGroup(group));
    Ok(())
}

/// The question was answered Delete: the editor goes, the engine is told.
/// The group leaves with the engine's next book; its contacts stay.
pub(super) fn delete_now(state: &mut AppState, group: GroupId, out: &mut Outcome) {
    let screen = &mut state.contacts_screen;
    if screen
        .group_editor
        .as_ref()
        .is_some_and(|open| open.group == Some(group))
    {
        screen.group_editor = None;
    }
    screen.awaited_group_delete = Some(group);
    tracing::info!(group = group.0, "group delete sent");
    out.commands.push(UiCommand::DeleteGroup(group));
}

/// A new engine book: settle the awaited save and delete, and close an
/// editor whose group is gone.
pub(super) fn settle(state: &mut AppState, out: &mut Outcome) {
    settle_save(state, out);
    if let Some(group) = state.contacts_screen.awaited_group_delete
        && !state.groups.iter().any(|g| g.id == group)
    {
        state.contacts_screen.awaited_group_delete = None;
        notices::say(state, tr!("Group deleted"), out);
    }
    let gone = state
        .contacts_screen
        .group_editor
        .as_ref()
        .and_then(|open| open.group)
        .is_some_and(|id| !state.groups.iter().any(|g| g.id == id));
    if gone {
        state.contacts_screen.group_editor = None;
    }
}

/// The awaited save is in the book: say so, and an editor that saved a new
/// group now edits the stored one.
fn settle_save(state: &mut AppState, out: &mut Outcome) {
    let Some(awaited) = state.contacts_screen.awaited_group.as_ref() else {
        return;
    };
    let saved = state.groups.iter().find(|g| {
        !g.is_system && g.name == awaited.name && awaited.group.is_none_or(|id| id == g.id)
    });
    // A book sent before the save was seen: keep waiting.
    let Some(saved) = saved else {
        return;
    };
    let (saved_id, saved_name) = (saved.id, saved.name.clone());
    let editor = awaited.editor;
    state.contacts_screen.awaited_group = None;
    if let Some(open) = state
        .contacts_screen
        .group_editor
        .as_mut()
        .filter(|open| open.id == editor)
    {
        open.group = Some(saved_id);
        open.stored_name.clone_from(&saved_name);
        open.typed = saved_name;
        open.revision += 1;
        open.message = None;
    }
    tracing::info!("group saved");
    notices::say(state, tr!("Group saved"), out);
}

/// An engine error with no account. The store's group refusals answer the
/// awaited save (the editor says why); any such error ends the wait for a
/// delete, which then never gets its toast. The engine's own error toast
/// shows in every case.
pub(super) fn refused(state: &mut AppState, message: &str, out: &mut Outcome) {
    state.contacts_screen.awaited_group_delete = None;
    let Some(reason) = group_refusal(message) else {
        if let Some(awaited) = state.contacts_screen.awaited_group.as_mut() {
            awaited.may_resend = true;
        }
        return;
    };
    let Some(awaited) = state.contacts_screen.awaited_group.take() else {
        return;
    };
    tracing::info!("group save refused");
    match state
        .contacts_screen
        .group_editor
        .as_mut()
        .filter(|open| open.id == awaited.editor)
    {
        Some(open) => open.message = Some(reason),
        None => notices::say(state, reason, out),
    }
}

impl AppState {
    pub(super) fn group_editor_dto(&self, editor: &GroupEditor) -> GroupEditorDto {
        let book: HashMap<ContactId, &alcedo_core::Contact> =
            self.contacts.iter().map(|c| (c.id, c)).collect();
        let members = editor
            .group
            .and_then(|id| self.groups.iter().find(|g| g.id == id))
            .map(|g| {
                g.member_ids
                    .iter()
                    .filter_map(|id| book.get(id))
                    .map(|c| contact_title(c).to_string())
                    .collect()
            })
            .unwrap_or_default();
        let checked = check_group_name(&editor.typed, &self.groups, editor.group);
        let live = match &checked {
            Err(GroupNameProblem::Refused(reason)) => Some(reason.clone()),
            _ => None,
        };
        GroupEditorDto {
            id: editor.id,
            revision: editor.revision,
            labels: GroupEditorLabels {
                name: tr!("Name"),
                members: tr!("Members"),
                save: tr!("Save"),
                delete: tr!("Delete group"),
            },
            name: editor.stored_name.clone(),
            members,
            can_save: checked.is_ok(),
            group: editor.group,
            message: live.or_else(|| editor.message.clone()),
        }
    }
}
