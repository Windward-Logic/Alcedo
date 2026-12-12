//! Mock mail data (P4).

use std::collections::{HashMap, HashSet};

use alcedo_core::{
    Account, AccountId, AccountIdentity, AccountSignature, Address, AuthMethod, ComposeFormat,
    Contact, ContactGroup, ContactId, ContactStatus, Envelope, Folder, FolderId, GroupId,
    IdentityId, MessageId, OAuthProvider, Snippet, SnippetId, SpecialUse, SyncEvent, ThreadId,
    UNAPPROVED_GROUP_ID,
};
use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use crate::mock_rich::{MockBody, rich_standard_mails};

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
    /// Messages with an HTML body, inline images or attachments. Each also has
    /// a plain-text entry in `bodies`.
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

/// Subject of the demo mail that [`MockData::add_conversation_replies`]
/// answers.
/// The demo address book: two approved contacts and one still suggested.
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
        group_ids: vec![match status {
            ContactStatus::Approved => family,
            _ => UNAPPROVED_GROUP_ID,
        }],
        created_at: now,
        updated_at: now,
        last_used_at: None,
    };
    let contacts = vec![
        contact(2, "alice@example.com", "Alice", ContactStatus::Approved),
        contact(4, "bob@example.com", "Bob", ContactStatus::Suggested),
        contact(5, "carol@example.com", "Carol", ContactStatus::Approved),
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

/// Which demo start the GNOME app shows. The desktop has more kinds of mock
/// (large, hostile, …) and reads the same values in its own engine choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MockVariant {
    /// The standard demo: every account signed in.
    #[default]
    Standard,
    /// [`AUTH_REQUIRED_MODE`]: see [`mock_sign_in_refusals`].
    AuthRequired,
}

