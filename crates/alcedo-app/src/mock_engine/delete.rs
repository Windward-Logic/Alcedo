//! How the mock answers delete, permanent delete and undelete: the same events,
//! in the same order, as `alcedo-sync` (`runtime.rs` and `worker/delete.rs`).
//!
//! Not modelled: a message with a second copy in another folder (the real
//! engine removes it instead of moving it to Trash), and Drafts folders (the
//! mock has none). A lost connection, which the real worker retries, is not
//! modelled either.

use std::collections::HashSet;

use alcedo_core::{
    AccountId, EnvelopeListKind, Folder, FolderId, MessageId, SpecialUse, SyncEvent,
};

use super::{EngineState, list_event};
use crate::mock::is_gmail;

/// Why a delete the fixture marks as failing did not happen.
const MOVE_FAILED: &str = "UID MOVE left all messages in the source folder";

#[derive(Clone, Copy)]
pub(super) enum Removal {
    /// To Trash, or for good when already there or the account has none.
    Delete,
    Expunge,
}

impl EngineState {
    pub(super) fn delete_messages(&mut self, ids: &[MessageId]) -> Vec<SyncEvent> {
        self.remove_messages(ids, Removal::Delete)
    }

    pub(super) fn expunge_messages(&mut self, ids: &[MessageId]) -> Vec<SyncEvent> {
        self.remove_messages(ids, Removal::Expunge)
    }

    fn remove_messages(&mut self, ids: &[MessageId], removal: Removal) -> Vec<SyncEvent> {
        let batches = self.ids_by_account_and_folder(ids);
        if batches.is_empty() && !ids.is_empty() {
            return vec![SyncEvent::MessageDeleteFailed {
                ids: ids.to_vec(),
                reason: "Couldn't find messages to delete".into(),
            }];
        }
        let mut events = Vec::new();
        for (account, folders) in batches {
            let mut failed = Vec::new();
            for (folder, ids) in folders {
                self.remove_from_folder(account, folder, ids, removal, &mut failed, &mut events);
            }
            if !failed.is_empty() {
                events.push(SyncEvent::MessageDeleteFailed {
                    ids: failed,
                    reason: MOVE_FAILED.into(),
                });
            }
        }
        events
    }

    pub(super) fn remove_from_folder(
        &mut self,
        account: AccountId,
        source: FolderId,
        ids: Vec<MessageId>,
        removal: Removal,
        failed: &mut Vec<MessageId>,
        events: &mut Vec<SyncEvent>,
    ) {
        let trash = self.special_folder(account, &SpecialUse::Trash);
        let source_special = self.folder(source).map(|folder| folder.special.clone());
        // Like the real engine: one failing message fails the whole UID set.
        let fails = ids
            .iter()
            .any(|id| self.fixture.failing_deletes.contains(id));
        if matches!(removal, Removal::Expunge)
            && trash.is_some()
            && self.account_is_gmail(account)
            && !matches!(source_special, Some(SpecialUse::Trash | SpecialUse::Junk))
        {
            return self.purge_via_trash(account, source, ids, fails, events);
        }
        let before = self.counts(source);
        let trash_before = trash.map(|trash| self.counts(trash));
        if fails {
            failed.extend(ids);
        } else {
            match trash.filter(|trash| matches!(removal, Removal::Delete) && *trash != source) {
                Some(trash) => self.move_to(&ids, trash, Some((self.clock)())),
                None => self.drop_messages(&ids),
            }
        }
        self.push_folder_list_if_counts_moved(account, source, before, events);
        events.push(self.list_of(source));
        if source_special == Some(SpecialUse::Inbox) {
            events.push(self.unified_list());
        }
        if let (Some(trash), Some(before)) = (trash, trash_before) {
            self.push_folder_list_if_counts_moved(account, trash, before, events);
            events.push(self.list_of(trash));
        }
        events.extend(self.all_unread_counts());
    }

    /// Gmail erases only from Trash, so the real engine moves the mail there
    /// first and reports each message removed, with no new lists.
    fn purge_via_trash(
        &mut self,
        account: AccountId,
        source: FolderId,
        ids: Vec<MessageId>,
        fails: bool,
        events: &mut Vec<SyncEvent>,
    ) {
        if fails {
            events.extend(self.restored_list(source));
            events.push(SyncEvent::MessageDeleteFailed {
                ids,
                reason: MOVE_FAILED.into(),
            });
            return;
        }
        let before = self.counts(source);
        self.drop_messages(&ids);
        events.extend(ids.into_iter().map(|id| SyncEvent::EnvelopeRemoved { id }));
        self.push_folder_list_if_counts_moved(account, source, before, events);
        events.extend(self.all_unread_counts());
    }

