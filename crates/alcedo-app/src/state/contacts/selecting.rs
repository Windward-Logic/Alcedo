//! Select mode (GNOME's Select button, check boxes and selection bar).
//!
//! - Select opens on the list (an editor closes), the button reads Cancel,
//!   the title reads "{n} selected", and every row has a check box in place
//!   of its trash button.
//! - Only contacts the rows show can be ticked, and a change of search,
//!   filter or book un-ticks those that left the rows: "{n} selected" and
//!   what Delete removes always agree with what is on screen. (GNOME keeps
//!   hidden contacts ticked; deleting what you cannot see is the risk this
//!   avoids.)
//! - Delete asks one question for all; accepting deletes through the same
//!   path as a row's trash and stays in select mode with nothing ticked, as
//!   GNOME does.

use std::collections::HashSet;

use alcedo_core::ContactId;
use alcedo_i18n::{ntr, tr};

use super::{Asked, ContactsScreen, ask, pane_open};
use crate::contract::ContactSelectionDto;
use crate::state::{AppState, IntentError};

/// Select on or off. Off un-ticks everything. On with nothing shown does
/// nothing: the button is off then.
pub(super) fn set(state: &mut AppState, on: bool) -> Result<(), IntentError> {
    pane_open(state)?;
    let screen = &mut state.contacts_screen;
    if on {
        if screen.rows.rows.is_empty() {
            return Ok(());
        }
        screen.editor = None;
        screen.group_editor = None;
    } else {
        screen.selected.clear();
    }
    screen.selecting = on;
    Ok(())
}

/// A row's check box (or the row itself, in select mode).
pub(super) fn toggle(state: &mut AppState, contact: ContactId) -> Result<(), IntentError> {
    pane_open(state)?;
    let screen = &mut state.contacts_screen;
    if !screen.selecting || !screen.rows.rows.iter().any(|row| row.id == contact) {
        return Err(IntentError::UnknownContact);
    }
    if !screen.selected.remove(&contact) {
        screen.selected.insert(contact);
    }
    Ok(())
}

/// "Select All": every contact the search and the filter show.
pub(super) fn select_all(state: &mut AppState) -> Result<(), IntentError> {
    pane_open(state)?;
    let screen = &mut state.contacts_screen;
    if !screen.selecting {
        return Err(IntentError::UnknownContact);
    }
    screen.selected = screen.rows.rows.iter().map(|row| row.id).collect();
    Ok(())
}

/// The bar's Delete: one question for the contacts ticked, in list order.
/// Nothing ticked: nothing (the button is off).
pub(super) fn ask_delete(state: &mut AppState) -> Result<(), IntentError> {
    pane_open(state)?;
    let screen = &state.contacts_screen;
    if !screen.selecting {
        return Err(IntentError::UnknownContact);
    }
    let ids: Vec<ContactId> = screen
        .rows
        .rows
        .iter()
        .map(|row| row.id)
        .filter(|id| screen.selected.contains(id))
        .collect();
    if ids.is_empty() {
        return Ok(());
    }
    ask(state, Asked::DeleteContacts(ids));
    Ok(())
}

/// The rows were built again: what is ticked must still be shown.
/// O(rows + ticked).
pub(super) fn keep_shown(screen: &mut ContactsScreen) {
    if screen.selected.is_empty() {
        return;
    }
    let shown: HashSet<ContactId> = screen.rows.rows.iter().map(|row| row.id).collect();
    screen.selected.retain(|id| shown.contains(id));
}

/// The pane's title: "Contacts", or "{n} selected".
pub(super) fn title(screen: &ContactsScreen) -> String {
    if screen.selecting {
        ntr!("{n} selected", "{n} selected", screen.selected.len())
    } else {
        tr!("Contacts")
    }
}

/// The bar's state, in select mode only.
pub(super) fn bar(screen: &ContactsScreen) -> Option<ContactSelectionDto> {
    screen.selecting.then_some(ContactSelectionDto {
        can_delete: !screen.selected.is_empty(),
        can_select_all: screen.selected.len() < screen.rows.rows.len(),
    })
}

/// The ticked contacts in a fixed order, for the patch.
pub(super) fn ticked(screen: &ContactsScreen) -> Vec<ContactId> {
    let mut ids: Vec<ContactId> = screen.selected.iter().copied().collect();
    ids.sort_unstable();
    ids
}
