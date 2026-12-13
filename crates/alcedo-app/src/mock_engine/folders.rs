//! How the mock answers the folder commands: the same events, in the same
//! order, as `alcedo-sync` (`runtime.rs` and `worker/folders.rs`).
//!
//! Not modelled: Gmail's own way of deleting a label, a server that refuses a
//! create or rename, and a lost connection. A renamed folder keeps its id, as
//! the real store does.

use std::collections::HashSet;

use alcedo_core::{
    AccountId, Folder, FolderId, MessageId, SpecialUse, SyncEvent, descendant_imap_names,
    effective_mailbox_delimiter, folder_delimiter_for_parent, folder_display_name,
    folder_is_mutable, imap_name_exists, join_mailbox_path, nested_imap_names, rename_imap_map,
    validate_folder_leaf,
};
use chrono::NaiveDate;

use super::EngineState;
use super::delete::Removal;
use super::moves::error;

const CANNOT_MODIFY: &str = "This folder cannot be modified";
const NOT_FOUND: &str = "Folder not found";
const NAME_TAKEN: &str = "A folder with this name already exists";
/// Why a folder the fixture marks as failing is still there.
const DELETE_FAILED: &str = "imap: DELETE failed";
/// What a refused sync says. Not one of the network failures that are
/// hidden at start-up: `alcedo_core::looks_like_network_failure`.
const SYNC_REFUSED: &str = "imap: SELECT failed";

impl EngineState {
    pub(super) fn create_folder(
        &mut self,
        account: AccountId,
        parent: Option<FolderId>,
        name: &str,
    ) -> Vec<SyncEvent> {
        let folders = self.account_folders(account);
        let (path, delimiter) = match new_path(&folders, parent, name) {
            Ok(found) => found,
            Err(message) => return then_idle(account, vec![error(Some(account), &message)]),
        };
        if imap_name_exists(&folders, &path) {
            return then_idle(account, vec![error(Some(account), NAME_TAKEN)]);
        }
        let folder = self.add_folder(account, path, delimiter);
        let mut events = vec![status(account, format!("Creating {}…", name.trim()))];
        events.extend(self.folder_list(account));
        events.push(status(
            account,
            format!("Syncing {}…", folder_display_name(&folder)),
        ));
        events.extend(self.restored_list(folder.id));
        then_idle(account, events)
    }

    pub(super) fn rename_folder(
        &mut self,
        id: FolderId,
        parent: Option<FolderId>,
        name: &str,
    ) -> Vec<SyncEvent> {
        let folder = match self.mutable_folder(id) {
            Ok(folder) => folder,
            Err(events) => return events,
        };
        let account = folder.account_id;
        let folders = self.account_folders(account);
        let (path, delimiter) = match new_path(&folders, parent, name) {
            Ok(found) => found,
            Err(message) => return then_idle(account, vec![error(Some(account), &message)]),
        };
        if path == folder.imap_name {
            return then_idle(account, Vec::new());
        }
        if imap_name_exists(&folders, &path) {
            return then_idle(account, vec![error(Some(account), NAME_TAKEN)]);
        }
        let names: Vec<String> = folders.iter().map(|f| f.imap_name.clone()).collect();
        self.rename_tree(
            account,
            &rename_imap_map(&folder.imap_name, &path, &delimiter, &names),
        );
        let mut events = vec![status(
            account,
            format!("Renaming {}…", folder_display_name(&folder)),
        )];
        events.extend(self.folder_list(account));
        then_idle(account, events)
    }

    /// Delete the folder and its subfolders. A failing one is listed again and
    /// then reported; there is no finished event either way.
    pub(super) fn delete_folder(&mut self, id: FolderId) -> Vec<SyncEvent> {
        let folder = match self.mutable_folder(id) {
            Ok(folder) => folder,
            Err(events) => return events,
        };
        let account = folder.account_id;
        let mut events = vec![status(
            account,
            format!("Deleting {}…", folder_display_name(&folder)),
        )];
        let fails = self.fixture.failing_folder_deletes.contains(&id);
        if !fails {
            let folders = self.account_folders(account);
            let delimiter = effective_mailbox_delimiter(&folder.delimiter);
            let names = descendant_imap_names(&folders, &folder.imap_name, delimiter);
            self.drop_folders(account, &names);
        }
        events.extend(self.folder_list(account));
        if fails {
            events.push(error(Some(account), DELETE_FAILED));
        }
        then_idle(account, events)
    }

