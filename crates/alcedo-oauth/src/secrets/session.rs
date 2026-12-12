//! The memory store: secrets kept for this run only.
//!
//! Used by tests, by every desktop demo run (`ALCEDO_MOCK`), and as the default
//! on systems with no keyring back end yet (Windows and macOS until their
//! stores are installed). Secrets are gone when the app quits; nothing is
//! written to disk.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use alcedo_core::Result;

use super::{SecretKind, SecretStore};
use crate::flow::BoxFuture;

#[derive(Default)]
struct Secrets {
    by_account: HashMap<(uuid::Uuid, SecretKind), String>,
    by_app: HashMap<String, String>,
}

/// Secrets in memory. Each store has its own map, so tests never share one.
///
/// The map is behind a std `Mutex`, owned by the store: every critical
/// section is a single map operation with no `.await` inside. It has no
/// `Debug`, so its values cannot be printed by accident.
#[derive(Default)]
pub struct MemoryStore {
    secrets: Mutex<Secrets>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Run `f` on the map. A poisoned lock is recovered: the map holds plain
    /// strings, so a panic in another thread cannot leave it half-updated.
    fn with_secrets<T>(&self, f: impl FnOnce(&mut Secrets) -> T) -> T {
        let mut guard: MutexGuard<'_, Secrets> =
            self.secrets.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut guard)
    }
}

impl SecretStore for MemoryStore {
    fn name(&self) -> &'static str {
        "memory"
    }

    fn store<'a>(
        &'a self,
        owner_id: uuid::Uuid,
        _email: &'a str,
        kind: SecretKind,
        value: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.with_secrets(|s| s.by_account.insert((owner_id, kind), value.to_string()));
            Ok(())
        })
    }

    fn get<'a>(
        &'a self,
        owner_id: uuid::Uuid,
        kind: SecretKind,
    ) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(
            async move { Ok(self.with_secrets(|s| s.by_account.get(&(owner_id, kind)).cloned())) },
        )
    }

    fn delete<'a>(&'a self, owner_id: uuid::Uuid, kind: SecretKind) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.with_secrets(|s| s.by_account.remove(&(owner_id, kind)));
            Ok(())
        })
    }

    /// Labels are not kept here (lookup is by account id), so there is
    /// nothing to rewrite and the stored values stay as they are.
    fn relabel<'a>(&'a self, _owner_id: uuid::Uuid, _email: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn store_app<'a>(
        &'a self,
        kind: &'a str,
        _label: &'a str,
        value: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.with_secrets(|s| s.by_app.insert(kind.to_string(), value.to_string()));
            Ok(())
        })
    }

    /// An empty value counts as absent, like the keyring back end.
    fn get_app<'a>(&'a self, kind: &'a str) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(async move {
            Ok(self.with_secrets(|s| s.by_app.get(kind).filter(|v| !v.is_empty()).cloned()))
        })
    }

    fn delete_app<'a>(&'a self, kind: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.with_secrets(|s| s.by_app.remove(kind));
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::MemoryStore;

    crate::secret_store_contract_tests!(MemoryStore::new());

    #[tokio::test]
    async fn two_stores_share_nothing() {
        use super::super::{SecretKind, SecretStore};
        let (a, b) = (MemoryStore::new(), MemoryStore::new());
        let id = uuid::Uuid::new_v4();
        a.store(id, "a@example.com", SecretKind::Password, "pw")
            .await
            .unwrap();
        assert_eq!(b.get(id, SecretKind::Password).await.unwrap(), None);
    }
}
