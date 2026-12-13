//! The macOS store: one Keychain item per secret, service `dev.alcedo.Mail`.
//!
//! Item accounts:
//! - an account's secret: `<owner_id>:<kind>` (the account's id, then
//!   [`SecretKind::as_str`]), e.g. `5f0c…-…:refresh_token`;
//! - an app secret: `app:<kind>`. An account id is a hyphenated UUID, never
//!   `app`, so the two forms cannot meet.
//!
//! No address goes into an item (no label, no comment), so `relabel` has
//! nothing to change. The store is written against
//! [`native_secrets::SecretItems`], so its rules are tested on any system with
//! a fake; only [`system_store`] builds the real Keychain, on macOS.

use std::sync::Arc;

use alcedo_core::{Error, Result};
use alcedo_oauth::flow::BoxFuture;
use alcedo_oauth::secrets::{SecretKind, SecretStore};
use native_secrets::{NativeError, SecretBytes, SecretItems};

/// The error when the blocking Keychain call ends without an answer.
pub(crate) const CALL_STOPPED: &str = "a Keychain call stopped";

/// The item account of an account's secret.
pub fn account_item(owner_id: uuid::Uuid, kind: SecretKind) -> String {
    format!("{owner_id}:{}", kind.as_str())
}

/// The item account of an app secret.
pub fn app_item(kind: &str) -> String {
    format!("app:{kind}")
}

/// Secrets as Keychain items. Each call runs on a blocking thread: the
/// Keychain may ask the user to unlock it, and that must not hold up the
/// engine's other work.
pub struct KeychainStore {
    items: Arc<dyn SecretItems>,
}

impl KeychainStore {
    pub fn new(items: Arc<dyn SecretItems>) -> Self {
        Self { items }
    }

    async fn on_blocking_thread<T: Send + 'static>(
        &self,
        call: impl FnOnce(&dyn SecretItems) -> std::result::Result<T, NativeError> + Send + 'static,
    ) -> Result<T> {
        let items = Arc::clone(&self.items);
        tokio::task::spawn_blocking(move || call(items.as_ref()))
            .await
            // The join error's text can carry a panic message; keep it out.
            .map_err(|_| Error::Other(CALL_STOPPED.into()))?
            .map_err(keychain_error)
    }

    async fn read(&self, name: String) -> Result<Option<String>> {
        let bytes = self
            .on_blocking_thread(move |items| items.read(&name))
            .await?;
        bytes.map(into_text).transpose()
    }

    async fn write(&self, name: String, value: &str) -> Result<()> {
        let value = SecretBytes::copy_from(value.as_bytes());
        self.on_blocking_thread(move |items| items.write(&name, &value))
            .await
    }

    async fn remove(&self, name: String) -> Result<()> {
        self.on_blocking_thread(move |items| items.remove(&name))
            .await
    }
}

/// A Keychain failure, as the Linux keyring's are: an `Auth` error, so the
/// account shows its "sign in" banner and the user can try again.
fn keychain_error(err: NativeError) -> Error {
    Error::Auth(err.to_string())
}

/// The item's bytes as text. The error names no byte (`FromUtf8Error`'s
/// `Debug` would print them all).
fn into_text(bytes: SecretBytes) -> Result<String> {
    match std::str::from_utf8(&bytes) {
        Ok(text) => Ok(text.to_owned()),
        Err(_) => Err(Error::Auth("keychain secret is not UTF-8".into())),
    }
}

impl SecretStore for KeychainStore {
    fn name(&self) -> &'static str {
        "keychain"
    }

    fn store<'a>(
        &'a self,
        owner_id: uuid::Uuid,
        _email: &'a str,
        kind: SecretKind,
        value: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.write(account_item(owner_id, kind), value))
    }

    fn get<'a>(
        &'a self,
        owner_id: uuid::Uuid,
        kind: SecretKind,
    ) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(self.read(account_item(owner_id, kind)))
    }

    fn delete<'a>(&'a self, owner_id: uuid::Uuid, kind: SecretKind) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.remove(account_item(owner_id, kind)))
    }

    /// Items carry no address, so there is nothing to change.
    fn relabel<'a>(&'a self, _owner_id: uuid::Uuid, _email: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn store_app<'a>(
        &'a self,
        kind: &'a str,
        _label: &'a str,
        value: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.write(app_item(kind), value))
    }

    /// An empty app secret reads as none, as in the Linux keyring.
    fn get_app<'a>(&'a self, kind: &'a str) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(async move {
            let value = self.read(app_item(kind)).await?;
            Ok(value.filter(|v| !v.is_empty()))
        })
    }

    fn delete_app<'a>(&'a self, kind: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.remove(app_item(kind)))
    }
}

