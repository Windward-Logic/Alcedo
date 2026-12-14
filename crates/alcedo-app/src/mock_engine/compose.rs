//! How the mock answers writing mail: `Send`, `SaveImapDraft`, `DeleteImapDraft`,
//! `PersistQueuedSend`, `ForgetQueuedSend`, `UpsertSnippet` and `DeleteSnippet`,
//! with the events and order of `alcedo-sync` (`runtime.rs`, `worker/send.rs`,
//! `worker/sent_copy.rs`, `worker/drafts.rs`). `Compose` is not answered: the
//! real engine ignores it too (`runtime.rs`).
//!
//! **A send** gives `SendProgress` for the placeholder message `0`: `Sending`,
//! then `Sent`, or `Failed` and nothing more (the SMTP loop drops the error, so
//! there is no `Error` event). An unknown account gives only
//! `Failed("Could not queue…")`. After `Sent`: the address book with the
//! recipients added when the draft asks for it; the Sent copy (its body, then the
//! Sent list and the people written to); the delete of the draft's IMAP copy;
//! `Saving to Sent…`; the folder list, the Sent list again, and idle.
//!
//! **A draft save** gives `ImapDraftSaved` with the draft's `ImapDraftRef` filled
//! in, then the Drafts list, then what a sync of Drafts gives (folder list, list).
//! It refuses with `ImapDraftSaveFailed`, the event the engine uses when it has
//! no Drafts folder or finds the draft invalid. A save for a draft that was sent
//! or deleted is dropped without a word, as the engine does for an autosave that
//! arrives late. **A draft delete** closes that draft first, then removes every
//! copy with its Message-ID (or the one UID) and syncs Drafts.
//!
//! **Failures on demand:** a recipient at [`FAILING_RECIPIENT_DOMAIN`] makes the
//! send, and the draft save, fail; so does `ALCEDO_MOCK=send-error` for every
//! send and `draft-error` for every draft save. The first works in one run next
//! to sends that succeed.
//!
//! Not modelled: a lost connection, the account being offline, the time window
//! after which a closed draft is forgotten, PGP, tracking pixels beyond the
//! `https` rule, a newer copy of a draft on the server (`replaced_newer`,
//! `kept_newer`), the attachments of the Sent copy, and Markdown or HTML turned
//! into the two bodies of the sent message (the Sent copy shows the text as
//! typed). The standard data has a Drafts folder for each account, so a save
//! works; an account without one answers `ImapDraftSaveFailed`, as the real
//! engine does. **Opening a draft** (`OpenMessage` of a saved row) answers
//! `ImapDraftReady` with the draft as last saved, files included; a prefetch of
//! the same row answers nothing, as the real engine does.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use alcedo_core::{
    Account, AccountId, AccountIdentity, AccountSignature, Address, ComposeDraft, ComposeFormat,
    Contact, ContactGroup, Envelope, FolderId, ImapDraftRef, MAX_COMPOSE_INLINES, MessageId,
    QueuedSend, QueuedSendId, SendState, Snippet, SnippetId, SpecialUse, SyncEvent,
    collect_outgoing_into, content_id_is_safe, filename_is_safe, mime_from_for_draft,
    orphan_thread_id, parse_address_token, preview_snippet,
};
use alcedo_i18n::tr;
use chrono::{DateTime, Utc};

use super::EngineState;
use super::folders::{status, then_idle};
use super::moves::error;
use super::queued_sends::{FileQueuedSends, MemoryQueuedSends, QueuedSendLog};
use crate::mock::{mock_contacts, mock_identities, mock_signature, mock_snippets};
use crate::mock_rich::MockBody;

/// A recipient at this domain makes the server refuse the send and the draft
/// save, so a failing send can be tried in the same run as sends that work.
pub const FAILING_RECIPIENT_DOMAIN: &str = "fail.example";

const SEND_REFUSED: &str = "smtp: the server refused the message";
const DRAFT_SAVE_REFUSED: &str = "the server refused the draft";
const SNIPPET_NAME_TAKEN: &str = "store: snippet name already exists";