    /// Trash and Junk are erased with their subfolders; any other folder's mail
    /// is deleted the way the list deletes it. A folder that cannot hold mail
    /// is silently left alone.
    pub(super) fn empty_folder(&mut self, id: FolderId) -> Vec<SyncEvent> {
        let Some(folder) = self.selectable_folder(id) else {
            return Vec::new();
        };
        let account = folder.account_id;
        let mut events = vec![status(
            account,
            format!("Emptying {}…", folder_display_name(&folder)),
        )];
        if matches!(folder.special, SpecialUse::Trash | SpecialUse::Junk) {
            self.erase_folder_contents(&folder, &mut events);
        } else {
            let ids = self.messages_in(id, |_| true);
            if !ids.is_empty() {
                // The real engine marks the mail read before it goes to Trash.
                if self.special_folder(account, &SpecialUse::Trash).is_some() {
                    self.mark_seen(&ids);
                }
                let mut failed = Vec::new();
                self.remove_from_folder(
                    account,
                    id,
                    ids,
                    Removal::Delete,
                    &mut failed,
                    &mut events,
                );
            }
        }
        then_idle(account, events)
    }

    pub(super) fn delete_folder_on_or_before(
        &mut self,
        id: FolderId,
        through: NaiveDate,
    ) -> Vec<SyncEvent> {
        let Some(folder) = self.folder(id).cloned() else {
            return vec![error(None, NOT_FOUND)];
        };
        let account = folder.account_id;
        if !folder.selectable {
            return vec![error(Some(account), CANNOT_MODIFY)];
        }
        let ids = self.messages_in(id, |date| date <= through);
        let trash = self.special_folder(account, &SpecialUse::Trash);
        let moved_to_trash = trash.is_some_and(|trash| trash != id);
        let mut events = vec![status(account, "Deleting older mail…".into())];
        if ids.is_empty() {
            events.push(status(
                account,
                format!(
                    "No messages on or before {}.",
                    through.format("%A %-d %B %Y")
                ),
            ));
        } else if ids
            .iter()
            .any(|id| self.fixture.failing_deletes.contains(id))
        {
            return then_idle(
                account,
                vec![events.remove(0), error(Some(account), DELETE_FAILED)],
            );
        } else {
            let mut failed = Vec::new();
            self.remove_from_folder(
                account,
                id,
                ids.clone(),
                Removal::Delete,
                &mut failed,
                &mut events,
            );
        }
        events.push(SyncEvent::FolderDeleteFinished {
            folder: id,
            removed: ids.len(),
            moved_to_trash,
        });
        then_idle(account, events)
    }

    pub(super) fn mark_folder_read(&mut self, id: FolderId) -> Vec<SyncEvent> {
        let Some(folder) = self.selectable_folder(id) else {
            return Vec::new();
        };
        let account = folder.account_id;
        let unread_before = folder.unread;
        let mut events = vec![status(
            account,
            format!("Marking {} read…", folder.imap_name),
        )];
        let ids = self.messages_in(id, |_| true);
        self.mark_seen(&ids);
        if self.fixture.folder_unread(id) != unread_before {
            events.extend(self.folder_list(account));
        }
        events.push(self.list_of(id));
        if folder.special == SpecialUse::Inbox {
            events.push(self.unified_list());
        }
        events.extend(self.all_unread_counts());
        then_idle(account, events)
    }

    pub(super) fn sync_folder(&mut self, id: FolderId) -> Vec<SyncEvent> {
        let Some(folder) = self.selectable_folder(id) else {
            return Vec::new();
        };
        let account = folder.account_id;
        let mut events = vec![status(
            account,
            format!("Syncing {}…", folder_display_name(&folder)),
        )];
        if self.fixture.refuse_sync {
            events.push(error(Some(account), SYNC_REFUSED));
            return then_idle(account, events);
        }
        events.extend(self.restored_list(id));
        events.extend(self.all_unread_counts());
        then_idle(account, events)
    }

    /// The folder list again, then the inbox as a sync brings it.
    pub(super) fn refresh_account(&mut self, account: AccountId) -> Vec<SyncEvent> {
        if self.fixture.refuse_sync {
            let events = vec![
                status(account, "Syncing Inbox…".into()),
                error(Some(account), SYNC_REFUSED),
            ];
            return then_idle(account, events);
        }
        let mut events: Vec<SyncEvent> = self.folder_list(account).into_iter().collect();
        if let Some(inbox) = self.special_folder(account, &SpecialUse::Inbox) {
            events.push(status(account, "Syncing Inbox…".into()));
            events.extend(self.restored_list(inbox));
            events.extend(self.all_unread_counts());
        }
        then_idle(account, events)
    }

    pub(super) fn account_folders(&self, account: AccountId) -> Vec<Folder> {
        self.fixture
            .folders
            .iter()
            .filter(|(owner, _)| *owner == account)
            .flat_map(|(_, folders)| folders.clone())
            .collect()
    }

    fn selectable_folder(&self, id: FolderId) -> Option<Folder> {
        self.folder(id).filter(|folder| folder.selectable).cloned()
    }

