//! The add-account dialog: what it shows, the changes it sends while the
//! person types, and the form it sends with Add. The typed passwords cross
//! from the webview to Rust only, inside [`FormSecret`].

use std::fmt;

use alcedo_core::OAuthProvider;
use serde::{Deserialize, Serialize};

/// A password as typed in the dialog. It can be read in from the webview but
/// never written back out: it has no `Serialize`, and its `Debug` prints
/// `<redacted>`, so neither a reply, a patch nor a log line can carry it.
#[derive(Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct FormSecret(String);

impl FormSecret {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The text, for the engine command and nothing else.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Hand the text on to an engine command, still redacted.
    pub fn into_secret(self) -> alcedo_core::SecretText {
        alcedo_core::SecretText::from(self.0)
    }
}

impl fmt::Debug for FormSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

/// The Provider row, in GNOME's order (`alcedo_core::mail_provider_labels`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum MailProviderChoice {
    Google,
    Microsoft,
    Yahoo,
    Other,
}

impl MailProviderChoice {
    pub const ALL: [Self; 4] = [Self::Google, Self::Microsoft, Self::Yahoo, Self::Other];

    /// The provider whose accounts sign in in the browser, if this is one.
    pub fn browser_sign_in(self) -> Option<OAuthProvider> {
        match self {
            Self::Google => Some(OAuthProvider::Google),
            Self::Microsoft => Some(OAuthProvider::Microsoft),
            Self::Yahoo | Self::Other => None,
        }
    }
}

/// The SMTP security row, implicit TLS first (GNOME's combo order).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SmtpSecurityChoice {
    ImplicitTls,
    Starttls,
}

/// Everything typed in the dialog, sent with Add.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AccountForm {
    pub email: String,
    /// The account name; empty: one is made from the address.
    pub name: String,
    pub provider: MailProviderChoice,
    /// The login name; empty: the address.
    pub username: String,
    #[serde(skip_serializing)]
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub password: FormSecret,
    /// "Different SMTP sign-in".
    pub split_credentials: bool,
    pub smtp_username: String,
    #[serde(skip_serializing)]
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub smtp_password: FormSecret,
    pub imap_host: String,
    /// As typed; anything outside 1–65535 is refused by core's check.
    pub imap_port: u32,
    pub smtp_host: String,
    pub smtp_port: u32,
    pub smtp_security: SmtpSecurityChoice,
}

/// One change in the dialog, sent as it happens. Passwords are not sent here,
/// only whether their field holds something (Add needs that).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "field", rename_all = "snake_case")]
pub enum AccountFormChange {
    Email { value: String },
    Provider { provider: MailProviderChoice },
    SplitCredentials { on: bool },
    ServersExpanded { on: bool },
    ImapHost { value: String },
    ImapPort { port: u32 },
    SmtpHost { value: String },
    SmtpPort { port: u32 },
    SmtpSecurity { security: SmtpSecurityChoice },
    PasswordFilled { filled: bool },
    SmtpPasswordFilled { filled: bool },
}

/// A row the dialog marks as wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum AccountFormField {
    Email,
    Password,
    SmtpPassword,
    Provider,
    ImapHost,
    ImapPort,
    SmtpHost,
    SmtpPort,
}

/// The add-account dialog on screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AddAccountDto {
    /// Grows with each opening; the front end keeps what is typed per id.
    pub id: u32,
    /// Grows each time Rust rewrites the server rows (the address's preset,
    /// the SMTP port following the security). The typed host and port text
    /// gives way to `imap_host`, `imap_port`, `smtp_host` and `smtp_port` then.
    pub revision: u32,
    pub labels: AddAccountLabels,
    pub provider: MailProviderChoice,
    pub providers: Vec<ProviderOptionDto>,
    /// Google or Microsoft: no password, user name or server rows; the
    /// browser sign-in row instead.
    pub is_browser_sign_in: bool,
    pub split_credentials: bool,
    pub servers_expanded: bool,
    pub imap_host: String,
    pub imap_port: u32,
    pub smtp_host: String,
    pub smtp_port: u32,
    pub smtp_security: SmtpSecurityChoice,
    pub securities: Vec<SecurityOptionDto>,
    pub can_add: bool,
    /// The browser sign-in Add started is waiting (GNOME's spinner).
    pub waiting_for_browser: bool,
    /// The row marked as wrong by the last Add.
    pub error_field: Option<AccountFormField>,
    /// The dialog's own toast (GNOME shows the refusals there).
    pub toast: Option<DialogToastDto>,
}

/// The dialog's words, in the user's language.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AddAccountLabels {
    pub title: String,
    pub cancel: String,
    pub add: String,
    pub close: String,
    pub email: String,
    pub name: String,
    pub provider: String,
    /// "Username", or "IMAP username" with a different SMTP sign-in.
    pub username: String,
    /// "Password", "App password" (Yahoo), "IMAP password"…
    pub password: String,
    pub show_password: String,
    pub split: String,
    pub split_detail: String,
    pub smtp_username: String,
    pub smtp_password: String,
    pub servers: String,
    pub servers_detail: String,
    pub imap_host: String,
    pub imap_port: String,
    pub smtp_host: String,
    pub smtp_port: String,
    pub smtp_security: String,
    pub browser: String,
    pub browser_detail: String,
    pub waiting: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ProviderOptionDto {
    pub provider: MailProviderChoice,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SecurityOptionDto {
    pub security: SmtpSecurityChoice,
    pub label: String,
}

/// A short message inside the dialog. A new `number` is a new toast, even
/// with the same words (the same refusal twice shows twice).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DialogToastDto {
    pub number: u32,
    pub text: String,
}
