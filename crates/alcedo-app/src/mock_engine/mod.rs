//! A stand-in for `SyncRuntime` that answers `UiCommand`s with `SyncEvent`s
//! from fixed data, over the same channels. Front-end work and tests run
//! against it with no network, database or keyring.
//!
//! Only the commands the desktop screen sends so far are answered (reading,
//! flags, delete and undo, move and copy, folder operations, search, writing
//! mail: send, drafts, snippets, queued sends, see `compose.rs`; contacts and
//! groups, `contacts.rs`; message rules, `rules.rs`); every other command is
//! ignored (logged at debug level).
//!
//! Differences from `SyncRuntime`, on purpose: at startup it does not send the
//! unified-inbox list (that needs the user's list mode, so the front end asks
//! with `SelectUnifiedInbox`) nor the remote-image-sender events or the PGP state of an account without a key; and
//! it sends `UnreadCounts` right after the folder lists, standing in for the
//! account workers that send them a little later in the real engine. In
//! between it follows the real order: per account its folders, signature,
//! From addresses and catch-all domains; then the queued sends left by an
//! earlier run, the address book, the snippets and the people written to;
//! last, each connected account's rules (a worker's first word once it has
//! signed in, so after the engine's own start-up events). The
//! rules live in [`EngineState`], which takes a command and returns the events
//! to send, so they are tested without a runtime. `MockEngine::start` only
//! moves commands and events between the channels and that state.

mod accounts;
mod compose;
mod contacts;
mod delete;
mod deliver;
mod extras;
mod fixture;
mod folders;
mod moves;
mod probe;
mod queued_sends;
mod rules;
mod search;

use std::collections::{BTreeSet, HashMap, HashSet};

use alcedo_core::{
    AccountId, CidInline, Envelope, EnvelopeListKind, FolderId, MessageId, MessageListMode,
    SpecialUse, SyncEvent, UiCommand, group_envelopes,
};
use chrono::{DateTime, Utc};
use tokio::runtime::Handle;

pub use accounts::{MockAccountState, REFUSED_LOGIN_PASSWORD};
use compose::ComposeState;
pub use compose::{FAILING_RECIPIENT_DOMAIN, MockCompose};
pub use deliver::{MockDelivery, UnknownDelivery};
pub use extras::{MockRecord, MockRecorder, RecordedAttachment, RecordedSend};
pub use fixture::{MockFixture, SyncRefusal};
use moves::Destination;
use probe::CatchUpAsk;
pub use probe::MockProbe;

use crate::mock_rich::MockBody;

/// Handle to a running mock engine. The engine stops when the command channel
/// closes.
#[derive(Debug)]
pub struct MockEngine;

impl MockEngine {
    /// Send the startup events, then answer `commands` until the channel
    /// closes, the same way `SyncRuntime::start` does.
    pub fn start(
        runtime: Handle,
        events: flume::Sender<SyncEvent>,
        commands: flume::Receiver<UiCommand>,
        fixture: MockFixture,
    ) -> Self {
        Self::start_with_deliveries(runtime, events, commands, None, fixture)
    }

    /// [`Self::start`], and new mail arrives whenever `deliveries` names one
    /// (see `deliver.rs`). The engine still stops only when `commands`
    /// closes; a closed `deliveries` just brings no more mail.
    pub fn start_with_deliveries(
        runtime: Handle,
        events: flume::Sender<SyncEvent>,
        commands: flume::Receiver<UiCommand>,
        deliveries: Option<flume::Receiver<MockDelivery>>,
        fixture: MockFixture,
    ) -> Self {
        let channels = EngineChannels {
            events,
            commands,
            deliveries,
            asks: None,
        };
        runtime.spawn(run(EngineState::new(fixture), channels));
        MockEngine
    }

    /// [`Self::start`], and the [`MockProbe`] a test asks to learn when the
    /// engine has answered every command sent so far.
    pub fn start_with_probe(
        runtime: Handle,
        events: flume::Sender<SyncEvent>,
        commands: flume::Receiver<UiCommand>,
        fixture: MockFixture,
    ) -> (Self, MockProbe) {
        let (probe, asks) = MockProbe::new();
        let channels = EngineChannels {
            events,
            commands,
            deliveries: None,
            asks: Some(asks),
        };
        runtime.spawn(run(EngineState::new(fixture), channels));
        (MockEngine, probe)
    }
}

