//! The add-account dialog's rules, without GTK: GNOME's `add_account.rs`
//! signal handlers as plain code over what is on screen. The address's preset
//! fills the server rows and picks the provider (the person's own pick wins);
//! a preset the address no longer has is taken back; the SMTP port and its
//! security follow each other; which rows show, what they are called, and
//! when Add may be pressed. Passwords are not held here, only whether their
//! fields hold something.

use alcedo_core::{
    Account, AccountDraft, AuthMethod, OAuthProvider, mail_provider_labels, smtp_security_labels,
};
use alcedo_i18n::tr;

use crate::account_drafts::account_identity;
use crate::contract::{
    AccountForm, AccountFormChange, AccountFormField, MailProviderChoice, SmtpSecurityChoice,
};

/// GNOME's starting IMAP port (implicit TLS).
pub const DEFAULT_IMAP_PORT: u32 = 993;
/// GNOME's starting SMTP port (implicit TLS).
pub const DEFAULT_SMTP_PORT: u32 = 465;
const STARTTLS_PORT: u32 = 587;

/// Server rows an address's preset filled in, taken back when the address no
/// longer has that preset and the rows still hold what it put there.
#[derive(Clone, Debug, PartialEq, Eq)]
struct AppliedPreset {
    imap_host: String,
    smtp_host: String,
    provider: MailProviderChoice,
}

/// The dialog's rows as the rules see them: everything but the passwords
/// themselves, the account name and the user names (no rule reads those).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddAccountRules {
    email: String,
    provider: MailProviderChoice,
    /// Once the person picks a provider, typed addresses no longer change it.
    user_picked_provider: Option<MailProviderChoice>,
    split_credentials: bool,
    servers_expanded: bool,
    imap_host: String,
    imap_port: u32,
    smtp_host: String,
    smtp_port: u32,
    smtp_security: SmtpSecurityChoice,
    password_filled: bool,
    smtp_password_filled: bool,
    last_preset: Option<AppliedPreset>,
}

impl Default for AddAccountRules {
    /// A fresh dialog: "Other email", the servers folded, the usual ports.
    fn default() -> Self {
        Self {
            email: String::new(),
            provider: MailProviderChoice::Other,
            user_picked_provider: None,
            split_credentials: false,
            servers_expanded: false,
            imap_host: String::new(),
            imap_port: DEFAULT_IMAP_PORT,
            smtp_host: String::new(),
            smtp_port: DEFAULT_SMTP_PORT,
            smtp_security: SmtpSecurityChoice::ImplicitTls,
            password_filled: false,
            smtp_password_filled: false,
            last_preset: None,
        }
    }
}

impl AddAccountRules {
    /// Take one change. Returns true when the host or port text was written
    /// over by a rule (the front end's typed text must give way then).
    pub fn apply(&mut self, change: AccountFormChange) -> bool {
        match change {
            AccountFormChange::Email { value } => return self.email_changed(value),
            AccountFormChange::Provider { provider } => {
                self.user_picked_provider = Some(provider);
                self.provider = provider;
            }
            AccountFormChange::SplitCredentials { on } => self.split_credentials = on,
            AccountFormChange::ServersExpanded { on } => self.servers_expanded = on,
            AccountFormChange::ImapHost { value } => self.imap_host = value,
            AccountFormChange::ImapPort { port } => self.imap_port = port,
            AccountFormChange::SmtpHost { value } => self.smtp_host = value,
            AccountFormChange::SmtpPort { port } => {
                self.smtp_port = port;
                if let Some(security) = smtp_security_for_port(port) {
                    self.smtp_security = security;
                }
            }
            AccountFormChange::SmtpSecurity { security } => {
                self.smtp_security = security;
                let port = smtp_port_for_security(security, self.smtp_port);
                let rewrote = port != self.smtp_port;
                self.smtp_port = port;
                return rewrote;
            }
            AccountFormChange::PasswordFilled { filled } => self.password_filled = filled,
            AccountFormChange::SmtpPasswordFilled { filled } => self.smtp_password_filled = filled,
        }
        false
    }

