//! Mock mail data (P4).

mod html;
pub mod source;

use std::collections::{HashMap, HashSet};

use alcedo_core::{
    Account, AccountId, AccountIdentity, AccountSignature, Address, AuthMethod, CidInline,
    ComposeFormat, Contact, ContactGroup, ContactId, ContactStatus, Envelope, Folder, FolderId,
    GroupId, IdentityId, MessageId, MessageRule, OAuthProvider, RuleAction, RuleCondition,
    RuleExecution, RuleField, RuleId, RuleMatchMode, RuleOp, ServerRuleAction, ServerRuleView,
    ServerRulesPreview, ServerRulesStatus, Snippet, SnippetId, SpecialUse, SyncEvent, ThreadId,
    UNAPPROVED_GROUP_ID, default_stop_processing, rule_can_run_on_server,
};
use chrono::{DateTime, Duration, TimeZone, Utc};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use self::html::{HTML_MESSAGES, HtmlMessage};
use crate::mock_rich::{MockBody, rich_standard_mails};

/// Subject of the mock newsletter, which carries a List-Unsubscribe action.
pub const MOCK_NEWSLETTER_SUBJECT: &str = html::NEWSLETTER_SUBJECT;

/// Fixed namespace for the ids of mock data, so the same input always gives
/// the same ids.
const MOCK_NAMESPACE: Uuid = Uuid::from_u128(0x6d6f_636b_5f61_6c63_6564_6f5f_6461_7461);

/// Generated messages in each mock account, before the rich mails.
const MOCK_MESSAGES_PER_ACCOUNT: usize = 10;

/// A stable thread id for mock message `id`.
pub fn mock_thread_id(id: MessageId) -> ThreadId {
    ThreadId(Uuid::new_v5(
        &MOCK_NAMESPACE,
        format!("thread-{}", id.0).as_bytes(),
    ))
}

/// Mock accounts, folders, envelopes, and message bodies for `ALCEDO_MOCK=1`.
pub struct MockData {
    pub accounts: Vec<Account>,
    pub folders: HashMap<AccountId, Vec<Folder>>,
    pub envelopes: Vec<Envelope>,
    pub bodies: HashMap<MessageId, String>,
    /// Messages with an HTML body, inline images or attachments (the rich
    /// mails and the HTML samples). Each also has a plain-text entry in
    /// `bodies`.
    pub rich: HashMap<MessageId, MockBody>,
}

impl Default for MockData {
    fn default() -> Self {
        Self::new()
    }
}

impl MockData {
    /// The data as of now: message dates count back from the current time.
    pub fn new() -> Self {
        Self::new_at(Utc::now())
    }

    /// The same data with message dates counting back from `now`.
    pub fn new_at(now: DateTime<Utc>) -> Self {
        let accounts = mock_accounts();
        let folders = mock_folders(&accounts);
        let (envelopes, bodies, rich) = mock_envelopes(&accounts, now);
        Self {
            accounts,
            folders,
            envelopes,
            bodies,
            rich,
        }
    }

    /// Two replies to one demo mail, so a front end has a conversation to
    /// group. Apart from [`Self::new_at`], so the lists recorded from the
    /// demo data keep their rows.
    pub fn add_conversation_replies(&mut self) {
        let Some(original) = self
            .envelopes
            .iter()
            .find(|env| env.subject == CONVERSATION_SUBJECT)
            .cloned()
        else {
            return;
        };
        let first_id = self.envelopes.iter().map(|env| env.id.0).max().unwrap_or(0) + 1;
        let first_uid = self
            .envelopes
            .iter()
            .filter(|env| env.folder_id == original.folder_id)
            .map(|env| env.uid)
            .max()
            .unwrap_or(0)
            + 1;
        let replies = [
            (
                ("Priya Shah", "priya@company.io"),
                Duration::hours(19),
                "Friday works for me. The Thai place on Fourth?",
            ),
            (
                ("Sam Rivera", "sam@client.org"),
                Duration::hours(20),
                "Count me in. I can book a table for noon.",
            ),
        ];
        for (offset, ((name, email), after, snippet)) in replies.into_iter().enumerate() {
            let mut reply = original.clone();
            reply.id = MessageId(first_id + offset as i64);
            reply.uid = first_uid + offset as u32;
            reply.date = original.date + after;
            reply.subject = format!("Re: {CONVERSATION_SUBJECT}");
            reply.from = vec![Address {
                name: Some(name.to_string()),
                email: email.to_string(),
            }];
            reply.snippet = snippet.to_string();
            reply.seen = true;
            reply.flagged = false;
            reply.has_attachments = false;
            self.bodies.insert(reply.id, snippet.to_string());
            self.envelopes.push(reply);
        }
        self.envelopes.sort_by(|a, b| b.date.cmp(&a.date));
    }
}

/// The demo address book, in the store's order (by name): two approved
/// contacts in "Family", one still suggested (in Unapproved) and one blocked.
/// A blocked contact is in no group, as the store leaves it
/// (`alcedo-store/src/contacts.rs`, `block_contact`). Alice's demo account
/// never wrote to the blocked address, so no list of people written to holds
/// it either.
pub fn mock_contacts(now: DateTime<Utc>) -> (Vec<Contact>, Vec<ContactGroup>) {
    let family = GroupId(3);
    let contact = |id, email: &str, name: &str, status| Contact {
        id: ContactId(id),
        email: email.to_string(),
        display_name: name.to_string(),
        nickname: String::new(),
        organization: String::new(),
        notes: String::new(),
        status,
        group_ids: match status {
            ContactStatus::Approved => vec![family],
            ContactStatus::Suggested => vec![UNAPPROVED_GROUP_ID],
            ContactStatus::Blocked => Vec::new(),
        },
        created_at: now,
        updated_at: now,
        last_used_at: None,
    };
    let contacts = vec![
        contact(2, "alice@example.com", "Alice", ContactStatus::Approved),
        contact(4, "bob@example.com", "Bob", ContactStatus::Suggested),
        contact(5, "carol@example.com", "Carol", ContactStatus::Approved),
        contact(
            BLOCKED_CONTACT_ID.0,
            BLOCKED_CONTACT_EMAIL,
            BLOCKED_CONTACT_NAME,
            ContactStatus::Blocked,
        ),
    ];
    let group = |id, name: &str, is_system, member_ids: &[u32]| ContactGroup {
        id,
        name: name.to_string(),
        is_system,
        member_ids: member_ids.iter().map(|&id| ContactId(id.into())).collect(),
        created_at: now,
    };
    let groups = vec![
        group(UNAPPROVED_GROUP_ID, "Unapproved", true, &[4]),
        group(family, "Family", false, &[2, 5]),
    ];
    (contacts, groups)
}

/// The extra From addresses of the demo accounts, as the store lists them
/// (the account's own address is not one). Only the first account has any, so
/// the others show the From row without a choice.
pub fn mock_identities(accounts: &[Account]) -> Vec<AccountIdentity> {
    let Some(account) = accounts.first() else {
        return Vec::new();
    };
    let identity = |name: &str, display_name: &str, email: &str| AccountIdentity {
        id: IdentityId(Uuid::new_v5(&MOCK_NAMESPACE, name.as_bytes())),
        account_id: account.id,
        display_name: display_name.to_string(),
        email: email.to_string(),
    };
    vec![
        identity("identity-work", "Alice at Work", "alice.work@gmail.com"),
        identity("identity-club", "Alice (Book Club)", "bookclub@gmail.com"),
    ]
}

/// The signature the first demo account has (the others have none).
pub fn mock_signature(accounts: &[Account]) -> Option<AccountSignature> {
    let account = accounts.first()?;
    Some(AccountSignature {
        account_id: account.id,
        format: ComposeFormat::Plain,
        body: "Alice\nSent from Alcedo".to_string(),
        inlines: Vec::new(),
    })
}