/// What the mock knows about writing mail, apart from the mail itself.
#[derive(Clone, Debug, Default)]
pub struct MockCompose {
    /// The extra From addresses of every account (the account's own is not one).
    pub identities: Vec<AccountIdentity>,
    pub signatures: Vec<AccountSignature>,
    pub snippets: Vec<Snippet>,
    /// Where queued sends are kept between runs; `None` keeps them in memory.
    pub queued_sends_file: Option<PathBuf>,
    /// The server refuses every send.
    pub refuse_sends: bool,
    /// The server refuses every draft save.
    pub refuse_draft_saves: bool,
}

impl MockCompose {
    /// The demo accounts' identities, signature and snippets, the same ones the
    /// GNOME demo shows.
    pub fn demo(accounts: &[Account]) -> Self {
        Self {
            identities: mock_identities(accounts),
            signatures: mock_signature(accounts).into_iter().collect(),
            snippets: mock_snippets(),
            ..Self::default()
        }
    }
}

/// What the engine remembers between compose commands.
pub(super) struct ComposeState {
    queued: Box<dyn QueuedSendLog>,
    snippets: Vec<Snippet>,
    /// Message-IDs of drafts that were sent or deleted, in the bare form.
    closed: HashSet<String>,
    /// The Message-ID of each draft row the mock made.
    draft_headers: HashMap<MessageId, String>,
    /// What each draft row was saved from, so opening it gives the message back
    /// with its files, as the real engine's stored copy does.
    saved_drafts: HashMap<MessageId, ComposeDraft>,
    /// The last UID given out in each folder. A server never reuses one, even
    /// after the message that had it is deleted.
    last_uid: HashMap<FolderId, u32>,
    /// Numbers the Message-IDs it makes.
    serial: u32,
    /// The address book, made at the first need so tests can fix the clock.
    address_book: Option<(Vec<Contact>, Vec<ContactGroup>)>,
}

impl ComposeState {
    pub(super) fn new(compose: &MockCompose) -> Self {
        let queued: Box<dyn QueuedSendLog> = match &compose.queued_sends_file {
            Some(path) => Box::new(FileQueuedSends::new(path.clone())),
            None => Box::<MemoryQueuedSends>::default(),
        };
        Self {
            queued,
            snippets: compose.snippets.clone(),
            closed: HashSet::new(),
            draft_headers: HashMap::new(),
            saved_drafts: HashMap::new(),
            last_uid: HashMap::new(),
            serial: 0,
            address_book: None,
        }
    }

    fn next_header(&mut self, kind: &str) -> String {
        self.serial += 1;
        format!("<mock-{kind}-{}@alcedo.mock>", self.serial)
    }
}

/// A Message-ID without brackets, spaces or case, which is how the engine
/// compares the copy it appended with the one it synced.
fn bare_id(id: &str) -> String {
    let id = id.trim();
    let id = id.strip_prefix('<').unwrap_or(id);
    let id = id.strip_suffix('>').unwrap_or(id);
    id.trim().to_ascii_lowercase()
}

fn progress(state: SendState) -> SyncEvent {
    SyncEvent::SendProgress {
        id: MessageId(0),
        state,
    }
}

fn recipients(draft: &ComposeDraft) -> impl Iterator<Item = Address> + '_ {
    [&draft.to, &draft.cc, &draft.bcc]
        .into_iter()
        .flatten()
        .filter_map(|token| parse_address_token(token))
}

fn has_failing_recipient(draft: &ComposeDraft) -> bool {
    recipients(draft).any(|address| {
        address
            .email
            .rsplit_once('@')
            .is_some_and(|(_, domain)| domain.eq_ignore_ascii_case(FAILING_RECIPIENT_DOMAIN))
    })
}

/// The engine's checks of attachments and inline images before it sends or saves.
fn invalid_files(draft: &ComposeDraft) -> Option<String> {
    if draft.inlines.len() > MAX_COMPOSE_INLINES {
        return Some(tr!("Too many inline images (max 10)"));
    }
    let unsafe_name = draft
        .attachments
        .iter()
        .map(|file| &file.filename)
        .chain(draft.inlines.iter().map(|file| &file.filename))
        .any(|name| !filename_is_safe(name));
    if unsafe_name {
        return Some("store: filename not allowed".to_string());
    }
    let unsafe_id = draft
        .inlines
        .iter()
        .any(|inline| !content_id_is_safe(&inline.content_id));
    unsafe_id.then(|| "store: invalid inline content-id".to_string())
}

