//! Mock mail data (P4).

mod html;

use std::collections::HashMap;

use alcedo_core::{
    Account, AccountId, Address, AuthMethod, CidInline, Envelope, Folder, FolderId, MessageId,
    OAuthProvider, SpecialUse, ThreadId, crlf_line_endings,
};
use alcedo_widgets::CidCache;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use chrono::{DateTime, Duration, Utc};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use self::html::HTML_MESSAGES;

/// Subject of the mock newsletter, which carries a List-Unsubscribe action.
pub const MOCK_NEWSLETTER_SUBJECT: &str = html::NEWSLETTER_SUBJECT;

/// Mock accounts, folders, envelopes, and message bodies for `ALCEDO_MOCK=1`.
///
/// `bodies` holds each message's text part. `html_bodies` holds the HTML
/// alternative for the few messages that have one.
pub struct MockData {
    pub accounts: Vec<Account>,
    pub folders: HashMap<AccountId, Vec<Folder>>,
    pub envelopes: Vec<Envelope>,
    pub bodies: HashMap<MessageId, String>,
    pub html_bodies: HashMap<MessageId, String>,
    /// Inline `cid:` image parts, for the reader's attachment cache.
    pub inlines: Vec<CidInline>,
    /// Per message: Content-ID to attachment SHA-256, as the reader expects.
    pub inline_cid_sha: HashMap<MessageId, HashMap<String, String>>,
}

impl Default for MockData {
    fn default() -> Self {
        Self::new()
    }
}

impl MockData {
    pub fn new() -> Self {
        let accounts = mock_accounts();
        let folders = mock_folders(&accounts);
        let messages = mock_messages(&accounts);
        Self {
            accounts,
            folders,
            envelopes: messages.envelopes,
            bodies: messages.bodies,
            html_bodies: messages.html_bodies,
            inlines: messages.inlines,
            inline_cid_sha: messages.inline_cid_sha,
        }
    }