/// The run's Keychain store (macOS).
#[cfg(target_os = "macos")]
pub fn system_store() -> Box<dyn SecretStore> {
    let items = native_secrets::keychain::Keychain::new(alcedo_oauth::secrets::APPLICATION);
    Box::new(KeychainStore::new(Arc::new(items)))
}

/// There is no Keychain here; `store_plan` only picks it on macOS.
#[cfg(not(target_os = "macos"))]
pub fn system_store() -> Box<dyn SecretStore> {
    Box::new(super::unavailable::UnavailableStore::new(
        "this system has no Keychain",
    ))
}

#[cfg(test)]
mod tests {
    use super::super::fake_items::{FakeItems, REFUSED_CODE};
    use super::*;

    fn store_over(items: &Arc<FakeItems>) -> KeychainStore {
        KeychainStore::new(Arc::clone(items) as Arc<dyn SecretItems>)
    }

    alcedo_oauth::secret_store_contract_tests!(KeychainStore::new(Arc::new(FakeItems::default())));

    #[tokio::test]
    async fn one_item_per_secret_named_by_account_id_and_kind() {
        let items = Arc::new(FakeItems::default());
        let store = store_over(&items);
        let id = uuid::Uuid::new_v4();
        store
            .store(id, "a@example.com", SecretKind::RefreshToken, "token")
            .await
            .unwrap();
        store
            .store(id, "a@example.com", SecretKind::Password, "pw")
            .await
            .unwrap();
        store.store_app("oauth_client", "label", "s").await.unwrap();

        let mut expected = vec![
            format!("{id}:refresh_token"),
            format!("{id}:password"),
            "app:oauth_client".to_owned(),
        ];
        expected.sort_unstable();
        assert_eq!(items.names(), expected);
        assert_eq!(
            items.value(&format!("{id}:refresh_token")).as_deref(),
            Some(&b"token"[..])
        );
    }

    #[tokio::test]
    async fn no_address_is_written_into_the_keychain() {
        let items = Arc::new(FakeItems::default());
        let store = store_over(&items);
        let id = uuid::Uuid::new_v4();
        store
            .store(id, "a@example.com", SecretKind::Password, "pw")
            .await
            .unwrap();
        store.relabel(id, "b@example.com").await.unwrap();
        store.store_app("k", "a@example.com", "v").await.unwrap();
        for name in items.names() {
            assert!(!name.contains("example.com"), "{name}");
            let value = items.value(&name).unwrap();
            assert!(!value.windows(11).any(|w| w == b"example.com"));
        }
    }

    #[tokio::test]
    async fn a_keychain_failure_is_a_sign_in_problem_without_the_secret() {
        let items = Arc::new(FakeItems::default());
        let store = store_over(&items);
        let id = uuid::Uuid::new_v4();
        store
            .store(id, "a@example.com", SecretKind::Password, "hunter2")
            .await
            .unwrap();
        items.refuse_reads();
        items.refuse_writes();

        let err = store.get(id, SecretKind::Password).await.unwrap_err();
        assert!(alcedo_core::is_auth_failure(&err), "{err}");
        assert_eq!(
            err.to_string(),
            format!("auth: fake store read failed (code {REFUSED_CODE})")
        );
        let err = store
            .store(id, "a@example.com", SecretKind::Password, "hunter2")
            .await
            .unwrap_err();
        assert!(alcedo_core::is_auth_failure(&err), "{err}");
        assert!(!format!("{err} {err:?}").contains("hunter2"));
    }

    #[tokio::test]
    async fn a_secret_that_is_not_text_is_refused_without_its_bytes() {
        let id = uuid::Uuid::new_v4();
        let items = Arc::new(FakeItems::with(
            &account_item(id, SecretKind::Password),
            &[0x68, 0xff, 0x69],
        ));
        let store = store_over(&items);

        let err = store.get(id, SecretKind::Password).await.unwrap_err();
        assert!(alcedo_core::is_auth_failure(&err));
        let shown = format!("{err} {err:?}");
        assert!(!shown.contains("255") && !shown.contains("104"), "{shown}");
    }

    #[test]
    fn app_items_never_meet_account_items() {
        let id = uuid::Uuid::new_v4();
        for kind in ["password", "refresh_token", "", ":"] {
            assert_ne!(app_item(kind), account_item(id, SecretKind::Password));
            assert!(app_item(kind).starts_with("app:"));
        }
        assert!(!account_item(id, SecretKind::Password).starts_with("app:"));
    }
}
