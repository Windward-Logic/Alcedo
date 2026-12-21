//! How the mock answers the account commands: `AddAccount`, `UpdateAccount`,
//! `RemoveAccount`, `SetSmtpEnvelopePolicy`, `RefreshSmtpEnvelopePolicy`,
//! `SetCatchAllDomains`, `UpsertSignature`, `UpsertIdentity` and
//! `DeleteIdentity`, with the events, order and refusals of `alcedo-sync`
//! (`runtime.rs` and `worker/mod.rs`, cited at each method).
//!
//! **Two routes, as in the real engine.** The runtime answers the first six
//! itself; a refusal there is an `Error` whose text starts with the kind of
//! failure (`auth: `, `store: `, or nothing for a plain message). Signature and
//! From-address commands go to the account's worker: an account the engine
//! does not know, or a From address no account has, gets no answer at all (the
//! engine only logs it), and a worker waiting for sign-in holds the command
//! without running it (see [`EngineState::parked_account`]).
//!
//! **A refused login.** `AddAccount` never checks the password with the server:
//! the account is saved and announced, and its worker then reports
//! `AuthRequired` and "Sign-in required" instead of folders. In the mock a
//! draft whose password is [`REFUSED_LOGIN_PASSWORD`] is refused that way, so
//! a refused and a working add can be tried in one run. A later
//! `UpdateAccount` with another password (or, for a browser sign-in account,
//! new tokens) lets the account in.
//!
//! Not modelled: the keyring (the mock keeps no secret; an update that needs a
//! stored password always finds one), a server that cannot be reached, the
//! PGP state, and the queued sends and saved drafts of a removed account.

use std::collections::HashMap;

use alcedo_core::{
    Account, AccountDraft, AccountId, AccountIdentity, AccountSettingsUpdate, AccountSignature,
    AuthMethod, Folder, FolderId, IdentityId, SmtpEnvelopePolicy, SpecialUse, SyncEvent,
    display_name_from_email, login_name_from, oauth_smtp_login, parse_catch_all_domains,
    sanitize_accent_color, sanitize_avatar_text, sanitize_sender_name,
};
use alcedo_i18n::tr;
use uuid::Uuid;

use super::EngineState;
use super::folders::{status, then_idle};
use super::moves::error;
use crate::mock::{
    REFUSED_LOGIN_MESSAGE, SIGN_IN_REQUIRED_STATUS, mock_uuid, sign_in_refused_events,
};

/// A new account with this password is refused by its server, the way a
/// mistyped password is. Compared, then dropped: the mock keeps no password.
pub const REFUSED_LOGIN_PASSWORD: &str = "wrong-password";

/// Chip colours a new account gets, picked by its id (`runtime.rs:34`, 1463-1466).
const ACCENT_COLORS: [&str; 3] = ["#3584e4", "#7d4cdb", "#6141a5"];

/// What the store says when it reads back a row that is not there: rusqlite's
/// `QueryReturnedNoRows` through `StoreError::Sqlite` and `map_core_err`
/// (`alcedo-store/src/lib.rs:31-32, 172-174`).
const NO_SUCH_ACCOUNT_ROW: &str = "store: sqlite: Query returned no rows";

/// What the store says when an account already has the From address
/// (`alcedo-store/src/identities.rs:85-90`, through `map_core_err`).
const IDENTITY_EMAIL_TAKEN: &str = "store: identity email already exists";

/// The folders a new demo account's server lists at the first connect.
const NEW_ACCOUNT_FOLDERS: [(&str, SpecialUse); 5] = [
    ("INBOX", SpecialUse::Inbox),
    ("Drafts", SpecialUse::Drafts),
    ("Sent", SpecialUse::Sent),
    ("Junk", SpecialUse::Junk),
    ("Trash", SpecialUse::Trash),
];

/// What the mock's server and store know of the accounts besides the account
/// rows: who must sign in again, envelope policies and catch-all domains.
#[derive(Clone, Debug, Default)]
pub struct MockAccountState {
    /// Accounts whose server refuses the stored sign-in, with the error the
    /// engine reports for each.
    pub needs_sign_in: HashMap<AccountId, String>,
    /// Policies set while the mock runs. An account without one has the
    /// store's default for its sign-in method.
    pub envelope_policies: HashMap<AccountId, SmtpEnvelopePolicy>,
    /// Catch-all domains, normalized as the store keeps them.
    pub catch_all_domains: HashMap<AccountId, Vec<String>>,
    /// How many accounts were added, which names the next one's id.
    pub added: u32,
}

