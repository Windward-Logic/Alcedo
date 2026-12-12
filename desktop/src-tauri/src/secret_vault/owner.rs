//! The vault's one owner: a thread that does every read and every
//! read-modify-write in turn, so two account workers writing at once can never
//! lose each other's secret. Callers talk to it by message ([`Request`]) and
//! wait for the answer on a one-shot channel.
//!
//! A thread, not a Tokio task: file syncs and renames block, and the store is
//! built at start-up before the engine's runtime runs anything.
//!
//! Each request reads and decrypts the file again rather than keeping the
//! secrets in memory: the clear secrets live only while one request runs, and
//! a vault changed or set aside on disk is seen at the next call. One process
//! writes a given vault: the mail store's lock (`alcedo_store::lock`) stops a
//! second app on the same database; two apps on two databases would share the
//! vault file and could lose each other's writes (not a supported setup).

use std::path::PathBuf;

use tokio::sync::oneshot;

use super::contents::{Contents, Secret};
use super::format::{Cipher, NONCE_LEN};
use super::{NonceSource, Unreadable, VaultError, file};

/// Where a secret lives in the vault.
pub(super) enum Key {
    Account(uuid::Uuid, &'static str),
    App(String),
}

pub(super) enum Op {
    Get(Key),
    Put(Key, Secret),
    Delete(Key),
}

pub(super) struct Request {
    pub(super) op: Op,
    pub(super) reply: oneshot::Sender<Result<Option<String>, VaultError>>,
}

pub(super) struct Owner {
    pub(super) path: PathBuf,
    pub(super) cipher: Cipher,
    pub(super) nonces: Box<dyn NonceSource>,
}

impl Owner {
    /// Answer requests until every sender is gone (the store was dropped).
    pub(super) fn run(mut self, requests: flume::Receiver<Request>) {
        while let Ok(Request { op, reply }) = requests.recv() {
            let answer = self.handle(op);
            if let Err(err) = &answer {
                tracing::warn!(%err, "secrets vault request failed");
            }
            // The caller may have stopped waiting; the change is made either way.
            let _ = reply.send(answer);
        }
    }

    fn handle(&mut self, op: Op) -> Result<Option<String>, VaultError> {
        match op {
            Op::Get(key) => Ok(self.load()?.get(&key)),
            Op::Put(key, value) => self.change(|contents| {
                contents.put(key, value);
                true
            }),
            Op::Delete(key) => self.change(|contents| contents.remove(&key)),
        }
    }

    /// The vault's secrets; no file yet is an empty vault.
    fn load(&self) -> Result<Contents, VaultError> {
        let Some(bytes) = file::read(&self.path)? else {
            return Ok(Contents::default());
        };
        let plaintext = self.cipher.open(&bytes).map_err(VaultError::Unreadable)?;
        Contents::decode(&plaintext).map_err(VaultError::Unreadable)
    }

    /// Read, apply `edit`, write back if it changed anything. A vault that
    /// cannot be read (changed on disk, or a different key) is set aside, not
    /// overwritten, and the change starts a new one: that is how "sign in
    /// again" recovers. A read that failed for an I/O reason changes nothing.
    fn change(
        &mut self,
        edit: impl FnOnce(&mut Contents) -> bool,
    ) -> Result<Option<String>, VaultError> {
        let mut contents = match self.load() {
            Ok(contents) => contents,
            Err(VaultError::Unreadable(why)) => self.start_over(why)?,
            Err(err) => return Err(err),
        };
        if edit(&mut contents) {
            self.write(&contents)?;
        }
        Ok(None)
    }

    fn start_over(&self, why: Unreadable) -> Result<Contents, VaultError> {
        file::set_aside(&self.path)?;
        tracing::warn!(
            reason = %why,
            "the secrets vault could not be read; it was set aside and a new one started"
        );
        Ok(Contents::default())
    }

    fn write(&mut self, contents: &Contents) -> Result<(), VaultError> {
        let nonce: [u8; NONCE_LEN] = self.nonces.fresh_nonce()?;
        let plaintext = contents.encode();
        let sealed = self.cipher.seal(nonce, &plaintext)?;
        file::replace(&self.path, &sealed)
    }
}

impl Contents {
    fn get(&self, key: &Key) -> Option<String> {
        let value = match key {
            Key::Account(owner_id, kind) => self.by_account.get(&(*owner_id, (*kind).to_owned())),
            // An empty app secret reads as none, like the keyring.
            Key::App(kind) => self.by_app.get(kind).filter(|v| !v.is_empty()),
        };
        value.map(|v| v.as_str().to_owned())
    }

    fn put(&mut self, key: Key, value: Secret) {
        match key {
            Key::Account(owner_id, kind) => {
                self.by_account.insert((owner_id, kind.to_owned()), value);
            }
            Key::App(kind) => {
                self.by_app.insert(kind, value);
            }
        }
    }

    /// Whether anything was removed.
    fn remove(&mut self, key: &Key) -> bool {
        match key {
            Key::Account(owner_id, kind) => self
                .by_account
                .remove(&(*owner_id, (*kind).to_owned()))
                .is_some(),
            Key::App(kind) => self.by_app.remove(kind).is_some(),
        }
    }
}
