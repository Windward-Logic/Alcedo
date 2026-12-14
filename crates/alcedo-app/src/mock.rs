//! Mock mail data (P4).

mod html;

use std::collections::HashMap;

use alcedo_core::{
    Account, AccountId, Address, AuthMethod, CidInline, Envelope, Folder, FolderId, MessageId,
    OAuthProvider, SpecialUse, ThreadId,
};
use chrono::{DateTime, Duration, Utc};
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
}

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

fn is_gmail(account: &Account) -> bool {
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