    /// GNOME's `apply_preset_from_email`, run on every change of the address.
    fn email_changed(&mut self, email: String) -> bool {
        self.email = email;
        let Some(preset) = Account::preset_for_email(&self.email) else {
            let rewrote = self.take_back_preset();
            self.servers_expanded = self.email.contains('@');
            return rewrote;
        };
        let before = self.server_text();
        let provider = provider_of_preset(&preset);
        self.imap_port = u32::from(preset.imap_port);
        self.smtp_port = u32::from(preset.smtp_port);
        self.smtp_security = if preset.smtp_starttls {
            SmtpSecurityChoice::Starttls
        } else {
            SmtpSecurityChoice::ImplicitTls
        };
        self.last_preset = Some(AppliedPreset {
            imap_host: preset.imap_host.clone(),
            smtp_host: preset.smtp_host.clone(),
            provider,
        });
        self.imap_host = preset.imap_host;
        self.smtp_host = preset.smtp_host;
        self.provider = provider_for_address(self.user_picked_provider, provider);
        self.servers_expanded = false;
        self.server_text() != before
    }

    /// GNOME's `clear_autofilled_preset`: rows that still hold the old
    /// preset's servers are emptied; its provider goes back to "Other email"
    /// unless the person picked one.
    fn take_back_preset(&mut self) -> bool {
        let Some(last) = self.last_preset.take() else {
            return false;
        };
        let before = self.server_text();
        if self.imap_host == last.imap_host {
            self.imap_host.clear();
            self.imap_port = DEFAULT_IMAP_PORT;
        }
        if self.smtp_host == last.smtp_host {
            self.smtp_host.clear();
            self.smtp_port = DEFAULT_SMTP_PORT;
            self.smtp_security = SmtpSecurityChoice::ImplicitTls;
        }
        if self.user_picked_provider.is_none() && self.provider == last.provider {
            self.provider = MailProviderChoice::Other;
        }
        self.server_text() != before
    }

    fn server_text(&self) -> (String, u32, String, u32) {
        (
            self.imap_host.clone(),
            self.imap_port,
            self.smtp_host.clone(),
            self.smtp_port,
        )
    }

    /// Opens the server rows, so a refused server row can be seen.
    pub fn show_servers(&mut self) {
        self.servers_expanded = true;
    }

    pub fn provider(&self) -> MailProviderChoice {
        self.provider
    }

    /// Google or Microsoft: the browser signs in, so no password rows.
    pub fn is_browser_sign_in(&self) -> bool {
        self.provider.browser_sign_in().is_some()
    }

    pub fn split_credentials(&self) -> bool {
        self.split_credentials
    }

