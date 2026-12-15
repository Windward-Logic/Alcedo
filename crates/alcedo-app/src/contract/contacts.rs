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
    /// An address of the open message was clicked: its popover (GNOME's
    /// `show_address_popover`). Only the message's own addresses open one.
    OpenSender {
        email: String,
    },
    /// The popover closed (Escape, a click elsewhere, or one of its buttons).
    CloseSender,
    /// The popover's copy button: the address goes on the clipboard.
    CopySenderEmail,
    /// The sender popover's "View contact": the pane at that contact. Also
    /// "Add to Contacts" for an address stored as Unapproved or Blocked,
    /// which opens that contact rather than adding it twice.
    ViewSender {
        email: String,
    },
    /// The sender popover's "Add to Contacts": the add dialog, with the name
    /// the message gives.
    AddSender {
        email: String,
    },
    /// The add dialog's Add, with the name as typed.
    SaveSender {
        dialog: u32,
        name: String,
    },
    /// The add dialog's Cancel or Escape.
    CloseAddSender {
        dialog: u32,
    },
    /// "Always load remote images" / "Stop loading remote images" in the
    /// popover, or the editor's "Load remote images" switch. Only the
    /// popover's address or the editor's own.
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
    // Boxed, as the Snapshot's other big parts: a test fixture holds a
    // dozen Snapshots, and the debug stack overflowed reading them inline.
    /// The Contacts pane, while it is open in place of the mail.
    pub pane: Option<Box<ContactsPaneDto>>,
    /// The popover of an address in the reader.
    #[serde(default)]
    pub sender: Option<Box<SenderPopoverDto>>,
    /// "Add contact" from that popover.
    #[serde(default)]
    pub add_sender: Option<Box<AddSenderDto>>,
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
    pub labels: ContactsPaneLabels,
    /// The search field's text.
    pub query: String,
    /// The "Show" filter's choices, in GNOME's order.
    pub filters: Vec<ContactFilterOptionDto>,
    /// Index of the chosen filter in `filters`.
    pub filter: u32,
    /// The contacts the search and the filter show, in the book's order.
    pub rows: Vec<ContactRowDto>,
    /// The list's line when it is empty.
    pub empty: Option<String>,
    pub groups: Vec<GroupRowDto>,
    /// The contact editor pushed over the list.
    pub editor: Option<ContactEditorDto>,
    /// The group editor pushed over the list.
    pub group_editor: Option<GroupEditorDto>,
    /// Select is on: the Select button reads Cancel, and there is nothing to
    /// select until some contact is shown.
    pub select_enabled: bool,
    /// Select mode: its bar's state. `None` outside select mode.
    pub selection: Option<ContactSelectionDto>,
    /// The contacts ticked, in no order; every one is in `rows`. Kept out of
    /// the rows, which are sent whole only when the book, the search or the
    /// filter changes.
    #[cfg_attr(feature = "ts", ts(type = "Array<number>"))]
    pub selected: Vec<ContactId>,
    /// "Delete contact?", while it is asked.
    pub question: Option<crate::contract::ConfirmDto>,
}

/// The pane's fixed words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ContactsPaneLabels {
    pub help: String,
    pub select: String,
    pub select_tooltip: String,
    pub search: String,
    pub show: String,
    pub contacts: String,
    pub groups: String,
    pub add: String,
    pub add_contact: String,
    pub add_group: String,
    /// A row's trash button.
    pub delete_contact: String,
    /// The Select button while selecting, and its tooltip.
    pub cancel_selection: String,
    pub cancel_selection_tooltip: String,
    pub select_all: String,
    /// The selection bar's trash button.
    pub delete_selected: String,
}

/// Select mode's bar (GNOME's `alcedo-selection-bar`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ContactSelectionDto {
    /// Something is ticked: Delete is on.
    pub can_delete: bool,
    /// Some shown contact is not ticked: Select All is on.
    pub can_select_all: bool,
}