impl EngineState {
    /// `runtime.rs:1181-1251` (`add_account`): a draft that fails its checks is
    /// refused with `Error { account: None, "auth: …" }`. Otherwise the account
    /// is saved and announced, with its (empty) signature, From addresses and
    /// catch-all domains (`emit_account_compose_state`, 663-684), and its new
    /// worker connects.
    pub(super) fn add_account(&mut self, draft: AccountDraft) -> Vec<SyncEvent> {
        let checked = match &draft.auth {
            AuthMethod::Password => draft.validate_password_auth(),
            AuthMethod::OAuth2 { .. } => draft.validate_oauth_auth(),
        };
        if let Err(message) = checked {
            return vec![error(None, &format!("auth: {message}"))];
        }
        let refused = draft.password.as_deref() == Some(REFUSED_LOGIN_PASSWORD);
        let account = self.new_account(draft);
        let id = account.id;
        if refused {
            self.fixture
                .account_state
                .needs_sign_in
                .insert(id, REFUSED_LOGIN_MESSAGE.to_string());
        }
        self.fixture.accounts.push(account.clone());
        self.fixture.folders.push((id, Vec::new()));
        let mut events = vec![SyncEvent::AccountAdded(account)];
        events.extend(self.compose_startup(id));
        events.extend(self.connect(id));
        events
    }

    /// `account_from_draft` (`runtime.rs:1430-1461`) with an id the mock can
    /// repeat.
    fn new_account(&mut self, draft: AccountDraft) -> Account {
        let state = &mut self.fixture.account_state;
        state.added += 1;
        let id = AccountId(mock_uuid(&format!("added-account-{}", state.added)));
        let username = login_name_from(&draft.username, &draft.email);
        let split_credentials =
            matches!(draft.auth, AuthMethod::Password) && draft.split_credentials;
        let smtp_username = if split_credentials {
            login_name_from(&draft.smtp_username, &draft.email)
        } else if matches!(draft.auth, AuthMethod::OAuth2 { .. }) {
            oauth_smtp_login("", draft.oauth_tokens.as_ref())
        } else {
            String::new()
        };
        let avatar_image = alcedo_core::new_account_photo(&draft.auth, &draft.imap_host);
        Account {
            id,
            email: draft.email,
            username,
            split_credentials,
            smtp_username,
            display_name: draft.display_name,
            sender_name: String::new(),
            imap_host: draft.imap_host,
            imap_port: draft.imap_port,
            smtp_host: draft.smtp_host,
            smtp_port: draft.smtp_port,
            smtp_starttls: draft.smtp_starttls,
            auth: draft.auth,
            accent_color: accent_for(id.0),
            avatar_text: String::new(),
            avatar_image,
        }
    }

    /// A worker's first connect (`worker/session.rs:198-230`, 665-710):
    /// "Syncing…" and "Connecting…"; then either the refused sign-in, or the
    /// folders, the account's rules, the inbox, the unread counts and idle.
    fn connect(&mut self, account: AccountId) -> Vec<SyncEvent> {
        let mut events = vec![
            status(account, tr!("Syncing…")),
            status(account, tr!("Connecting…")),
        ];
        if let Some(message) = self.fixture.account_state.needs_sign_in.get(&account) {
            events.extend(sign_in_refused_events(account, message));
            return events;
        }
        events.push(status(account, tr!("Listing folders…")));
        self.list_new_account_folders(account);
        events.extend(self.folder_list(account));
        // A new worker asks the server about rules once, before the Inbox
        // sync (`worker/session.rs:692-694`).
        events.push(self.rules_settled(account));
        if let Some(inbox) = self.special_folder(account, &SpecialUse::Inbox) {
            events.push(status(account, "Syncing Inbox…".into()));
            events.extend(self.restored_list(inbox));
        }
        events.extend(self.all_unread_counts());
        then_idle(account, events)
    }

