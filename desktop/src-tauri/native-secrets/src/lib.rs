//! The system secret stores the Alcedo desktop app uses on macOS and Windows,
//! reduced to one small interface: named secret items, read, written and
//! removed as bytes.
//!
//! - macOS: [`keychain::Keychain`], one generic-password item per name in the
//!   user's login Keychain.
//! - Windows: [`credential_manager::CredentialManager`], one generic
//!   credential per name in the user's Credential Manager.
//!
//! This crate holds only those calls. What the app keeps in them (one item
//! per secret on macOS, one vault key on Windows) is the desktop crate's
//! business, and is tested there on any system against a fake
//! [`SecretItems`]. The crate's dependencies for both systems are pure Rust,
//! so it can be compile-checked for both from Linux.
//!
//! No secret ever appears in an error, a log line or a `Debug` output: errors
//! hold the operation and the system's status code only.

#![cfg_attr(not(test), deny(clippy::too_many_lines))]

use std::fmt;
use std::ops::Deref;

use zeroize::Zeroizing;

#[cfg(windows)]
pub mod credential_manager;
#[cfg(target_os = "macos")]
pub mod keychain;

/// A secret's bytes, wiped from memory when dropped. `Debug` prints no byte
/// (`Zeroizing`'s own `Debug` would print them all).
pub struct SecretBytes(Zeroizing<Vec<u8>>);

impl SecretBytes {
    /// Takes `bytes` over without copying them.
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// A copy of `bytes`, sized exactly, so no grown buffer leaves a copy.
    pub fn copy_from(bytes: &[u8]) -> Self {
        let mut copy = Vec::with_capacity(bytes.len());
        copy.extend_from_slice(bytes);
        Self::new(copy)
    }
}

impl Deref for SecretBytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for SecretBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretBytes(<redacted>)")
    }
}

/// Named secret items in a system store. Every method blocks (a system call,
/// and on macOS maybe a prompt to unlock the Keychain), so async callers run
/// them on a blocking thread.
///
/// The contract every implementation keeps:
/// - `read` of a name never written, or removed, is `Ok(None)`;
/// - `write` replaces any item of the same name;
/// - `remove` of a missing name is `Ok(())`;
/// - an `Err` means the store could not answer; it never stands for "missing".
pub trait SecretItems: Send + Sync {
    fn read(&self, name: &str) -> Result<Option<SecretBytes>, NativeError>;

    fn write(&self, name: &str, value: &[u8]) -> Result<(), NativeError>;

    fn remove(&self, name: &str) -> Result<(), NativeError>;
}

/// What a system store call was doing when it failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Read,
    Write,
    Remove,
}

impl Operation {
    fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Remove => "remove",
        }
    }
}

/// A system store call failed. Holds no secret, name or path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeError {
    /// The system refused: an `OSStatus` on macOS, a Win32 error code on
    /// Windows.
    System {
        store: &'static str,
        op: Operation,
        code: i64,
    },
    /// The value is larger than the store accepts (Credential Manager: 2,560
    /// bytes).
    TooLarge { store: &'static str, limit: usize },
}

impl fmt::Display for NativeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::System { store, op, code } => {
                write!(f, "{store} {} failed (code {code})", op.as_str())
            }
            Self::TooLarge { store, limit } => {
                write!(f, "the {store} keeps at most {limit} bytes per item")
            }
        }
    }
}

impl std::error::Error for NativeError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_bytes_never_print() {
        let bytes = SecretBytes::copy_from(b"hunter2");
        assert_eq!(format!("{bytes:?}"), "SecretBytes(<redacted>)");
        assert_eq!(&*bytes, b"hunter2");
    }

    #[test]
    fn an_error_names_the_store_operation_and_code_only() {
        let err = NativeError::System {
            store: "Keychain",
            op: Operation::Read,
            code: -25308,
        };
        assert_eq!(err.to_string(), "Keychain read failed (code -25308)");
        let err = NativeError::TooLarge {
            store: "Credential Manager",
            limit: 2560,
        };
        assert_eq!(
            err.to_string(),
            "the Credential Manager keeps at most 2560 bytes per item"
        );
    }
}
