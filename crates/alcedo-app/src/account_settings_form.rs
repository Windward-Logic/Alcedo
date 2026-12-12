//! The account page's rules, without GTK: GNOME's `account_settings.rs`
//! subpage (`push_account_subpage` and its helpers) as plain code over what
//! is on screen. The rows start from the saved [`Account`]; an edit changes
//! them; the page is "changed" when a row differs from the saved account
//! (`subpage_is_dirty`); the hero above the rows follows the name, address,
//! chip, colour and photo as they are typed (`refresh_hero_from_rows`); and
//! Save sends core's [`AccountSettingsUpdate`] (`build_settings_update`).
//!
//! Passwords are not held here, only whether their fields were changed from
//! the saved-password placeholder; their text joins the update at Save.

use alcedo_core::{
    Account, AccountSettingsUpdate, AuthMethod, avatar_from_label, sanitize_accent_color,
    sanitize_avatar_text, sanitize_sender_name, username_for_email_change,
};
use alcedo_i18n::tr;

use crate::account_form::{
    field_for_message, port, smtp_port_for_security, smtp_security_for_port,
};
use crate::contract::{AccountFormField, AccountSettingsChange, SmtpSecurityChoice};

/// What GNOME's password rows show for the saved password, which stays in
/// the system's secret store and never reaches the page.
pub const SAVED_PASSWORD_MASK: &str = "********";

/// The account page's rows as the rules see them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountSettingsForm {
    is_password: bool,
    display_name: String,
    email: String,
    sender_name: String,
    /// Already cut down to the chip's two letters or digits.
    chip: String,
    /// `#rrggbb`.
    accent: String,
    /// The photo as it will be saved: the account's, one just picked, or none.
    photo: Vec<u8>,
    username: String,
    imap_host: String,
    imap_port: u32,
    smtp_host: String,
    smtp_port: u32,
    smtp_security: SmtpSecurityChoice,
    split_credentials: bool,
    smtp_username: String,
    password_changed: bool,
    smtp_password_changed: bool,
    /// Once the SMTP user name is typed in, turning the split on no longer
    /// copies the IMAP user name into it.
    smtp_username_touched: bool,
}

/// The typed passwords, at Save. `None` for a field left at the placeholder.
#[derive(Clone, Copy, Debug, Default)]
pub struct TypedPasswords<'a> {
    pub password: Option<&'a str>,
    pub smtp_password: Option<&'a str>,
}

impl AccountSettingsForm {
    /// The rows as GNOME fills them when the page opens, or after a save.
    pub fn from_account(account: &Account) -> Self {
        let is_password = matches!(account.auth, AuthMethod::Password);
        Self {
            is_password,
            display_name: account.display_name.clone(),
            email: account.email.clone(),
            sender_name: account.sender_name.clone(),
            chip: sanitize_avatar_text(&account.avatar_text),
            accent: sanitize_accent_color(&account.accent_color),
            photo: account.avatar_image.clone(),
            username: account.login_name().to_string(),
            imap_host: account.imap_host.clone(),
            imap_port: u32::from(account.imap_port),
            smtp_host: account.smtp_host.clone(),
            smtp_port: u32::from(account.smtp_port),
            smtp_security: security_of(account.smtp_starttls),
            split_credentials: account.uses_split_credentials(),
            // GNOME fills the SMTP user name row for password accounts only.
            smtp_username: if is_password {
                account.smtp_login_name().to_string()
            } else {
                String::new()
            },
            password_changed: false,
            smtp_password_changed: false,
            smtp_username_touched: false,
        }
    }

