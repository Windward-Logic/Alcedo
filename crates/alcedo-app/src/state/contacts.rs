//! The address book on screen: GNOME's Contacts pane, which takes the place
//! of the mail (`ContentPane::Contacts`), its editors and the reader's
//! sender popover.
//!
//! - "Contacts" opens the pane and closes Preferences, as GNOME's
//!   `OpenContacts` does; Back shows the mail again.
//! - The engine's `ContactsChanged` is the address book's only source; it
//!   arrives here ([`contacts_changed`]) and feeds autocomplete, search and
//!   the palette as before.
//! - Every other action answers [`IntentError::NotYet`] until 5.9 and 5.10
//!   build it.
//!
//! The pane is redrawn after every event and intent ([`refresh`]); a patch
//! goes out only when what it shows changed.

use alcedo_core::{Contact, ContactGroup};
use alcedo_i18n::tr;

use super::account_page::Leave;
use super::{AppState, IntentError, Outcome, preferences};
use crate::contract::{ContactsAction, ContactsDto, ContactsPaneDto, PatchKind};

#[derive(Debug, Default)]
pub(super) struct ContactsScreen {
    /// Number of the last pane opened.
    last: u32,
    /// The open pane's number.
    pane: Option<u32>,
    /// What was last sent.
    shown: ContactsDto,
}

pub(super) fn act(
    state: &mut AppState,
    action: ContactsAction,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    match action {
        ContactsAction::Open => open(state, out),
        ContactsAction::Close => close(state),
        _ => {
            return Err(IntentError::NotYet {
                what: "this Contacts action",
            });
        }
    }
    Ok(())
}

/// The pane, in place of the mail; an open one stays as it is.
fn open(state: &mut AppState, out: &mut Outcome) {
    if preferences::is_open(state) {
        // A changed account page asks first, as when the window is closed.
        preferences::leave(state, Leave::Close, out);
    }
    let screen = &mut state.contacts_screen;
    if screen.pane.is_none() {
        screen.last = screen.last.wrapping_add(1);
        screen.pane = Some(screen.last);
        tracing::info!(pane = screen.last, "contacts opened");
    }
}

fn close(state: &mut AppState) {
    if state.contacts_screen.pane.take().is_some() {
        tracing::info!("contacts closed");
    }
}

/// The engine's address book, new or changed.
pub(super) fn contacts_changed(
    state: &mut AppState,
    contacts: Vec<Contact>,
    groups: Vec<ContactGroup>,
) {
    state.contacts = contacts;
    state.groups = groups;
}

/// Send the pane if what it shows changed.
pub(super) fn refresh(state: &mut AppState, out: &mut Outcome) {
    let dto = state.contacts_dto();
    if state.contacts_screen.shown == dto {
        return;
    }
    state.contacts_screen.shown = dto.clone();
    out.patch(PatchKind::Contacts {
        contacts: Box::new(dto),
    });
}

impl AppState {
    pub(super) fn contacts_dto(&self) -> ContactsDto {
        ContactsDto {
            pane: self.contacts_screen.pane.map(|id| ContactsPaneDto {
                id,
                title: tr!("Contacts"),
                back: tr!("Back"),
            }),
        }
    }
}
