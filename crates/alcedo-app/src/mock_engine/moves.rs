//! How the mock answers moves and copies: the same events, in the same order,
//! as `alcedo-sync` (`runtime.rs` and `worker/moves.rs`).
//!
//! A move that works sends no new list and no removal; only folder lists whose
//! unread counts moved, and the unread counts. A move that fails sends the
//! source folder's list again, with the mail still in it.
//!
//! Not modelled: an account that is not connected, a lost connection, a row the
//! engine cannot find again at its destination (it reports that one removed),
//! and the sent-recipients event after a failed move out of Sent.

use alcedo_core::{AccountId, FolderId, MessageId, SpecialUse, SyncEvent};

use super::EngineState;

const NO_DESTINATION: &str = "store: destination folder not found";

/// Where a move should end up.
pub(super) enum Destination {
    /// The account's folder with this role (archive, junk, inbox).
    Special(SpecialUse),
    Folder(FolderId),
}

impl EngineState {
    /// Account by account, folder by folder. Unknown ids are skipped. Failures
    /// of one account are reported together, after its unread counts.
    pub(super) fn move_messages(
        &mut self,
        ids: &[MessageId],
        destination: Destination,
    ) -> Vec<SyncEvent> {
        let mut events = Vec::new();
        for (account, folders) in self.ids_by_account_and_folder(ids) {
            let target = match &destination {
                Destination::Special(special) => self.special_folder(account, special),
                Destination::Folder(folder) if !self.account_has(account, *folder) => {
                    events.push(error(Some(account), NO_DESTINATION));
                    continue;
                }
                Destination::Folder(folder) => Some(*folder).filter(|id| self.is_selectable(*id)),
            };
            let mut errors = Vec::new();
            for (source, ids) in folders {
                match target {
                    None => errors.push(NO_DESTINATION.to_string()),
                    Some(target) if target == source => {}
                    Some(target) => errors.extend(
                        self.move_from(account, source, target, &ids, &mut events)
                            .err(),
                    ),
                }
            }
            events.extend(self.all_unread_counts());
            if !errors.is_empty() {
                events.push(error(Some(account), &errors.join("; ")));
            }
        }
        events
    }

    /// Move one folder's share. As in the real engine, one refused message
    /// fails the folder's whole set.
    fn move_from(
        &mut self,
        account: AccountId,
        source: FolderId,
        target: FolderId,
        ids: &[MessageId],
        events: &mut Vec<SyncEvent>,
    ) -> Result<(), String> {
        if ids.iter().any(|id| self.fixture.failing_moves.contains(id)) {
            events.extend(self.restored_list(source));
            return Err(format!(
                "imap: UID MOVE left {} message(s) in the source folder",
                ids.len()
            ));
        }
        let source_unread = self.fixture.folder_unread(source);
        let target_unread = self.fixture.folder_unread(target);
        self.move_to(ids, target, None);
        for (folder, before) in [(source, source_unread), (target, target_unread)] {
            if self.fixture.folder_unread(folder) != before {
                events.extend(self.folder_list(account));
            }
        }
        Ok(())
    }

    /// Add a copy of the message to `dest`, then sync that folder, as the real
    /// engine does. Nothing happens when the message is already there.
    pub(super) fn copy_message(&mut self, id: MessageId, dest: FolderId) -> Vec<SyncEvent> {
        let Some(original) = self.fixture.envelopes.iter().find(|e| e.id == id).cloned() else {
            return vec![error(None, "Message not found")];
        };
        let account = original.account_id;
        if !self.account_has(account, dest) || !self.is_selectable(dest) {
            return vec![error(Some(account), NO_DESTINATION)];
        }
        if original.folder_id == dest {
            return Vec::new();
        }
        if self.fixture.failing_moves.contains(&id) {
            return vec![error(Some(account), "imap: UID COPY failed")];
        }
        self.add_copy(original, dest);
        let name = self
            .folder(dest)
            .map(|folder| folder.imap_name.clone())
            .unwrap_or_default();
        let mut events = vec![SyncEvent::Status {
            account,
            text: format!("Syncing {name}…"),
        }];
        events.extend(self.folder_list(account));
        events.extend(self.restored_list(dest));
        events.extend(self.all_unread_counts());
        events.push(SyncEvent::Status {
            account,
            text: "IDLE".into(),
        });
        events
    }

    pub(super) fn add_copy(&mut self, mut copy: alcedo_core::Envelope, dest: FolderId) {
        let original = copy.id;
        let last = self.fixture.envelopes.iter().map(|e| e.id.0).max();
        copy.id = MessageId(last.unwrap_or_default() + 1);
        copy.folder_id = dest;
        copy.deleted_at = None;
        if let Some(body) = self.fixture.bodies.get(&original).cloned() {
            self.fixture.bodies.insert(copy.id, body);
        }
        self.fixture.envelopes.push(copy);
        self.fixture.recount_folders();
    }

    fn account_has(&self, account: AccountId, folder: FolderId) -> bool {
        self.folder(folder)
            .is_some_and(|folder| folder.account_id == account)
    }

    fn is_selectable(&self, folder: FolderId) -> bool {
        self.folder(folder).is_some_and(|folder| folder.selectable)
    }
}

pub(super) fn error(account: Option<AccountId>, message: &str) -> SyncEvent {
    SyncEvent::Error {
        account,
        message: message.to_string(),
    }
}
