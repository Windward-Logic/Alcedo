//! The secrets vault: every account and app secret in one file, sealed with
//! AES-256-GCM under a 32-byte key the caller hands in.
//!
//! Built for Windows, where Credential Manager holds only the vault key (it
//! limits one secret to 2,560 bytes; a PGP secret key is larger) and the file
//! lives in `%LOCALAPPDATA%\Alcedo\secrets.vault`. The code here is plain
//! Rust with no Windows call, so it builds and is tested on every system;
//! fetching the key and installing the store is the Windows start-up's job.
//!
//! - [`format`]: the file's bytes (magic, version, nonce, sealed secrets).
//! - [`contents`]: the secrets and their encoding.
//! - [`file`]: reading, atomic replace, setting a bad vault aside.
//! - [`owner`]: the one thread that reads and writes the file.
//!
//! A vault that was changed on disk, or that does not open with the key, is
//! refused with an error that tells the user to sign in again; it never
//! yields wrong data. The next change sets the old file aside (never
//! overwritten) and starts a new vault.

mod contents;
mod file;
mod format;
mod owner;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use alcedo_core::{Error, Result};
use alcedo_oauth::flow::BoxFuture;
use alcedo_oauth::secrets::{SecretKind, SecretStore};
use tokio::sync::oneshot;
use zeroize::Zeroizing;

pub use file::set_aside;

use format::{Cipher, NONCE_LEN};
use owner::{Key, Op, Owner, Request};

/// The vault file's name, inside the app's local data folder.
pub const FILE_NAME: &str = "secrets.vault";

/// The vault key: 32 random bytes. Wiped when dropped; `Debug` prints no byte.
pub struct VaultKey(Zeroizing<[u8; KEY_LEN]>);

/// The length of a vault key in bytes.
pub const KEY_LEN: usize = 32;

impl VaultKey {
    /// The key from its bytes, as Credential Manager returns them. Any length
    /// but 32 is refused (a damaged entry).
    pub fn from_slice(bytes: &[u8]) -> std::result::Result<Self, WrongKeyLength> {
        let mut key = Zeroizing::new([0; KEY_LEN]);
        if bytes.len() != KEY_LEN {
            return Err(WrongKeyLength(bytes.len()));
        }
        key.copy_from_slice(bytes);
        Ok(Self(key))
    }

    fn bytes(&self) -> &[u8] {
        self.0.as_slice()
    }
}

impl std::fmt::Debug for VaultKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("VaultKey(<redacted>)")
    }
}

/// A vault key was not 32 bytes long (holds only the length).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a vault key must be {KEY_LEN} bytes, not {0}")]
pub struct WrongKeyLength(pub usize);

/// Where fresh nonces come from. The system's random source in the app;
/// tests hand in their own to see what each write used.
pub(crate) trait NonceSource: Send {
    fn fresh_nonce(&mut self) -> std::result::Result<[u8; NONCE_LEN], VaultError>;
}

/// Random nonces from the system (aws-lc's random source). With random
/// 96-bit nonces one key stays safe for about 2^32 writes (NIST SP 800-38D);
/// a vault is written once per sign-in or token change.
struct SystemNonces;

impl NonceSource for SystemNonces {
    fn fresh_nonce(&mut self) -> std::result::Result<[u8; NONCE_LEN], VaultError> {
        let mut nonce = [0; NONCE_LEN];
        aws_lc_rs::rand::fill(&mut nonce).map_err(|_| VaultError::NoRandom)?;
        Ok(nonce)
    }
}

/// Why a vault file cannot be trusted. Each one means: sign in again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Unreadable {
    #[error("the file is too short to be a vault")]
    TooShort,
    #[error("the file is too large to be a vault")]
    TooLarge,
    #[error("the file is not a vault")]
    NotAVault,
    #[error("the vault has format version {0}, which this version of Alcedo cannot read")]
    UnknownVersion(u16),
    #[error("the vault was changed, or was sealed with a different key")]
    FailedCheck,
    #[error("the vault's contents are malformed")]
    BadContents,
}

