//! Session-only secret store for systems without a keyring back end yet
//! (Windows and macOS until Phase 4).
//!
//! This is a working store with one documented limit: secrets live in memory
//! and are gone when the app quits. Nothing is written to disk. The map is
//! behind a std `Mutex` because every critical section is a single map
//! operation with no `.await` inside.
//!
//! Compiled on Linux too, only so its tests run there.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use alcedo_core::Result;

use super::SecretKind;

#[derive(Default)]
struct Secrets {
    by_account: HashMap<(uuid::Uuid, &'static str), String>,
    by_app: HashMap<String, String>,
}

static SECRETS: Mutex<Option<Secrets>> = Mutex::new(None);

/// Run `f` on the map. A poisoned lock is recovered: the map holds plain
/// strings, so a panic in another thread cannot leave it half-updated.
fn with_secrets<T>(f: impl FnOnce(&mut Secrets) -> T) -> T {
    let mut guard: MutexGuard<'_, Option<Secrets>> =
        SECRETS.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(Secrets::default))
}

pub(super) async fn with_quiet_keyring<T>(fut: impl std::future::Future<Output = T>) -> T {
    fut.await
}

pub(super) async fn store_secret(
    owner_id: uuid::Uuid,
    _email: &str,
    kind: SecretKind,
    value: &str,
) -> Result<()> {
    with_secrets(|s| {
        s.by_account
            .insert((owner_id, kind.as_str()), value.to_string())
    });
    Ok(())
}

pub(super) async fn get_secret(owner_id: uuid::Uuid, kind: SecretKind) -> Result<Option<String>> {
    Ok(with_secrets(|s| {
        s.by_account.get(&(owner_id, kind.as_str())).cloned()
    }))
}

pub(super) async fn delete_secret(owner_id: uuid::Uuid, kind: SecretKind) -> Result<()> {
    with_secrets(|s| s.by_account.remove(&(owner_id, kind.as_str())));
    Ok(())
}

pub(super) async fn store_app_secret(kind: &str, _label: &str, value: &str) -> Result<()> {
    with_secrets(|s| s.by_app.insert(kind.to_string(), value.to_string()));
    Ok(())
}

/// An empty value counts as absent, like the keyring back end.
pub(super) async fn get_app_secret(kind: &str) -> Result<Option<String>> {
    Ok(with_secrets(|s| {
        s.by_app.get(kind).filter(|v| !v.is_empty()).cloned()
    }))
}

pub(super) async fn delete_app_secret(kind: &str) -> Result<()> {
    with_secrets(|s| s.by_app.remove(kind));
    Ok(())
}

/// Labels are not kept here (lookup is by account id), so there is nothing to
/// rewrite and the stored values stay as they are.
pub(super) async fn relabel_account_secrets(_owner_id: uuid::Uuid, _email: &str) -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn stored_secret_is_returned() {
        let id = uuid::Uuid::new_v4();
        store_secret(id, "a@example.com", SecretKind::Password, "hunter2")
            .await
            .unwrap();
        assert_eq!(
            get_secret(id, SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("hunter2")
        );
        assert_eq!(
            get_secret(id, SecretKind::SmtpPassword).await.unwrap(),
            None
        );
        store_app_secret("vault", "Alcedo", "k").await.unwrap();
        assert_eq!(get_app_secret("vault").await.unwrap().as_deref(), Some("k"));
        assert_eq!(with_quiet_keyring(async { 7 }).await, 7);
    }

    #[tokio::test]
    async fn delete_removes_secret() {
        let id = uuid::Uuid::new_v4();
        store_secret(id, "a@example.com", SecretKind::RefreshToken, "t")
            .await
            .unwrap();
        delete_secret(id, SecretKind::RefreshToken).await.unwrap();
        assert_eq!(
            get_secret(id, SecretKind::RefreshToken).await.unwrap(),
            None
        );
        store_app_secret("gone", "Alcedo", "k").await.unwrap();
        delete_app_secret("gone").await.unwrap();
        assert_eq!(get_app_secret("gone").await.unwrap(), None);
    }

    #[tokio::test]
    async fn relabel_keeps_values() {
        let id = uuid::Uuid::new_v4();
        store_secret(id, "old@example.com", SecretKind::Password, "pw")
            .await
            .unwrap();
        relabel_account_secrets(id, "new@example.com")
            .await
            .unwrap();
        assert_eq!(
            get_secret(id, SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("pw")
        );
    }
}
