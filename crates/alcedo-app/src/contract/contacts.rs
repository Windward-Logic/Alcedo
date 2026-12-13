//! The address book on screen: GNOME's Contacts pane (list, search, filter,
//! select mode), the contact and group editors pushed over it, and the
//! reader's sender popover. Everything the page sends about contacts is one
//! [`ContactsAction`] inside `Intent::Contacts`; everything it shows is in
//! [`ContactsDto`]. Tasks 5.9 and 5.10 grow both here.
//!
//! No type here is logged: contact names and addresses are personal data.

use alcedo_core::{ContactId, GroupId};
use serde::{Deserialize, Serialize};

/// One action on the address book.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ContactsAction {
    /// "Contacts" (main menu, rail, "Open Contacts" in Preferences): the pane
    /// takes the place of the mail; Preferences closes, as in GNOME.
    Open,
    /// The pane's Back button: the mail again.
    Close,
    /// The search field's text (name, email, nickname, group name).
    Search {
        query: String,
    },
    /// The "Show" filter.
    Filter {
        filter: ContactFilterChoice,
    },
    /// A contact row, or "Add contact" (`None`): the contact editor.
    OpenContact {
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        contact: Option<ContactId>,
    },
    /// Something typed in the contact editor `editor`.
    EditContact {
        editor: u32,
        change: ContactEditorChange,
    },
    /// Save in the contact editor; only when the address parses.
    SaveContact {
        editor: u32,
    },
    /// The editor's Back button.
    CloseContact {
        editor: u32,
    },
    /// A row's trash button or the editor's Delete: asks first.
    DeleteContacts {
        #[cfg_attr(feature = "ts", ts(type = "Array<number>"))]
        contacts: Vec<ContactId>,
    },
    /// The answer to the pane's question `question` (a delete).
    AnswerQuestion {
        question: u32,
        accept: bool,
    },
    /// "Save to contacts" for an Unapproved contact.
    PromoteContact {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        contact: ContactId,
    },
    /// A group row, or "Add group" (`None`): the group editor.
    OpenGroup {
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        group: Option<GroupId>,
    },
    /// The group editor's name field.
    EditGroupName {
        editor: u32,
        name: String,
    },
    SaveGroup {
        editor: u32,
    },
    CloseGroup {
        editor: u32,
    },
    /// The group editor's Delete: asks first; its contacts stay.
    DeleteGroup {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        group: GroupId,
    },
    /// The Select button, or Escape in select mode.
    SetSelecting {
        on: bool,
    },
    /// A row's check box in select mode.
    ToggleSelected {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        contact: ContactId,
    },
    /// "Select All": every contact the filter and search show.
    SelectAll,
    /// The selection bar's Delete: one question for all.
    DeleteSelected,
    /// The sender popover's "View contact": the pane at that contact.
    ViewSender {
        email: String,
    },
    /// The sender popover's "Add to Contacts" (the add dialog).
    AddSender {
        email: String,
        name: String,
    },
    /// The "Load remote images" switch, in the popover or the editor.
    SetSenderRemoteImages {
        email: String,
        allow: bool,
    },
}

/// The "Show" filter of the pane (GNOME's `ContactFilter`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ContactFilterChoice {
    All,
    Approved,
    Unapproved,
    Blocked,
    /// One user group.
    Group {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        group: GroupId,
    },
}

/// One field typed in the contact editor, sent as it changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "field", rename_all = "snake_case")]
pub enum ContactEditorChange {
    Name { value: String },
    Email { value: String },
    Nickname { value: String },
    Organization { value: String },
    Notes { value: String },
}

/// The address book's part of the screen. Empty while none of it is shown.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ContactsDto {
    /// The Contacts pane, while it is open in place of the mail.
    pub pane: Option<ContactsPaneDto>,
}

/// The Contacts pane (GNOME's `ContentPane::Contacts`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ContactsPaneDto {
    /// Grows with each opening.
    pub id: u32,
    pub title: String,
    /// The Back button's name.
    pub back: String,
}