/// What a running engine reads from and writes to.
struct EngineChannels {
    events: flume::Sender<SyncEvent>,
    commands: flume::Receiver<UiCommand>,
    deliveries: Option<flume::Receiver<MockDelivery>>,
    asks: Option<flume::Receiver<CatchUpAsk>>,
}

/// Send the startup events, then answer commands, deliveries and a probe's
/// asks until `commands` closes.
async fn run(mut state: EngineState, mut channels: EngineChannels) {
    send_all(&channels.events, state.startup_events());
    let mut answered: u64 = 0;
    loop {
        tokio::select! {
            command = channels.commands.recv_async() => match command {
                Ok(command) => {
                    send_all(&channels.events, state.handle(command));
                    answered += 1;
                }
                Err(_) => break,
            },
            delivery = next_from(channels.deliveries.as_ref()) => match delivery {
                Some(delivery) => send_all(&channels.events, state.deliver(delivery)),
                None => channels.deliveries = None,
            },
            ask = next_from(channels.asks.as_ref()) => match ask {
                Some(reply) => {
                    // `select!` may take the ask before commands sent ahead
                    // of it: those are answered first.
                    while let Ok(command) = channels.commands.try_recv() {
                        send_all(&channels.events, state.handle(command));
                        answered += 1;
                    }
                    reply.answer(answered);
                }
                None => channels.asks = None,
            },
        }
    }
}

fn send_all(events: &flume::Sender<SyncEvent>, answer: Vec<SyncEvent>) {
    for event in answer {
        let _ = events.send(event);
    }
}

/// The next message on `channel`; `None` once nobody can send on it any
/// more, and never ready without a channel.
async fn next_from<T>(channel: Option<&flume::Receiver<T>>) -> Option<T> {
    match channel {
        Some(channel) => channel.recv_async().await.ok(),
        None => std::future::pending().await,
    }
}

/// What the engine remembers between commands.
pub(crate) struct EngineState {
    fixture: MockFixture,
    /// Messages whose remote images the user allowed.
    images_allowed: HashSet<MessageId>,
    /// Senders whose remote images always load (lower case, sorted).
    image_senders: BTreeSet<String>,
    /// Inboxes a delivery has already sent whole, as the start-up sync the
    /// mock skips would have (`deliver.rs`).
    synced_inboxes: HashSet<FolderId>,
    /// The list mode of the last view asked for, used when the engine sends a
    /// list on its own (after a delete).
    list_mode: MessageListMode,
    /// When a message moved to Trash; tests fix it.
    clock: fn() -> DateTime<Utc>,
    /// Snippets, queued sends, drafts and the address book.
    compose: ComposeState,
    /// OpenPGP keys, reactions, offers and the record of outside effects.
    extras: extras::ExtrasState,
}

impl EngineState {
    pub(crate) fn new(fixture: MockFixture) -> Self {
        Self {
            compose: ComposeState::new(&fixture.compose),
            extras: extras::ExtrasState::new(&fixture.reader_demo),
            fixture,
            images_allowed: HashSet::new(),
            image_senders: BTreeSet::new(),
            synced_inboxes: HashSet::new(),
            list_mode: MessageListMode::Flat,
            clock: Utc::now,
        }
    }

    /// Every account first (so the app knows them all before any folder
    /// arrives); then, account by account, its folders (only when it has
    /// some), its signature, its From addresses and its catch-all domains, as
    /// the real engine does; then the unread counts of every account; the
    /// sends queued before the last stop (when there are any); the address
    /// book; the snippets; the people written to; and each signed-in
    /// account's rules.
    pub(crate) fn startup_events(&mut self) -> Vec<SyncEvent> {
        let mut events: Vec<SyncEvent> = self
            .fixture
            .accounts
            .iter()
            .cloned()
            .map(SyncEvent::AccountAdded)
            .collect();
        for account in self.fixture.accounts.iter().map(|account| account.id) {
            events.extend(self.folder_list(account).filter(|event| {
                matches!(event, SyncEvent::FoldersUpdated { folders, .. } if !folders.is_empty())
            }));
            events.extend(self.compose_startup(account));
        }
        events.extend(self.all_unread_counts());
        events.extend(self.startup_sign_in_refusals());
        events.extend(self.queued_sends_recovered());
        events.push(self.contacts_changed());
        events.push(self.snippets_changed());
        events.push(self.sent_recipients_changed());
        events.extend(self.pgp_startup());
        events.extend(self.startup_rules());
        events
    }

