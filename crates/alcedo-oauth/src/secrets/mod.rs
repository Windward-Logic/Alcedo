//! Secret storage for accounts and the app.
//!
//! The public functions below are the same on every system. Linux keeps its
//! secrets in the Secret Service or portal keyring (`linux`). Other systems get
//! a session-only store (`session`) until the desktop app gets real Keychain and
//! Credential Manager back ends in Phase 4.

use alcedo_core::Result;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(not(target_os = "linux"), test))]
mod session;

#[cfg(target_os = "linux")]
use linux as backend;
#[cfg(not(target_os = "linux"))]
use session as backend;

/// Secret Service / portal application identifier.
/// Kept at the pre-rename ID on purpose: it keys stored passwords, so changing it would make every user sign in again.
pub const APPLICATION: &str = "dev.alcedo.Mail";

/// Kind of credential stored in the keyring.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SecretKind {
    RefreshToken,
    AccessToken,
    Password,
    SmtpPassword,
    PgpSecretKey,
    PgpPassphrase,
}

impl SecretKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::RefreshToken => "refresh_token",
            Self::AccessToken => "access_token",
            Self::Password => "password",
            Self::SmtpPassword => "smtp_password",
            Self::PgpSecretKey => "pgp_secret_key",
            Self::PgpPassphrase => "pgp_passphrase",
        }
    }
}

/// Run a secret read without prompting to unlock the keyring.
///
/// Used when a previous sign-in already failed because the keyring was locked.
/// The desktop may unlock it later; those retries only succeed if it is already open.
/// Backends that never prompt just run the future.
pub async fn with_quiet_keyring<T>(fut: impl std::future::Future<Output = T>) -> T {
    backend::with_quiet_keyring(fut).await
}

/// Store a secret for an account (replaces any existing item with the same attributes).
pub async fn store_secret(
    owner_id: uuid::Uuid,
    email: &str,
    kind: SecretKind,
    value: &str,
) -> Result<()> {
    backend::store_secret(owner_id, email, kind, value).await
}

/// Retrieve a stored secret, if present.
pub async fn get_secret(owner_id: uuid::Uuid, kind: SecretKind) -> Result<Option<String>> {
    backend::get_secret(owner_id, kind).await
}

/// Delete a stored secret for an account.
pub async fn delete_secret(owner_id: uuid::Uuid, kind: SecretKind) -> Result<()> {
    backend::delete_secret(owner_id, kind).await
}

/// Store an application-scoped secret (replaces any existing item with the same attributes).
pub async fn store_app_secret(kind: &str, label: &str, value: &str) -> Result<()> {
    backend::store_app_secret(kind, label, value).await
}

/// Retrieve an application-scoped secret, if present.
pub async fn get_app_secret(kind: &str) -> Result<Option<String>> {
    backend::get_app_secret(kind).await
}

/// Delete an application-scoped secret.
pub async fn delete_app_secret(kind: &str) -> Result<()> {
    backend::delete_app_secret(kind).await
}

/// Point existing keyring items for this account at the current mailbox address.
///
/// Lookup is by account id. The label is only what the keyring shows.
pub async fn relabel_account_secrets(owner_id: uuid::Uuid, email: &str) -> Result<()> {
    backend::relabel_account_secrets(owner_id, email).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pgp_secret_kinds_as_str() {
        assert_eq!(SecretKind::PgpSecretKey.as_str(), "pgp_secret_key");
        assert_eq!(SecretKind::PgpPassphrase.as_str(), "pgp_passphrase");
        assert_eq!(SecretKind::SmtpPassword.as_str(), "smtp_password");
    }
}