impl MockVariant {
    /// From the value of `ALCEDO_MOCK`. Values this enum does not know give
    /// the standard demo.
    pub fn from_mock_value(value: &str) -> Self {
        if value == AUTH_REQUIRED_MODE {
            Self::AuthRequired
        } else {
            Self::Standard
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
/// `AuthRequired` and status.
pub fn mock_startup_events(accounts: &[Account], variant: MockVariant) -> Vec<SyncEvent> {
    let mut events = mock_compose_events(accounts);
    if variant == MockVariant::AuthRequired {
        for (account, message) in mock_sign_in_refusals(accounts) {
            events.extend(sign_in_refused_events(account, &message));
        }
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

            // The first account's inbox also holds the rich mails (all unread).
            let inbox_unread = 10;
            let inbox_total = if account_index == 0 { 11 } else { 10 };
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

type MockEnvelopes = (
    Vec<Envelope>,
    HashMap<MessageId, String>,
    HashMap<MessageId, MockBody>,
);

fn mock_envelopes(accounts: &[Account], now: DateTime<Utc>) -> MockEnvelopes {
    let subjects = [
        "Project kickoff notes",
        "Re: Design review feedback",
        "Your weekly digest",
        "Invoice #1042 attached",
        "Meeting moved to Thursday",
        "Welcome to Alcedo mock mode",
        "Security alert: new sign-in",
        "Team lunch on Friday?",
        "Fwd: Conference registration",
        "Quick question about the API",
    ];
    let senders = [
        ("Jordan Lee", "jordan@example.com"),
        ("Priya Shah", "priya@company.io"),
        ("Notifications", "noreply@service.dev"),
        ("Sam Rivera", "sam@client.org"),
        ("HR Team", "hr@company.io"),
    ];
    let snippets = [
        "Thanks for joining today — here are the action items we agreed on…",
        "I left a few comments inline. Overall this is looking great.",
        "Top stories from your subscriptions this week.",
        "Please find the PDF attached. Payment is due in 14 days.",
        "Can we push the sync to 3pm? I have a conflict at 2.",
    ];

    let mut envelopes = Vec::new();
    let mut bodies = HashMap::new();
    let mut message_id: i64 = 1;

    for (account_index, account) in accounts.iter().enumerate() {
        let inbox_id = inbox_folder_id(account_index);
        let sent_id = sent_folder_id(account_index);
        let per_account = MOCK_MESSAGES_PER_ACCOUNT;

        for offset in 0..per_account {
            let folder_id = if account_index == 0 && offset < 2 {
                sent_id
            } else {
                inbox_id
            };
            let global = account_index * per_account + offset;
            let (sender_name, sender_email) = senders[global % senders.len()];
            let subject = subjects[global % subjects.len()];
            let snippet = snippets[global % snippets.len()];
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
                } else if account_index == 0 && offset == 1 {
                    (
                        vec![from_addr],
                        vec![Address {
                            name: Some("Alice".to_string()),
                            email: "alice@example.com".to_string(),
                        }],
                        vec![Address {
                            name: Some("Priya Shah".to_string()),
                            email: "priya@company.io".to_string(),
                        }],
                    )
                } else {
                    (
                        vec![from_addr],
                        vec![Address {
                            name: Some(sender_name.to_string()),
                            email: sender_email.to_string(),
                        }],
                        vec![],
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

            let to_line = to
                .iter()
                .map(|addr| addr.formatted())
                .collect::<Vec<_>>()
                .join(", ");

            let body = format!(
                "From: {}\n\
                 To: {to_line}\n\
                 Subject: {subject}\n\
                 Date: {date}\n\n\
                 {snippet}\n\n\
                 Visit https://example.com/mock or email mock-links@example.com for details.\n\n\
                 This is mock message body #{global} from the {} account.",
                from.first().map(|a| a.formatted()).unwrap_or_default(),
                account.display_name
            );
            bodies.insert(id, body);

            envelopes.push(Envelope {
                id,
                account_id: account.id,
                folder_id,
                uid: (offset + 1) as u32,
                thread_id: mock_thread_id(id),
                date,
                subject: subject.to_string(),
                from,
                to,
                cc,
                reply_to: Vec::new(),
                sender: Vec::new(),
                routing: None,
                snippet: snippet.to_string(),
                seen,
                flagged,
                answered: false,
                draft: false,
                has_attachments: subject == "Meeting moved to Thursday" || global.is_multiple_of(5),
                deleted_at: None,
                account_accent: account.accent_color.clone(),
                account_avatar: account.avatar_chip(),
                size_bytes: 0,
            });
        }
    }

    let mut rich = HashMap::new();
    if let Some(account) = accounts.first() {
        let inbox = inbox_folder_id(0);
        for (offset, mail) in rich_standard_mails().into_iter().enumerate() {
            let id = MessageId(message_id);
            message_id += 1;
            let mut envelope = mail.envelope(account, inbox, id, now - mail.age);
            envelope.uid = (MOCK_MESSAGES_PER_ACCOUNT + offset + 1) as u32;
            bodies.insert(id, mail.body.text.clone());
            rich.insert(id, mail.body);
            envelopes.push(envelope);
        }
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

    #[test]
    fn the_gnome_auth_required_start_adds_the_refusals_after_the_compose_events() {
        let accounts = mock_accounts();
        let standard = mock_startup_events(&accounts, MockVariant::Standard);

        let auth_required = mock_startup_events(&accounts, MockVariant::AuthRequired);

        assert_eq!(standard.len(), mock_compose_events(&accounts).len());
        let added = &auth_required[standard.len()..];
        assert!(matches!(
            added,
            [
                SyncEvent::AuthRequired { account: bob, .. },
                SyncEvent::Status { text: bob_status, .. },
                SyncEvent::AuthRequired { account: carol, .. },
                SyncEvent::Status { text: carol_status, .. },
            ] if *bob == accounts[1].id
                && *carol == accounts[2].id
                && bob_status == SIGN_IN_REQUIRED_STATUS
                && carol_status == SIGN_IN_REQUIRED_STATUS
        ));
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
}