    /// Refuse to delete `id`.
    #[cfg(test)]
    pub(crate) fn fail_deletes_of(&mut self, id: MessageId) {
        self.fixture.failing_deletes.insert(id);
    }

    /// Refuse to delete the folder `id`.
    #[cfg(test)]
    pub(crate) fn fail_folder_deletes_of(&mut self, id: FolderId) {
        self.fixture.failing_folder_deletes.insert(id);
    }

    /// Refuse to move or copy `id`.
    #[cfg(test)]
    pub(crate) fn fail_moves_of(&mut self, id: MessageId) {
        self.fixture.failing_moves.insert(id);
    }

    #[expect(clippy::too_many_lines)]
    pub(crate) fn handle(&mut self, command: UiCommand) -> Vec<SyncEvent> {
        if let Some(account) = self.parked_account(&command) {
            return accounts::parked_answer(account);
        }
        match command {
            UiCommand::AddAccount(draft) => self.add_account(draft),
            UiCommand::UpdateAccount { id, update } => self.update_account(id, update),
            UiCommand::RemoveAccount(id) => self.remove_account(id),
            UiCommand::SetMarkTrashRead(on) => {
                self.fixture.mark_trash_read = on;
                Vec::new()
            }
            UiCommand::SetSmtpEnvelopePolicy {
                account,
                same_domain_identity,
            } => self.set_smtp_envelope_policy(account, same_domain_identity),
            UiCommand::RefreshSmtpEnvelopePolicy { account } => {
                self.refresh_smtp_envelope_policy(account)
            }
            UiCommand::SetCatchAllDomains { account, domains } => {
                self.set_catch_all_domains(account, &domains)
            }
            UiCommand::UpsertSignature(signature) => self.upsert_signature(signature),
            UiCommand::UpsertIdentity(identity) => self.upsert_identity(identity),
            UiCommand::DeleteIdentity { id } => self.delete_identity(id),
            UiCommand::SelectFolder { folder, mode, .. } => {
                self.list_mode = mode;
                let list = self.sorted(|envelope| envelope.folder_id == folder);
                vec![list_event(list, mode, EnvelopeListKind::Folder(folder))]
            }
            UiCommand::SelectUnifiedInbox { mode } => {
                self.list_mode = mode;
                vec![self.unified_inbox_list()]
            }
            UiCommand::Search {
                query,
                folder_ids,
                mode,
            } => {
                self.list_mode = mode;
                let list = self.search(&query, folder_ids.as_deref());
                vec![list_event(list, mode, EnvelopeListKind::Search)]
            }
            UiCommand::OpenMessage(id) => self
                .open_draft(id, true)
                .unwrap_or_else(|| self.body_and_offer(id)),
            UiCommand::PrefetchMessage(id) => self
                .open_draft(id, false)
                .unwrap_or_else(|| self.body_and_offer(id)),
            UiCommand::SetFlag { id, seen, flagged } => self.set_flags(&[id], seen, flagged),
            UiCommand::SetFlags { ids, seen, flagged } => self.set_flags(&ids, seen, flagged),
            UiCommand::DeleteMessages { ids } => self.delete_messages(&ids),
            UiCommand::ExpungeMessages { ids } => self.expunge_messages(&ids),
            UiCommand::UndeleteMessage { id, dest } => self.undelete(id, dest),
            UiCommand::MoveMessages { ids, dest } => {
                self.move_messages(&ids, Destination::Special(dest))
            }
            UiCommand::MoveMessagesToFolder { ids, dest } => {
                self.move_messages(&ids, Destination::Folder(dest))
            }
            UiCommand::CopyMessageToFolder { id, dest } => self.copy_message(id, dest),
            // Like the real engine: remember the choice and send nothing. The
            // front end re-prepares the body it already has; a later open
            // reports `allow_remote_images: true`.
            UiCommand::LoadRemoteImages(id) => {
                self.images_allowed.insert(id);
                Vec::new()
            }
            UiCommand::SetSenderRemoteImages { emails, allow } => {
                for email in emails {
                    let email = email.trim().to_lowercase();
                    if allow {
                        self.image_senders.insert(email);
                    } else {
                        self.image_senders.remove(&email);
                    }
                }
                vec![SyncEvent::RemoteImageSendersChanged {
                    emails: self.image_senders.iter().cloned().collect(),
                }]
            }
            UiCommand::CreateFolder {
                account,
                parent,
                name,
            } => self.create_folder(account, parent, &name),
            UiCommand::RenameFolder { id, parent, name } => self.rename_folder(id, parent, &name),
            UiCommand::DeleteFolder(id) => self.delete_folder(id),
            UiCommand::EmptyFolder(id) => self.empty_folder(id),
            UiCommand::DeleteFolderOnOrBefore { folder, through } => {
                self.delete_folder_on_or_before(folder, through)
            }
            UiCommand::MarkFolderRead(id) => self.mark_folder_read(id),
            UiCommand::SyncFolder(id) => self.sync_folder(id),
            UiCommand::RefreshAccount(account) => self.refresh_account(account),
            UiCommand::Send(draft) => self.send(draft),
            UiCommand::PersistQueuedSend { id, draft } => self.persist_queued_send(id, draft),
            UiCommand::ForgetQueuedSend { id } => self.forget_queued_send(id),
            UiCommand::SaveImapDraft(draft) => self.save_imap_draft(draft),
            UiCommand::DeleteImapDraft {
                account,
                folder,
                uid,
                message_id,
            } => self.delete_imap_draft(account, folder, uid, &message_id),
            UiCommand::UpsertSnippet(snippet) => self.upsert_snippet(snippet),
            UiCommand::DeleteSnippet(id) => self.delete_snippet(id),
            UiCommand::UpsertContact(draft) => self.upsert_contact(draft),
            UiCommand::DeleteContacts(ids) => self.delete_contacts(&ids),
            UiCommand::UpsertGroup(draft) => self.upsert_group(draft),
            UiCommand::DeleteGroup(id) => self.delete_group(id),
            UiCommand::PromoteContact(id) => self.promote_contact(id),
            UiCommand::BlockContact { id } => self.block_contact(id),
            UiCommand::AllowSender {
                email,
                display_name,
            } => self.allow_sender(&email, &display_name),
            UiCommand::UpsertMessageRule(rule) => self.upsert_rule(rule),
            UiCommand::DeleteMessageRule { id } => self.delete_rule(id),
            UiCommand::ReorderMessageRules { account, ids } => self.reorder_rules(account, &ids),
            UiCommand::RunMessageRules {
                account,
                folder,
                rule_ids,
            } => self.run_rules(account, folder, rule_ids),
            UiCommand::AdoptServerRules(account) => self.adopt_server_rules(account),
            // The real engine ignores it too.
            UiCommand::Compose(_) => Vec::new(),
            UiCommand::FetchRawMessage(id) => self.fetch_raw_message(id),
            UiCommand::LoadReactions { target_id } => self.load_reactions(target_id),
            UiCommand::LoadReactionOriginal { id } => self.load_reaction_original(id),
            UiCommand::OneClickUnsubscribe(id) => self.one_click_unsubscribe(id),
            UiCommand::PgpGenerate { account, .. } => self.pgp_generate(account),
            UiCommand::PgpImport {
                account,
                passphrase,
                ..
            } => self.pgp_import(account, passphrase.is_some()),
            UiCommand::PgpExportPublic { account } => self.pgp_export_public(account),
            UiCommand::PgpSetSignOutgoing { account, enabled } => {
                self.pgp_set_sign_outgoing(account, enabled)
            }
            UiCommand::PgpDeleteKey { account } => self.pgp_delete_key(account),
            UiCommand::PgpAcceptPeer { account, email, .. } => self.pgp_accept_peer(account, email),
            UiCommand::PgpRefreshState { account } => self.pgp_refresh_state(account),
            other => {
                log_ignored(&other);
                Vec::new()
            }
        }
    }