    pub fn servers_expanded(&self) -> bool {
        self.servers_expanded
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

    /// GNOME's `update_add_sensitive`, before a sign-in runs: the browser
    /// needs an address; a password account needs the address, its
    /// password(s) and both hosts.
    pub fn can_add(&self) -> bool {
        if self.email.is_empty() {
            return false;
        }
        if self.is_browser_sign_in() {
            return true;
        }
        let smtp_password_ok = !self.split_credentials || self.smtp_password_filled;
        self.password_filled
            && smtp_password_ok
            && !self.imap_host.is_empty()
            && !self.smtp_host.is_empty()
    }

    /// The user name row's title.
    pub fn username_label(&self) -> String {
        if self.split_shown() {
            tr!("IMAP username")
        } else {
            tr!("Username")
        }
    }

    /// The password row's title: Yahoo wants an app password.
    pub fn password_label(&self) -> String {
        let yahoo = self.provider == MailProviderChoice::Yahoo;
        match (self.split_shown(), yahoo) {
            (true, true) => tr!("IMAP app password"),
            (true, false) => tr!("IMAP password"),
            (false, true) => tr!("App password"),
            (false, false) => tr!("Password"),
        }
    }

    pub fn smtp_password_label(&self) -> String {
        if self.provider == MailProviderChoice::Yahoo {
            tr!("SMTP app password")
        } else {
            tr!("SMTP password")
        }
    }

    /// The separate SMTP rows show: a password account with "Different SMTP
    /// sign-in" on.
    fn split_shown(&self) -> bool {
        !self.is_browser_sign_in() && self.split_credentials
    }
}

/// The provider an address's preset belongs to (GNOME's `provider_from_preset`).
fn provider_of_preset(preset: &AccountDraft) -> MailProviderChoice {
    match &preset.auth {
        AuthMethod::OAuth2 {
            provider: OAuthProvider::Google,
        } => MailProviderChoice::Google,
        AuthMethod::OAuth2 {
            provider: OAuthProvider::Microsoft,
        } => MailProviderChoice::Microsoft,
        AuthMethod::Password if preset.imap_host.contains("yahoo") => MailProviderChoice::Yahoo,
        AuthMethod::Password => MailProviderChoice::Other,
    }
}

/// The provider to show for an address: the person's own pick wins over the
/// address's preset.
pub fn provider_for_address(
    user_picked: Option<MailProviderChoice>,
    preset: MailProviderChoice,
) -> MailProviderChoice {
    user_picked.unwrap_or(preset)
}

/// The SMTP port after the security changed: the usual port of the other
/// security follows it; a port of the person's own stays.
pub fn smtp_port_for_security(security: SmtpSecurityChoice, port: u32) -> u32 {
    match security {
        SmtpSecurityChoice::Starttls if port == DEFAULT_SMTP_PORT || port == STARTTLS_PORT => {
            STARTTLS_PORT
        }
        SmtpSecurityChoice::ImplicitTls if port == DEFAULT_SMTP_PORT || port == STARTTLS_PORT => {
            DEFAULT_SMTP_PORT
        }
        _ => port,
    }
}

/// The security a typed SMTP port stands for, if it is one of the usual two.
pub fn smtp_security_for_port(port: u32) -> Option<SmtpSecurityChoice> {
    match port {
        DEFAULT_SMTP_PORT => Some(SmtpSecurityChoice::ImplicitTls),
        STARTTLS_PORT => Some(SmtpSecurityChoice::Starttls),
        _ => None,
    }
}

/// The row a core validation message is about (GNOME's
/// `apply_validation_error`), by its fixed English text. `None`: the message
/// is shown with no row marked.
pub fn field_for_message(message: &str) -> Option<AccountFormField> {
    Some(match message {
        "Email is required" | "Email must contain @" | "Email is invalid" => {
            AccountFormField::Email
        }
        "Password is required" => AccountFormField::Password,
        "SMTP password is required" => AccountFormField::SmtpPassword,
        "This address uses Google OAuth"
        | "This address uses Microsoft OAuth"
        | "Use an app password for this address, not OAuth" => AccountFormField::Provider,
        "IMAP host is required" => AccountFormField::ImapHost,
        "SMTP host is required" => AccountFormField::SmtpHost,
        "IMAP port must be between 1 and 65535" => AccountFormField::ImapPort,
        "SMTP port must be between 1 and 65535" => AccountFormField::SmtpPort,
        _ => return None,
    })
}

/// Whether `field` sits among the server rows, which then open so the mark
/// can be seen.
pub fn is_server_field(field: AccountFormField) -> bool {
    matches!(
        field,
        AccountFormField::ImapHost
            | AccountFormField::ImapPort
            | AccountFormField::SmtpHost
            | AccountFormField::SmtpPort
    )
}

/// A password account as typed (GNOME's Add for "Other email" and Yahoo),
/// checked with core's `validate_password_auth`. The refusal is core's fixed
/// English text.
pub fn password_draft(form: &AccountForm) -> Result<AccountDraft, &'static str> {
    let (display_name, username) = account_identity(&form.name, &form.username, &form.email);
    let split = form.split_credentials;
    let draft = AccountDraft {
        email: form.email.clone(),
        username,
        display_name,
        imap_host: form.imap_host.clone(),
        imap_port: port(form.imap_port),
        smtp_host: form.smtp_host.clone(),
        smtp_port: port(form.smtp_port),
        smtp_starttls: form.smtp_security == SmtpSecurityChoice::Starttls,
        auth: AuthMethod::Password,
        password: Some(form.password.expose().to_string()),
        oauth_tokens: None,
        split_credentials: split,
        smtp_username: if split {
            form.smtp_username.clone()
        } else {
            String::new()
        },
        smtp_password: split.then(|| form.smtp_password.expose().to_string()),
    };
    draft.validate_password_auth()?;
    Ok(draft)
}

/// A typed port; one that does not fit is 0, which core's check refuses.
pub(crate) fn port(typed: u32) -> u16 {
    u16::try_from(typed).unwrap_or(0)
}

/// The Provider row's choices, labelled as GNOME labels them.
pub fn provider_options() -> Vec<(MailProviderChoice, String)> {
    // Both lists are in GNOME's combo order.
    MailProviderChoice::ALL
        .into_iter()
        .zip(mail_provider_labels())
        .map(|(choice, label)| (choice, label.to_string()))
        .collect()
}

/// The SMTP security row's choices, labelled as GNOME labels them.
pub fn security_options() -> Vec<(SmtpSecurityChoice, String)> {
    let [tls, starttls] = smtp_security_labels();
    vec![
        (SmtpSecurityChoice::ImplicitTls, tls.to_string()),
        (SmtpSecurityChoice::Starttls, starttls.to_string()),
    ]
}

#[cfg(test)]
mod tests;
