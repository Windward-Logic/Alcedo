//! The Preferences window (only its Accounts tab so far) and the account page
//! inside it: what they show and what the page sends. No type here holds a
//! password, a token or a photo's bytes: the photo is served by address, and
//! typed passwords cross from the webview to Rust only, inside
//! [`FormSecret`], when Save is pressed.

use alcedo_core::AccountId;
use serde::{Deserialize, Serialize};

use super::accounts::{AccountFormField, DialogToastDto, FormSecret, SmtpSecurityChoice};
use super::dto::ConfirmDto;

/// A tab of the Preferences window. Phase 5 adds the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PreferencesTab {
    Accounts,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PreferencesTabDto {
    pub tab: PreferencesTab,
    pub label: String,
}

/// The Preferences window, while it is open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PreferencesDto {
    /// Grows with each opening.
    pub id: u32,
    pub labels: PreferencesLabels,
    /// The tabs there are. With one, the window shows no tab bar, as a
    /// libadwaita preferences dialog with one page.
    pub tabs: Vec<PreferencesTabDto>,
    pub tab: PreferencesTab,
    /// The Accounts tab's list.
    pub accounts: Vec<AccountRowDto>,
    /// The account page, when one is open over the list.
    pub page: Option<AccountSettingsDto>,
    /// "Save changes to …?", asked before leaving a changed account page.
    pub question: Option<ConfirmDto>,
    /// The window's own toast.
    pub toast: Option<DialogToastDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PreferencesLabels {
    pub title: String,
    pub close: String,
    pub back: String,
    pub accounts: String,
    /// Under "Accounts" while there is none.
    pub accounts_detail: Option<String>,
    pub add_account: String,
}

/// An account chip: letters on a colour, or a photo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AccountChipDto {
    pub text: String,
    /// CSS colour behind the letters.
    pub accent: String,
    /// Where the photo is served, when there is one. A new photo gets a new
    /// address.
    pub photo_url: Option<String>,
}

/// One account in the Accounts tab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AccountRowDto {
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub account: AccountId,
    pub title: String,
    /// The address, or "Sign-in required".
    pub subtitle: String,
    pub needs_sign_in: bool,
    pub chip: AccountChipDto,
}

/// The account page (GNOME's account subpage).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AccountSettingsDto {
    /// Grows with each page opened; the page keeps what is typed per id.
    pub id: u32,
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub account: AccountId,
    /// Grows each time Rust writes over a row the page holds as typed (the
    /// chip cut down, the SMTP port following its security). The typed text
    /// gives way to the values below then; passwords stay.
    pub revision: u32,
    /// Grows each time the page goes back to the saved account (after Save,
    /// or a new sign-in). Everything typed gives way then, the passwords
    /// back to the placeholder.
    pub resets: u32,
    /// The account's saved name, the page's title.
    pub title: String,
    pub labels: AccountSettingsLabels,
    pub hero_name: String,
    pub hero_email: String,
    pub hero_chip: AccountChipDto,
    pub display_name: String,
    pub email: String,
    pub sender_name: String,
    pub chip: String,
    /// `#rrggbb`.
    pub accent: String,
    pub has_photo: bool,
    pub sign_in_method: String,
    /// Google or Microsoft: "Sign in again" instead of the password rows.
    pub is_browser_sign_in: bool,
    /// The provider's servers cannot be changed for a browser sign-in.
    pub hosts_editable: bool,
    pub imap_host: String,
    pub imap_port: u32,
    pub smtp_host: String,
    pub smtp_port: u32,
    pub smtp_security: SmtpSecurityChoice,
    pub split_credentials: bool,
    pub username: String,
    pub smtp_username: String,
    /// Whether the page told Rust a password field was changed.
    pub password_changed: bool,
    pub smtp_password_changed: bool,
    /// "Sign in again" is waiting for the browser.
    pub signing_in: bool,
    pub can_save: bool,
    /// The row the last Save refusal marked.
    pub error_field: Option<AccountFormField>,
}

/// The page's words, in the user's language.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AccountSettingsLabels {
    pub identity: String,
    pub identity_detail: String,
    pub display_name: String,
    pub email: String,
    pub sender_name: String,
    pub chip: String,
    pub background: String,
    pub background_detail: String,
    pub chip_color: String,
    pub custom_color: String,
    pub photo: String,
    /// "None" or "Cropped to a circle".
    pub photo_detail: String,
    pub remove_photo: String,
    pub sign_in_method: String,
    pub incoming: String,
    pub imap_host: String,
    pub imap_port: String,
    pub outgoing: String,
    pub smtp_host: String,
    pub smtp_port: String,
    pub smtp_security: String,
    pub smtp_security_detail: String,
    pub securities: Vec<SettingsSecurityOptionDto>,
    pub authentication: String,
    pub authentication_detail: Option<String>,
    pub split: String,
    pub split_detail: String,
    pub username: String,
    pub password: String,
    pub smtp_username: String,
    pub smtp_password: String,
    pub show_password: String,
    /// What a password row shows for the saved password.
    pub password_mask: String,
    pub sign_in_again: String,
    pub sign_in_again_detail: String,
    pub save: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SettingsSecurityOptionDto {
    pub security: SmtpSecurityChoice,
    pub label: String,
}

/// One edit on the account page, sent as it happens. Passwords are not sent
/// here, only whether their field now differs from the placeholder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "field", rename_all = "snake_case")]
pub enum AccountSettingsChange {
    DisplayName { value: String },
    Email { value: String },
    SenderName { value: String },
    Chip { value: String },
    Accent { color: String },
    ClearPhoto,
    ImapHost { value: String },
    ImapPort { port: u32 },
    SmtpHost { value: String },
    SmtpPort { port: u32 },
    SmtpSecurity { security: SmtpSecurityChoice },
    SplitCredentials { on: bool },
    Username { value: String },
    SmtpUsername { value: String },
    PasswordChanged { changed: bool },
    SmtpPasswordChanged { changed: bool },
}

/// The passwords typed on the page, sent with Save. A field left at the
/// placeholder is `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AccountPasswords {
    #[serde(skip_serializing)]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub password: Option<FormSecret>,
    #[serde(skip_serializing)]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub smtp_password: Option<FormSecret>,
}

/// The answer to "Save changes to …?".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum LeaveAnswer {
    Cancel,
    Discard,
    Save,
}