    /// Messages matching `keep`, as the store lists them: those moved to Trash
    /// by when they were deleted, then newest first (ties by id, newest id
    /// first).
    fn sorted(&self, keep: impl Fn(&Envelope) -> bool) -> Vec<Envelope> {
        let mut list: Vec<Envelope> = self
            .fixture
            .envelopes
            .iter()
            .filter(|envelope| keep(envelope))
            .cloned()
            .collect();
        list.sort_by(|a, b| {
            b.deleted_at
                .cmp(&a.deleted_at)
                .then_with(|| b.date.cmp(&a.date))
                .then_with(|| b.id.0.cmp(&a.id.0))
        });
        list
    }

    /// The unified inbox in the list mode last asked for, as the engine sends
    /// it after a change to the address book (`refresh_virtual_inboxes`,
    /// `aggregator.rs:65-71`).
    fn unified_inbox_list(&self) -> SyncEvent {
        let list = self.sorted(|envelope| self.is_in_inbox(envelope));
        list_event(list, self.list_mode, EnvelopeListKind::UnifiedInbox)
    }

    fn is_in_inbox(&self, envelope: &Envelope) -> bool {
        self.special_of(envelope) == Some(SpecialUse::Inbox)
    }

    fn special_of(&self, envelope: &Envelope) -> Option<SpecialUse> {
        self.fixture
            .folders
            .iter()
            .flat_map(|(_, folders)| folders)
            .find(|folder| folder.id == envelope.folder_id)
            .map(|folder| folder.special.clone())
    }