    /// Move a message back (undo). Nothing happens when it is already there.
    pub(super) fn undelete(&mut self, id: MessageId, dest: FolderId) -> Vec<SyncEvent> {
        let found = self
            .fixture
            .envelopes
            .iter()
            .find(|envelope| envelope.id == id)
            .map(|envelope| (envelope.account_id, envelope.folder_id));
        let Some((account, source)) = found else {
            return vec![SyncEvent::Error {
                account: None,
                message: "Message not found".into(),
            }];
        };
        if source == dest {
            return Vec::new();
        }
        let source_before = self.counts(source);
        let dest_before = self.counts(dest);
        self.move_to(&[id], dest, None);
        let mut events = vec![SyncEvent::EnvelopeRemoved { id }, self.list_of(dest)];
        if self.folder_special(dest) == Some(SpecialUse::Inbox) {
            events.push(self.unified_list());
        }
        if self.folder_special(source) == Some(SpecialUse::Trash) {
            events.push(self.list_of(source));
        }
        self.push_folder_list_if_counts_moved(account, source, source_before, &mut events);
        self.push_folder_list_if_counts_moved(account, dest, dest_before, &mut events);
        events.extend(self.all_unread_counts());
        events
    }

    /// Mail that lands in Trash is read while the setting is on, as in the
    /// real engine.
    pub(super) fn move_to(
        &mut self,
        ids: &[MessageId],
        dest: FolderId,
        deleted_at: Option<chrono::DateTime<chrono::Utc>>,
    ) {
        let ids: HashSet<MessageId> = ids.iter().copied().collect();
        let mark_read =
            self.fixture.mark_trash_read && self.folder_special(dest) == Some(SpecialUse::Trash);
        for envelope in &mut self.fixture.envelopes {
            if ids.contains(&envelope.id) {
                envelope.folder_id = dest;
                envelope.deleted_at = deleted_at;
                envelope.seen |= mark_read;
            }
        }
        self.fixture.recount_folders();
    }

    fn drop_messages(&mut self, ids: &[MessageId]) {
        let ids: HashSet<MessageId> = ids.iter().copied().collect();
        self.fixture
            .envelopes
            .retain(|envelope| !ids.contains(&envelope.id));
        self.fixture.recount_folders();
    }

    pub(super) fn folder(&self, id: FolderId) -> Option<&Folder> {
        self.fixture
            .folders
            .iter()
            .flat_map(|(_, folders)| folders)
            .find(|folder| folder.id == id)
    }

    pub(super) fn folder_special(&self, id: FolderId) -> Option<SpecialUse> {
        self.folder(id).map(|folder| folder.special.clone())
    }

    pub(super) fn special_folder(
        &self,
        account: AccountId,
        special: &SpecialUse,
    ) -> Option<FolderId> {
        self.fixture
            .folders
            .iter()
            .filter(|(owner, _)| *owner == account)
            .flat_map(|(_, folders)| folders)
            .find(|folder| folder.selectable && folder.special == *special)
            .map(|folder| folder.id)
    }

    fn account_is_gmail(&self, id: AccountId) -> bool {
        self.fixture
            .accounts
            .iter()
            .any(|account| account.id == id && is_gmail(account))
    }

    /// `(unread, total)` of a folder as last counted.
    fn counts(&self, id: FolderId) -> (u32, u32) {
        self.folder(id)
            .map_or((0, 0), |folder| (folder.unread, folder.total))
    }

    /// The real engine sends the account's folders again when a folder's
    /// unread count changed or its total grew; a total never shrinks until the
    /// next sync.
    fn push_folder_list_if_counts_moved(
        &self,
        account: AccountId,
        folder: FolderId,
        (unread, total): (u32, u32),
        events: &mut Vec<SyncEvent>,
    ) {
        let (unread_now, total_now) = self.counts(folder);
        if unread_now != unread || total_now > total {
            events.extend(self.folder_list(account));
        }
    }

    pub(super) fn list_of(&self, folder: FolderId) -> SyncEvent {
        let list = self.sorted(|envelope| envelope.folder_id == folder);
        list_event(list, self.list_mode, EnvelopeListKind::Folder(folder))
    }

    pub(super) fn unified_list(&self) -> SyncEvent {
        let list = self.sorted(|envelope| self.is_in_inbox(envelope));
        list_event(list, self.list_mode, EnvelopeListKind::UnifiedInbox)
    }
}