    /// An account with no folders yet gets the ones its server lists.
    fn list_new_account_folders(&mut self, account: AccountId) {
        let mut next = self.last_folder_id();
        let Some((_, folders)) = self
            .fixture
            .folders
            .iter_mut()
            .find(|(owner, folders)| *owner == account && folders.is_empty())
        else {
            return;
        };
        for (imap_name, special) in NEW_ACCOUNT_FOLDERS {
            next += 1;
            folders.push(Folder {
                id: FolderId(next),
                account_id: account,
                imap_name: imap_name.to_string(),
                delimiter: "/".to_string(),
                special,
                selectable: true,
                uidvalidity: None,
                uidnext: None,
                highest_modseq: None,
                unread: 0,
                total: 0,
            });
        }
    }

    fn last_folder_id(&self) -> i64 {
        self.fixture
            .folders
            .iter()
            .flat_map(|(_, folders)| folders)
            .map(|folder| folder.id.0)
            .max()
            .unwrap_or_default()
    }

    /// `runtime.rs:1281-1427` (`update_account`), refusing in its order: an
    /// address another account has, an unknown account, the settings' own
    /// checks, an address that is already one of the account's From addresses,
    /// and new tokens without a refresh token. Then the account is changed by
    /// the engine's rules, `AccountUpdated` is sent and its worker connects
    /// again. A new password, or new tokens, end a refused sign-in; an update
    /// without them meets the same refusal again.
    ///
    /// The real engine starts the new worker just before it sends
    /// `AccountUpdated`, so the worker's first status may come first; the mock
    /// always sends `AccountUpdated` first.
    pub(super) fn update_account(
        &mut self,
        id: AccountId,
        update: AccountSettingsUpdate,
    ) -> Vec<SyncEvent> {
        if let Err(message) = self.check_update(id, &update) {
            return vec![error(Some(id), &message)];
        }
        let Some(account) = self.fixture.accounts.iter_mut().find(|a| a.id == id) else {
            return Vec::new();
        };
        apply_update(account, &update);
        let account = account.clone();
        self.update_sign_in(&account, &update);
        let mut events = vec![SyncEvent::AccountUpdated(account)];
        events.extend(self.connect(id));
        events
    }

    fn check_update(&self, id: AccountId, update: &AccountSettingsUpdate) -> Result<(), String> {
        let email = update.email.trim();
        let accounts = &self.fixture.accounts;
        if accounts
            .iter()
            .any(|other| other.id != id && other.email.eq_ignore_ascii_case(email))
        {
            return Err(tr!("Another account already uses this email"));
        }
        let Some(account) = accounts.iter().find(|account| account.id == id) else {
            return Err("store: account not found".to_string());
        };
        update
            .validate_for_auth(&account.auth)
            .map_err(|message| format!("auth: {message}"))?;
        if self
            .fixture
            .compose
            .identities
            .iter()
            .any(|identity| identity.account_id == id && identity.email.eq_ignore_ascii_case(email))
        {
            return Err(tr!(
                "This address is already a From address on this account"
            ));
        }
        let tokens_lack_refresh = update.oauth_tokens.as_ref().is_some_and(|tokens| {
            tokens
                .refresh_token
                .as_deref()
                .is_none_or(|token| token.is_empty())
        });
        if tokens_lack_refresh {
            return Err("auth: OAuth refresh token required".to_string());
        }
        Ok(())
    }

    /// A new password or new tokens are what the server checks at the next
    /// connect; a password of [`REFUSED_LOGIN_PASSWORD`] is refused again.
    fn update_sign_in(&mut self, account: &Account, update: &AccountSettingsUpdate) {
        let new_password = update
            .password
            .as_deref()
            .filter(|password| !password.is_empty());
        let signs_in_again = match (&account.auth, new_password) {
            (AuthMethod::Password, Some(REFUSED_LOGIN_PASSWORD)) => Some(false),
            (AuthMethod::Password, Some(_)) => Some(true),
            (AuthMethod::Password, None) => None,
            (AuthMethod::OAuth2 { .. }, _) => update.oauth_tokens.as_ref().map(|_| true),
        };
        let needs_sign_in = &mut self.fixture.account_state.needs_sign_in;
        match signs_in_again {
            Some(true) => {
                needs_sign_in.remove(&account.id);
            }
            Some(false) => {
                needs_sign_in.insert(account.id, REFUSED_LOGIN_MESSAGE.to_string());
            }
            None => {}
        }
    }

