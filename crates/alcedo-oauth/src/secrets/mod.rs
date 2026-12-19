//! Secret storage for accounts and the app.
//!
//! The public functions below are the same on every system and call the one
//! [`SecretStore`] in use for the run. An app may [`install`] its store once at
//! start-up, before the first secret is read or written; the desktop app
//! installs the memory store for every demo run, so a demo never reaches the
//! system keyring. With nothing installed, the first secret call picks the
//! system's default: the Secret Service or portal keyring on Linux (`linux`),
//! a session-only memory store elsewhere (`session`). The GNOME app installs
//! nothing and so keeps the keyring.

use std::future::Future;
use std::sync::OnceLock;

use alcedo_core::Result;

use crate::flow::BoxFuture;

#[cfg(any(test, feature = "test-support"))]
pub mod contract;
#[cfg(target_os = "linux")]
mod linux;
mod session;

pub use session::MemoryStore;

/// Secret Service / portal application identifier.
/// Kept at the pre-rename ID on purpose: it keys stored passwords, so changing it would make every user sign in again.
pub const APPLICATION: &str = "dev.alcedo.Mail";

/// Kind of credential stored in the keyring.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum SecretKind {
    RefreshToken,
    AccessToken,
    Password,
    SmtpPassword,
    PgpSecretKey,
    PgpPassphrase,
}

impl SecretKind {
    /// The stable name a store keys this kind by (the keyring's `kind` attribute).
    pub fn as_str(self) -> &'static str {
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

/// Where secrets are kept: one account's secrets by `(owner_id, kind)`, and
/// app-wide secrets by a kind name.
///
/// Every store keeps this contract (checked by [`contract`]'s tests):
/// - `store` replaces any value stored under the same key;
/// - `get` of a key never stored, or deleted, is `Ok(None)`;
/// - `delete` of a missing key is `Ok(())`;
/// - an empty app secret reads as `Ok(None)`;
/// - account secrets, app secrets and different accounts never share keys;
/// - `relabel` changes only what the store shows people, never a value;
/// - `with_quiet` runs `fut` to completion.
///
/// No value may appear in a log line, an error text, a panic or a `Debug`
/// output of the store.
pub trait SecretStore: Send + Sync {
    /// A short name for logs (no data in it).
    fn name(&self) -> &'static str;

    /// Store a secret for an account. `email` is only the label people see.
    fn store<'a>(
        &'a self,
        owner_id: uuid::Uuid,
        email: &'a str,
        kind: SecretKind,
        value: &'a str,
    ) -> BoxFuture<'a, Result<()>>;

    fn get<'a>(
        &'a self,
        owner_id: uuid::Uuid,
        kind: SecretKind,
    ) -> BoxFuture<'a, Result<Option<String>>>;

    fn delete<'a>(&'a self, owner_id: uuid::Uuid, kind: SecretKind) -> BoxFuture<'a, Result<()>>;

    /// Show the account's stored secrets under its current address.
    fn relabel<'a>(&'a self, owner_id: uuid::Uuid, email: &'a str) -> BoxFuture<'a, Result<()>>;

    fn store_app<'a>(
        &'a self,
        kind: &'a str,
        label: &'a str,
        value: &'a str,
    ) -> BoxFuture<'a, Result<()>>;

    fn get_app<'a>(&'a self, kind: &'a str) -> BoxFuture<'a, Result<Option<String>>>;

    fn delete_app<'a>(&'a self, kind: &'a str) -> BoxFuture<'a, Result<()>>;

    /// Run `fut` so that the secret calls inside it raise no unlock prompt.
    /// Stores that never prompt just run it.
    fn with_quiet<'a>(&'a self, fut: BoxFuture<'a, ()>) -> BoxFuture<'a, ()> {
        fut
    }
}

/// A store was already in use, so another one was not installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlreadyInstalled {
    /// The name of the store that stays in use.
    pub in_use: &'static str,
}

impl std::fmt::Display for AlreadyInstalled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the {} secret store is already in use; another one cannot replace it",
            self.in_use
        )
    }
}

impl std::error::Error for AlreadyInstalled {}

/// The one store of a run. The first `install`, or the first secret call
/// (which picks the default), fixes it for good: secrets written to one store
/// must never be looked for in another.
struct StoreSlot {
    store: OnceLock<Box<dyn SecretStore>>,
}

impl StoreSlot {
    const fn new() -> Self {
        Self {
            store: OnceLock::new(),
        }
    }