    /// Unread messages in the account's inboxes, and unread everywhere in it.
    fn unread_counts(&self, account: AccountId) -> SyncEvent {
        let (mut inbox, mut total) = (0u32, 0u32);
        for envelope in self
            .fixture
            .envelopes
            .iter()
            .filter(|e| e.account_id == account && !e.seen)
        {
            total += 1;
            inbox += u32::from(self.is_in_inbox(envelope));
        }
        SyncEvent::UnreadCounts {
            account,
            inbox,
            total,
        }
    }

    fn all_unread_counts(&self) -> Vec<SyncEvent> {
        self.fixture
            .accounts
            .iter()
            .map(|account| self.unread_counts(account.id))
            .collect()
    }

    /// Update the flags and report them in the real engine's order: account by
    /// account, folder by folder, each changed message and then that account's
    /// folder list if the folder's unread count moved; after each account, the
    /// unread counts of every account. Unknown and erased ids are skipped.
    fn set_flags(
        &mut self,
        ids: &[MessageId],
        seen: Option<bool>,
        flagged: Option<bool>,
    ) -> Vec<SyncEvent> {
        let mut events = Vec::new();
        for (account, folders) in self.group_by_account_and_folder(ids) {
            for (folder, positions) in folders {
                let unread_before = self.fixture.folder_unread(folder);
                for position in positions {
                    let envelope = &mut self.fixture.envelopes[position];
                    envelope.seen = seen.unwrap_or(envelope.seen);
                    envelope.flagged = flagged.unwrap_or(envelope.flagged);
                    events.push(SyncEvent::EnvelopeUpdated(envelope.clone()));
                }
                self.fixture.recount_folders();
                if self.fixture.folder_unread(folder) != unread_before {
                    events.extend(self.folder_list(account));
                }
            }
            events.extend(self.all_unread_counts());
        }
        events
    }

    /// Where the listed `ids` sit in the fixture, grouped by account and then
    /// folder, in the order they were first named.
    fn group_by_account_and_folder(&self, ids: &[MessageId]) -> Vec<AccountBatch> {
        let positions: HashMap<MessageId, usize> = self
            .fixture
            .envelopes
            .iter()
            .enumerate()
            .map(|(position, envelope)| (envelope.id, position))
            .collect();
        let mut batches: Vec<AccountBatch> = Vec::new();
        for position in ids.iter().filter_map(|id| positions.get(id).copied()) {
            let envelope = &self.fixture.envelopes[position];
            let account = entry_of(&mut batches, envelope.account_id);
            entry_of(account, envelope.folder_id).push(position);
        }
        batches
    }

    /// The ids of `ids` the engine has, grouped like
    /// [`Self::group_by_account_and_folder`].
    fn ids_by_account_and_folder(&self, ids: &[MessageId]) -> Vec<IdBatch> {
        self.group_by_account_and_folder(ids)
            .into_iter()
            .map(|(account, folders)| {
                let folders = folders
                    .into_iter()
                    .map(|(folder, positions)| {
                        let ids = positions
                            .iter()
                            .map(|position| self.fixture.envelopes[*position].id)
                            .collect();
                        (folder, ids)
                    })
                    .collect();
                (account, folders)
            })
            .collect()
    }