/// Two more approved contacts, in no group, for the GNOME demo only: typing
/// "sa" in To then has something to suggest. The desktop's mock does not use
/// them, because its search suggestions list every contact (and `search.mjs`
/// types `from:sam`).
pub fn mock_extra_contacts(now: DateTime<Utc>) -> Vec<Contact> {
    let contact = |id, email: &str, name: &str| Contact {
        id: ContactId(id),
        email: email.to_string(),
        display_name: name.to_string(),
        nickname: String::new(),
        organization: String::new(),
        notes: String::new(),
        status: ContactStatus::Approved,
        group_ids: Vec::new(),
        created_at: now,
        updated_at: now,
        last_used_at: None,
    };
    vec![
        contact(6, "sam.rivera@example.com", "Sam Rivera"),
        contact(7, "sasha.petrov@example.com", "Sasha Petrov"),
    ]
}

/// What the engine tells a window about writing mail, for the GNOME demo
/// (which has no engine): each account's signature and From addresses, then
/// the snippets, in the real start-up order.
pub fn mock_compose_events(accounts: &[Account]) -> Vec<SyncEvent> {
    let signature = mock_signature(accounts);
    let identities = mock_identities(accounts);
    let mut events = Vec::new();
    for account in accounts {
        events.push(SyncEvent::SignaturesUpdated {
            account: account.id,
            signature: signature
                .clone()
                .filter(|signature| signature.account_id == account.id),
        });
        events.push(SyncEvent::IdentitiesUpdated {
            account: account.id,
            identities: identities
                .iter()
                .filter(|identity| identity.account_id == account.id)
                .cloned()
                .collect(),
        });
    }
    events.push(SyncEvent::SnippetsUpdated {
        snippets: mock_snippets(),
    });
    events
}

/// The `ALCEDO_MOCK` value that starts the demo with accounts whose server
/// refuses the stored sign-in (both apps read it).
pub const AUTH_REQUIRED_MODE: &str = "auth-required";

/// The `ALCEDO_MOCK` value that starts the demo with a first account whose
/// server runs another program's filters (both apps read it; see
/// [`mock_server_scripts`]).
pub const SERVER_RULES_MODE: &str = "server-rules";

/// Which demo start the GNOME app shows. The desktop has more kinds of mock
/// (large, hostile, …) and reads the same values in its own engine choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MockVariant {
    /// The standard demo: every account signed in.
    #[default]
    Standard,
    /// [`AUTH_REQUIRED_MODE`]: see [`mock_sign_in_refusals`].
    AuthRequired,
    /// [`SERVER_RULES_MODE`]: see [`mock_server_scripts`].
    ServerRules,
    /// [`crate::mock_extras::EXTRAS_MODE`]: the demo with the Phase 7 extras
    /// (five more mails, an OpenPGP key for the first account).
    Extras,
}

impl MockVariant {
    /// From the value of `ALCEDO_MOCK`. Values this enum does not know give
    /// the standard demo.
    pub fn from_mock_value(value: &str) -> Self {
        match value {
            AUTH_REQUIRED_MODE => Self::AuthRequired,
            SERVER_RULES_MODE => Self::ServerRules,
            crate::mock_extras::EXTRAS_MODE => Self::Extras,
            _ => Self::Standard,
        }
    }

    /// The server scripts this demo start has (only [`Self::ServerRules`]
    /// has any).
    pub fn server_scripts(self, accounts: &[Account]) -> HashMap<AccountId, MockServerScript> {
        match self {
            Self::ServerRules => mock_server_scripts(accounts),
            Self::Standard | Self::AuthRequired | Self::Extras => HashMap::new(),
        }
    }
}

/// The demo accounts whose server refuses the stored sign-in in
/// [`AUTH_REQUIRED_MODE`], with the error text the real engine reports for
/// each: the Microsoft account's refresh token was revoked
/// (`alcedo-oauth/src/microsoft.rs:122`, `lib.rs:85,132`), the password
/// account's password was changed on the server (`alcedo-imap/src/client.rs:155-158`).
/// One of each, so both ways back in (browser sign-in and a new password) can
/// be tried; the Google account stays signed in.
pub fn mock_sign_in_refusals(accounts: &[Account]) -> Vec<(AccountId, String)> {
    accounts
        .iter()
        .filter_map(|account| {
            let message = match &account.auth {
                AuthMethod::OAuth2 {
                    provider: OAuthProvider::Microsoft,
                } => "auth: microsoft token refresh failed: invalid_grant",
                AuthMethod::Password => REFUSED_LOGIN_MESSAGE,
                AuthMethod::OAuth2 { .. } => return None,
            };
            Some((account.id, message.to_string()))
        })
        .collect()
}

/// What the real engine says when the IMAP server refuses a password login:
/// `Error::Imap("login failed: …")` (`alcedo-imap/src/client.rs:155-158`).
pub const REFUSED_LOGIN_MESSAGE: &str =
    "imap: login failed: NO [AUTHENTICATIONFAILED] Invalid credentials (Failure)";

/// What an account worker sends when its sign-in is refused: `AuthRequired`
/// once, then the status line (`alcedo-sync/src/worker/session.rs:93-106`).
pub fn sign_in_refused_events(account: AccountId, message: &str) -> Vec<SyncEvent> {
    vec![
        SyncEvent::AuthRequired {
            account,
            message: message.to_string(),
        },
        SyncEvent::Status {
            account,
            text: SIGN_IN_REQUIRED_STATUS.to_string(),
        },
    ]
}

/// The status line of a worker waiting for sign-in. The engine sends it
/// untranslated (`alcedo-sync/src/worker/session.rs:105`).
pub const SIGN_IN_REQUIRED_STATUS: &str = "Sign-in required";

/// The start-up events of the GNOME demo in `variant`: the compose events,
/// then, in [`MockVariant::AuthRequired`], each refused account's
/// `AuthRequired` and status; then the rules of every account that signed in
/// (a worker sends them once it is connected, `worker/session.rs:692-694`, so
/// an account waiting for sign-in sends none).
pub fn mock_startup_events(accounts: &[Account], variant: MockVariant) -> Vec<SyncEvent> {
    let mut events = mock_compose_events(accounts);
    let mut refused = HashSet::new();
    if variant == MockVariant::AuthRequired {
        for (account, message) in mock_sign_in_refusals(accounts) {
            events.extend(sign_in_refused_events(account, &message));
            refused.insert(account);
        }
    }
    let mut rules = mock_rules(accounts);
    let scripts = variant.server_scripts(accounts);
    let folders = mock_folders(accounts);
    for account in accounts.iter().filter(|a| !refused.contains(&a.id)) {
        let script = scripts.get(&account.id);
        let account_folders = folders.get(&account.id).map_or(&[][..], Vec::as_slice);
        refresh_rule_executions(&mut rules, account.id, script, account_folders);
        events.push(rules_updated_event(account.id, &rules, script));
    }
    events
}

/// A stable id in the mock namespace, for things the demo makes while it
/// runs (an added account).
pub(crate) fn mock_uuid(name: &str) -> Uuid {
    Uuid::new_v5(&MOCK_NAMESPACE, name.as_bytes())
}

/// The demo text snippets, in the order the store lists them.
pub fn mock_snippets() -> Vec<Snippet> {
    let snippet = |position: i32, name: &str, body: &str| Snippet {
        id: SnippetId(Uuid::new_v5(&MOCK_NAMESPACE, name.as_bytes())),
        name: name.to_string(),
        format: ComposeFormat::Plain,
        body: body.to_string(),
        position,
    };
    vec![
        snippet(0, "Thanks", "Thank you, I appreciate it."),
        snippet(
            1,
            "Meeting request",
            "Do you have time for a short call this week? Any afternoon works for me.",
        ),
        snippet(
            2,
            "Out of office",
            "I am away until Monday and will answer when I am back.",
        ),
    ]
}

