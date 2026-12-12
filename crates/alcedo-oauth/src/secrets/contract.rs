//! The behaviour every [`SecretStore`] must have, as tests any store can run.
//!
//! Each check takes the store under test and uses fresh account ids and app
//! kinds, so a store that keeps data between runs (a vault file) passes too.
//! A store's tests call [`secret_store_contract_tests!`](crate::secret_store_contract_tests)
//! once with an expression that builds the store; it writes one `#[tokio::test]`
//! per check below. Other crates reach this module through the `test-support`
//! feature (as a dev-dependency feature).

use super::{SecretKind, SecretStore};

/// About the size of an armored PGP secret key: larger than Windows Credential
/// Manager allows for one secret (2,560 bytes).
const LARGE_SECRET_BYTES: usize = 8 * 1024;

fn fresh_account() -> uuid::Uuid {
    uuid::Uuid::new_v4()
}

fn fresh_app_kind(what: &str) -> String {
    format!("contract-{what}-{}", uuid::Uuid::new_v4())
}

async fn read(store: &dyn SecretStore, id: uuid::Uuid, kind: SecretKind) -> Option<String> {
    store.get(id, kind).await.expect("get")
}

pub async fn stored_secret_round_trips(store: &dyn SecretStore) {
    let id = fresh_account();
    let value = "pässwörd ✓ with spaces";
    store
        .store(id, "a@example.com", SecretKind::Password, value)
        .await
        .expect("store");
    assert_eq!(
        read(store, id, SecretKind::Password).await.as_deref(),
        Some(value)
    );
}

pub async fn large_secret_round_trips(store: &dyn SecretStore) {
    let id = fresh_account();
    let line = "-----A PGP-LIKE LINE OF SIXTY-FOUR CHARACTERS WITH A NEWLINE--\n";
    let value: String = line.repeat(LARGE_SECRET_BYTES / line.len() + 1);
    assert!(value.len() >= LARGE_SECRET_BYTES);
    store
        .store(id, "a@example.com", SecretKind::PgpSecretKey, &value)
        .await
        .expect("store");
    let back = read(store, id, SecretKind::PgpSecretKey).await;
    assert!(
        back.as_deref() == Some(value.as_str()),
        "the large secret came back changed"
    );
}

pub async fn missing_secret_is_none(store: &dyn SecretStore) {
    assert_eq!(
        read(store, fresh_account(), SecretKind::RefreshToken).await,
        None
    );
}

pub async fn delete_then_get_is_none(store: &dyn SecretStore) {
    let id = fresh_account();
    store
        .store(id, "a@example.com", SecretKind::RefreshToken, "token")
        .await
        .expect("store");
    store
        .delete(id, SecretKind::RefreshToken)
        .await
        .expect("delete");
    assert_eq!(read(store, id, SecretKind::RefreshToken).await, None);
}

pub async fn deleting_a_missing_secret_is_ok(store: &dyn SecretStore) {
    store
        .delete(fresh_account(), SecretKind::SmtpPassword)
        .await
        .expect("delete of a missing secret");
    store
        .delete_app(&fresh_app_kind("missing"))
        .await
        .expect("delete of a missing app secret");
}

pub async fn storing_again_replaces_the_value(store: &dyn SecretStore) {
    let id = fresh_account();
    for value in ["old", "new"] {
        store
            .store(id, "a@example.com", SecretKind::AccessToken, value)
            .await
            .expect("store");
    }
    assert_eq!(
        read(store, id, SecretKind::AccessToken).await.as_deref(),
        Some("new")
    );
}

pub async fn accounts_do_not_share_secrets(store: &dyn SecretStore) {
    let (a, b) = (fresh_account(), fresh_account());
    store
        .store(a, "a@example.com", SecretKind::Password, "a-secret")
        .await
        .expect("store a");
    store
        .store(b, "b@example.com", SecretKind::Password, "b-secret")
        .await
        .expect("store b");
    store
        .delete(b, SecretKind::Password)
        .await
        .expect("delete b");
    assert_eq!(
        read(store, a, SecretKind::Password).await.as_deref(),
        Some("a-secret")
    );
    assert_eq!(read(store, b, SecretKind::Password).await, None);
}