    /// `runtime.rs:1253-1264` (`remove_account`): the store drops the account
    /// with its folders, mail, signature, From addresses and queued sends
    /// (`ON DELETE CASCADE`), the worker stops, the secrets go (the mock keeps
    /// none), and the one event is `AccountRemoved`, also for an id the store
    /// did not have.
    pub(super) fn remove_account(&mut self, id: AccountId) -> Vec<SyncEvent> {
        let fixture = &mut self.fixture;
        fixture.accounts.retain(|account| account.id != id);
        fixture.folders.retain(|(owner, _)| *owner != id);
        let bodies = &mut fixture.bodies;
        fixture.envelopes.retain(|envelope| {
            let keep = envelope.account_id != id;
            if !keep {
                bodies.remove(&envelope.id);
            }
            keep
        });
        fixture.compose.identities.retain(|i| i.account_id != id);
        fixture.compose.signatures.retain(|s| s.account_id != id);
        let state = &mut fixture.account_state;
        state.needs_sign_in.remove(&id);
        state.envelope_policies.remove(&id);
        state.catch_all_domains.remove(&id);
        self.forget_rules_of(id);
        let mut events = self.drop_queued_sends_of(id);
        events.push(SyncEvent::AccountRemoved(id));
        events
    }

    /// `runtime.rs:534-548`: the store's `UPDATE` changes no row for an
    /// unknown account and still succeeds, so the policy comes back either way.
    pub(super) fn set_smtp_envelope_policy(
        &mut self,
        account: AccountId,
        same_domain_identity: bool,
    ) -> Vec<SyncEvent> {
        let policy = if same_domain_identity {
            SmtpEnvelopePolicy::SameDomainIdentity
        } else {
            SmtpEnvelopePolicy::Mailbox
        };
        if self.has_account(account) {
            self.fixture
                .account_state
                .envelope_policies
                .insert(account, policy);
        }
        vec![SyncEvent::SmtpEnvelopePolicy { account, policy }]
    }

    /// `runtime.rs:556-563`: the stored policy, or the store's read error for
    /// an unknown account. A new password account starts with
    /// `SameDomainIdentity`, a browser sign-in one with `Mailbox`
    /// (`alcedo-store/src/accounts.rs:35-41`).
    pub(super) fn refresh_smtp_envelope_policy(&self, account: AccountId) -> Vec<SyncEvent> {
        let Some(found) = self.account(account) else {
            return vec![error(Some(account), NO_SUCH_ACCOUNT_ROW)];
        };
        let policy = self
            .fixture
            .account_state
            .envelope_policies
            .get(&account)
            .copied()
            .unwrap_or(match found.auth {
                AuthMethod::Password => SmtpEnvelopePolicy::SameDomainIdentity,
                AuthMethod::OAuth2 { .. } => SmtpEnvelopePolicy::Mailbox,
            });
        vec![SyncEvent::SmtpEnvelopePolicy { account, policy }]
    }

    /// `runtime.rs:549-555` and 686-697: the domains are normalized as the
    /// store keeps them (`alcedo-store/src/accounts.rs:199-210`), then read
    /// back; for an unknown account the read-back fails.
    pub(super) fn set_catch_all_domains(
        &mut self,
        account: AccountId,
        domains: &[String],
    ) -> Vec<SyncEvent> {
        if !self.has_account(account) {
            return vec![error(Some(account), NO_SUCH_ACCOUNT_ROW)];
        }
        let domains = parse_catch_all_domains(&domains.join(","));
        self.fixture
            .account_state
            .catch_all_domains
            .insert(account, domains.clone());
        vec![SyncEvent::CatchAllDomainsUpdated { account, domains }]
    }

    /// The account's catch-all domains, as start-up and the compose state send them.
    pub(super) fn catch_all_domains_of(&self, account: AccountId) -> Vec<String> {
        self.fixture
            .account_state
            .catch_all_domains
            .get(&account)
            .cloned()
            .unwrap_or_default()
    }

