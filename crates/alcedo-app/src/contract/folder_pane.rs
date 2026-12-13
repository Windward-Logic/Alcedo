//! The folder pane's account switcher (picker mode). The stacked layout needs
//! nothing from here: it draws the accounts and folder trees the snapshot
//! already holds. 5.11b adds the account order, hidden accounts and the
//! "Folders" group in this file.

use alcedo_core::AccountId;
use serde::{Deserialize, Serialize};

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