/// One choice of the "Show" filter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ContactFilterOptionDto {
    pub label: String,
    pub filter: ContactFilterChoice,
}

/// One contact in the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ContactRowDto {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub id: ContactId,
    /// The name, or the address.
    pub title: String,
    /// The address and groups, "Unapproved," or "Blocked," first.
    pub subtitle: String,
    /// The avatar's letters and colour (1 to 14, libadwaita's).
    pub initials: String,
    pub colour: u8,
}

/// One group in the Groups list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct GroupRowDto {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub id: GroupId,
    pub name: String,
    /// "{n} members".
    pub subtitle: String,
}

/// The contact editor (GNOME's `push_contact_editor`). The page keeps what
/// is typed and sends each change; `values` are where it starts, and change
/// only with `revision` (after a save, to what was stored).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ContactEditorDto {
    pub id: u32,
    pub revision: u32,
    pub labels: ContactEditorLabels,
    pub values: ContactEditorValues,
    /// The Email field does not hold an address: it is marked, Save is off.
    pub email_error: bool,
    /// Save is on: something changed and the address parses.
    pub can_save: bool,
    /// The stored contact (Delete is shown), or `None` for a new one.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub contact: Option<ContactId>,
    /// Why the last Save was refused.
    pub message: Option<String>,
    /// The "Load remote images" switch, for the address typed.
    pub remote_images: bool,
    /// The switch works only for an address.
    pub remote_images_enabled: bool,
    /// An Unapproved contact: "Save to contacts" is offered.
    pub can_promote: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ContactEditorLabels {
    pub name: String,
    pub email: String,
    pub nickname: String,
    pub organization: String,
    pub notes: String,
    pub remote_images: String,
    pub remote_images_detail: String,
    pub save: String,
    pub delete: String,
    /// "Save to contacts" (an Unapproved contact becomes Approved).
    pub promote: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ContactEditorValues {
    pub name: String,
    pub email: String,
    pub nickname: String,
    pub organization: String,
    pub notes: String,
}

/// The group editor (GNOME's `push_group_editor`). The page keeps the name
/// being typed and sends each change; Rust says whether Save is on and why a
/// name is refused. Members are shown, not edited (plan decision 13).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct GroupEditorDto {
    pub id: u32,
    pub revision: u32,
    pub labels: GroupEditorLabels,
    /// The name the editor starts from; changes only with `revision`.
    pub name: String,
    /// The members' names (or addresses), as the book has them now.
    pub members: Vec<String>,
    /// The name typed is one a group may have.
    pub can_save: bool,
    /// The stored group (Delete is shown), or `None` for a new one.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub group: Option<GroupId>,
    /// Why the name typed, or the last Save, is refused.
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct GroupEditorLabels {
    pub name: String,
    pub members: String,
    pub save: String,
    pub delete: String,
}

/// The popover of an address in the reader (GNOME's `show_address_popover`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SenderPopoverDto {
    pub id: u32,
    /// The name, or the address.
    pub heading: String,
    pub email: String,
    pub copy: String,
    pub send: String,
    /// "Always load remote images" or "Stop loading remote images".
    pub remote_images: String,
    /// What the remote-images button sets.
    pub allow_remote_images: bool,
    /// "View contact" or "Add to Contacts".
    pub contact: String,
    /// The contact button opens a stored contact (`ViewSender`) rather than
    /// the add dialog (`AddSender`).
    pub opens_contact: bool,
    /// Extensions' buttons for the address; each runs its `action` with
    /// `RunAction`.
    pub extension_actions: Vec<super::MenuItemDto>,
}

/// "Add contact" from the sender popover (GNOME's `prompt_add_contact`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AddSenderDto {
    pub id: u32,
    pub title: String,
    pub name_label: String,
    pub email_label: String,
    /// The name the message gives, where typing starts.
    pub name: String,
    /// Shown, not editable.
    pub email: String,
    pub cancel: String,
    pub add: String,
}
