//! The macOS Keychain: one generic-password item per name, under one service.
//!
//! Uses the file-based login Keychain (the default of `SecItem*` without
//! `kSecUseDataProtectionKeychain`): the data-protection Keychain needs a
//! signed app with a keychain-access-groups entitlement, which unsigned and
//! development builds lack. No label is set, so Keychain Access shows the
//! service as the item's name and no address is ever written into an item.

use security_framework::passwords::{
    PasswordOptions, delete_generic_password, generic_password, set_generic_password,
};
use security_framework_sys::base::errSecItemNotFound;
use zeroize::Zeroizing;

use crate::{NativeError, Operation, SecretBytes, SecretItems};

const STORE: &str = "Keychain";

/// Items of one service in the user's Keychain; the item's account is the
/// name given to [`SecretItems`].
pub struct Keychain {
    service: String,
}

impl Keychain {
    pub fn new(service: &str) -> Self {
        Self {
            service: service.to_owned(),
        }
    }
}

fn failed(op: Operation, err: &security_framework::base::Error) -> NativeError {
    NativeError::System {
        store: STORE,
        op,
        code: i64::from(err.code()),
    }
}

impl SecretItems for Keychain {
    fn read(&self, name: &str) -> Result<Option<SecretBytes>, NativeError> {
        match generic_password(PasswordOptions::new_generic_password(&self.service, name)) {
            Ok(bytes) => Ok(Some(Zeroizing::new(bytes))),
            Err(err) if err.code() == errSecItemNotFound => Ok(None),
            Err(err) => Err(failed(Operation::Read, &err)),
        }
    }

    /// Adds the item, or updates its value when it exists.
    fn write(&self, name: &str, value: &[u8]) -> Result<(), NativeError> {
        set_generic_password(&self.service, name, value)
            .map_err(|err| failed(Operation::Write, &err))
    }

    fn remove(&self, name: &str) -> Result<(), NativeError> {
        match delete_generic_password(&self.service, name) {
            Ok(()) => Ok(()),
            Err(err) if err.code() == errSecItemNotFound => Ok(()),
            Err(err) => Err(failed(Operation::Remove, &err)),
        }
    }
}