    /// The folder to rename or delete, or the events that refuse it.
    fn mutable_folder(&self, id: FolderId) -> Result<Folder, Vec<SyncEvent>> {
        match self.folder(id) {
            Some(folder) if folder_is_mutable(folder) => Ok(folder.clone()),
            Some(folder) => Err(vec![error(Some(folder.account_id), CANNOT_MODIFY)]),
            None => Err(vec![error(None, NOT_FOUND)]),
        }
    }

    /// Ids of the folder's messages whose date `keep` accepts.
    fn messages_in(&self, folder: FolderId, keep: impl Fn(NaiveDate) -> bool) -> Vec<MessageId> {
        self.fixture
            .envelopes
            .iter()
            .filter(|e| e.folder_id == folder && keep(e.date.date_naive()))
            .map(|e| e.id)
            .collect()
    }

    fn mark_seen(&mut self, ids: &[MessageId]) {
        let ids: HashSet<MessageId> = ids.iter().copied().collect();
        for envelope in &mut self.fixture.envelopes {
            if ids.contains(&envelope.id) {
                envelope.seen = true;
            }
        }
        self.fixture.recount_folders();
    }

    fn add_folder(&mut self, account: AccountId, imap_name: String, delimiter: String) -> Folder {
        let last = self
            .fixture
            .folders
            .iter()
            .flat_map(|(_, folders)| folders)
            .map(|folder| folder.id.0)
            .max();
        let folder = Folder {
            id: FolderId(last.unwrap_or_default() + 1),
            account_id: account,
            imap_name,
            delimiter,
            special: SpecialUse::Other,
            selectable: true,
            uidvalidity: None,
            uidnext: None,
            highest_modseq: None,
            unread: 0,
            total: 0,
        };
        if let Some((_, folders)) = self
            .fixture
            .folders
            .iter_mut()
            .find(|(owner, _)| *owner == account)
        {
            folders.push(folder.clone());
        }
        folder
    }

    fn rename_tree(&mut self, account: AccountId, pairs: &[(String, String)]) {
        for (_, folders) in self
            .fixture
            .folders
            .iter_mut()
            .filter(|(owner, _)| *owner == account)
        {
            for folder in folders {
                if let Some((_, to)) = pairs.iter().find(|(from, _)| *from == folder.imap_name) {
                    folder.imap_name = to.clone();
                }
            }
        }
    }

    /// Remove the account's folders with these server names, and their mail.
    fn drop_folders(&mut self, account: AccountId, names: &[String]) {
        let mut gone = HashSet::new();
        for (_, folders) in self
            .fixture
            .folders
            .iter_mut()
            .filter(|(owner, _)| *owner == account)
        {
            folders.retain(|folder| {
                let is_gone = names.contains(&folder.imap_name);
                if is_gone {
                    gone.insert(folder.id);
                }
                !is_gone
            });
        }
        self.fixture
            .envelopes
            .retain(|envelope| !gone.contains(&envelope.folder_id));
    }

    fn erase_folder_contents(&mut self, folder: &Folder, events: &mut Vec<SyncEvent>) {
        let account = folder.account_id;
        let folders = self.account_folders(account);
        let delimiter = effective_mailbox_delimiter(&folder.delimiter);
        let nested = nested_imap_names(&folders, &folder.imap_name, delimiter);
        self.fixture
            .envelopes
            .retain(|envelope| envelope.folder_id != folder.id);
        if !nested.is_empty() {
            self.drop_folders(account, &nested);
            self.fixture.recount_folders();
            events.extend(self.folder_list(account));
        }
        self.fixture.recount_folders();
        events.extend(self.folder_list(account));
        events.push(self.list_of(folder.id));
        events.extend(self.all_unread_counts());
    }
}

/// The server path and delimiter for `name` under `parent`, or why the name
/// cannot be used.
fn new_path(
    folders: &[Folder],
    parent: Option<FolderId>,
    name: &str,
) -> Result<(String, String), String> {
    let delimiter = folder_delimiter_for_parent(folders, parent);
    validate_folder_leaf(name.trim(), &delimiter)?;
    let parent_name = match parent {
        Some(id) => Some(
            folders
                .iter()
                .find(|folder| folder.id == id)
                .map(|folder| folder.imap_name.as_str())
                .ok_or_else(|| NOT_FOUND.to_string())?,
        ),
        None => None,
    };
    Ok((
        join_mailbox_path(parent_name, &delimiter, name.trim()),
        delimiter,
    ))
}

pub(super) fn status(account: AccountId, text: String) -> SyncEvent {
    SyncEvent::Status { account, text }
}

/// The account's worker reports it is waiting again after each command.
pub(super) fn then_idle(account: AccountId, mut events: Vec<SyncEvent>) -> Vec<SyncEvent> {
    events.push(status(account, "IDLE".into()));
    events
}
