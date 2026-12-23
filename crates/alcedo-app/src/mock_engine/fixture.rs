//! The mail a [`super::MockEngine`] serves: accounts, folders, messages and
//! their bodies. Every constructor takes the base time and builds ids from a
//! fixed namespace, so the same call always gives the same fixture.

use std::collections::{HashMap, HashSet};

use alcedo_core::{
    Account, AccountId, Address, Envelope, Folder, FolderId, MessageId, MessageRule, PgpStatus,
    SpecialUse,
};
use chrono::{DateTime, Duration, Utc};

use super::accounts::MockAccountState;
use super::compose::MockCompose;
use crate::mock::{
    MockData, MockServerScript, MockVariant, mock_accounts, mock_folders, mock_rules,
    mock_server_scripts, mock_sign_in_refusals, mock_thread_id,
};
use crate::mock_extras::{ReaderDemo, demo_pgp_state, message_demos, seed_invite};
use crate::mock_rich::{
    MockBody, MockMail, account_photo_probe_mail, hostile_account_photo, hostile_mails,
    hostile_mails_reaching, remote_image_control_mail,
};

/// Outside the ranges [`mock_folders`] uses.
const ARCHIVE_FOLDER: FolderId = FolderId(600);

/// How the server refuses a sync.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncRefusal {
    /// It answers with an error. Not a network failure, so it always toasts
    /// (`ALCEDO_MOCK=sync-error`).
    Server,
    /// The connection drops: a network failure, which a toast filter may
    /// hide (`ALCEDO_MOCK=network-error`).
    Network,
}

impl SyncRefusal {
    /// What the refused sync says, as the real engine words each.
    pub fn message(self) -> &'static str {
        match self {
            Self::Server => "imap: SELECT failed",
            Self::Network => "imap: io: Connection reset by peer (os error 104)",
        }
    }
}

/// Accounts, folders, messages and bodies for the mock engine.
#[derive(Clone, Debug)]
pub struct MockFixture {
    pub accounts: Vec<Account>,
    /// Folders per account, in the same order as `accounts`.
    pub folders: Vec<(AccountId, Vec<Folder>)>,
    pub envelopes: Vec<Envelope>,
    /// Bodies by message. A message without an entry opens with its snippet
    /// as plain text, which keeps large fixtures small.
    pub bodies: HashMap<MessageId, MockBody>,
    /// Messages the server refuses to delete, so that failure can be tried.
    pub failing_deletes: HashSet<MessageId>,
    /// Messages the server refuses to move or copy.
    pub failing_moves: HashSet<MessageId>,
    /// Folders the server refuses to delete.
    pub failing_folder_deletes: HashSet<FolderId>,
    /// The user's setting as the app starts: mail that goes to Trash is
    /// marked read.
    pub mark_trash_read: bool,
    /// The server refuses every sync, so the error toast, the activity log
    /// and (with [`SyncRefusal::Network`]) the network rule can be tried end
    /// to end.
    pub refuse_sync: Option<SyncRefusal>,
    /// Identities, signatures, snippets and the failures of writing mail.
    pub compose: MockCompose,
    /// Sign-in state, envelope policies and catch-all domains of the accounts.
    pub account_state: MockAccountState,
    /// Every account's message rules, as the store's one table holds them.
    pub rules: Vec<MessageRule>,
    /// What each account's server holds for filters; an account with no
    /// entry cannot run rules on the server.
    pub server_scripts: HashMap<AccountId, MockServerScript>,
    /// OpenPGP keys, reactions, Autocrypt offers and the like, by account and
    /// message (see `mock_extras`). The bodies carry the rest.
    pub reader_demo: ReaderDemo,
}

impl MockFixture {
    /// Today's demo data plus the rich mails (newsletter with remote images,
    /// inline image, two attachments). Folder counts are recomputed from the
    /// messages, so they always match what the engine serves.
    pub fn standard(base: DateTime<Utc>) -> Self {
        let mut data = MockData::new_at(base);
        data.add_conversation_replies();
        let mut fixture = Self::from_data(data);
        fixture.apply_demos(base, MockVariant::Standard);
        fixture
    }

    fn from_data(data: MockData) -> Self {
        let mut bodies: HashMap<MessageId, MockBody> = data
            .bodies
            .into_iter()
            .map(|(id, text)| {
                (
                    id,
                    MockBody {
                        text,
                        ..MockBody::default()
                    },
                )
            })
            .collect();
        bodies.extend(data.rich);
        let folders = data
            .accounts
            .iter()
            .map(|account| {
                (
                    account.id,
                    data.folders.get(&account.id).cloned().unwrap_or_default(),
                )
            })
            .collect();
        let compose = MockCompose::demo(&data.accounts);
        let rules = mock_rules(&data.accounts);
        let mut fixture = Self {
            accounts: data.accounts,
            folders,
            envelopes: data.envelopes,
            bodies,
            failing_deletes: HashSet::new(),
            failing_moves: HashSet::new(),
            failing_folder_deletes: HashSet::new(),
            mark_trash_read: true,
            refuse_sync: None,
            compose,
            account_state: MockAccountState::default(),
            rules,
            server_scripts: HashMap::new(),
            reader_demo: ReaderDemo::default(),
        };
        fixture.add_archive_folder();
        fixture.recount_folders();
        fixture
    }

