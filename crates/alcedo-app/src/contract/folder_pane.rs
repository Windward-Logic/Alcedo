//! The folder pane beyond its trees: the account switcher (picker layout),
//! which accounts the stacked layout shows and the "Hidden Accounts (n)"
//! area, the divider's limits, and an account's "Folders" group.

use alcedo_core::AccountId;
use serde::{Deserialize, Serialize};

use super::FolderNodeDto;

/// What the folder pane draws besides its trees. Rust decides which accounts
/// have a heading, in which order, and which are hidden; the page draws them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FolderPaneDto {
    /// The stacked layout's account headings, in the saved order, without
    /// the hidden accounts.
    #[cfg_attr(feature = "ts", ts(type = "Array<string>"))]
    pub shown: Vec<AccountId>,
    /// The "Hidden Accounts (n)" area under them; `None` while no account
    /// is hidden.
    pub hidden: Option<HiddenAccountsDto>,
    /// How far the divider goes (GNOME's 180 to 560 pixels). The width
    /// itself is `settings.folder_pane_width`; Rust clamps what a drag sends.
    pub min_width: u32,
    pub max_width: u32,
}

/// GNOME's "Hidden Accounts (n)" row and the accounts it holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct HiddenAccountsDto {
    pub label: String,
    /// What a click on the row does.
    pub tooltip: String,
    /// In the saved order.
    #[cfg_attr(feature = "ts", ts(type = "Array<string>"))]
    pub accounts: Vec<AccountId>,
    /// The accounts show under the row.
    pub expanded: bool,
    /// Unread in their inboxes, shown on the row while it is closed.
    pub unread: u32,
}

/// GNOME's "Folders" group: the account's own (user-created) folders, after
/// its system folders.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PersonalFoldersDto {
    pub label: String,
    /// What a click on the row does.
    pub tooltip: String,
    pub expanded: bool,
    /// Unread in every folder of the group, shown while it is closed.
    pub unread: u32,
    /// The group's folders in tree order; `depth` counts from the group.
    pub nodes: Vec<FolderNodeDto>,
}

/// The account switcher at the top of the folder pane. Rust decides whether
/// the pane uses it at all (`Snapshot.account_picker` is `None` in the
/// stacked layout) and which account is the current one; the rows and unread
/// counts come from the snapshot's accounts and unread slots.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AccountPickerDto {
    /// The account whose folders the pane shows; `None` while there is no
    /// account.
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub current: Option<AccountId>,
    /// The second line of the button: the account count, or a sign-in problem.
    pub caption: Option<SwitcherCaptionDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SwitcherCaptionDto {
    pub text: String,
    /// An account needs the person to sign in, so the line is coloured.
    pub needs_attention: bool,
}
