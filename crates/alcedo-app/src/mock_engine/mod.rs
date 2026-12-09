//! A stand-in for `SyncRuntime` that answers `UiCommand`s with `SyncEvent`s
//! from fixed data, over the same channels. Front-end work and tests run
//! against it with no network, database or keyring.
//!
//! Only the commands a reading screen needs are answered; every other command
//! is ignored (logged at debug level).
//!
//! Differences from `SyncRuntime`, on purpose: at startup it does not send the
//! unified-inbox list (that needs the user's list mode, so the front end asks
//! with `SelectUnifiedInbox`) nor the contact, snippet and PGP events; and it
//! sends `UnreadCounts` right after the folder lists, standing in for the
//! account workers that send them a little later in the real engine. The rules live in [`EngineState`], which
//! takes a command and returns the events to send, so they are tested without a
//! runtime. `MockEngine::start` only moves commands and events between the
//! channels and that state.

mod fixture;

use std::collections::{BTreeSet, HashSet};
use std::fmt::Write as _;

use alcedo_core::{
    AccountId, Envelope, EnvelopeListKind, MessageId, MessageListMode, PgpStatus, SpecialUse,
    SyncEvent, UiCommand, group_envelopes,
};
use tokio::runtime::Handle;

pub use fixture::MockFixture;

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
        let mut state = EngineState::new(fixture);
        runtime.spawn(async move {
            for event in state.startup_events() {
                let _ = events.send(event);
            }
            while let Ok(command) = commands.recv_async().await {
                for event in state.handle(command) {
                    let _ = events.send(event);
                }
            }
        });
        MockEngine
    }
}

/// What the engine remembers between commands.
struct EngineState {
    fixture: MockFixture,
    /// Messages whose remote images the user allowed.
    images_allowed: HashSet<MessageId>,
    /// Senders whose remote images always load (lower case, sorted).
    image_senders: BTreeSet<String>,
}

impl EngineState {
    fn new(fixture: MockFixture) -> Self {
        Self {
            fixture,
            images_allowed: HashSet::new(),
            image_senders: BTreeSet::new(),
        }
    }

    /// Every account first (so the app knows them all before any folder
    /// arrives), then each account's folders (only when it has some, as the
    /// real engine does), then the unread counts of every account.
    fn startup_events(&self) -> Vec<SyncEvent> {
        let mut events: Vec<SyncEvent> = self
            .fixture
            .accounts
            .iter()
            .cloned()
            .map(SyncEvent::AccountAdded)
            .collect();
        for (account, folders) in &self.fixture.folders {
            if !folders.is_empty() {
                events.push(SyncEvent::FoldersUpdated {
                    account: *account,
                    folders: folders.clone(),
                });
            }
        }
        events.extend(self.all_unread_counts());
        events
    }

    fn handle(&mut self, command: UiCommand) -> Vec<SyncEvent> {
        match command {
            UiCommand::SelectFolder { folder, mode, .. } => {
                let list = self.sorted(|envelope| envelope.folder_id == folder);
                vec![list_event(list, mode, EnvelopeListKind::Folder(folder))]
            }
            UiCommand::SelectUnifiedInbox { mode } => {
                let list = self.sorted(|envelope| self.is_in_inbox(envelope));
                vec![list_event(list, mode, EnvelopeListKind::UnifiedInbox)]
            }
            UiCommand::OpenMessage(id) | UiCommand::PrefetchMessage(id) => {
                self.body_ready(id).into_iter().collect()
            }
            UiCommand::SetFlag { id, seen, flagged } => self.set_flags(&[id], seen, flagged),
            UiCommand::SetFlags { ids, seen, flagged } => self.set_flags(&ids, seen, flagged),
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
            other => {
                log_ignored(&other);
                Vec::new()
            }
        }
    }

    /// Messages matching `keep`, newest first (ties by id, newest id first).
    fn sorted(&self, keep: impl Fn(&Envelope) -> bool) -> Vec<Envelope> {
        let mut list: Vec<Envelope> = self
            .fixture
            .envelopes
            .iter()
            .filter(|envelope| envelope.deleted_at.is_none() && keep(envelope))
            .cloned()
            .collect();
        list.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| b.id.0.cmp(&a.id.0)));
        list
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
            .filter(|e| e.account_id == account && e.deleted_at.is_none() && !e.seen)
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

    /// Update the flags, then report in the real engine's order: each changed
    /// message, the folder list of each account touched (new badges), and the
    /// unread counts of every account.
    fn set_flags(
        &mut self,
        ids: &[MessageId],
        seen: Option<bool>,
        flagged: Option<bool>,
    ) -> Vec<SyncEvent> {
        let mut events = Vec::new();
        let mut accounts: Vec<AccountId> = Vec::new();
        for id in ids {
            let Some(envelope) = self.fixture.envelopes.iter_mut().find(|e| e.id == *id) else {
                tracing::debug!("mock engine: flags for a message it does not have");
                continue;
            };
            if let Some(seen) = seen {
                envelope.seen = seen;
            }
            if let Some(flagged) = flagged {
                envelope.flagged = flagged;
            }
            if !accounts.contains(&envelope.account_id) {
                accounts.push(envelope.account_id);
            }
            events.push(SyncEvent::EnvelopeUpdated(envelope.clone()));
        }
        self.fixture.recount_folders();
        for account in accounts {
            if let Some((_, folders)) = self.fixture.folders.iter().find(|(a, _)| *a == account) {
                events.push(SyncEvent::FoldersUpdated {
                    account,
                    folders: folders.clone(),
                });
            }
        }
        events.extend(self.all_unread_counts());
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
        Some(SyncEvent::BodyReady {
            id,
            html: body.html,
            text: body.text,
            cids: body.cids,
            attachments: body.attachments.into_iter().map(|a| a.meta).collect(),
            allow_remote_images: self.images_allowed.contains(&id),
            list_unsubscribe: None,
            message_id_hdr: Some(format!("<mock-{}@alcedo.mock>", id.0)),
            in_reply_to: None,
            references_hdr: None,
            pgp: PgpStatus::default(),
            attachments_pending: false,
            attachments_failed: false,
        })
    }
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
/// passwords or message text. The name is cut from the `Debug` output as it is
/// written, so the rest is never stored.
fn log_ignored(command: &UiCommand) {
    if !tracing::enabled!(tracing::Level::DEBUG) {
        return;
    }
    let mut name = VariantName::default();
    // The error only means the writer stopped after the name.
    let _ = write!(name, "{command:?}");
    tracing::debug!(command = name.0, "mock engine ignores this command");
}

/// A `fmt::Write` that keeps the leading word and then refuses more text.
#[derive(Default)]
struct VariantName(String);

impl std::fmt::Write for VariantName {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        for c in text.chars() {
            if !c.is_alphanumeric() && c != '_' {
                return Err(std::fmt::Error);
            }
            self.0.push(c);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
