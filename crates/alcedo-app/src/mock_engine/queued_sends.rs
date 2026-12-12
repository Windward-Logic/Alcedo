//! Where the mock keeps the sends queued for their delay, as the engine's store
//! does (`alcedo-store` `queued_sends.rs`): insert, delete by id, and list
//! oldest first, at most 100. An account's sends go with the account
//! (`migrations/035_queued_sends.sql`: `ON DELETE CASCADE`).
//!
//! A kill check needs a queued send to still be there at the next start. The
//! desktop gives the mock a file in its throwaway config folder; tests use
//! memory. Like the store, inserting an id twice is an error.

use std::fmt;
use std::path::PathBuf;

use alcedo_core::private_fs::write_private_file_atomic;
use alcedo_core::{AccountId, QueuedSend, QueuedSendId};

/// The store lists at most this many.
const LIST_LIMIT: usize = 100;

pub(super) trait QueuedSendLog: Send {
    fn insert(&mut self, queued: QueuedSend) -> Result<(), String>;
    fn delete(&mut self, id: QueuedSendId) -> Result<(), String>;
    /// Every send of `account`, when the account is removed.
    fn delete_account(&mut self, account: AccountId) -> Result<(), String>;
    /// Oldest first.
    fn list(&self) -> Result<Vec<QueuedSend>, String>;
}

/// The sends in the order the store lists them.
fn oldest_first(mut sends: Vec<QueuedSend>) -> Vec<QueuedSend> {
    sends.sort_by_key(|queued| queued.queued_at);
    sends.truncate(LIST_LIMIT);
    sends
}

fn already_queued(id: QueuedSendId) -> String {
    format!("queued send {} already exists", id.0)
}

#[derive(Default)]
pub(super) struct MemoryQueuedSends(Vec<QueuedSend>);

impl QueuedSendLog for MemoryQueuedSends {
    fn insert(&mut self, queued: QueuedSend) -> Result<(), String> {
        if self.0.iter().any(|existing| existing.id == queued.id) {
            return Err(already_queued(queued.id));
        }
        self.0.push(queued);
        Ok(())
    }

    fn delete(&mut self, id: QueuedSendId) -> Result<(), String> {
        self.0.retain(|queued| queued.id != id);
        Ok(())
    }

    fn delete_account(&mut self, account: AccountId) -> Result<(), String> {
        self.0.retain(|queued| queued.draft.account_id != account);
        Ok(())
    }

    fn list(&self) -> Result<Vec<QueuedSend>, String> {
        Ok(oldest_first(self.0.clone()))
    }
}

/// One JSON file holding every queued send. It is read on each call and
/// replaced whole (write, then rename), so a kill between two calls never
/// leaves half a file.
pub(super) struct FileQueuedSends {
    path: PathBuf,
}

impl FileQueuedSends {
    pub(super) fn new(path: PathBuf) -> Self {
        Self { path }
    }

    fn read(&self) -> Result<Vec<QueuedSend>, String> {
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(describe("read", err)),
        };
        serde_json::from_slice(&bytes).map_err(|err| describe("parse", err))
    }

    fn write(&self, sends: &[QueuedSend]) -> Result<(), String> {
        let bytes = serde_json::to_vec(sends).map_err(|err| describe("encode", err))?;
        if let Some(folder) = self.path.parent() {
            alcedo_core::private_fs::create_private_dir_all(folder)
                .map_err(|err| describe("create the folder of", err))?;
        }
        write_private_file_atomic(&self.path, &bytes).map_err(|err| describe("write", err))
    }
}

fn describe(what: &str, err: impl fmt::Display) -> String {
    format!("could not {what} the queued sends: {err}")
}

impl QueuedSendLog for FileQueuedSends {
    fn insert(&mut self, queued: QueuedSend) -> Result<(), String> {
        let mut sends = self.read()?;
        if sends.iter().any(|existing| existing.id == queued.id) {
            return Err(already_queued(queued.id));
        }
        sends.push(queued);
        self.write(&sends)
    }

    fn delete(&mut self, id: QueuedSendId) -> Result<(), String> {
        let mut sends = self.read()?;
        let before = sends.len();
        sends.retain(|queued| queued.id != id);
        if sends.len() == before {
            return Ok(());
        }
        self.write(&sends)
    }

    fn delete_account(&mut self, account: AccountId) -> Result<(), String> {
        let mut sends = self.read()?;
        let before = sends.len();
        sends.retain(|queued| queued.draft.account_id != account);
        if sends.len() == before {
            return Ok(());
        }
        self.write(&sends)
    }

    fn list(&self) -> Result<Vec<QueuedSend>, String> {
        self.read().map(oldest_first)
    }
}