/// A draft is on the server when it has a UID or a Message-ID the server can find.
fn names_a_server_draft(imap: &ImapDraftRef) -> bool {
    !imap.message_id.trim().is_empty() || imap.uid != 0
}

impl EngineState {
    /// Signature, From addresses and catch-all domains of one account, as the
    /// engine sends them right after that account's folders.
    pub(super) fn compose_startup(&self, account: AccountId) -> Vec<SyncEvent> {
        let compose = &self.fixture.compose;
        let signature = compose
            .signatures
            .iter()
            .find(|signature| signature.account_id == account)
            .cloned();
        let identities = compose
            .identities
            .iter()
            .filter(|identity| identity.account_id == account)
            .cloned()
            .collect();
        vec![
            SyncEvent::SignaturesUpdated { account, signature },
            SyncEvent::IdentitiesUpdated {
                account,
                identities,
            },
            SyncEvent::CatchAllDomainsUpdated {
                account,
                domains: self.catch_all_domains_of(account),
            },
        ]
    }

    /// How many sends the queue holds.
    #[cfg(test)]
    pub(crate) fn queued_send_count(&self) -> usize {
        self.compose.queued.list().map_or(0, |list| list.len())
    }

    /// The sends that were queued before the last stop, when there are any.
    pub(super) fn queued_sends_recovered(&self) -> Vec<SyncEvent> {
        match self.compose.queued.list() {
            Ok(list) if list.is_empty() => Vec::new(),
            Ok(list) => vec![SyncEvent::QueuedSendsRecovered(list)],
            Err(message) => vec![error(None, &message)],
        }
    }

    pub(super) fn snippets_changed(&self) -> SyncEvent {
        SyncEvent::SnippetsUpdated {
            snippets: self.compose.snippets.clone(),
        }
    }

    /// The address book, as the engine sends it at start and after changes,
    /// in the store's order (`alcedo-store/src/contacts.rs:54-60`, 118-120):
    /// contacts by name, then email; groups system first, then by name
    /// (`COLLATE NOCASE` folds only ASCII letters).
    pub(super) fn contacts_changed(&mut self) -> SyncEvent {
        let (contacts, groups) = self.address_book();
        contacts.sort_by_cached_key(|contact| {
            (
                contact.display_name.to_ascii_lowercase(),
                contact.email.to_ascii_lowercase(),
            )
        });
        groups.sort_by_cached_key(|group| (!group.is_system, group.name.to_ascii_lowercase()));
        let (contacts, groups) = self.address_book().clone();
        SyncEvent::ContactsChanged { contacts, groups }
    }

    pub(super) fn address_book(&mut self) -> &mut (Vec<Contact>, Vec<ContactGroup>) {
        let now = (self.clock)();
        self.compose
            .address_book
            .get_or_insert_with(|| mock_contacts(now))
    }

    pub(super) fn persist_queued_send(
        &mut self,
        id: QueuedSendId,
        draft: ComposeDraft,
    ) -> Vec<SyncEvent> {
        let queued = QueuedSend {
            id,
            draft,
            queued_at: (self.clock)(),
        };
        match self.compose.queued.insert(queued) {
            Ok(()) => Vec::new(),
            Err(message) => vec![error(None, &message)],
        }
    }

    /// The store drops an account's queued sends with the account.
    pub(super) fn drop_queued_sends_of(&mut self, account: AccountId) -> Vec<SyncEvent> {
        match self.compose.queued.delete_account(account) {
            Ok(()) => Vec::new(),
            Err(message) => vec![error(None, &message)],
        }
    }

    pub(super) fn forget_queued_send(&mut self, id: QueuedSendId) -> Vec<SyncEvent> {
        match self.compose.queued.delete(id) {
            Ok(()) => Vec::new(),
            Err(message) => vec![error(None, &message)],
        }
    }