/// What went wrong in the vault. Holds no secret, no key and no path.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VaultError {
    #[error("{0}")]
    Unreadable(Unreadable),
    #[error("secrets vault {op} failed: {kind}")]
    Io {
        op: &'static str,
        kind: std::io::ErrorKind,
    },
    #[error("the vault key could not be used")]
    Key,
    #[error("the secrets vault could not be sealed")]
    Seal,
    #[error("the system's random source failed")]
    NoRandom,
    #[error("the secrets vault would be too large to read back")]
    TooLarge,
    #[error("too many unreadable secrets vaults are already set aside")]
    TooManySetAside,
    #[error("the secrets vault stopped")]
    Stopped,
}

impl VaultError {
    fn io(op: &'static str, err: &std::io::Error) -> Self {
        Self::Io {
            op,
            kind: err.kind(),
        }
    }
}

/// The user-facing text when the vault cannot be read: the engine shows it
/// on the account's "sign in" banner.
const SIGN_IN_AGAIN: &str = "the saved sign-in details could not be read; sign in again";

impl From<VaultError> for Error {
    /// An unreadable vault is an `Auth` error (the account needs signing in
    /// again). Anything else is not fixed by signing in, so it is not one.
    fn from(err: VaultError) -> Self {
        match err {
            VaultError::Unreadable(why) => Error::Auth(format!("{SIGN_IN_AGAIN} ({why})")),
            other => Error::Other(other.to_string()),
        }
    }
}

/// The vault as a [`SecretStore`]. It holds only the channel to the owner
/// thread, which stops when the store is dropped.
pub struct VaultStore {
    requests: flume::Sender<Request>,
}

impl VaultStore {
    /// A store over the vault at `path` (created on the first write). Only
    /// starts the owner thread; the file is read at the first call.
    pub fn open(path: PathBuf, key: VaultKey) -> std::result::Result<Self, VaultError> {
        Self::open_with(path, key, Box::new(SystemNonces))
    }

    pub(crate) fn open_with(
        path: PathBuf,
        key: VaultKey,
        nonces: Box<dyn NonceSource>,
    ) -> std::result::Result<Self, VaultError> {
        let owner = Owner {
            path,
            cipher: Cipher::new(key)?,
            nonces,
        };
        let (requests, inbox) = flume::unbounded();
        std::thread::Builder::new()
            .name("secrets-vault".into())
            .spawn(move || owner.run(inbox))
            .map_err(|err| VaultError::io("start", &err))?;
        Ok(Self { requests })
    }

    async fn ask(&self, op: Op) -> Result<Option<String>> {
        let (reply, answer) = oneshot::channel();
        self.requests
            .send(Request { op, reply })
            .map_err(|_| VaultError::Stopped)?;
        Ok(answer.await.map_err(|_| VaultError::Stopped)??)
    }
}

fn secret(value: &str) -> contents::Secret {
    Zeroizing::new(value.to_owned())
}

impl SecretStore for VaultStore {
    fn name(&self) -> &'static str {
        "vault"
    }

    fn store<'a>(
        &'a self,
        owner_id: uuid::Uuid,
        _email: &'a str,
        kind: SecretKind,
        value: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        let op = Op::Put(Key::Account(owner_id, kind.as_str()), secret(value));
        Box::pin(async move { self.ask(op).await.map(drop) })
    }

    fn get<'a>(
        &'a self,
        owner_id: uuid::Uuid,
        kind: SecretKind,
    ) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(self.ask(Op::Get(Key::Account(owner_id, kind.as_str()))))
    }

    fn delete<'a>(&'a self, owner_id: uuid::Uuid, kind: SecretKind) -> BoxFuture<'a, Result<()>> {
        let op = Op::Delete(Key::Account(owner_id, kind.as_str()));
        Box::pin(async move { self.ask(op).await.map(drop) })
    }

    /// The vault keeps no labels (nothing shows them, and it keeps the
    /// address out of the file), so there is nothing to change.
    fn relabel<'a>(&'a self, _owner_id: uuid::Uuid, _email: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn store_app<'a>(
        &'a self,
        kind: &'a str,
        _label: &'a str,
        value: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        let op = Op::Put(Key::App(kind.to_owned()), secret(value));
        Box::pin(async move { self.ask(op).await.map(drop) })
    }

    fn get_app<'a>(&'a self, kind: &'a str) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(self.ask(Op::Get(Key::App(kind.to_owned()))))
    }

    fn delete_app<'a>(&'a self, kind: &'a str) -> BoxFuture<'a, Result<()>> {
        let op = Op::Delete(Key::App(kind.to_owned()));
        Box::pin(async move { self.ask(op).await.map(drop) })
    }
}