    /// A folder's whole list again, as the engine sends it to bring back rows
    /// it could not act on: the messages, and in conversation mode the grouped
    /// list too.
    fn restored_list(&self, folder: FolderId) -> Vec<SyncEvent> {
        let envelopes = self.sorted(|envelope| envelope.folder_id == folder);
        let grouped = (self.list_mode == MessageListMode::Conversation).then(|| {
            list_event(
                envelopes.clone(),
                self.list_mode,
                EnvelopeListKind::Folder(folder),
            )
        });
        let mut events = vec![SyncEvent::EnvelopesAppended { folder, envelopes }];
        events.extend(grouped);
        events
    }

    fn folder_list(&self, account: AccountId) -> Option<SyncEvent> {
        let (_, folders) = self.fixture.folders.iter().find(|(a, _)| *a == account)?;
        Some(SyncEvent::FoldersUpdated {
            account,
            folders: folders.clone(),
        })
    }

    /// The body, then the Autocrypt offer its mail carries, as the real
    /// engine sends them when it fetches a message.
    fn body_and_offer(&mut self, id: MessageId) -> Vec<SyncEvent> {
        let mut events: Vec<SyncEvent> = self.body_ready(id).into_iter().collect();
        events.extend(self.autocrypt_offer_for(id));
        events
    }

    fn body_ready(&self, id: MessageId) -> Option<SyncEvent> {
        let Some(envelope) = self.fixture.envelopes.iter().find(|e| e.id == id) else {
            tracing::debug!("mock engine: open for a message it does not have");
            return None;
        };
        let body = self
            .fixture
            .bodies
            .get(&id)
            .cloned()
            .unwrap_or_else(|| MockBody {
                text: envelope.snippet.clone(),
                ..MockBody::default()
            });
        // As the real engine (`cid_inlines_for`): every stored part's bytes,
        // the files' too, so the reader can open and save them.
        let mut cids = body.cids;
        let mut attachments = Vec::with_capacity(body.attachments.len());
        for file in body.attachments {
            cids.push(CidInline {
                sha256: file.meta.sha256.clone(),
                mime: file.meta.mime.clone(),
                bytes: file.bytes,
                cid: None,
            });
            attachments.push(file.meta);
        }
        Some(SyncEvent::BodyReady {
            id,
            html: body.html,
            text: body.text,
            cids,
            attachments,
            allow_remote_images: self.images_allowed.contains(&id),
            list_unsubscribe: body.list_unsubscribe,
            message_id_hdr: Some(format!("<mock-{}@alcedo.mock>", id.0)),
            in_reply_to: None,
            references_hdr: None,
            pgp: body.pgp,
            attachments_pending: false,
            attachments_failed: false,
        })
    }
}

/// One account's share of a move or delete: its folders, in the order first
/// named, with the ids to act on in each.
type IdBatch = (AccountId, Vec<(FolderId, Vec<MessageId>)>);

/// One account's share of a flag change: per folder, the positions of the
/// messages in the fixture.
type AccountBatch = (AccountId, Vec<(FolderId, Vec<usize>)>);

/// The group of `key`, added at the end when new.
fn entry_of<K: PartialEq, V: Default>(groups: &mut Vec<(K, V)>, key: K) -> &mut V {
    let index = match groups.iter().position(|(existing, _)| *existing == key) {
        Some(index) => index,
        None => {
            groups.push((key, V::default()));
            groups.len() - 1
        }
    };
    &mut groups[index].1
}

/// The list event for the user's list mode: threads or flat rows.
fn list_event(list: Vec<Envelope>, mode: MessageListMode, kind: EnvelopeListKind) -> SyncEvent {
    match mode {
        MessageListMode::Conversation => SyncEvent::ConversationsReplaced {
            conversations: group_envelopes(&list),
            kind,
        },
        MessageListMode::Flat => SyncEvent::EnvelopesReplaced {
            envelopes: list,
            kind,
        },
    }
}

/// Log which command was ignored, by variant name only: the fields can hold
/// passwords or message text.
fn log_ignored(command: &UiCommand) {
    if !tracing::enabled!(tracing::Level::DEBUG) {
        return;
    }
    let name = crate::variant_name::variant_name(command);
    tracing::debug!(command = name, "mock engine ignores this command");
}

#[cfg(test)]
mod tests;