pub async fn kinds_do_not_share_secrets(store: &dyn SecretStore) {
    let id = fresh_account();
    store
        .store(id, "a@example.com", SecretKind::Password, "imap")
        .await
        .expect("store");
    assert_eq!(read(store, id, SecretKind::SmtpPassword).await, None);
    store
        .store(id, "a@example.com", SecretKind::SmtpPassword, "smtp")
        .await
        .expect("store");
    assert_eq!(
        read(store, id, SecretKind::Password).await.as_deref(),
        Some("imap")
    );
}

pub async fn relabel_keeps_value(store: &dyn SecretStore) {
    let id = fresh_account();
    store
        .store(id, "old@example.com", SecretKind::Password, "pw")
        .await
        .expect("store");
    store.relabel(id, "new@example.com").await.expect("relabel");
    assert_eq!(
        read(store, id, SecretKind::Password).await.as_deref(),
        Some("pw")
    );
}

pub async fn relabel_of_an_account_with_no_secrets_is_ok(store: &dyn SecretStore) {
    store
        .relabel(fresh_account(), "new@example.com")
        .await
        .expect("relabel");
}

pub async fn app_secret_round_trips_and_deletes(store: &dyn SecretStore) {
    let kind = fresh_app_kind("round-trip");
    store
        .store_app(&kind, "Alcedo", "old")
        .await
        .expect("store");
    store
        .store_app(&kind, "Alcedo", "app-secret")
        .await
        .expect("store again");
    assert_eq!(
        store.get_app(&kind).await.expect("get").as_deref(),
        Some("app-secret")
    );
    store.delete_app(&kind).await.expect("delete");
    assert_eq!(store.get_app(&kind).await.expect("get"), None);
}

pub async fn an_empty_app_secret_reads_as_none(store: &dyn SecretStore) {
    let kind = fresh_app_kind("empty");
    store.store_app(&kind, "Alcedo", "").await.expect("store");
    assert_eq!(store.get_app(&kind).await.expect("get"), None);
}

pub async fn app_and_account_secrets_do_not_collide(store: &dyn SecretStore) {
    let id = fresh_account();
    let kind = SecretKind::Password.as_str();
    store
        .store(id, "a@example.com", SecretKind::Password, "account")
        .await
        .expect("store");
    assert_eq!(store.get_app(kind).await.expect("get app"), None);
    store
        .store_app(kind, "Alcedo", "app")
        .await
        .expect("store app");
    store.delete_app(kind).await.expect("delete app");
    assert_eq!(
        read(store, id, SecretKind::Password).await.as_deref(),
        Some("account")
    );
}

pub async fn calls_inside_a_quiet_scope_still_work(store: &dyn SecretStore) {
    let id = fresh_account();
    store
        .store(id, "a@example.com", SecretKind::RefreshToken, "token")
        .await
        .expect("store");
    let mut seen = None;
    store
        .with_quiet(Box::pin(async {
            seen = Some(read(store, id, SecretKind::RefreshToken).await);
        }))
        .await;
    assert_eq!(
        seen,
        Some(Some("token".to_string())),
        "with_quiet must run its future"
    );
}

/// One `#[tokio::test]` per contract check, each on a store built by `$make`.
///
/// ```ignore
/// alcedo_oauth::secret_store_contract_tests!(MyStore::for_tests());
/// ```
#[macro_export]
macro_rules! secret_store_contract_tests {
    ($make:expr) => {
        $crate::secret_store_contract_tests!(@checks $make;
            stored_secret_round_trips,
            large_secret_round_trips,
            missing_secret_is_none,
            delete_then_get_is_none,
            deleting_a_missing_secret_is_ok,
            storing_again_replaces_the_value,
            accounts_do_not_share_secrets,
            kinds_do_not_share_secrets,
            relabel_keeps_value,
            relabel_of_an_account_with_no_secrets_is_ok,
            app_secret_round_trips_and_deletes,
            an_empty_app_secret_reads_as_none,
            app_and_account_secrets_do_not_collide,
            calls_inside_a_quiet_scope_still_work,
        );
    };
    (@checks $make:expr; $($check:ident),+ $(,)?) => {
        $(
            #[tokio::test]
            async fn $check() {
                let store = $make;
                $crate::secrets::contract::$check(&store).await;
            }
        )+
    };
}