    /// `worker/mod.rs:869-877`: the signature's own checks refuse with a plain
    /// `Error`; otherwise it replaces the account's signature, which comes back.
    pub(super) fn upsert_signature(&mut self, signature: AccountSignature) -> Vec<SyncEvent> {
        let account = signature.account_id;
        if !self.has_account(account) {
            log_no_worker("upsert signature");
            return Vec::new();
        }
        if let Err(message) = signature.validate() {
            return vec![error(Some(account), message)];
        }
        let signatures = &mut self.fixture.compose.signatures;
        signatures.retain(|existing| existing.account_id != account);
        signatures.push(signature.clone());
        vec![SyncEvent::SignaturesUpdated {
            account,
            signature: Some(signature),
        }]
    }

    /// `worker/mod.rs:878-886`: the address's own checks refuse with a plain
    /// `Error`; an address the account already has (ignoring case) is the
    /// store's refusal; otherwise the From address is added at the end, or
    /// changed where it is, and the account's list comes back.
    pub(super) fn upsert_identity(&mut self, identity: AccountIdentity) -> Vec<SyncEvent> {
        let account = identity.account_id;
        let Some(owner) = self.account(account) else {
            log_no_worker("upsert identity");
            return Vec::new();
        };
        if let Err(message) = identity.validate(&owner.email) {
            return vec![error(Some(account), message)];
        }
        let identities = &mut self.fixture.compose.identities;
        let existing = identities.iter().position(|i| i.id == identity.id);
        // The store keeps a changed row with the account it was made for.
        let row_account = existing.map_or(account, |at| identities[at].account_id);
        let taken = identities.iter().any(|other| {
            other.id != identity.id
                && other.account_id == row_account
                && other.email.eq_ignore_ascii_case(&identity.email)
        });
        if taken {
            return vec![error(Some(account), IDENTITY_EMAIL_TAKEN)];
        }
        match existing {
            Some(at) => {
                identities[at].display_name = identity.display_name;
                identities[at].email = identity.email;
            }
            None => identities.push(identity),
        }
        vec![self.identities_of(account)]
    }

    /// `runtime.rs:722-739` finds the account that has the From address and
    /// hands the delete to its worker (`worker/mod.rs:887-891`), which sends
    /// that account's list. An address no account has gets no answer.
    pub(super) fn delete_identity(&mut self, id: IdentityId) -> Vec<SyncEvent> {
        let Some(account) = self.identity_owner(id) else {
            tracing::debug!("mock engine: delete identity: identity not found");
            return Vec::new();
        };
        self.fixture.compose.identities.retain(|i| i.id != id);
        vec![self.identities_of(account)]
    }

    fn identity_owner(&self, id: IdentityId) -> Option<AccountId> {
        self.fixture
            .compose
            .identities
            .iter()
            .find(|identity| identity.id == id)
            .map(|identity| identity.account_id)
    }

    fn identities_of(&self, account: AccountId) -> SyncEvent {
        SyncEvent::IdentitiesUpdated {
            account,
            identities: self
                .fixture
                .compose
                .identities
                .iter()
                .filter(|identity| identity.account_id == account)
                .cloned()
                .collect(),
        }
    }

    pub(super) fn has_account(&self, id: AccountId) -> bool {
        self.account(id).is_some()
    }

    /// Each refused account's `AuthRequired` and status, in account order, as
    /// their workers send them after the first connect at start-up.
    pub(super) fn startup_sign_in_refusals(&self) -> Vec<SyncEvent> {
        let needs_sign_in = &self.fixture.account_state.needs_sign_in;
        self.fixture
            .accounts
            .iter()
            .filter_map(|account| {
                let message = needs_sign_in.get(&account.id)?;
                Some(sign_in_refused_events(account.id, message))
            })
            .flatten()
            .collect()
    }

