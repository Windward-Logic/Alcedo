//! The Windows Credential Manager: one generic credential per name, its
//! target `<prefix>/<name>`.
//!
//! Credentials are written with `CRED_PERSIST_LOCAL_MACHINE`: they stay on
//! this computer and do not roam with the user's profile (the app's data in
//! `%LOCALAPPDATA%` does not roam either). Credential Manager keeps at most
//! 2,560 bytes per credential, so the app stores one vault key here, not its
//! secrets.

use std::ffi::{OsStr, c_void};
use std::os::windows::ffi::OsStrExt;
use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, GetLastError};
use windows_sys::Win32::Security::Credentials::{
    CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW,
    CredDeleteW, CredFree, CredReadW, CredWriteW,
};
use zeroize::Zeroizing;

use crate::{NativeError, Operation, SecretBytes, SecretItems};

const STORE: &str = "Credential Manager";

/// The user name every credential carries (Credential Manager shows it).
const USER_NAME: &str = "Alcedo";

/// Generic credentials whose targets start with one prefix.
pub struct CredentialManager {
    prefix: String,
}

impl CredentialManager {
    pub fn new(prefix: &str) -> Self {
        Self {
            prefix: prefix.to_owned(),
        }
    }

    /// The credential's target, as a NUL-terminated UTF-16 string.
    fn target(&self, name: &str) -> Vec<u16> {
        wide(&format!("{}/{name}", self.prefix))
    }
}

fn wide(text: &str) -> Vec<u16> {
    OsStr::new(text).encode_wide().chain(Some(0)).collect()
}

/// The calling thread's last Win32 error, as a [`NativeError`].
fn last_error(op: Operation) -> (u32, NativeError) {
    // SAFETY: GetLastError only reads the calling thread's error value.
    let code = unsafe { GetLastError() };
    let err = NativeError::System {
        store: STORE,
        op,
        code: i64::from(code),
    };
    (code, err)
}

/// A credential `CredReadW` returned; given back with `CredFree` when dropped,
/// after its secret bytes are wiped.
struct ReadCredential(*mut CREDENTIALW);

impl ReadCredential {
    fn blob(&self) -> &[u8] {
        // SAFETY: `self.0` is the non-null credential a successful CredReadW
        // returned; it stays valid until CredFree in `drop`. Its blob is
        // `CredentialBlobSize` bytes, or null when that is 0.
        unsafe {
            let credential = &*self.0;
            let size = credential.CredentialBlobSize as usize;
            if credential.CredentialBlob.is_null() || size == 0 {
                return &[];
            }
            std::slice::from_raw_parts(credential.CredentialBlob, size)
        }
    }
}

impl Drop for ReadCredential {
    fn drop(&mut self) {
        // SAFETY: as in `blob`; the blob is the system's buffer, which we may
        // overwrite before freeing it, and CredFree takes the pointer
        // CredReadW gave.
        unsafe {
            let credential = &*self.0;
            let size = credential.CredentialBlobSize as usize;
            if !credential.CredentialBlob.is_null() && size > 0 {
                ptr::write_bytes(credential.CredentialBlob, 0, size);
            }
            CredFree(self.0.cast::<c_void>());
        }
    }
}

impl SecretItems for CredentialManager {
    fn read(&self, name: &str) -> Result<Option<SecretBytes>, NativeError> {
        let target = self.target(name);
        let mut credential: *mut CREDENTIALW = ptr::null_mut();
        // SAFETY: `target` is NUL-terminated UTF-16 that outlives the call;
        // `credential` is a valid place for the returned pointer.
        let ok = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) };
        if ok == 0 {
            let (code, err) = last_error(Operation::Read);
            return if code == ERROR_NOT_FOUND {
                Ok(None)
            } else {
                Err(err)
            };
        }
        if credential.is_null() {
            // Success without a credential: not documented; never "missing".
            return Err(NativeError::System {
                store: STORE,
                op: Operation::Read,
                code: 0,
            });
        }
        let credential = ReadCredential(credential);
        let mut bytes = Zeroizing::new(Vec::with_capacity(credential.blob().len()));
        bytes.extend_from_slice(credential.blob());
        Ok(Some(bytes))
    }

    /// Creates the credential, or replaces it when it exists.
    fn write(&self, name: &str, value: &[u8]) -> Result<(), NativeError> {
        let limit = CRED_MAX_CREDENTIAL_BLOB_SIZE as usize;
        if value.len() > limit {
            return Err(NativeError::TooLarge {
                store: STORE,
                limit,
            });
        }
        let mut target = self.target(name);
        let mut user_name = wide(USER_NAME);
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: target.as_mut_ptr(),
            // Fits: checked against the 2,560-byte limit above.
            CredentialBlobSize: value.len() as u32,
            // CredWriteW only reads the blob.
            CredentialBlob: value.as_ptr().cast_mut(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: user_name.as_mut_ptr(),
            ..CREDENTIALW::default()
        };
        // SAFETY: every pointer in `credential` points into `target`,
        // `user_name` or `value`, which outlive the call; the rest are null
        // or zero, as `CREDENTIALW::default` makes them.
        let ok = unsafe { CredWriteW(&credential, 0) };
        if ok == 0 {
            return Err(last_error(Operation::Write).1);
        }
        Ok(())
    }

    fn remove(&self, name: &str) -> Result<(), NativeError> {
        let target = self.target(name);
        // SAFETY: `target` is NUL-terminated UTF-16 that outlives the call.
        let ok = unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) };
        if ok == 0 {
            let (code, err) = last_error(Operation::Remove);
            if code != ERROR_NOT_FOUND {
                return Err(err);
            }
        }
        Ok(())
    }
}