    /// Add or change a snippet. Names are unique without regard to case, as in
    /// the store; a new snippet goes last unless it names a position.
    pub(super) fn upsert_snippet(&mut self, snippet: Snippet) -> Vec<SyncEvent> {
        if let Err(message) = snippet.validate() {
            return vec![error(None, &format!("store: {message}"))];
        }
        let taken = self.compose.snippets.iter().any(|other| {
            other.id != snippet.id && other.name.trim().eq_ignore_ascii_case(snippet.name.trim())
        });
        if taken {
            return vec![error(None, SNIPPET_NAME_TAKEN)];
        }
        let position = match snippet.position {
            position if position >= 0 => position,
            _ => self
                .compose
                .snippets
                .iter()
                .map(|other| other.position)
                .max()
                .map_or(0, |last| last + 1),
        };
        let snippet = Snippet {
            position,
            ..snippet
        };
        match self
            .compose
            .snippets
            .iter_mut()
            .find(|other| other.id == snippet.id)
        {
            Some(existing) => *existing = snippet,
            None => self.compose.snippets.push(snippet),
        }
        // Stable, so equal positions keep the order they were made in.
        self.compose
            .snippets
            .sort_by_key(|snippet| snippet.position);
        vec![self.snippets_changed()]
    }

    pub(super) fn delete_snippet(&mut self, id: SnippetId) -> Vec<SyncEvent> {
        self.compose.snippets.retain(|snippet| snippet.id != id);
        vec![self.snippets_changed()]
    }

    /// Send `draft`: see the module comment for the order.
    pub(super) fn send(&mut self, draft: ComposeDraft) -> Vec<SyncEvent> {
        let Some(account) = self.account(draft.account_id).cloned() else {
            return vec![progress(SendState::Failed(tr!(
                "Could not queue message for sending"
            )))];
        };
        self.record_send(&draft);
        let mut events = vec![progress(SendState::Sending)];
        if let Some(reason) = self.refusal_to_send(&draft) {
            events.push(progress(SendState::Failed(reason)));
            return events;
        }
        let header = self.compose.next_header("sent");
        events.push(progress(SendState::Sent {
            message_id_hdr: header.clone(),
        }));
        if draft.collect_outgoing_contacts {
            events.push(self.collect_outgoing(&account, &draft));
        }
        if let Some(imap) = &draft.imap_draft {
            self.compose.closed.insert(bare_id(&imap.message_id));
        }
        let sent = self.special_folder(account.id, &SpecialUse::Sent);
        if let Some(sent) = sent {
            events.extend(self.publish_sent_copy(&account, sent, &draft));
        }
        if let Some(imap) = draft
            .imap_draft
            .as_ref()
            .filter(|i| names_a_server_draft(i))
        {
            events.extend(self.remove_draft_copies(
                account.id,
                imap.folder_id,
                imap.uid,
                &imap.message_id,
            ));
        }
        if let Some(sent) = sent {
            events.push(status(account.id, tr!("Saving to Sent…")));
            events.extend(self.sync_tail(account.id, sent));
            events.push(self.sent_recipients_changed());
        }
        then_idle(account.id, events)
    }

    fn refusal_to_send(&self, draft: &ComposeDraft) -> Option<String> {
        let https_only = draft
            .tracking_pixel_url
            .as_deref()
            .is_some_and(|url| !url.starts_with("https://"));
        if https_only {
            return Some("smtp: tracking pixel URL must use https".to_string());
        }
        if let Some(reason) = invalid_files(draft) {
            return Some(reason);
        }
        (self.fixture.compose.refuse_sends || has_failing_recipient(draft))
            .then(|| SEND_REFUSED.to_string())
    }

    /// Add the recipients to the address book, as `collect_outgoing` does.
    fn collect_outgoing(&mut self, account: &Account, draft: &ComposeDraft) -> SyncEvent {
        let now = (self.clock)();
        let addresses: Vec<Address> = recipients(draft).collect();
        let (contacts, groups) = self.address_book();
        collect_outgoing_into(contacts, groups, &account.email, &addresses, now);
        self.contacts_changed()
    }

