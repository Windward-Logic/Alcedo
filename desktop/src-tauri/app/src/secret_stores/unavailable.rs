//! The store a real run uses when its system store could not be opened.
//!
//! Every call fails with the reason, so the engine shows an error for each
//! account and keeps its saved mail on screen, as the GNOME app does when the
//! keyring cannot be reached. It never falls back to memory: secrets kept
//! there would be lost at quit without a word.

use alcedo_core::{Error, Result};
use alcedo_oauth::flow::BoxFuture;
use alcedo_oauth::secrets::{SecretKind, SecretStore};

/// A store that cannot be used. Holds the reason only (no secret, no path).
pub struct UnavailableStore {
    reason: String,
}

impl UnavailableStore {
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }

    fn refuse<'a, T: Send + 'a>(&'a self) -> BoxFuture<'a, Result<T>> {
        Box::pin(async move {
            Err(Error::Other(format!(
                "saved sign-ins cannot be used: {}",
                self.reason
            )))
        })
    }
}

impl SecretStore for UnavailableStore {
    fn name(&self) -> &'static str {
        "unavailable"
    }

    fn store<'a>(
        &'a self,
        _owner_id: uuid::Uuid,
        _email: &'a str,
        _kind: SecretKind,
        _value: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        self.refuse()
    }

    fn get<'a>(
        &'a self,
        _owner_id: uuid::Uuid,
        _kind: SecretKind,
    ) -> BoxFuture<'a, Result<Option<String>>> {
        self.refuse()
    }

    fn delete<'a>(&'a self, _owner_id: uuid::Uuid, _kind: SecretKind) -> BoxFuture<'a, Result<()>> {
        self.refuse()
    }

    fn relabel<'a>(&'a self, _owner_id: uuid::Uuid, _email: &'a str) -> BoxFuture<'a, Result<()>> {
        self.refuse()
    }

    fn store_app<'a>(
        &'a self,
        _kind: &'a str,
        _label: &'a str,
        _value: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        self.refuse()
    }

    fn get_app<'a>(&'a self, _kind: &'a str) -> BoxFuture<'a, Result<Option<String>>> {
        self.refuse()
    }

    fn delete_app<'a>(&'a self, _kind: &'a str) -> BoxFuture<'a, Result<()>> {
        self.refuse()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn every_call_fails_with_the_reason_and_is_not_a_sign_in_problem() {
        let store = UnavailableStore::new("Credential Manager read failed (code 5)");
        let id = uuid::Uuid::new_v4();
        let errors = [
            store
                .store(id, "a@example.com", SecretKind::Password, "pw")
                .await
                .err(),
            store.get(id, SecretKind::Password).await.err(),
            store.delete(id, SecretKind::Password).await.err(),
            store.relabel(id, "a@example.com").await.err(),
            store.store_app("k", "label", "v").await.err(),
            store.get_app("k").await.err(),
            store.delete_app("k").await.err(),
        ];
        for err in errors {
            let err = err.expect("an unavailable store refuses every call");
            assert!(
                err.to_string()
                    .contains("Credential Manager read failed (code 5)")
            );
            // Signing in again would not help, so no "sign in" banner.
            assert!(!alcedo_core::is_auth_failure(&err), "{err}");
        }
    }
}