/// The people the demo accounts wrote to, newest first, as the store derives
/// them from sent mail.
pub fn mock_sent_recipients<'a>(
    envelopes: &[Envelope],
    folders: impl IntoIterator<Item = &'a Folder>,
    accounts: &[Account],
) -> Vec<Address> {
    let sent_folders: HashSet<FolderId> = folders
        .into_iter()
        .filter(|folder| folder.special == SpecialUse::Sent)
        .map(|folder| folder.id)
        .collect();
    let own: HashMap<AccountId, &str> = accounts
        .iter()
        .map(|account| (account.id, account.email.as_str()))
        .collect();
    let mut sent: Vec<&Envelope> = envelopes
        .iter()
        .filter(|envelope| sent_folders.contains(&envelope.folder_id))
        .collect();
    sent.sort_by(|a, b| b.date.cmp(&a.date));
    let mut seen = HashSet::new();
    let mut recipients = Vec::new();
    for envelope in sent {
        let own = own.get(&envelope.account_id).copied().unwrap_or("");
        for address in envelope.to.iter().chain(envelope.cc.iter()) {
            if !address.email.is_empty()
                && !address.email.eq_ignore_ascii_case(own)
                && seen.insert(address.email.to_ascii_lowercase())
            {
                recipients.push(address.clone());
            }
        }
    }
    recipients
}

/// The blocked contact of the demo address book ([`mock_contacts`]). Ids 6
/// and 7 are [`mock_extra_contacts`].
pub const BLOCKED_CONTACT_ID: ContactId = ContactId(8);
pub const BLOCKED_CONTACT_NAME: &str = "Daily Deals";
pub const BLOCKED_CONTACT_EMAIL: &str = "deals@offers.example";

/// When the demo rules were made: fixed, so every call gives the same rules
/// (the store lists rules by position, then by this).
fn mock_rules_created_at() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 5, 9, 0, 0)
        .single()
        .expect("a valid fixed time")
}

/// The first demo account's message rules, in list order: two on, one off;
/// the other accounts have none (the empty state). "Invoices" moves the one
/// invoice in Alice's Inbox to Projects/Work and "Security alerts" stars the
/// alert, so running the rules on that Inbox changes two messages. The last
/// rule tests for an attachment, which no mail server can, so it stays on
/// this computer when the server takes the others ([`rule_can_run_on_server`]).
pub fn mock_rules(accounts: &[Account]) -> Vec<MessageRule> {
    let Some(alice) = accounts.first() else {
        return Vec::new();
    };
    let created_at = mock_rules_created_at();
    let rule =
        |position: i32, name: &str, enabled: bool, condition: RuleCondition, action: RuleAction| {
            let actions = vec![action];
            MessageRule {
                id: RuleId(mock_uuid(&format!("rule-{name}"))),
                account_id: alice.id,
                name: name.to_string(),
                enabled,
                position,
                match_mode: RuleMatchMode::All,
                stop_processing: default_stop_processing(&actions),
                conditions: vec![condition],
                actions,
                execution: RuleExecution::Client,
                created_at,
                updated_at: created_at,
            }
        };
    let subject_contains = |value: &str| RuleCondition {
        field: RuleField::Subject,
        op: RuleOp::Contains,
        value: value.to_string(),
    };
    vec![
        rule(
            0,
            "Invoices",
            true,
            subject_contains("invoice"),
            RuleAction::MoveToFolder(projects_work_folder_id(0)),
        ),
        rule(
            1,
            "Security alerts",
            true,
            subject_contains("security alert"),
            RuleAction::Star,
        ),
        rule(
            2,
            "Keep attachments",
            false,
            RuleCondition {
                field: RuleField::HasAttachment,
                op: RuleOp::Contains,
                value: String::new(),
            },
            RuleAction::CopyToFolder(projects_home_folder_id(0)),
        ),
    ]
}

/// What a demo account's mail server holds for filters. An account with
/// none cannot run rules on the server at all (no back end, as every account
/// of the public build: `ServerRulesStatus::Unavailable`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MockServerScript {
    /// A filter script Alcedo did not write is active
    /// (`ServerRulesStatus::ForeignActive`), with what Alcedo can show of it.
    Foreign(ServerRulesPreview),
    /// Alcedo's own rules are on the server (`ServerRulesStatus::Ready`).
    Alcedo,
}

impl MockServerScript {
    /// What the engine's probe reports for this script
    /// (`alcedo-sync/src/worker/rules.rs:48-54`); `None` is an account with no
    /// back end.
    pub fn status(script: Option<&Self>) -> ServerRulesStatus {
        match script {
            None => ServerRulesStatus::Unavailable,
            Some(Self::Foreign(preview)) => ServerRulesStatus::ForeignActive {
                name: preview.script_name.clone(),
            },
            Some(Self::Alcedo) => ServerRulesStatus::Ready,
        }
    }
}

/// The server scripts of [`SERVER_RULES_MODE`]: the first account's server
/// runs a script of another mail program, three filters Alcedo can show and
/// two it cannot. The other accounts cannot run rules on the server.
pub fn mock_server_scripts(accounts: &[Account]) -> HashMap<AccountId, MockServerScript> {
    let Some(alice) = accounts.first() else {
        return HashMap::new();
    };
    let view = |name: &str, field, op, value: &str, action| ServerRuleView {
        name: name.to_string(),
        match_mode: RuleMatchMode::All,
        stop_processing: false,
        conditions: vec![RuleCondition {
            field,
            op,
            value: value.to_string(),
        }],
        actions: vec![action],
    };
    let preview = ServerRulesPreview {
        script_name: "roundcube".to_string(),
        fingerprint: "mock-roundcube-1".to_string(),
        rules: vec![
            view(
                "Receipts",
                RuleField::Subject,
                RuleOp::Contains,
                "receipt",
                ServerRuleAction::MoveToFolder {
                    imap_name: "Projects/Work".to_string(),
                    folder_id: Some(projects_work_folder_id(0)),
                },
            ),
            view(
                "Mailing lists",
                RuleField::From,
                RuleOp::Contains,
                "lists.",
                ServerRuleAction::MarkRead,
            ),
            view(
                "Old shop",
                RuleField::From,
                RuleOp::Is,
                "news@shop.example",
                ServerRuleAction::MoveToTrash,
            ),
        ],
        unsupported_count: 2,
    };
    HashMap::from([(alice.id, MockServerScript::Foreign(preview))])
}

/// Set each of `account`'s rules to run where the engine would put it after a
/// change (`refresh_rule_executions`, `worker/rules.rs:59-79`): on the server
/// when Alcedo's rules are there and the rule can run on it with the
/// account's `folders` (the back end's default `can_publish`), else in Alcedo.
pub fn refresh_rule_executions(
    rules: &mut [MessageRule],
    account: AccountId,
    script: Option<&MockServerScript>,
    folders: &[Folder],
) {
    let ready = matches!(script, Some(MockServerScript::Alcedo));
    for rule in rules.iter_mut().filter(|rule| rule.account_id == account) {
        rule.execution = if ready && rule_can_run_on_server(rule, folders) {
            RuleExecution::Server
        } else {
            RuleExecution::Client
        };
    }
}

/// The `RulesUpdated` an account worker sends (`emit_rules`,
/// `worker/rules.rs:101-128`): the account's rules as the store lists them
/// (by position, then by when made), the server's status, and the preview of
/// a foreign script only while that script is active.
pub fn rules_updated_event(
    account: AccountId,
    rules: &[MessageRule],
    script: Option<&MockServerScript>,
) -> SyncEvent {
    let mut listed: Vec<MessageRule> = rules
        .iter()
        .filter(|rule| rule.account_id == account)
        .cloned()
        .collect();
    listed.sort_by(|a, b| {
        a.position
            .cmp(&b.position)
            .then_with(|| a.created_at.cmp(&b.created_at))
    });
    let preview = match script {
        Some(MockServerScript::Foreign(preview)) => Some(preview.clone()),
        _ => None,
    };
    SyncEvent::RulesUpdated {
        account,
        rules: listed,
        server_rules: MockServerScript::status(script),
        preview,
    }
}

/// Subject of the demo mail that [`MockData::add_conversation_replies`]
/// answers.
pub(crate) const CONVERSATION_SUBJECT: &str = "Team lunch on Friday?";