    /// Show the sent message in Sent before the server copy: its body, then
    /// the list. The message goes in as a read row from the sender.
    fn publish_sent_copy(
        &mut self,
        account: &Account,
        sent: FolderId,
        draft: &ComposeDraft,
    ) -> Vec<SyncEvent> {
        let (from_email, from_name) = self.sender_of(account, draft);
        let id = self.next_message_id();
        let text = draft.body_text.clone();
        let html = if draft.format == ComposeFormat::Html {
            draft.body_text.clone()
        } else {
            String::new()
        };
        let uid = self.next_uid(sent);
        let envelope = Envelope {
            id,
            account_id: account.id,
            folder_id: sent,
            uid,
            thread_id: draft
                .thread_id
                .unwrap_or_else(|| orphan_thread_id(sent, uid)),
            date: (self.clock)(),
            subject: draft.subject.clone(),
            from: vec![Address {
                name: Some(from_name).filter(|name| !name.is_empty()),
                email: from_email,
            }],
            to: draft_addresses(&draft.to),
            cc: draft_addresses(&draft.cc),
            snippet: preview_snippet(&text),
            has_attachments: !draft.attachments.is_empty(),
            size_bytes: draft.body_text.len() as i64,
            ..sent_row(account)
        };
        self.fixture.envelopes.push(envelope);
        self.fixture.bodies.insert(
            id,
            MockBody {
                html,
                text,
                ..MockBody::default()
            },
        );
        self.fixture.recount_folders();
        let mut events: Vec<SyncEvent> = self.body_ready(id).into_iter().collect();
        events.extend(self.restored_list(sent));
        events.push(self.sent_recipients_changed());
        events
    }

    /// Save `draft` in the account's Drafts folder.
    pub(super) fn save_imap_draft(&mut self, draft: ComposeDraft) -> Vec<SyncEvent> {
        let Some(account) = self.account(draft.account_id).cloned() else {
            return Vec::new();
        };
        if let Some(imap) = &draft.imap_draft
            && self.compose.closed.contains(&bare_id(&imap.message_id))
        {
            tracing::debug!("mock engine: draft save dropped, its draft was sent or deleted");
            return Vec::new();
        }
        let Some(drafts) = self.special_folder(account.id, &SpecialUse::Drafts) else {
            return vec![save_failed(tr!("This account has no Drafts folder"))];
        };
        if let Some(reason) = invalid_files(&draft) {
            return vec![save_failed(reason)];
        }
        if self.fixture.compose.refuse_draft_saves || has_failing_recipient(&draft) {
            return vec![save_failed(DRAFT_SAVE_REFUSED.to_string())];
        }
        let old = self.draft_ref_in_account(&draft, account.id);
        let header = match &old {
            Some(old) if !old.message_id.trim().is_empty() => old.message_id.trim().to_string(),
            _ => self.compose.next_header("draft"),
        };
        let removed_missing = old
            .as_ref()
            .is_some_and(|old| old.uid != 0 && !self.has_row(drafts, old.uid));
        self.drop_draft_rows(drafts, &header, old.as_ref().map(|old| old.uid));
        let (uid, row) = self.add_draft_row(&account, drafts, &draft);
        self.compose.draft_headers.insert(row, bare_id(&header));
        self.fixture.recount_folders();

        let saved = ComposeDraft {
            imap_draft: Some(ImapDraftRef {
                folder_id: drafts,
                uid,
                uidvalidity: self.folder(drafts).and_then(|f| f.uidvalidity).unwrap_or(1),
                message_id: header,
                last_internaldate: Some((self.clock)()),
            }),
            ..draft
        };
        self.compose.saved_drafts.insert(row, saved.clone());
        let mut events = vec![SyncEvent::ImapDraftSaved {
            account: account.id,
            draft: saved,
            replaced_newer: false,
            removed_missing,
            kept_newer: false,
            save_detail: if removed_missing {
                "the earlier copy of this draft was no longer in Drafts".to_string()
            } else {
                String::new()
            },
        }];
        events.extend(self.restored_list(drafts));
        events.extend(self.sync_tail(account.id, drafts));
        events
    }