    /// Take one edit, against the saved `account`. Returns true when a rule
    /// wrote over text the page holds (the chip cut down, the SMTP port
    /// following its security, the IMAP user name copied into the SMTP one):
    /// the page's typed text must give way then.
    pub fn apply(&mut self, account: &Account, change: AccountSettingsChange) -> bool {
        match change {
            AccountSettingsChange::DisplayName { value } => self.display_name = value,
            AccountSettingsChange::Email { value } => self.email = value,
            AccountSettingsChange::SenderName { value } => self.sender_name = value,
            AccountSettingsChange::Chip { value } => {
                self.chip = sanitize_avatar_text(&value);
                return self.chip != value;
            }
            AccountSettingsChange::Accent { color } => {
                // Only a colour; anything else leaves the chip as it was.
                if is_hex_colour(&color) {
                    self.accent = sanitize_accent_color(&color);
                }
            }
            AccountSettingsChange::ClearPhoto => self.photo.clear(),
            AccountSettingsChange::ImapHost { value } if self.hosts_editable() => {
                self.imap_host = value;
            }
            AccountSettingsChange::SmtpHost { value } if self.hosts_editable() => {
                self.smtp_host = value;
            }
            AccountSettingsChange::ImapHost { .. } | AccountSettingsChange::SmtpHost { .. } => {}
            AccountSettingsChange::ImapPort { port } => self.imap_port = port,
            AccountSettingsChange::SmtpPort { port } => {
                self.smtp_port = port;
                if let Some(security) = smtp_security_for_port(port) {
                    self.smtp_security = security;
                }
            }
            AccountSettingsChange::SmtpSecurity { security } => {
                self.smtp_security = security;
                let port = smtp_port_for_security(security, self.smtp_port);
                let rewrote = port != self.smtp_port;
                self.smtp_port = port;
                return rewrote;
            }
            AccountSettingsChange::SplitCredentials { on } => return self.split(account, on),
            AccountSettingsChange::Username { value } => self.username = value,
            AccountSettingsChange::SmtpUsername { value } => {
                self.smtp_username = value;
                self.smtp_username_touched = true;
            }
            AccountSettingsChange::PasswordChanged { changed } => self.password_changed = changed,
            AccountSettingsChange::SmtpPasswordChanged { changed } => {
                self.smtp_password_changed = changed;
            }
        }
        false
    }

    /// "Different SMTP sign-in". Turned on for an account that had none, with
    /// the SMTP user name never typed in, it starts as the IMAP user name.
    fn split(&mut self, account: &Account, on: bool) -> bool {
        if !self.is_password {
            return false;
        }
        self.split_credentials = on;
        let copies = on && !self.smtp_username_touched && !account.uses_split_credentials();
        if copies {
            self.smtp_username = self.username.clone();
        }
        copies
    }

    /// A photo just picked, already cropped.
    pub fn set_photo(&mut self, photo: Vec<u8>) {
        self.photo = photo;
    }

    /// Whether any row differs from the saved `account` (GNOME's
    /// `subpage_is_dirty`).
    pub fn is_changed(&self, account: &Account) -> bool {
        let identity_changed = self.display_name != account.display_name
            || self.email.trim() != account.email
            || sanitize_sender_name(&self.sender_name) != account.sender_name
            || self.chip != sanitize_avatar_text(&account.avatar_text)
            || self.accent != sanitize_accent_color(&account.accent_color)
            || self.photo != account.avatar_image;
        let servers_changed = self.username != account.login_name()
            || self.imap_host != account.imap_host
            || self.imap_port != u32::from(account.imap_port)
            || self.smtp_host != account.smtp_host
            || self.smtp_port != u32::from(account.smtp_port)
            || self.smtp_security != security_of(account.smtp_starttls);
        identity_changed || servers_changed || self.sign_in_changed(account)
    }

    fn sign_in_changed(&self, account: &Account) -> bool {
        if !self.is_password {
            return false;
        }
        let split = self.split_credentials;
        split != account.uses_split_credentials()
            || (split && self.smtp_username != account.smtp_login_name())
            || self.password_changed
            || (split && self.smtp_password_changed)
    }

    /// What Save sends (GNOME's `build_settings_update`), with the typed
    /// passwords of the fields that were changed.
    pub fn update(&self, account: &Account, typed: TypedPasswords<'_>) -> AccountSettingsUpdate {
        let split = self.is_password && self.split_credentials;
        let email = self.email.trim();
        let typed_password = |changed: bool, text: Option<&str>| {
            text.filter(|text| changed && !text.is_empty() && *text != SAVED_PASSWORD_MASK)
                .map(str::to_string)
        };
        AccountSettingsUpdate {
            email: email.to_string(),
            display_name: self.display_name.clone(),
            sender_name: self.sender_name.clone(),
            avatar_text: self.chip.clone(),
            accent_color: self.accent.clone(),
            avatar_image: self.photo.clone(),
            username: username_for_email_change(&self.username, &account.email, email),
            imap_host: self.imap_host.clone(),
            imap_port: port(self.imap_port),
            smtp_host: self.smtp_host.clone(),
            smtp_port: port(self.smtp_port),
            smtp_starttls: self.smtp_security == SmtpSecurityChoice::Starttls,
            password: if self.is_password {
                typed_password(self.password_changed, typed.password)
            } else {
                None
            },
            oauth_tokens: None,
            split_credentials: split,
            smtp_username: if split {
                username_for_email_change(&self.smtp_username, &account.email, email)
            } else {
                String::new()
            },
            smtp_password: if split {
                typed_password(self.smtp_password_changed, typed.smtp_password)
            } else {
                None
            },
        }
    }