    fn install(&self, store: Box<dyn SecretStore>) -> std::result::Result<(), AlreadyInstalled> {
        self.store.set(store).map_err(|_refused| AlreadyInstalled {
            in_use: self.store.get().map_or("unknown", |s| s.name()),
        })
    }

    fn installed(&self) -> Option<&dyn SecretStore> {
        self.store.get().map(|s| s.as_ref())
    }

    fn active_or(&self, default: impl FnOnce() -> Box<dyn SecretStore>) -> &dyn SecretStore {
        self.store
            .get_or_init(|| {
                let store = default();
                tracing::info!(store = store.name(), "using the default secret store");
                store
            })
            .as_ref()
    }
}

static STORE: StoreSlot = StoreSlot::new();

/// Make `store` the run's secret store. Call it once at start-up, before any
/// secret is read or written; after that, or a second time, it is refused.
pub fn install(store: Box<dyn SecretStore>) -> std::result::Result<(), AlreadyInstalled> {
    let name = store.name();
    STORE.install(store)?;
    tracing::info!(store = name, "secret store installed");
    Ok(())
}

/// The name of the store in use, if one was installed or already picked.
/// Never picks the default itself.
pub fn store_in_use() -> Option<&'static str> {
    STORE.installed().map(|s| s.name())
}

fn active() -> &'static dyn SecretStore {
    STORE.active_or(default_store)
}

#[cfg(target_os = "linux")]
fn default_store() -> Box<dyn SecretStore> {
    Box::new(linux::SecretServiceStore)
}

#[cfg(not(target_os = "linux"))]
fn default_store() -> Box<dyn SecretStore> {
    Box::new(MemoryStore::new())
}

/// Run a secret read without prompting to unlock the keyring.
///
/// Used when a previous sign-in already failed because the keyring was locked.
/// The desktop may unlock it later; those retries only succeed if it is already open.
/// Backends that never prompt just run the future.
pub async fn with_quiet_keyring<T: Send>(fut: impl Future<Output = T> + Send) -> T {
    let mut output = None;
    active()
        .with_quiet(Box::pin(async {
            output = Some(fut.await);
        }))
        .await;
    output.expect("a secret store's with_quiet runs its future to completion")
}

/// Store a secret for an account (replaces any existing item with the same attributes).
pub async fn store_secret(
    owner_id: uuid::Uuid,
    email: &str,
    kind: SecretKind,
    value: &str,
) -> Result<()> {
    active().store(owner_id, email, kind, value).await
}

/// Retrieve a stored secret, if present.
pub async fn get_secret(owner_id: uuid::Uuid, kind: SecretKind) -> Result<Option<String>> {
    active().get(owner_id, kind).await
}

/// Delete a stored secret for an account.
pub async fn delete_secret(owner_id: uuid::Uuid, kind: SecretKind) -> Result<()> {
    active().delete(owner_id, kind).await
}

/// Store an application-scoped secret (replaces any existing item with the same attributes).
pub async fn store_app_secret(kind: &str, label: &str, value: &str) -> Result<()> {
    active().store_app(kind, label, value).await
}

/// Retrieve an application-scoped secret, if present.
pub async fn get_app_secret(kind: &str) -> Result<Option<String>> {
    active().get_app(kind).await
}

/// Delete an application-scoped secret.
pub async fn delete_app_secret(kind: &str) -> Result<()> {
    active().delete_app(kind).await
}

/// Point existing keyring items for this account at the current mailbox address.
///
/// Lookup is by account id. The label is only what the keyring shows.
pub async fn relabel_account_secrets(owner_id: uuid::Uuid, email: &str) -> Result<()> {
    active().relabel(owner_id, email).await
}

#[cfg(test)]
mod tests {
    use std::sync::Once;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn pgp_secret_kinds_as_str() {
        assert_eq!(SecretKind::PgpSecretKey.as_str(), "pgp_secret_key");
        assert_eq!(SecretKind::PgpPassphrase.as_str(), "pgp_passphrase");
        assert_eq!(SecretKind::SmtpPassword.as_str(), "smtp_password");
    }

    fn memory() -> Box<dyn SecretStore> {
        Box::new(MemoryStore::new())
    }

    /// A store whose every call fails the test: it must never be reached.
    struct UnreachableStore;