    /// Opening a row of a Drafts folder gives the saved message back, not a
    /// body to read (the real engine does the same for an open the person
    /// asked for; a prefetch of a draft does nothing). `None` for any other row.
    pub(super) fn open_draft(&self, id: MessageId, interactive: bool) -> Option<Vec<SyncEvent>> {
        let draft = self.compose.saved_drafts.get(&id)?;
        if !interactive {
            return Some(Vec::new());
        }
        Some(vec![SyncEvent::ImapDraftReady {
            message_id: id,
            draft: draft.clone(),
        }])
    }

    /// Delete a draft's copies from the server. The draft is closed first, so a
    /// save that arrives later does not bring it back.
    pub(super) fn delete_imap_draft(
        &mut self,
        account: AccountId,
        folder: FolderId,
        uid: u32,
        message_id: &str,
    ) -> Vec<SyncEvent> {
        // `runtime.rs:618-631` hands it to the account's worker; with the
        // account removed there is none, and the engine only logs that.
        if !self.has_account(account) {
            tracing::debug!(account = ?account, "mock engine: no worker for a draft delete");
            return Vec::new();
        }
        self.compose.closed.insert(bare_id(message_id));
        self.remove_draft_copies(account, folder, uid, message_id)
    }

    /// Remove the rows of one draft, and say what a sync of Drafts says.
    fn remove_draft_copies(
        &mut self,
        account: AccountId,
        folder: FolderId,
        uid: u32,
        message_id: &str,
    ) -> Vec<SyncEvent> {
        // A composer that has not heard back from its first save knows only the
        // Message-ID: its folder is 0, which means the account's Drafts.
        let folder = if folder.0 == 0 {
            match self.special_folder(account, &SpecialUse::Drafts) {
                Some(drafts) => drafts,
                None => return Vec::new(),
            }
        } else {
            folder
        };
        let Some(found) = self.folder(folder) else {
            return vec![error(Some(account), "store: draft folder not found")];
        };
        if found.account_id != account || !found.selectable {
            return Vec::new();
        }
        let removed = self.drop_draft_rows(folder, message_id, (uid != 0).then_some(uid));
        if !removed {
            return Vec::new();
        }
        self.fixture.recount_folders();
        self.sync_tail(account, folder)
    }

    /// Take out the rows of `folder` that have this Message-ID, and the row with
    /// `uid` when none has. True when any row went.
    fn drop_draft_rows(&mut self, folder: FolderId, message_id: &str, uid: Option<u32>) -> bool {
        let wanted = bare_id(message_id);
        let by_header: Vec<MessageId> = self
            .fixture
            .envelopes
            .iter()
            .filter(|row| row.folder_id == folder && row.draft)
            .filter(|row| {
                !wanted.is_empty() && self.compose.draft_headers.get(&row.id) == Some(&wanted)
            })
            .map(|row| row.id)
            .collect();
        let doomed: Vec<MessageId> = if by_header.is_empty() {
            self.fixture
                .envelopes
                .iter()
                .filter(|row| row.folder_id == folder && Some(row.uid) == uid)
                .map(|row| row.id)
                .collect()
        } else {
            by_header
        };
        self.fixture
            .envelopes
            .retain(|row| !doomed.contains(&row.id));
        for id in &doomed {
            self.compose.draft_headers.remove(id);
            self.compose.saved_drafts.remove(id);
            self.fixture.bodies.remove(id);
        }
        !doomed.is_empty()
    }

    fn add_draft_row(
        &mut self,
        account: &Account,
        drafts: FolderId,
        draft: &ComposeDraft,
    ) -> (u32, MessageId) {
        let (from_email, from_name) = self.sender_of(account, draft);
        let id = self.next_message_id();
        let uid = self.next_uid(drafts);
        let envelope = Envelope {
            id,
            folder_id: drafts,
            uid,
            thread_id: draft
                .thread_id
                .unwrap_or_else(|| orphan_thread_id(drafts, uid)),
            date: (self.clock)(),
            subject: draft.subject.clone(),
            from: vec![Address {
                name: Some(from_name).filter(|name| !name.is_empty()),
                email: from_email,
            }],
            to: draft_addresses(&draft.to),
            snippet: preview_snippet(&draft.body_text),
            has_attachments: !draft.attachments.is_empty(),
            draft: true,
            ..sent_row(account)
        };
        self.fixture.envelopes.push(envelope);
        self.fixture.bodies.insert(
            id,
            MockBody {
                text: draft.body_text.clone(),
                ..MockBody::default()
            },
        );
        (uid, id)
    }