    /// The name above the rows: the account name, else the address, else
    /// "Account".
    pub fn hero_name(&self) -> String {
        let name = self.display_name.trim();
        let email = self.email.trim();
        if !name.is_empty() {
            name.to_string()
        } else if !email.is_empty() {
            email.to_string()
        } else {
            tr!("Account")
        }
    }

    /// The chip's letters: the typed ones, else made from the hero's name.
    pub fn hero_chip(&self) -> String {
        if self.chip.is_empty() {
            avatar_from_label(&self.hero_name())
        } else {
            self.chip.clone()
        }
    }

    /// The name the "Save changes?" question gives the account (GNOME's
    /// `account_edit_label`).
    pub fn question_name(&self, account: &Account) -> String {
        let name = self.display_name.trim();
        let email = self.email.trim();
        if !name.is_empty() {
            name.to_string()
        } else if !email.is_empty() {
            email.to_string()
        } else {
            account.label().to_string()
        }
    }

    /// The IMAP and SMTP hosts of a browser sign-in account are the
    /// provider's and cannot be changed (GNOME greys them out).
    pub fn hosts_editable(&self) -> bool {
        self.is_password
    }

    pub fn is_password(&self) -> bool {
        self.is_password
    }

    pub fn display_name(&self) -> &str {
        &self.display_name
    }

    pub fn email(&self) -> &str {
        &self.email
    }

    pub fn sender_name(&self) -> &str {
        &self.sender_name
    }

    pub fn chip(&self) -> &str {
        &self.chip
    }

    pub fn accent(&self) -> &str {
        &self.accent
    }

    pub fn photo(&self) -> &[u8] {
        &self.photo
    }

    pub fn username(&self) -> &str {
        &self.username
    }

    pub fn imap_host(&self) -> &str {
        &self.imap_host
    }

    pub fn imap_port(&self) -> u32 {
        self.imap_port
    }

    pub fn smtp_host(&self) -> &str {
        &self.smtp_host
    }

    pub fn smtp_port(&self) -> u32 {
        self.smtp_port
    }

    pub fn smtp_security(&self) -> SmtpSecurityChoice {
        self.smtp_security
    }

    pub fn split_credentials(&self) -> bool {
        self.is_password && self.split_credentials
    }

    pub fn smtp_username(&self) -> &str {
        &self.smtp_username
    }

    pub fn password_changed(&self) -> bool {
        self.password_changed
    }

    pub fn smtp_password_changed(&self) -> bool {
        self.smtp_password_changed
    }

    /// "Username", or "IMAP username" with a different SMTP sign-in (GNOME's
    /// `apply_credential_mode`).
    pub fn username_label(&self) -> String {
        if self.split_credentials() {
            tr!("IMAP username")
        } else {
            tr!("Username")
        }
    }

    pub fn password_label(&self) -> String {
        if self.split_credentials() {
            tr!("IMAP password")
        } else {
            tr!("Password")
        }
    }

    /// The Authentication group's words for a password account.
    pub fn authentication_detail(&self) -> Option<String> {
        if !self.is_password {
            return None;
        }
        Some(if self.split_credentials() {
            tr!(
                "Each saved password appears as dots. Replace the dots only to change that password. Mail filters keep using the incoming sign-in."
            )
        } else {
            tr!("The saved password appears as dots. Replace the dots only to change it.")
        })
    }
}

/// The row a Save refusal marks (GNOME's `apply_subpage_validation_error`):
/// the add dialog's rows, plus the hosts a browser sign-in account must keep.
pub fn settings_field_for_message(message: &str) -> Option<AccountFormField> {
    match message {
        "IMAP host must match the OAuth provider" => Some(AccountFormField::ImapHost),
        "SMTP host must match the OAuth provider" => Some(AccountFormField::SmtpHost),
        "Email is required"
        | "Email must contain @"
        | "Email is invalid"
        | "IMAP host is required"
        | "SMTP host is required"
        | "IMAP port must be between 1 and 65535"
        | "SMTP port must be between 1 and 65535" => field_for_message(message),
        _ => None,
    }
}

/// `#rgb` or `#rrggbb`, with or without the `#`.
fn is_hex_colour(text: &str) -> bool {
    let hex = text.trim();
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    matches!(hex.len(), 3 | 6) && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

fn security_of(starttls: bool) -> SmtpSecurityChoice {
    if starttls {
        SmtpSecurityChoice::Starttls
    } else {
        SmtpSecurityChoice::ImplicitTls
    }
}

#[cfg(test)]
mod tests;