    /// [`Self::standard`] plus five inbox mails and an OpenPGP key for the
    /// first account (`ALCEDO_MOCK=extras`; see [`crate::mock_extras`]).
    pub fn extras(base: DateTime<Utc>) -> Self {
        let mut data = MockData::new_at(base);
        data.add_conversation_replies();
        data.add_extras();
        let mut fixture = Self::from_data(data);
        fixture.apply_demos(base, MockVariant::Extras);
        fixture
    }

    /// Put each demo state on its message: the OpenPGP result and the
    /// unsubscribe header go into the body, the rest stays in `reader_demo`.
    fn apply_demos(&mut self, base: DateTime<Utc>, variant: MockVariant) {
        let demos = message_demos(&self.envelopes, &self.accounts, variant);
        seed_invite(&mut self.bodies, &self.envelopes, &self.accounts, base);
        for (id, demo) in &demos {
            if demo.pgp == PgpStatus::default() && demo.list_unsubscribe.is_none() {
                continue;
            }
            let body = self.bodies.entry(*id).or_insert_with(|| MockBody {
                text: self
                    .envelopes
                    .iter()
                    .find(|envelope| envelope.id == *id)
                    .map(|envelope| envelope.snippet.clone())
                    .unwrap_or_default(),
                ..MockBody::default()
            });
            body.pgp = demo.pgp.clone();
            body.list_unsubscribe = demo.list_unsubscribe.clone();
        }
        self.reader_demo = ReaderDemo {
            pgp: if variant == MockVariant::Extras {
                self.accounts
                    .first()
                    .map(|account| (account.id, demo_pgp_state(account.id)))
                    .into_iter()
                    .collect()
            } else {
                HashMap::new()
            },
            demos,
            recorder: self.reader_demo.recorder.clone(),
        };
    }

    /// [`Self::standard`] whose server refuses the stored sign-in of the
    /// Microsoft and the password account (`ALCEDO_MOCK=auth-required`; see
    /// [`mock_sign_in_refusals`]). Their folders and mail are still there, as
    /// for an account that worked before.
    pub fn auth_required(base: DateTime<Utc>) -> Self {
        let mut fixture = Self::standard(base);
        fixture.account_state.needs_sign_in = mock_sign_in_refusals(&fixture.accounts)
            .into_iter()
            .collect();
        fixture
    }

    /// [`Self::standard`] whose first account's server runs another mail
    /// program's filters (`ALCEDO_MOCK=server-rules`; see
    /// [`mock_server_scripts`]).
    pub fn server_rules(base: DateTime<Utc>) -> Self {
        let mut fixture = Self::standard(base);
        fixture.server_scripts = mock_server_scripts(&fixture.accounts);
        fixture
    }

    /// Give the last account an Archive folder, so Archive can be tried both
    /// where it works and where it does not. Not in [`mock_folders`], which the
    /// GNOME demo shares.
    fn add_archive_folder(&mut self) {
        let Some((account, folders)) = self.folders.last_mut() else {
            return;
        };
        let Some(inbox) = folders.iter().find(|f| f.special == SpecialUse::Inbox) else {
            return;
        };
        folders.push(Folder {
            id: ARCHIVE_FOLDER,
            account_id: *account,
            imap_name: "Archive".into(),
            special: SpecialUse::Archive,
            ..inbox.clone()
        });
    }

    /// One account whose inbox holds only the hostile mails from
    /// [`crate::mock_rich::HOSTILE_CASES`]. Kept apart from [`Self::standard`]
    /// so demo screens never show them.
    pub fn hostile(base: DateTime<Utc>) -> Self {
        Self::from_hostile_mails(base, hostile_mails())
    }

    /// [`Self::hostile`] with every tracker address on `origin`, so an
    /// end-to-end test can count the requests that get through (none should),
    /// plus a control mail whose one remote image reaches `origin` only after
    /// "Load remote images".
    ///
    /// The account has a chip photo, and a mail between the hostile ones and
    /// the control names it on the mail origin: the test checks it does not
    /// load there, while the app's own chip shows it (review finding 6).
    pub fn hostile_reaching(base: DateTime<Utc>, origin: &str) -> Self {
        let owner = mock_accounts()[0].id;
        let mut mails = hostile_mails_reaching(origin);
        mails.push(account_photo_probe_mail(owner));
        mails.push(remote_image_control_mail(origin));
        let mut fixture = Self::from_hostile_mails(base, mails);
        for account in fixture.accounts.iter_mut().filter(|a| a.id == owner) {
            account.avatar_image = hostile_account_photo();
        }
        fixture
    }