fn inbox_folder_id(account_index: usize) -> FolderId {
    FolderId((account_index + 1) as i64)
}

fn sent_folder_id(account_index: usize) -> FolderId {
    FolderId(100 + account_index as i64)
}

fn trash_folder_id(account_index: usize) -> FolderId {
    FolderId(200 + account_index as i64)
}

fn junk_folder_id(account_index: usize) -> FolderId {
    FolderId(500 + account_index as i64)
}

fn drafts_folder_id(account_index: usize) -> FolderId {
    FolderId(700 + account_index as i64)
}

fn nosel_folder_id(account_index: usize) -> FolderId {
    FolderId(300 + account_index as i64)
}

fn projects_folder_id(account_index: usize) -> FolderId {
    FolderId(400 + account_index as i64)
}

fn projects_work_folder_id(account_index: usize) -> FolderId {
    FolderId(401 + account_index as i64)
}

fn projects_home_folder_id(account_index: usize) -> FolderId {
    FolderId(402 + account_index as i64)
}

pub(crate) fn is_gmail(account: &Account) -> bool {
    account.imap_host == OAuthProvider::Google.imap_host() || account.email.ends_with("@gmail.com")
}

#[expect(clippy::too_many_lines)]
pub(crate) fn mock_folders(accounts: &[Account]) -> HashMap<AccountId, Vec<Folder>> {
    accounts
        .iter()
        .enumerate()
        .map(|(account_index, account)| {
            let mut folders = Vec::new();

            if is_gmail(account) {
                folders.push(Folder {
                    id: nosel_folder_id(account_index),
                    account_id: account.id,
                    imap_name: "[Gmail]".to_string(),
                    delimiter: "/".to_string(),
                    special: SpecialUse::Other,
                    selectable: false,
                    uidvalidity: None,
                    uidnext: None,
                    highest_modseq: None,
                    unread: 0,
                    total: 0,
                });
            }

            let sent_imap_name = if is_gmail(account) {
                "[Gmail]/Sent Mail".to_string()
            } else {
                "Sent".to_string()
            };
            let drafts_imap_name = if is_gmail(account) {
                "[Gmail]/Drafts".to_string()
            } else {
                "Drafts".to_string()
            };
            let junk_imap_name = if is_gmail(account) {
                "[Gmail]/Spam".to_string()
            } else {
                "Junk".to_string()
            };

            // The first account's inbox also holds the rich mails (all unread),
            // and each inbox its own HTML samples.
            let (html_total, html_unread) = html_message_counts(account_index);
            let inbox_unread = 10 + html_unread;
            let inbox_total = (if account_index == 0 { 11 } else { 10 }) + html_total;
            let sent_unread = if account_index == 0 { 2 } else { 0 };
            let sent_total = if account_index == 0 { 2 } else { 0 };

            folders.extend([
                Folder {
                    id: inbox_folder_id(account_index),
                    account_id: account.id,
                    imap_name: "INBOX".to_string(),
                    delimiter: "/".to_string(),
                    special: SpecialUse::Inbox,
                    selectable: true,
                    uidvalidity: None,
                    uidnext: None,
                    highest_modseq: None,
                    unread: inbox_unread,
                    total: inbox_total,
                },
                Folder {
                    id: drafts_folder_id(account_index),
                    account_id: account.id,
                    imap_name: drafts_imap_name,
                    delimiter: "/".to_string(),
                    special: SpecialUse::Drafts,
                    selectable: true,
                    uidvalidity: None,
                    uidnext: None,
                    highest_modseq: None,
                    unread: 0,
                    total: 0,
                },
                Folder {
                    id: sent_folder_id(account_index),
                    account_id: account.id,
                    imap_name: sent_imap_name,
                    delimiter: "/".to_string(),
                    special: SpecialUse::Sent,
                    selectable: true,
                    uidvalidity: None,
                    uidnext: None,
                    highest_modseq: None,
                    unread: sent_unread,
                    total: sent_total,
                },
                Folder {
                    id: trash_folder_id(account_index),
                    account_id: account.id,
                    imap_name: "Trash".to_string(),
                    delimiter: "/".to_string(),
                    special: SpecialUse::Trash,
                    selectable: true,
                    uidvalidity: None,
                    uidnext: None,
                    highest_modseq: None,
                    unread: 0,
                    total: 0,
                },
                Folder {
                    id: junk_folder_id(account_index),
                    account_id: account.id,
                    imap_name: junk_imap_name,
                    delimiter: "/".to_string(),
                    special: SpecialUse::Junk,
                    selectable: true,
                    uidvalidity: None,
                    uidnext: None,
                    highest_modseq: None,
                    unread: 0,
                    total: 0,
                },
            ]);

            if is_gmail(account) {
                folders.extend([
                    Folder {
                        id: projects_folder_id(account_index),
                        account_id: account.id,
                        imap_name: "Projects".to_string(),
                        delimiter: "/".to_string(),
                        special: SpecialUse::Other,
                        selectable: true,
                        uidvalidity: None,
                        uidnext: None,
                        highest_modseq: None,
                        unread: 0,
                        total: 0,
                    },
                    Folder {
                        id: projects_work_folder_id(account_index),
                        account_id: account.id,
                        imap_name: "Projects/Work".to_string(),
                        delimiter: "/".to_string(),
                        special: SpecialUse::Other,
                        selectable: true,
                        uidvalidity: None,
                        uidnext: None,
                        highest_modseq: None,
                        unread: 1,
                        total: 1,
                    },
                    Folder {
                        id: projects_home_folder_id(account_index),
                        account_id: account.id,
                        imap_name: "Projects/Home".to_string(),
                        delimiter: "/".to_string(),
                        special: SpecialUse::Other,
                        selectable: true,
                        uidvalidity: None,
                        uidnext: None,
                        highest_modseq: None,
                        unread: 0,
                        total: 0,
                    },
                ]);
            }

            (account.id, folders)
        })
        .collect()
}

pub(crate) fn mock_accounts() -> Vec<Account> {
    vec![
        Account {
            id: AccountId(Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap()),
            email: "alice@gmail.com".to_string(),
            username: "alice@gmail.com".to_string(),
            split_credentials: false,
            smtp_username: String::new(),
            display_name: "Alice Gmail".to_string(),
            sender_name: String::new(),
            imap_host: OAuthProvider::Google.imap_host().to_string(),
            imap_port: 993,
            smtp_host: OAuthProvider::Google.smtp_host().to_string(),
            smtp_port: 465,
            smtp_starttls: false,
            auth: AuthMethod::OAuth2 {
                provider: OAuthProvider::Google,
            },
            accent_color: "#3584e4".to_string(),
            avatar_text: String::new(),
            avatar_image: Vec::new(),
        },
        Account {
            id: AccountId(Uuid::parse_str("22222222-2222-2222-2222-222222222222").unwrap()),
            email: "bob@outlook.com".to_string(),
            username: "bob@outlook.com".to_string(),
            split_credentials: false,
            smtp_username: String::new(),
            display_name: "Bob Outlook".to_string(),
            sender_name: String::new(),
            imap_host: OAuthProvider::Microsoft.imap_host().to_string(),
            imap_port: 993,
            smtp_host: OAuthProvider::Microsoft.smtp_host().to_string(),
            smtp_port: 587,
            smtp_starttls: true,
            auth: AuthMethod::OAuth2 {
                provider: OAuthProvider::Microsoft,
            },
            accent_color: "#8661c5".to_string(),
            avatar_text: String::new(),
            avatar_image: Vec::new(),
        },
        Account {
            id: AccountId(Uuid::parse_str("33333333-3333-3333-3333-333333333333").unwrap()),
            email: "carol@yahoo.com".to_string(),
            username: "carol@yahoo.com".to_string(),
            split_credentials: false,
            smtp_username: String::new(),
            display_name: "Carol Yahoo".to_string(),
            sender_name: String::new(),
            imap_host: "imap.mail.yahoo.com".to_string(),
            imap_port: 993,
            smtp_host: "smtp.mail.yahoo.com".to_string(),
            smtp_port: 465,
            smtp_starttls: false,
            auth: AuthMethod::Password,
            accent_color: "#720e9e".to_string(),
            avatar_text: String::new(),
            avatar_image: Vec::new(),
        },
    ]
}