    /// Put the inline image bytes where the reader's `alcedo-cid:` handler looks.
    pub fn fill_cid_cache(&self, cache: &CidCache) {
        let mut cache = cache.borrow_mut();
        for inline in &self.inlines {
            cache.insert(
                inline.sha256.clone(),
                (inline.bytes.clone(), inline.mime.clone()),
            );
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

fn mock_folders(accounts: &[Account]) -> HashMap<AccountId, Vec<Folder>> {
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

            let html_total = HTML_MESSAGES
                .iter()
                .filter(|message| message.account_index == account_index)
                .count();
            let html_unread = HTML_MESSAGES
                .iter()
                .filter(|message| message.account_index == account_index && !message.seen)
                .count();
            let inbox_unread = (if account_index == 0 { 7 } else { 10 }) + html_unread as u32;
            let inbox_total = (if account_index == 0 { 8 } else { 10 }) + html_total as u32;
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

fn mock_accounts() -> Vec<Account> {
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

struct PlainMessage {
    sender: (&'static str, &'static str),
    subject: &'static str,
    snippet: &'static str,
    body: &'static str,
    signoff: &'static str,
    has_attachments: bool,
}

const PLAIN_MESSAGES: [PlainMessage; 10] = [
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

struct MockMessages {
    envelopes: Vec<Envelope>,
    bodies: HashMap<MessageId, String>,
    html_bodies: HashMap<MessageId, String>,
    inlines: Vec<CidInline>,
    inline_cid_sha: HashMap<MessageId, HashMap<String, String>>,
}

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
        thread_id: ThreadId(Uuid::new_v4()),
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

fn mock_messages(accounts: &[Account]) -> MockMessages {
    let now = Utc::now();
    let mut envelopes = Vec::new();
    let mut bodies = HashMap::new();
    let mut message_id: i64 = 1;

    for (account_index, account) in accounts.iter().enumerate() {
        let inbox_id = inbox_folder_id(account_index);
        let sent_id = sent_folder_id(account_index);
        let per_account = PLAIN_MESSAGES.len();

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

    let mut html_bodies = HashMap::new();
    let mut inlines = Vec::new();
    let mut inline_cid_sha = HashMap::new();

    for (index, message) in HTML_MESSAGES.iter().enumerate() {
        let account = &accounts[message.account_index];
        let id = MessageId(message_id);
        message_id += 1;

        let mut envelope = base_envelope(
            id,
            account,
            inbox_folder_id(message.account_index),
            (index + 1 + PLAIN_MESSAGES.len()) as u32,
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
        html_bodies.insert(id, message.html.to_string());
        if let Some(image) = &message.inline {
            let sha256 = format!("{:x}", Sha256::digest(image.bytes));
            inline_cid_sha.insert(id, HashMap::from([(image.cid.to_string(), sha256.clone())]));
            inlines.push(CidInline {
                sha256,
                mime: image.mime.to_string(),
                bytes: image.bytes.to_vec(),
                cid: Some(image.cid.to_string()),
            });
        }
    }

    envelopes.sort_by(|a, b| b.date.cmp(&a.date));
    MockMessages {
        envelopes,
        bodies,
        html_bodies,
        inlines,
        inline_cid_sha,
    }
}

/// Inline image for [`mock_raw_message`].
pub struct RawInline<'a> {
    pub cid: &'a str,
    pub mime: &'a str,
    pub bytes: &'a [u8],
}

/// RFC 822 source for a mock message, for View Source and Save As.
///
/// A message with an HTML part becomes `multipart/alternative`, with the
/// inline images wrapped in `multipart/related` around the HTML.
pub fn mock_raw_message(
    headers: &str,
    text: &str,
    html: Option<&str>,
    inlines: &[RawInline<'_>],
) -> Vec<u8> {
    let Some(html) = html else {
        return format!(
            "{headers}Content-Type: text/plain; charset=utf-8\r\n\r\n{}",
            crlf(text)
        )
        .into_bytes();
    };

    let mut out = format!(
        "{headers}Content-Type: multipart/alternative; boundary=\"alt-mock\"\r\n\r\n\
         --alt-mock\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\r\n{}\r\n",
        crlf(text)
    );
    if inlines.is_empty() {
        out.push_str(&format!(
            "--alt-mock\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{}\r\n",
            crlf(html)
        ));
    } else {
        out.push_str(&format!(
            "--alt-mock\r\n\
             Content-Type: multipart/related; boundary=\"rel-mock\"\r\n\r\n\
             --rel-mock\r\n\
             Content-Type: text/html; charset=utf-8\r\n\r\n{}\r\n",
            crlf(html)
        ));
        for inline in inlines {
            let encoded = STANDARD.encode(inline.bytes);
            let wrapped = encoded
                .as_bytes()
                .chunks(76)
                .map(|line| String::from_utf8_lossy(line))
                .collect::<Vec<_>>()
                .join("\r\n");
            out.push_str(&format!(
                "--rel-mock\r\n\
                 Content-Type: {}\r\n\
                 Content-Transfer-Encoding: base64\r\n\
                 Content-ID: <{}>\r\n\
                 Content-Disposition: inline\r\n\r\n{wrapped}\r\n",
                inline.mime, inline.cid
            ));
        }
        out.push_str("--rel-mock--\r\n");
    }
    out.push_str("--alt-mock--\r\n");
    out.into_bytes()
}

fn crlf(text: &str) -> String {
    String::from_utf8_lossy(&crlf_line_endings(text.as_bytes())).into_owned()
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
            if mock.html_bodies.contains_key(&envelope.id) {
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
        assert!(mock.html_bodies.len() >= 4);
        let mut accounts = HashSet::new();
        for (id, html) in &mock.html_bodies {
            let envelope = mock.envelopes.iter().find(|e| e.id == *id).unwrap();
            accounts.insert(envelope.account_id);
            assert!(!mock.bodies[id].trim().is_empty());
            assert!(!html.trim().is_empty());
        }
        assert_eq!(accounts.len(), mock.accounts.len());
    }

    #[test]
    fn html_messages_use_the_html_viewer_and_load_nothing_remote() {
        let mock = MockData::new();
        for (id, html) in &mock.html_bodies {
            let text = &mock.bodies[id];
            let prepared = crate::reader::prepare_body(Some(html), text);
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
        let map = &mock.inline_cid_sha[&id];
        let rewritten = alcedo_html::rewrite_cids(&mock.html_bodies[&id], map);
        let sha256 = map.values().next().unwrap();
        assert!(rewritten.contains(&format!("alcedo-cid://{sha256}")));
        assert!(!rewritten.contains("cid:orbit-hero"));

        let inline = mock
            .inlines
            .iter()
            .find(|inline| &inline.sha256 == sha256)
            .expect("inline bytes");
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

    #[test]
    fn raw_message_is_multipart_alternative_when_html_present() {
        let headers = "From: a@example.com\r\n";
        let image = RawInline {
            cid: "pic@example.org",
            mime: "image/png",
            bytes: &[1, 2, 3],
        };
        let raw = String::from_utf8(mock_raw_message(
            headers,
            "plain",
            Some("<p>rich</p>"),
            &[image],
        ))
        .unwrap();
        assert!(raw.contains("multipart/alternative"));
        assert!(raw.contains("multipart/related"));
        assert!(raw.contains("Content-ID: <pic@example.org>"));
        assert!(raw.contains("AQID"));
        assert!(raw.trim_end().ends_with("--alt-mock--"));

        let plain = String::from_utf8(mock_raw_message(headers, "plain", None, &[])).unwrap();
        assert!(plain.contains("Content-Type: text/plain"));
        assert!(!plain.contains("multipart"));
    }
}