    fn from_hostile_mails(base: DateTime<Utc>, mails: Vec<MockMail>) -> Self {
        let accounts: Vec<Account> = mock_accounts().into_iter().take(1).collect();
        let folders_by_account = mock_folders(&accounts);
        let account = &accounts[0];
        let folders = folders_by_account
            .get(&account.id)
            .cloned()
            .unwrap_or_default();
        let inbox = inbox_of(&folders);
        let mut envelopes = Vec::new();
        let mut bodies = HashMap::new();
        for (index, mail) in mails.into_iter().enumerate() {
            let id = MessageId(index as i64 + 1);
            envelopes.push(mail.envelope(account, inbox, id, base - mail.age));
            bodies.insert(id, mail.body);
        }
        let compose = MockCompose::demo(&accounts);
        let mut fixture = Self {
            folders: vec![(account.id, folders)],
            accounts,
            envelopes,
            bodies,
            failing_deletes: HashSet::new(),
            failing_moves: HashSet::new(),
            failing_folder_deletes: HashSet::new(),
            mark_trash_read: true,
            refuse_sync: None,
            compose,
            account_state: MockAccountState::default(),
            rules: Vec::new(),
            server_scripts: HashMap::new(),
            reader_demo: ReaderDemo::default(),
        };
        fixture.recount_folders();
        fixture
    }

    /// One account with `count` generated messages in its inbox, one minute
    /// apart, for checking list performance.
    pub fn large(count: usize, base: DateTime<Utc>) -> Self {
        let accounts: Vec<Account> = mock_accounts().into_iter().take(1).collect();
        let folders = mock_folders(&accounts)
            .remove(&accounts[0].id)
            .unwrap_or_default();
        let inbox = inbox_of(&folders);
        let account = &accounts[0];
        let envelopes = (0..count)
            .map(|index| {
                let id = MessageId(index as i64 + 1);
                let mail = generated_mail(index);
                let mut envelope =
                    mail.envelope(account, inbox, id, base - Duration::minutes(index as i64));
                envelope.uid = index as u32 + 1;
                envelope.seen = !index.is_multiple_of(3);
                envelope.thread_id = mock_thread_id(id);
                envelope
            })
            .collect();
        let compose = MockCompose::demo(&accounts);
        let mut fixture = Self {
            folders: vec![(account.id, folders)],
            accounts,
            envelopes,
            bodies: HashMap::new(),
            failing_deletes: HashSet::new(),
            failing_moves: HashSet::new(),
            failing_folder_deletes: HashSet::new(),
            mark_trash_read: true,
            refuse_sync: None,
            compose,
            account_state: MockAccountState::default(),
            rules: Vec::new(),
            server_scripts: HashMap::new(),
            reader_demo: ReaderDemo::default(),
        };
        fixture.recount_folders();
        fixture
    }

    /// The folder's unread count as last recounted.
    pub(super) fn folder_unread(&self, id: FolderId) -> u32 {
        self.folders
            .iter()
            .flat_map(|(_, folders)| folders)
            .find(|folder| folder.id == id)
            .map_or(0, |folder| folder.unread)
    }

    /// Set every folder's `unread` and `total` from the messages in it.
    pub(super) fn recount_folders(&mut self) {
        for (_, folders) in &mut self.folders {
            for folder in folders {
                let (mut unread, mut total) = (0u32, 0u32);
                for envelope in self.envelopes.iter().filter(|e| e.folder_id == folder.id) {
                    total += 1;
                    unread += u32::from(!envelope.seen);
                }
                folder.unread = unread;
                folder.total = total;
            }
        }
    }
}

fn inbox_of(folders: &[Folder]) -> FolderId {
    folders
        .iter()
        .find(|folder| folder.special == SpecialUse::Inbox)
        .map(|folder| folder.id)
        .expect("mock folders always include an inbox")
}

/// A plain generated mail for the large fixture.
fn generated_mail(index: usize) -> MockMail {
    const SENDERS: [(&str, &str); 4] = [
        ("Jordan Lee", "jordan@example.com"),
        ("Priya Shah", "priya@company.io"),
        ("Notifications", "noreply@service.dev"),
        ("Sam Rivera", "sam@client.org"),
    ];
    let (name, email) = SENDERS[index % SENDERS.len()];
    MockMail {
        subject: format!("Generated message {}", index + 1),
        from: Address {
            name: Some(name.to_string()),
            email: email.to_string(),
        },
        snippet: format!("Body of generated message {}.", index + 1),
        age: Duration::zero(),
        has_attachments: index.is_multiple_of(5),
        body: MockBody::default(),
    }
}