fn html_message_counts(account_index: usize) -> (u32, u32) {
    let in_account = HTML_MESSAGES
        .iter()
        .filter(|message| message.account_index == account_index);
    let total = in_account.clone().count() as u32;
    let unread = in_account.filter(|message| !message.seen).count() as u32;
    (total, unread)
}

struct PlainMessage {
    sender: (&'static str, &'static str),
    subject: &'static str,
    snippet: &'static str,
    body: &'static str,
    signoff: &'static str,
    has_attachments: bool,
}

const PLAIN_MESSAGES: [PlainMessage; MOCK_MESSAGES_PER_ACCOUNT] = [
    PlainMessage {
        sender: ("Jordan Lee", "jordan@example.com"),
        subject: "Project kickoff notes",
        snippet: "Thanks for joining today. Here are the action items we agreed on.",
        body: "Thanks for joining today. Here are the action items we agreed on:\n\n\
               - Draft the project brief by Wednesday\n\
               - Share the timeline with the wider team\n\
               - Book a check-in for next Monday\n\n\
               Let me know if I missed anything.",
        signoff: "Best,\n{from}",
        has_attachments: false,
    },
    PlainMessage {
        sender: ("Priya Shah", "priya@company.io"),
        subject: "Re: Design review feedback",
        snippet: "I left a few comments inline. Overall this is looking great.",
        body: "I left a few comments inline on the latest mockups. Overall this is looking great, \
               and the new navigation feels much clearer.\n\n\
               The two things I would revisit are the spacing in the sidebar and the contrast on \
               the secondary buttons. Happy to hop on a call if that is easier.",
        signoff: "Thanks,\n{from}",
        has_attachments: false,
    },
    PlainMessage {
        sender: ("Notifications", "noreply@service.dev"),
        subject: "Your weekly digest",
        snippet: "Here is what happened in your workspace this week.",
        body: "Here is what happened in your workspace this week:\n\n\
               - 12 new comments on your projects\n\
               - 3 tasks completed by your team\n\
               - 2 upcoming deadlines\n\n\
               You can change how often you get this digest in your notification settings.",
        signoff: "The Service Team",
        has_attachments: false,
    },
    PlainMessage {
        sender: ("Sam Rivera", "sam@client.org"),
        subject: "Invoice #1042 attached",
        snippet: "Please find the invoice attached. Payment is due within 14 days.",
        body: "Please find the invoice attached. Payment is due within 14 days of the invoice \
               date.\n\n\
               If anything looks off, just reply to this email and I will sort it out right away.",
        signoff: "Kind regards,\n{from}",
        has_attachments: true,
    },
    PlainMessage {
        sender: ("Priya Shah", "priya@company.io"),
        subject: "Meeting moved to Thursday",
        snippet: "Can we push the sync to 3pm? I have a conflict at 2.",
        body: "Can we push the sync to 3pm on Thursday? I have a conflict at 2.\n\n\
               I have attached an updated invite, so just accept it if the new time works for you.",
        signoff: "Thanks,\n{from}",
        has_attachments: true,
    },
    PlainMessage {
        sender: ("HR Team", "hr@company.io"),
        subject: "Welcome to the team",
        snippet: "We are so glad you are joining us. Here is what to expect on your first day.",
        body: "We are so glad you are joining us. Your laptop and accounts will be ready on your \
               first day, and your buddy will meet you at the front desk at 9:30.\n\n\
               If you have any questions before then, just reply here.",
        signoff: "Warm wishes,\nThe HR Team",
        has_attachments: false,
    },
    PlainMessage {
        sender: ("Notifications", "noreply@service.dev"),
        subject: "Security alert: new sign-in",
        snippet: "We noticed a new sign-in to your account from a Linux computer.",
        body: "We noticed a new sign-in to your account from a Linux computer.\n\n\
               If this was you, there is nothing to do. If it was not, please reset your password \
               right away.",
        signoff: "The Service Team",
        has_attachments: false,
    },
    PlainMessage {
        sender: ("Jordan Lee", "jordan@example.com"),
        subject: "Team lunch on Friday?",
        snippet: "A few of us are heading out for lunch on Friday around 12:30.",
        body: "A few of us are heading out for lunch on Friday around 12:30. There is a new place \
               around the corner that does great noodles.\n\n\
               Want to join? Let me know by Thursday so I can book a table.",
        signoff: "Cheers,\n{from}",
        has_attachments: false,
    },
    PlainMessage {
        sender: ("Priya Shah", "priya@company.io"),
        subject: "Fwd: Conference registration",
        snippet: "Forwarding the registration details for the conference in March.",
        body: "Forwarding the registration details for the conference in March. Early-bird pricing \
               ends next Friday, so if you would like to go, let us sign up soon.\n\n\
               The programme is attached.",
        signoff: "Best,\n{from}",
        has_attachments: true,
    },
    PlainMessage {
        sender: ("Sam Rivera", "sam@client.org"),
        subject: "Quick question about the API",
        snippet: "Will the messages endpoint stay paginated by cursor?",
        body: "Quick question about the API: will the messages endpoint stay paginated by cursor, \
               or will offset paging come back? I am updating our integration this week and want \
               to build it the right way.\n\n\
               Thanks!",
        signoff: "{from}",
        has_attachments: false,
    },
];

fn first_name(name: &str) -> &str {
    name.split_whitespace().next().unwrap_or(name)
}

fn plain_body(message: &PlainMessage, to: &[Address], from: &[Address]) -> String {
    let greeting_name = to
        .first()
        .and_then(|addr| addr.name.as_deref())
        .map(first_name)
        .unwrap_or("there");
    let from_name = from
        .first()
        .and_then(|addr| addr.name.as_deref())
        .map(first_name)
        .unwrap_or_default();
    format!(
        "Hi {greeting_name},\n\n{}\n\n{}",
        message.body,
        message.signoff.replace("{from}", from_name)
    )
}

fn base_envelope(
    id: MessageId,
    account: &Account,
    folder_id: FolderId,
    uid: u32,
    date: DateTime<Utc>,
    subject: &str,
) -> Envelope {
    Envelope {
        id,
        account_id: account.id,
        folder_id,
        uid,
        thread_id: mock_thread_id(id),
        date,
        subject: subject.to_string(),
        from: Vec::new(),
        to: Vec::new(),
        cc: Vec::new(),
        reply_to: Vec::new(),
        sender: Vec::new(),
        routing: None,
        snippet: String::new(),
        seen: true,
        flagged: false,
        answered: false,
        draft: false,
        has_attachments: false,
        deleted_at: None,
        account_accent: account.accent_color.clone(),
        account_avatar: account.avatar_chip(),
        size_bytes: 0,
    }
}

/// The text, HTML and inline image of one HTML sample, as the reader gets it.
fn html_message_body(message: &HtmlMessage) -> MockBody {
    let cids = message
        .inline
        .iter()
        .map(|image| CidInline {
            sha256: format!("{:x}", Sha256::digest(image.bytes)),
            mime: image.mime.to_string(),
            bytes: image.bytes.to_vec(),
            cid: Some(image.cid.to_string()),
        })
        .collect();
    MockBody {
        html: message.html.to_string(),
        text: message.text.to_string(),
        cids,
        ..MockBody::default()
    }
}

type MockEnvelopes = (
    Vec<Envelope>,
    HashMap<MessageId, String>,
    HashMap<MessageId, MockBody>,
);

