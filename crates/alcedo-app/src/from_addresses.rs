//! The account page's From addresses group, without GTK: GNOME's
//! `account_settings.rs` (the group's rows, `open_add_identity_dialog`, and
//! the parts of `subpage_is_dirty` and the Save handler about this group).
//!
//! - "Send from the saved address itself" shows the engine's SMTP envelope
//!   policy. Until the engine has said it, the switch counts as unchanged.
//! - "Catch-all domains" is typed text; it counts as changed when its domains,
//!   read as core reads them, differ from the saved ones.
//! - Save sends the policy and the domains that changed, before the account
//!   update, and from then on takes them as saved (GNOME's order).
//! - A From address is checked as GNOME's dialog checks it: its own three
//!   checks, then core's `AccountIdentity::validate`, on the trimmed text.

use alcedo_core::{
    Account, AccountId, AccountIdentity, AuthMethod, IdentityId, OAuthProvider, SmtpEnvelopePolicy,
    UiCommand, parse_catch_all_domains,
};
use alcedo_i18n::tr;

/// The switch and the catch-all row as they are on screen, and as saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FromAddressRows {
    /// The switch as the engine last said it; `None` until it has.
    saved_same_domain: Option<bool>,
    same_domain: bool,
    saved_catch_all: Vec<String>,
    catch_all_text: String,
}

impl FromAddressRows {
    /// The rows as a page opens: the switch off until the engine says the
    /// policy, the domains the window knows.
    pub fn new(catch_all: &[String]) -> Self {
        Self {
            saved_same_domain: None,
            same_domain: false,
            saved_catch_all: catch_all.to_vec(),
            catch_all_text: catch_all.join(", "),
        }
    }

    /// The engine said the account's policy: the switch shows it.
    pub fn policy_arrived(&mut self, policy: SmtpEnvelopePolicy) {
        let on = policy == SmtpEnvelopePolicy::SameDomainIdentity;
        self.saved_same_domain = Some(on);
        self.same_domain = on;
    }

    /// The engine said the account's catch-all domains: the row shows them.
    /// True when the row's text changed.
    pub fn domains_arrived(&mut self, domains: Vec<String>) -> bool {
        let text = domains.join(", ");
        self.saved_catch_all = domains;
        if text == self.catch_all_text {
            return false;
        }
        self.catch_all_text = text;
        true
    }

    pub fn set_same_domain(&mut self, on: bool) {
        self.same_domain = on;
    }

    pub fn set_catch_all_text(&mut self, text: String) {
        self.catch_all_text = text;
    }

    pub fn same_domain(&self) -> bool {
        self.same_domain
    }

    pub fn catch_all_text(&self) -> &str {
        &self.catch_all_text
    }

    /// Whether Save has something of this group to send.
    pub fn is_changed(&self) -> bool {
        self.policy_changed() || self.domains_changed()
    }

    fn policy_changed(&self) -> bool {
        self.saved_same_domain
            .is_some_and(|saved| saved != self.same_domain)
    }

    fn domains_changed(&self) -> bool {
        parse_catch_all_domains(&self.catch_all_text) != self.saved_catch_all
    }

    /// What Save sends for this group, before the account update: the policy,
    /// then the domains, each only when changed. They count as saved from
    /// then on, as in GNOME.
    pub fn commands_for_save(&mut self, account: AccountId) -> Vec<UiCommand> {
        let mut commands = Vec::new();
        if self.policy_changed() {
            self.saved_same_domain = Some(self.same_domain);
            commands.push(UiCommand::SetSmtpEnvelopePolicy {
                account,
                same_domain_identity: self.same_domain,
            });
        }
        if self.domains_changed() {
            let domains = parse_catch_all_domains(&self.catch_all_text);
            self.saved_catch_all.clone_from(&domains);
            commands.push(UiCommand::SetCatchAllDomains { account, domains });
        }
        commands
    }
}

/// The From address the dialog's Add (or Save) makes for `account`, or core's
/// words for why not.
pub fn identity_from_dialog(
    account: &Account,
    id: IdentityId,
    name: &str,
    email: &str,
) -> Result<AccountIdentity, &'static str> {
    let email = email.trim();
    // GNOME's dialog asks these before core's own check; the words are core's.
    if email.is_empty() {
        return Err("Email is required");
    }
    if !email.contains('@') {
        return Err("Email must contain @");
    }
    if email.eq_ignore_ascii_case(&account.email) {
        return Err("This address is already the account address");
    }
    let identity = AccountIdentity {
        id,
        account_id: account.id,
        display_name: name.trim().to_string(),
        email: email.to_string(),
    };
    identity.validate(&account.email)?;
    Ok(identity)
}

/// The words under "From addresses", which depend on how the account signs in.
pub fn from_addresses_detail(auth: &AuthMethod) -> String {
    match auth {
        AuthMethod::OAuth2 {
            provider: OAuthProvider::Google,
        } => tr!(
            "Extra From addresses only work if you have added them in Gmail under Settings → Accounts → Send mail as. Plus-addresses of this account (like you+shop@gmail.com) usually work. Keep “Send from the saved address itself” off unless Gmail has accepted that address."
        ),
        AuthMethod::OAuth2 {
            provider: OAuthProvider::Microsoft,
        } => tr!(
            "Extra From addresses only work if Outlook allows this mailbox to send as them. Keep “Send from the saved address itself” off unless Outlook has accepted that address."
        ),
        AuthMethod::Password => tr!(
            "Add extra addresses you can choose as the From address when writing. Saved addresses on this account’s domain can be used as the real sender too (see the switch below). An address you type while writing, or one on another domain, is still sent through this account. Some mail servers reject mail sent from an address they don’t know."
        ),
    }
}

#[cfg(test)]
mod tests;