    /// What a sync of a folder sends after the mail changed: the account's
    /// folder list, then the folder's list.
    fn sync_tail(&self, account: AccountId, folder: FolderId) -> Vec<SyncEvent> {
        let mut events: Vec<SyncEvent> = self.folder_list(account).into_iter().collect();
        events.extend(self.restored_list(folder));
        events
    }

    pub(super) fn sent_recipients_changed(&self) -> SyncEvent {
        SyncEvent::SentRecipientsChanged {
            addresses: crate::mock::mock_sent_recipients(
                &self.fixture.envelopes,
                self.fixture.folders.iter().flat_map(|(_, folders)| folders),
                &self.fixture.accounts,
            ),
        }
    }

    pub(super) fn account(&self, id: AccountId) -> Option<&Account> {
        self.fixture
            .accounts
            .iter()
            .find(|account| account.id == id)
    }

    /// The From address and name the draft is sent as.
    fn sender_of(&self, account: &Account, draft: &ComposeDraft) -> (String, String) {
        let identities: Vec<AccountIdentity> = self
            .fixture
            .compose
            .identities
            .iter()
            .filter(|identity| identity.account_id == account.id)
            .cloned()
            .collect();
        mime_from_for_draft(
            &account.email,
            &account.display_name,
            draft.identity_id,
            draft.custom_from.as_deref(),
            &identities,
        )
    }

    /// A reference to a draft in another account's Drafts means nothing here:
    /// keep the Message-ID and forget the folder and UID.
    fn draft_ref_in_account(
        &self,
        draft: &ComposeDraft,
        account: AccountId,
    ) -> Option<ImapDraftRef> {
        let old = draft.imap_draft.clone()?;
        let here = old.folder_id.0 == 0
            || self
                .folder(old.folder_id)
                .is_some_and(|folder| folder.account_id == account);
        Some(if here {
            old
        } else {
            ImapDraftRef {
                folder_id: FolderId(0),
                uid: 0,
                uidvalidity: 0,
                message_id: old.message_id,
                last_internaldate: None,
            }
        })
    }

    fn has_row(&self, folder: FolderId, uid: u32) -> bool {
        self.fixture
            .envelopes
            .iter()
            .any(|row| row.folder_id == folder && row.uid == uid)
    }

    pub(super) fn next_message_id(&self) -> MessageId {
        let last = self.fixture.envelopes.iter().map(|row| row.id.0).max();
        MessageId(last.map_or(1, |last| last + 1))
    }

    fn next_uid(&mut self, folder: FolderId) -> u32 {
        let in_folder = self
            .fixture
            .envelopes
            .iter()
            .filter(|row| row.folder_id == folder)
            .map(|row| row.uid)
            .max()
            .unwrap_or(0);
        let given = self.compose.last_uid.entry(folder).or_insert(0);
        *given = in_folder.max(*given) + 1;
        *given
    }
}

fn save_failed(message: String) -> SyncEvent {
    SyncEvent::ImapDraftSaveFailed { message }
}

fn draft_addresses(tokens: &[String]) -> Vec<Address> {
    tokens
        .iter()
        .filter_map(|token| parse_address_token(token))
        .collect()
}

/// The fields every row of the user's own writing shares: read, not starred,
/// no routing headers, the account's colours.
fn sent_row(account: &Account) -> Envelope {
    Envelope {
        id: MessageId(0),
        account_id: account.id,
        folder_id: FolderId(0),
        uid: 0,
        thread_id: orphan_thread_id(FolderId(0), 0),
        date: DateTime::<Utc>::UNIX_EPOCH,
        subject: String::new(),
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
        size_bytes: 0,
        deleted_at: None,
        account_accent: account.accent_color.clone(),
        account_avatar: account.avatar_text.clone(),
    }
}