#[expect(clippy::too_many_lines)]
fn mock_envelopes(accounts: &[Account], now: DateTime<Utc>) -> MockEnvelopes {
    let mut envelopes = Vec::new();
    let mut bodies = HashMap::new();
    let mut message_id: i64 = 1;

    for (account_index, account) in accounts.iter().enumerate() {
        let inbox_id = inbox_folder_id(account_index);
        let sent_id = sent_folder_id(account_index);
        let per_account = MOCK_MESSAGES_PER_ACCOUNT;

        for (offset, message) in PLAIN_MESSAGES.iter().enumerate() {
            let folder_id = if account_index == 0 && offset < 2 {
                sent_id
            } else {
                inbox_id
            };
            let global = account_index * per_account + offset;
            let (sender_name, sender_email) = message.sender;
            let id = MessageId(message_id);
            message_id += 1;

            let hours_ago = (global as i64 * 3) + account_index as i64;
            let date = now - Duration::hours(hours_ago);
            let seen = !global.is_multiple_of(3);
            let flagged = global.is_multiple_of(7);

            let (from, to, cc) = if folder_id == sent_id {
                let from_addr = Address {
                    name: Some(account.display_name.clone()),
                    email: account.email.clone(),
                };
                if account_index == 0 && offset == 0 {
                    (
                        vec![from_addr],
                        vec![Address {
                            name: Some("Jordan Lee".to_string()),
                            email: "jordan@example.com".to_string(),
                        }],
                        vec![],
                    )
                } else {
                    (
                        vec![from_addr],
                        vec![Address {
                            name: Some("Sam Rivera".to_string()),
                            email: "sam@client.org".to_string(),
                        }],
                        vec![Address {
                            name: Some("Priya Shah".to_string()),
                            email: "priya@company.io".to_string(),
                        }],
                    )
                }
            } else {
                (
                    vec![Address {
                        name: Some(sender_name.to_string()),
                        email: sender_email.to_string(),
                    }],
                    vec![Address {
                        name: Some(account.display_name.clone()),
                        email: account.email.clone(),
                    }],
                    vec![],
                )
            };

            bodies.insert(id, plain_body(message, &to, &from));

            let mut envelope = base_envelope(
                id,
                account,
                folder_id,
                (offset + 1) as u32,
                date,
                message.subject,
            );
            envelope.from = from;
            envelope.to = to;
            envelope.cc = cc;
            envelope.snippet = message.snippet.to_string();
            envelope.seen = seen;
            envelope.flagged = flagged;
            envelope.has_attachments = message.has_attachments;
            envelopes.push(envelope);
        }
    }

    let mut rich = HashMap::new();
    let rich_mails = rich_standard_mails();
    let rich_count = rich_mails.len();
    if let Some(account) = accounts.first() {
        let inbox = inbox_folder_id(0);
        for (offset, mail) in rich_mails.into_iter().enumerate() {
            let id = MessageId(message_id);
            message_id += 1;
            let mut envelope = mail.envelope(account, inbox, id, now - mail.age);
            envelope.uid = (MOCK_MESSAGES_PER_ACCOUNT + offset + 1) as u32;
            bodies.insert(id, mail.body.text.clone());
            rich.insert(id, mail.body);
            envelopes.push(envelope);
        }
    }

    // HTML samples take uids after the rich mails, which share the first inbox.
    for (index, message) in HTML_MESSAGES.iter().enumerate() {
        let Some(account) = accounts.get(message.account_index) else {
            continue;
        };
        let id = MessageId(message_id);
        message_id += 1;

        let mut envelope = base_envelope(
            id,
            account,
            inbox_folder_id(message.account_index),
            (MOCK_MESSAGES_PER_ACCOUNT + rich_count + index + 1) as u32,
            now - Duration::minutes(message.minutes_ago),
            message.subject,
        );
        envelope.from = vec![Address {
            name: Some(message.sender.0.to_string()),
            email: message.sender.1.to_string(),
        }];
        envelope.to = vec![Address {
            name: Some(account.display_name.clone()),
            email: account.email.clone(),
        }];
        envelope.snippet = message.snippet.to_string();
        envelope.seen = message.seen;
        envelope.flagged = message.flagged;
        envelopes.push(envelope);

        bodies.insert(id, message.text.to_string());
        rich.insert(id, html_message_body(message));
    }

    envelopes.sort_by(|a, b| b.date.cmp(&a.date));
    (envelopes, bodies, rich)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_gnome_demo_hears_about_every_account_then_the_snippets_like_the_engine_start_up() {
        let accounts = mock_accounts();
        let events = mock_compose_events(&accounts);

        assert_eq!(events.len(), accounts.len() * 2 + 1);
        for (account, pair) in accounts.iter().zip(events.chunks(2)) {
            let SyncEvent::SignaturesUpdated {
                account: signed,
                signature,
            } = &pair[0]
            else {
                panic!("expected the signature first, got {:?}", pair[0]);
            };
            let SyncEvent::IdentitiesUpdated {
                account: addressed,
                identities,
            } = &pair[1]
            else {
                panic!("expected the From addresses second, got {:?}", pair[1]);
            };
            assert_eq!((*signed, *addressed), (account.id, account.id));
            // Only the first account has a signature and extra From addresses.
            let is_first = account.id == accounts[0].id;
            assert_eq!(signature.is_some(), is_first);
            assert_eq!(identities.len(), if is_first { 2 } else { 0 });
        }
        let Some(SyncEvent::SnippetsUpdated { snippets }) = events.last() else {
            panic!("the snippets come last");
        };
        assert_eq!(snippets.len(), 3);
    }

    #[test]
    fn the_extra_demo_contacts_are_approved_and_answer_to_sa() {
        let extra = mock_extra_contacts(Utc::now());
        assert!(extra.iter().all(|c| c.status == ContactStatus::Approved));
        let (base, _) = mock_contacts(Utc::now());
        let taken: HashSet<_> = base.iter().map(|c| c.id).collect();
        assert!(extra.iter().all(|c| !taken.contains(&c.id)));
        assert!(
            extra
                .iter()
                .all(|c| c.display_name.to_lowercase().starts_with("sa"))
        );
    }

    #[test]
    fn mock_folder_ids_are_unique_and_match_envelopes() {
        let mock = MockData::new();
        let mut ids = HashSet::new();
        for folders in mock.folders.values() {
            for folder in folders {
                assert!(
                    ids.insert(folder.id),
                    "duplicate mock folder id {:?}",
                    folder.id
                );
            }
        }
        for envelope in &mock.envelopes {
            assert!(
                ids.contains(&envelope.folder_id),
                "envelope folder {:?} is not in mock folders",
                envelope.folder_id
            );
        }
    }

    #[test]
    fn replies_make_one_conversation_of_three_in_one_folder() {
        let now = Utc::now();
        let mut mock = MockData::new_at(now);
        let before = mock.envelopes.len();
        mock.add_conversation_replies();

        let threads = alcedo_core::group_envelopes(&mock.envelopes);
        let long: Vec<_> = threads.iter().filter(|t| t.message_count > 1).collect();
        assert_eq!(long.len(), 1);
        let thread = long[0];
        assert_eq!(thread.message_count, 3);
        assert_eq!(mock.envelopes.len(), before + 2);
        let original = &thread.members[0];
        assert_eq!(original.subject, CONVERSATION_SUBJECT);
        for reply in &thread.members[1..] {
            assert_eq!(reply.folder_id, original.folder_id);
            assert!(reply.date > original.date && reply.date < now);
            assert!(mock.bodies.contains_key(&reply.id));
        }
        let ids: HashSet<_> = mock.envelopes.iter().map(|env| env.id).collect();
        assert_eq!(ids.len(), mock.envelopes.len(), "ids stay unique");
        assert!(mock.envelopes.windows(2).all(|p| p[0].date >= p[1].date));
    }

    #[test]
    fn only_the_auth_required_value_picks_the_auth_required_demo() {
        assert_eq!(
            MockVariant::from_mock_value("auth-required"),
            MockVariant::AuthRequired
        );
        for other in ["1", "", "large", "Auth-Required"] {
            assert_eq!(MockVariant::from_mock_value(other), MockVariant::Standard);
        }
    }

    #[test]
    fn the_microsoft_and_the_password_account_must_sign_in_again() {
        let accounts = mock_accounts();

        let refused: Vec<&str> = mock_sign_in_refusals(&accounts)
            .into_iter()
            .map(|(id, _)| {
                accounts
                    .iter()
                    .find(|account| account.id == id)
                    .map(|account| account.email.as_str())
                    .unwrap()
            })
            .collect();

        assert_eq!(refused, ["bob@outlook.com", "carol@yahoo.com"]);
    }

    #[test]
    fn every_refusal_is_one_the_app_treats_as_a_sign_in_failure() {
        for (_, message) in mock_sign_in_refusals(&mock_accounts()) {
            let (kind, rest) = message.split_once(": ").unwrap();
            let error = match kind {
                "auth" => alcedo_core::Error::Auth(rest.into()),
                "imap" => alcedo_core::Error::Imap(rest.into()),
                other => panic!("unexpected kind {other}"),
            };
            assert!(alcedo_core::is_auth_failure(&error), "{message}");
        }
    }

    /// The account of each `RulesUpdated` in `events`, in order.
    fn ruled_accounts(events: &[SyncEvent]) -> Vec<AccountId> {
        events
            .iter()
            .filter_map(|event| match event {
                SyncEvent::RulesUpdated { account, .. } => Some(*account),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_gnome_demo_start_sends_every_accounts_rules_after_the_compose_events() {
        let accounts = mock_accounts();
        let compose = mock_compose_events(&accounts).len();

        let standard = mock_startup_events(&accounts, MockVariant::Standard);

        assert_eq!(standard.len(), compose + accounts.len());
        let ids: Vec<AccountId> = accounts.iter().map(|account| account.id).collect();
        assert_eq!(ruled_accounts(&standard[compose..]), ids);
    }

    #[test]
    fn the_gnome_auth_required_start_adds_the_refusals_and_only_the_signed_in_rules() {
        let accounts = mock_accounts();
        let compose = mock_compose_events(&accounts).len();

        let auth_required = mock_startup_events(&accounts, MockVariant::AuthRequired);

        let added = &auth_required[compose..];
        assert!(matches!(
            added,
            [
                SyncEvent::AuthRequired { account: bob, .. },
                SyncEvent::Status { text: bob_status, .. },
                SyncEvent::AuthRequired { account: carol, .. },
                SyncEvent::Status { text: carol_status, .. },
                SyncEvent::RulesUpdated { account: alice, .. },
            ] if *bob == accounts[1].id
                && *carol == accounts[2].id
                && *alice == accounts[0].id
                && bob_status == SIGN_IN_REQUIRED_STATUS
                && carol_status == SIGN_IN_REQUIRED_STATUS
        ));
    }

    #[test]
    fn alice_has_three_demo_rules_one_off_and_the_other_accounts_none() {
        let accounts = mock_accounts();
        let rules = mock_rules(&accounts);

        assert!(rules.iter().all(|rule| rule.account_id == accounts[0].id));
        let names: Vec<(&str, bool)> = rules
            .iter()
            .map(|rule| (rule.name.as_str(), rule.enabled))
            .collect();
        assert_eq!(
            names,
            [
                ("Invoices", true),
                ("Security alerts", true),
                ("Keep attachments", false)
            ]
        );
        let positions: Vec<i32> = rules.iter().map(|rule| rule.position).collect();
        assert_eq!(positions, [0, 1, 2]);
        let ids: HashSet<RuleId> = rules.iter().map(|rule| rule.id).collect();
        assert_eq!(ids.len(), 3, "ids are unique");
        assert_eq!(mock_rules(&accounts), rules, "the same every time");
    }

    #[test]
    fn every_demo_rule_passes_the_editors_check_and_names_folders_alice_has() {
        let accounts = mock_accounts();
        let folders = mock_folders(&accounts);
        let alice: HashSet<FolderId> = folders[&accounts[0].id].iter().map(|f| f.id).collect();

        for rule in mock_rules(&accounts) {
            assert_eq!(alcedo_core::validate_rule(&rule), Ok(()), "{}", rule.name);
            for action in &rule.actions {
                if let RuleAction::MoveToFolder(id) | RuleAction::CopyToFolder(id) = action {
                    assert!(alice.contains(id), "{} names folder {}", rule.name, id.0);
                }
            }
        }
    }

    #[test]
    fn running_alices_rules_on_her_inbox_moves_the_invoice_and_stars_the_alert() {
        let mock = MockData::new();
        let inbox = inbox_folder_id(0);
        let mail: Vec<Envelope> = mock
            .envelopes
            .iter()
            .filter(|envelope| envelope.folder_id == inbox)
            .cloned()
            .collect();

        let plans = alcedo_core::plan_rules(&mock_rules(&mock.accounts), &mail, None);

        let subject = |id: MessageId| {
            mail.iter()
                .find(|envelope| envelope.id == id)
                .map(|envelope| envelope.subject.clone())
                .unwrap()
        };
        let planned: Vec<(String, Option<FolderId>, Option<bool>)> = plans
            .iter()
            .map(|plan| (subject(plan.message_id), plan.moves, plan.flagged))
            .collect();
        assert_eq!(
            planned,
            [
                (
                    "Invoice #1042 attached".to_string(),
                    Some(projects_work_folder_id(0)),
                    None
                ),
                ("Security alert: new sign-in".to_string(), None, Some(true)),
            ]
        );
        assert!(
            plans.iter().all(|plan| plan.copies.is_empty()),
            "the copy rule is off"
        );
    }

    #[test]
    fn only_the_server_rules_demo_has_a_server_script_and_only_on_alice() {
        let accounts = mock_accounts();
        assert_eq!(
            MockVariant::from_mock_value(SERVER_RULES_MODE),
            MockVariant::ServerRules
        );
        assert!(MockVariant::Standard.server_scripts(&accounts).is_empty());
        assert!(
            MockVariant::AuthRequired
                .server_scripts(&accounts)
                .is_empty()
        );

        let scripts = MockVariant::ServerRules.server_scripts(&accounts);

        assert_eq!(scripts.len(), 1);
        let Some(MockServerScript::Foreign(preview)) = scripts.get(&accounts[0].id) else {
            panic!("Alice's server runs another program's filters");
        };
        assert_eq!(preview.rules.len(), 3);
        assert_eq!(preview.unsupported_count, 2);
    }

    #[test]
    fn a_rules_update_lists_by_position_and_shows_the_preview_only_while_foreign() {
        let accounts = mock_accounts();
        let alice = accounts[0].id;
        let mut rules = mock_rules(&accounts);
        rules.reverse();
        let scripts = mock_server_scripts(&accounts);
        let foreign = scripts.get(&alice);

        let SyncEvent::RulesUpdated {
            rules: listed,
            server_rules,
            preview,
            ..
        } = rules_updated_event(alice, &rules, foreign)
        else {
            unreachable!()
        };
        let positions: Vec<i32> = listed.iter().map(|rule| rule.position).collect();
        assert_eq!(positions, [0, 1, 2]);
        assert_eq!(
            server_rules,
            ServerRulesStatus::ForeignActive {
                name: "roundcube".into()
            }
        );
        assert_eq!(preview.map(|p| p.rules.len()), Some(3));

        let SyncEvent::RulesUpdated {
            server_rules,
            preview,
            ..
        } = rules_updated_event(alice, &rules, Some(&MockServerScript::Alcedo))
        else {
            unreachable!()
        };
        assert_eq!(server_rules, ServerRulesStatus::Ready);
        assert_eq!(preview, None);

        let SyncEvent::RulesUpdated {
            rules: none,
            server_rules,
            ..
        } = rules_updated_event(accounts[1].id, &rules, None)
        else {
            unreachable!()
        };
        assert!(none.is_empty(), "Bob has no rules");
        assert_eq!(server_rules, ServerRulesStatus::Unavailable);
    }

    #[test]
    fn with_alcedos_rules_on_the_server_only_the_attachment_rule_stays_here() {
        let accounts = mock_accounts();
        let folders = mock_folders(&accounts);
        let alice = accounts[0].id;
        let mut rules = mock_rules(&accounts);

        refresh_rule_executions(
            &mut rules,
            alice,
            Some(&MockServerScript::Alcedo),
            &folders[&alice],
        );
        let runs: Vec<RuleExecution> = rules.iter().map(|rule| rule.execution).collect();
        assert_eq!(
            runs,
            [
                RuleExecution::Server,
                RuleExecution::Server,
                RuleExecution::Client
            ]
        );

        let foreign = mock_server_scripts(&accounts);
        refresh_rule_executions(&mut rules, alice, foreign.get(&alice), &folders[&alice]);
        assert!(
            rules
                .iter()
                .all(|rule| rule.execution == RuleExecution::Client)
        );
    }

    #[test]
    fn the_blocked_demo_contact_is_in_no_group_and_nobody_wrote_to_it() {
        let (contacts, groups) = mock_contacts(Utc::now());
        let blocked: Vec<&Contact> = contacts
            .iter()
            .filter(|contact| contact.status == ContactStatus::Blocked)
            .collect();
        assert_eq!(blocked.len(), 1);
        assert_eq!(blocked[0].id, BLOCKED_CONTACT_ID);
        assert!(blocked[0].group_ids.is_empty());
        assert!(
            groups
                .iter()
                .all(|group| !group.member_ids.contains(&BLOCKED_CONTACT_ID))
        );

        let mock = MockData::new();
        let written_to = mock_sent_recipients(
            &mock.envelopes,
            mock.folders.values().flatten(),
            &mock.accounts,
        );
        assert!(
            written_to
                .iter()
                .all(|address| !address.email.eq_ignore_ascii_case(BLOCKED_CONTACT_EMAIL))
        );
    }

    #[test]
    fn first_account_has_sent_envelopes() {
        let mock = MockData::new();
        let alice = &mock.accounts[0];
        let sent_id = mock
            .folders
            .get(&alice.id)
            .into_iter()
            .flatten()
            .find(|folder| matches!(folder.special, SpecialUse::Sent))
            .map(|folder| folder.id)
            .expect("alice sent folder");
        let sent_count = mock
            .envelopes
            .iter()
            .filter(|envelope| envelope.folder_id == sent_id)
            .count();
        assert!(sent_count >= 1, "expected seeded Sent envelopes");
        let other_inbox = inbox_folder_id(1);
        assert_ne!(sent_id, other_inbox);
    }

    #[test]
    fn sent_envelopes_are_outbound_shaped() {
        let mock = MockData::new();
        let alice = &mock.accounts[0];
        let sent_id = mock
            .folders
            .get(&alice.id)
            .into_iter()
            .flatten()
            .find(|folder| matches!(folder.special, SpecialUse::Sent))
            .map(|folder| folder.id)
            .expect("alice sent folder");
        for envelope in mock.envelopes.iter().filter(|e| e.folder_id == sent_id) {
            assert!(
                !envelope
                    .to
                    .iter()
                    .any(|addr| addr.email.eq_ignore_ascii_case(&alice.email)),
                "Sent envelope To should not be the account email"
            );
        }
    }

    fn mock_message_id(mock: &MockData, subject: &str) -> MessageId {
        mock.envelopes
            .iter()
            .find(|envelope| envelope.subject == subject)
            .unwrap_or_else(|| panic!("mock message {subject:?}"))
            .id
    }

    #[test]
    fn inbox_folder_counts_match_envelopes() {
        let mock = MockData::new();
        for account in &mock.accounts {
            let inbox = mock
                .folders
                .get(&account.id)
                .into_iter()
                .flatten()
                .find(|folder| matches!(folder.special, SpecialUse::Inbox))
                .expect("inbox");
            let in_inbox = mock
                .envelopes
                .iter()
                .filter(|envelope| envelope.folder_id == inbox.id)
                .count();
            assert_eq!(inbox.total as usize, in_inbox, "{}", account.email);
        }
    }

    #[test]
    fn plain_bodies_read_like_short_emails() {
        let mock = MockData::new();
        for envelope in &mock.envelopes {
            if mock.rich.contains_key(&envelope.id) {
                continue;
            }
            let body = &mock.bodies[&envelope.id];
            assert!(body.starts_with("Hi "), "{body}");
            for raw_dump in ["From:", "To:", "Subject:", "Date:", "mock message body"] {
                assert!(!body.contains(raw_dump), "{raw_dump:?} in {body}");
            }
        }
    }

    #[test]
    fn html_messages_spread_across_accounts_with_text_alternative() {
        let mock = MockData::new();
        let mut accounts = HashSet::new();
        for message in &HTML_MESSAGES {
            let id = mock_message_id(&mock, message.subject);
            let envelope = mock.envelopes.iter().find(|e| e.id == id).unwrap();
            accounts.insert(envelope.account_id);
            assert!(!mock.bodies[&id].trim().is_empty());
            assert!(!mock.rich[&id].html.trim().is_empty());
        }
        assert_eq!(accounts.len(), mock.accounts.len());
    }

    #[test]
    fn html_messages_use_the_html_viewer_and_load_nothing_remote() {
        let mock = MockData::new();
        for message in &HTML_MESSAGES {
            let id = mock_message_id(&mock, message.subject);
            let html = &mock.rich[&id].html;
            let prepared = crate::reader_body::prepare_body(Some(html), &mock.bodies[&id]);
            assert!(prepared.is_html);
            assert_eq!(prepared.source, html.trim());
            assert!(alcedo_html::looks_like_html(&prepared.source));
            assert!(!alcedo_html::html_has_remote_images(&prepared.source));

            let blocked = alcedo_html::sanitize_html(
                &prepared.source,
                alcedo_html::SanitizeOptions {
                    allow_remote_images: false,
                },
            );
            assert!(blocked.contains("<table") || blocked.contains("<div"));
            assert!(!blocked.to_ascii_lowercase().contains("<script"));
        }
    }

    #[test]
    fn html_messages_only_reference_reserved_example_domains() {
        for message in &HTML_MESSAGES {
            for part in [message.html, message.text] {
                for url in part.split("https://").skip(1) {
                    let host = url
                        .split(|c: char| {
                            c == '/' || c == '"' || c == '<' || c == ')' || c.is_whitespace()
                        })
                        .next()
                        .unwrap();
                    assert!(
                        ["example.com", "example.org", "example.net"]
                            .iter()
                            .any(|domain| host == *domain || host.ends_with(&format!(".{domain}"))),
                        "{host} in {}",
                        message.subject
                    );
                }
            }
            let sender_domain = message.sender.1.rsplit('@').next().unwrap();
            assert!(sender_domain.contains("example."), "{sender_domain}");
        }
    }

    #[test]
    fn inline_image_resolves_through_the_cid_rewrite() {
        let mock = MockData::new();
        let id = mock_message_id(
            &mock,
            "Introducing Orbit 2.0: faster boards, calmer inboxes",
        );
        let body = &mock.rich[&id];
        let inline = &body.cids[0];
        let map = HashMap::from([(
            alcedo_html::cid_map_key(inline.cid.as_deref().unwrap()),
            inline.sha256.clone(),
        )]);
        let rewritten = alcedo_html::rewrite_cids(&body.html, &map);
        let sha256 = &inline.sha256;
        assert!(rewritten.contains(&format!("alcedo-cid://{sha256}")));
        assert!(!rewritten.contains("cid:orbit-hero"));
        assert!(alcedo_core::raster_image_header(&inline.bytes).is_some());

        let kept = alcedo_html::sanitize_html(
            &rewritten,
            alcedo_html::SanitizeOptions {
                allow_remote_images: false,
            },
        );
        assert!(kept.contains(&format!("alcedo-cid://{sha256}")));
    }

    #[test]
    fn newsletter_exists_for_the_unsubscribe_action() {
        let mock = MockData::new();
        mock_message_id(&mock, MOCK_NEWSLETTER_SUBJECT);
    }
}