    /// The account whose worker would run `command`, when that worker is
    /// waiting for sign-in. Such a worker holds the command and tries to
    /// connect again, which fails (`worker/session.rs:133-172`, 218-240); the
    /// command is dropped when the worker is replaced. Only the commands that
    /// go to a worker and would otherwise report the account idle (which
    /// clears the sign-in banner), plus the signature, From-address and rule
    /// commands, are held here. Not modelled: flags, moves, deletes and sends
    /// for such an account still answer as if it were signed in.
    pub(super) fn parked_account(&self, command: &alcedo_core::UiCommand) -> Option<AccountId> {
        use alcedo_core::UiCommand as C;
        let account = match command {
            C::RefreshAccount(account) | C::CreateFolder { account, .. } => Some(*account),
            C::SyncFolder(folder)
            | C::RenameFolder { id: folder, .. }
            | C::DeleteFolder(folder)
            | C::EmptyFolder(folder)
            | C::DeleteFolderOnOrBefore { folder, .. }
            | C::MarkFolderRead(folder) => self.folder_owner(*folder),
            C::UpsertSignature(signature) => Some(signature.account_id),
            C::UpsertIdentity(identity) => Some(identity.account_id),
            C::DeleteIdentity { id } => self.identity_owner(*id),
            C::SaveImapDraft(draft) => Some(draft.account_id),
            C::DeleteImapDraft { account, .. }
            | C::ReorderMessageRules { account, .. }
            | C::RunMessageRules { account, .. }
            | C::AdoptServerRules(account) => Some(*account),
            C::UpsertMessageRule(rule) => Some(rule.account_id),
            C::DeleteMessageRule { id } => self.rule_owner(*id),
            _ => None,
        }?;
        self.fixture
            .account_state
            .needs_sign_in
            .contains_key(&account)
            .then_some(account)
    }

    fn folder_owner(&self, id: FolderId) -> Option<AccountId> {
        self.fixture
            .folders
            .iter()
            .find(|(_, folders)| folders.iter().any(|folder| folder.id == id))
            .map(|(owner, _)| *owner)
    }
}

/// What a worker waiting for sign-in sends when a command wakes it: it tries
/// again, and the second refusal only repeats the status (`AuthRequired` is
/// sent once per failure streak, `worker/session.rs:91-106`).
pub(super) fn parked_answer(account: AccountId) -> Vec<SyncEvent> {
    vec![
        status(account, tr!("Syncing…")),
        status(account, tr!("Connecting…")),
        status(account, SIGN_IN_REQUIRED_STATUS.to_string()),
    ]
}

/// The settings change of `runtime.rs:1310-1350`.
fn apply_update(account: &mut Account, update: &AccountSettingsUpdate) {
    account.email = update.email.trim().to_string();
    let display_name = update.display_name.trim();
    account.display_name = if display_name.is_empty() {
        display_name_from_email(&account.email)
    } else {
        display_name.to_string()
    };
    account.sender_name = sanitize_sender_name(&update.sender_name);
    account.avatar_text = sanitize_avatar_text(&update.avatar_text);
    account.accent_color = sanitize_accent_color(&update.accent_color);
    account.avatar_image = update.avatar_image.clone();
    account.username = login_name_from(&update.username, &account.email);
    account.imap_host = update.imap_host.clone();
    account.imap_port = update.imap_port;
    account.smtp_host = update.smtp_host.clone();
    account.smtp_port = update.smtp_port;
    account.smtp_starttls = update.smtp_starttls;
    match &account.auth {
        AuthMethod::OAuth2 { .. } => {
            account.split_credentials = false;
            account.smtp_username =
                oauth_smtp_login(&account.smtp_username, update.oauth_tokens.as_ref());
        }
        AuthMethod::Password if update.split_credentials => {
            account.split_credentials = true;
            account.smtp_username = login_name_from(&update.smtp_username, &account.email);
        }
        AuthMethod::Password => {
            account.split_credentials = false;
            account.smtp_username.clear();
        }
    }
}

fn accent_for(id: Uuid) -> String {
    let index = id.as_bytes().first().copied().unwrap_or(0) as usize % ACCENT_COLORS.len();
    ACCENT_COLORS[index].to_string()
}

/// The engine logs a command for an account it has no worker for, and sends
/// nothing (`runtime.rs:154-166`).
fn log_no_worker(command: &str) {
    tracing::debug!(command, "mock engine: no worker for the account");
}