    impl SecretStore for UnreachableStore {
        fn name(&self) -> &'static str {
            "unreachable"
        }
        fn store<'a>(
            &'a self,
            _: uuid::Uuid,
            _: &'a str,
            _: SecretKind,
            _: &'a str,
        ) -> BoxFuture<'a, Result<()>> {
            unreachable!("the second store was used")
        }
        fn get<'a>(
            &'a self,
            _: uuid::Uuid,
            _: SecretKind,
        ) -> BoxFuture<'a, Result<Option<String>>> {
            unreachable!("the second store was used")
        }
        fn delete<'a>(&'a self, _: uuid::Uuid, _: SecretKind) -> BoxFuture<'a, Result<()>> {
            unreachable!("the second store was used")
        }
        fn relabel<'a>(&'a self, _: uuid::Uuid, _: &'a str) -> BoxFuture<'a, Result<()>> {
            unreachable!("the second store was used")
        }
        fn store_app<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> BoxFuture<'a, Result<()>> {
            unreachable!("the second store was used")
        }
        fn get_app<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Option<String>>> {
            unreachable!("the second store was used")
        }
        fn delete_app<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<()>> {
            unreachable!("the second store was used")
        }
    }

    #[tokio::test]
    async fn a_second_install_is_refused_and_the_first_store_stays() {
        let slot = StoreSlot::new();
        slot.install(memory()).expect("first install");
        let id = uuid::Uuid::new_v4();
        let active = slot.active_or(|| unreachable!("the default was picked"));
        active
            .store(id, "a@example.com", SecretKind::Password, "first")
            .await
            .unwrap();

        let refused = slot.install(Box::new(UnreachableStore));

        assert_eq!(refused, Err(AlreadyInstalled { in_use: "memory" }));
        let still = slot.active_or(|| unreachable!("the default was picked"));
        assert_eq!(still.name(), "memory");
        assert_eq!(
            still
                .get(id, SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("first")
        );
    }

    #[test]
    fn an_install_after_the_default_was_picked_is_refused() {
        let slot = StoreSlot::new();
        assert_eq!(slot.active_or(memory).name(), "memory");

        let refused = slot.install(Box::new(UnreachableStore));

        assert_eq!(refused, Err(AlreadyInstalled { in_use: "memory" }));
        assert_eq!(slot.installed().map(|s| s.name()), Some("memory"));
    }

    #[test]
    fn an_installed_store_means_the_default_is_never_built() {
        let built = AtomicUsize::new(0);
        let slot = StoreSlot::new();
        slot.install(memory()).unwrap();

        for _ in 0..3 {
            slot.active_or(|| {
                built.fetch_add(1, Ordering::SeqCst);
                Box::new(UnreachableStore)
            });
        }

        assert_eq!(built.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn nothing_is_in_use_until_installed_or_picked() {
        let slot = StoreSlot::new();
        assert!(slot.installed().is_none());
        slot.active_or(memory);
        assert_eq!(slot.installed().map(|s| s.name()), Some("memory"));
    }

    #[test]
    fn the_refusal_names_no_secret() {
        let err = AlreadyInstalled { in_use: "memory" };
        assert_eq!(
            err.to_string(),
            "the memory secret store is already in use; another one cannot replace it"
        );
    }

    /// Every test in this binary that goes through the free functions calls
    /// this first, so none of them can reach the Linux keyring (the default).
    fn use_memory_store_for_this_test_binary() {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            install(memory()).expect(
                "a test reached the default secret store before the memory store was installed",
            );
        });
        assert_eq!(store_in_use(), Some("memory"));
    }

    #[tokio::test]
    async fn the_free_functions_use_the_installed_store() {
        use_memory_store_for_this_test_binary();
        let id = uuid::Uuid::new_v4();
        store_secret(id, "a@example.com", SecretKind::RefreshToken, "token")
            .await
            .unwrap();
        relabel_account_secrets(id, "b@example.com").await.unwrap();
        let read = with_quiet_keyring(get_secret(id, SecretKind::RefreshToken))
            .await
            .unwrap();
        assert_eq!(read.as_deref(), Some("token"));
        delete_secret(id, SecretKind::RefreshToken).await.unwrap();
        assert_eq!(
            get_secret(id, SecretKind::RefreshToken).await.unwrap(),
            None
        );

        let app_kind = format!("free-functions-{id}");
        store_app_secret(&app_kind, "Alcedo", "k").await.unwrap();
        assert_eq!(
            get_app_secret(&app_kind).await.unwrap().as_deref(),
            Some("k")
        );
        delete_app_secret(&app_kind).await.unwrap();
        assert_eq!(get_app_secret(&app_kind).await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_quiet_scope_returns_its_futures_output() {
        use_memory_store_for_this_test_binary();
        assert_eq!(with_quiet_keyring(async { 7 }).await, 7);
    }
}
