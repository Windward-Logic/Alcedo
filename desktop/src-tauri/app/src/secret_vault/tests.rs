//! Vault tests. Every vault lives in its own temporary folder (under
//! `$TMPDIR`), deleted when the test ends; none touches the app's real data
//! folder or any system keyring.

#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use alcedo_core::Error;
use alcedo_oauth::flow::BoxFuture;
use alcedo_oauth::secrets::{SecretKind, SecretStore};

use super::contents::Contents;
use super::format::{Cipher, NONCE_AT, NONCE_LEN, VERSION};
use super::*;

const KEY_A: [u8; 32] = [0x11; 32];
const KEY_B: [u8; 32] = [0x22; 32];
const SECRET: &str = "correct horse battery staple";

fn key(bytes: &[u8; 32]) -> VaultKey {
    VaultKey::from_slice(bytes).expect("32 bytes")
}

fn temp_folder() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("alcedo-vault-test-")
        .tempdir()
        .expect("temp folder")
}

/// A vault in its own temporary folder; the folder goes when this is dropped
/// (after the store, so the owner thread is idle by then).
struct TestVault {
    store: VaultStore,
    path: PathBuf,
    _folder: tempfile::TempDir,
}

impl TestVault {
    fn new() -> Self {
        Self::with_nonces(Box::new(SystemNonces))
    }

    fn with_nonces(nonces: Box<dyn NonceSource>) -> Self {
        let folder = temp_folder();
        let path = folder.path().join(FILE_NAME);
        let store = VaultStore::open_with(path.clone(), key(&KEY_A), nonces).expect("open");
        Self {
            store,
            path,
            _folder: folder,
        }
    }

    /// A second store over the same file, with `key_bytes`.
    fn reopen(&self, key_bytes: &[u8; 32]) -> VaultStore {
        VaultStore::open(self.path.clone(), key(key_bytes)).expect("reopen")
    }

    fn bytes(&self) -> Vec<u8> {
        std::fs::read(&self.path).expect("vault file")
    }

    fn temp_path(&self) -> PathBuf {
        let mut name = self.path.as_os_str().to_owned();
        name.push(".tmp");
        PathBuf::from(name)
    }
}

impl SecretStore for TestVault {
    fn name(&self) -> &'static str {
        self.store.name()
    }
    fn store<'a>(
        &'a self,
        owner_id: uuid::Uuid,
        email: &'a str,
        kind: SecretKind,
        value: &'a str,
    ) -> BoxFuture<'a, alcedo_core::Result<()>> {
        self.store.store(owner_id, email, kind, value)
    }
    fn get<'a>(
        &'a self,
        owner_id: uuid::Uuid,
        kind: SecretKind,
    ) -> BoxFuture<'a, alcedo_core::Result<Option<String>>> {
        self.store.get(owner_id, kind)
    }
    fn delete<'a>(
        &'a self,
        owner_id: uuid::Uuid,
        kind: SecretKind,
    ) -> BoxFuture<'a, alcedo_core::Result<()>> {
        self.store.delete(owner_id, kind)
    }
    fn relabel<'a>(
        &'a self,
        owner_id: uuid::Uuid,
        email: &'a str,
    ) -> BoxFuture<'a, alcedo_core::Result<()>> {
        self.store.relabel(owner_id, email)
    }
    fn store_app<'a>(
        &'a self,
        kind: &'a str,
        label: &'a str,
        value: &'a str,
    ) -> BoxFuture<'a, alcedo_core::Result<()>> {
        self.store.store_app(kind, label, value)
    }
    fn get_app<'a>(&'a self, kind: &'a str) -> BoxFuture<'a, alcedo_core::Result<Option<String>>> {
        self.store.get_app(kind)
    }
    fn delete_app<'a>(&'a self, kind: &'a str) -> BoxFuture<'a, alcedo_core::Result<()>> {
        self.store.delete_app(kind)
    }
}

/// The shared behaviour every store keeps (`alcedo_oauth::secrets::contract`).
mod contract {
    use super::TestVault;

    alcedo_oauth::secret_store_contract_tests!(TestVault::new());
}

/// Nonces 1, 2, 3, … (the counter in the last byte), recording each one handed out.
struct CountingNonces {
    handed_out: Arc<Mutex<Vec<[u8; NONCE_LEN]>>>,
}

impl NonceSource for CountingNonces {
    fn fresh_nonce(&mut self) -> std::result::Result<[u8; NONCE_LEN], VaultError> {
        let mut handed_out = self.handed_out.lock().unwrap();
        let mut nonce = [0; NONCE_LEN];
        nonce[NONCE_LEN - 1] = u8::try_from(handed_out.len() + 1).unwrap();
        handed_out.push(nonce);
        Ok(nonce)
    }
}

/// A random source that works `works` times, then fails.
struct FailingNonces {
    works: usize,
}

impl NonceSource for FailingNonces {
    fn fresh_nonce(&mut self) -> std::result::Result<[u8; NONCE_LEN], VaultError> {
        if self.works == 0 {
            return Err(VaultError::NoRandom);
        }
        self.works -= 1;
        SystemNonces.fresh_nonce()
    }
}

fn nonce_of(file: &[u8]) -> [u8; NONCE_LEN] {
    file[NONCE_AT..NONCE_AT + NONCE_LEN].try_into().unwrap()
}

/// The error a refused vault gives: an `Auth` error (sign in again) whose
/// text holds no secret.
fn assert_sign_in_again(err: &Error) {
    let text = err.to_string();
    assert!(matches!(err, Error::Auth(_)), "not an auth error: {text}");
    assert!(text.contains("sign in again"), "{text}");
    assert!(!text.contains(SECRET), "the error text holds the secret");
    assert!(
        !format!("{err:?}").contains(SECRET),
        "the error's Debug holds the secret"
    );
}

async fn store_one(store: &dyn SecretStore, id: uuid::Uuid) {
    store
        .store(id, "a@example.com", SecretKind::RefreshToken, SECRET)
        .await
        .expect("store");
}

#[tokio::test]
async fn tampered_vault_is_rejected() {
    let vault = TestVault::new();
    let id = uuid::Uuid::new_v4();
    store_one(&vault, id).await;
    vault.store_app("app-kind", "Alcedo", SECRET).await.unwrap();
    let good = vault.bytes();
    let last = good.len() - 1;

    // magic, version, nonce, ciphertext, tag
    for at in [0, 8, NONCE_AT, NONCE_AT + NONCE_LEN + 3, last] {
        let mut bad = good.clone();
        bad[at] ^= 0x01;
        std::fs::write(&vault.path, &bad).unwrap();

        let err = vault
            .get(id, SecretKind::RefreshToken)
            .await
            .expect_err(&format!("a vault changed at byte {at} was read"));
        assert_sign_in_again(&err);
        let app_err = vault
            .get_app("app-kind")
            .await
            .expect_err("app secret read");
        assert_sign_in_again(&app_err);
        assert_eq!(vault.bytes(), bad, "a read changed the file");
    }
    for len in [0, 10, NONCE_AT + NONCE_LEN + 15, last] {
        std::fs::write(&vault.path, &good[..len]).unwrap();
        let err = vault.get(id, SecretKind::RefreshToken).await.unwrap_err();
        assert_sign_in_again(&err);
    }

    // The same bytes, unchanged, still read: the refusals were the edits.
    std::fs::write(&vault.path, &good).unwrap();
    assert_eq!(
        vault
            .get(id, SecretKind::RefreshToken)
            .await
            .unwrap()
            .as_deref(),
        Some(SECRET)
    );
}

#[tokio::test]
async fn wrong_key_is_rejected() {
    let vault = TestVault::new();
    let id = uuid::Uuid::new_v4();
    store_one(&vault, id).await;
    let sealed = vault.bytes();

    let other = vault.reopen(&KEY_B);
    let err = other.get(id, SecretKind::RefreshToken).await.unwrap_err();
    assert_sign_in_again(&err);
    assert!(err.to_string().contains("different key"), "{err}");
    assert_sign_in_again(&other.get_app("app-kind").await.unwrap_err());
    assert_eq!(vault.bytes(), sealed, "a refused read changed the file");

    let same = vault.reopen(&KEY_A);
    assert_eq!(
        same.get(id, SecretKind::RefreshToken)
            .await
            .unwrap()
            .as_deref(),
        Some(SECRET)
    );
}

#[tokio::test]
async fn write_is_atomic() {
    let vault = TestVault::new();
    let id = uuid::Uuid::new_v4();
    store_one(&vault, id).await;
    let before = vault.bytes();

    // A write that cannot finish (its temp file cannot be made) leaves the
    // old vault byte for byte, still readable.
    std::fs::create_dir(vault.temp_path()).unwrap();
    let other = uuid::Uuid::new_v4();
    vault
        .store(other, "b@example.com", SecretKind::Password, "new")
        .await
        .expect_err("the write went through without its temp file");
    assert_eq!(vault.bytes(), before);
    assert_eq!(
        vault
            .get(id, SecretKind::RefreshToken)
            .await
            .unwrap()
            .as_deref(),
        Some(SECRET)
    );
    assert_eq!(vault.get(other, SecretKind::Password).await.unwrap(), None);
    std::fs::remove_dir(vault.temp_path()).unwrap();

    // A temp file left by a crash is harmless, and no temp file is left behind.
    std::fs::write(vault.temp_path(), b"left over from a crash").unwrap();
    vault
        .store(other, "b@example.com", SecretKind::Password, "new")
        .await
        .unwrap();
    assert!(!vault.temp_path().exists());
    assert_eq!(
        vault
            .get(other, SecretKind::Password)
            .await
            .unwrap()
            .as_deref(),
        Some("new")
    );

    // A reader decrypting the file over and over during many writes always
    // finds a whole vault: the file is replaced, never rewritten in place.
    let path = vault.path.clone();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let reader = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            let cipher = Cipher::new(key(&KEY_A)).unwrap();
            let mut reads = 0usize;
            while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                let bytes = std::fs::read(&path).expect("the vault was missing mid-write");
                cipher
                    .open(&bytes)
                    .expect("a reader saw a half-written vault");
                reads += 1;
            }
            reads
        })
    };
    for n in 0..200 {
        vault
            .store(
                id,
                "a@example.com",
                SecretKind::AccessToken,
                &format!("token-{n}"),
            )
            .await
            .unwrap();
    }
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(reader.join().expect("reader") > 0);
}

/// The old file's bytes stay whole under a handle opened before a write: the
/// write made a new file and renamed it over the old name. (Unix only: it
/// relies on a file staying readable after it is replaced.)
#[cfg(unix)]
#[tokio::test]
async fn a_write_never_changes_the_old_file_in_place() {
    use std::io::Read;

    let vault = TestVault::new();
    let id = uuid::Uuid::new_v4();
    store_one(&vault, id).await;
    let before = vault.bytes();
    let mut old = std::fs::File::open(&vault.path).unwrap();

    vault
        .store(id, "a@example.com", SecretKind::Password, "another")
        .await
        .unwrap();

    let mut through_old_handle = Vec::new();
    old.read_to_end(&mut through_old_handle).unwrap();
    assert_eq!(through_old_handle, before);
    assert_ne!(vault.bytes(), before);
}

#[tokio::test]
async fn nonce_is_fresh_per_write() {
    // Each write asks the random source for a new nonce and seals with it;
    // reads ask for none.
    let handed_out = Arc::new(Mutex::new(Vec::new()));
    let vault = TestVault::with_nonces(Box::new(CountingNonces {
        handed_out: handed_out.clone(),
    }));
    let id = uuid::Uuid::new_v4();
    let mut on_disk = Vec::new();
    for _ in 0..3 {
        store_one(&vault, id).await;
        vault.get(id, SecretKind::RefreshToken).await.unwrap();
        on_disk.push(nonce_of(&vault.bytes()));
    }
    let handed_out = handed_out.lock().unwrap().clone();
    assert_eq!(handed_out.len(), 3, "one nonce per write, none per read");
    assert_eq!(on_disk, handed_out, "a write did not use its fresh nonce");

    // With the system's random source, the same secrets written twice give
    // a different nonce and different ciphertext each time.
    let vault = TestVault::new();
    store_one(&vault, id).await;
    let first = vault.bytes();
    store_one(&vault, id).await;
    let second = vault.bytes();
    assert_ne!(nonce_of(&first), nonce_of(&second));
    assert_ne!(
        first[NONCE_AT + NONCE_LEN..],
        second[NONCE_AT + NONCE_LEN..]
    );
}

#[tokio::test]
async fn a_failed_random_source_leaves_the_old_vault() {
    let vault = TestVault::with_nonces(Box::new(FailingNonces { works: 1 }));
    let id = uuid::Uuid::new_v4();
    store_one(&vault, id).await;
    let before = vault.bytes();

    let err = vault
        .store(id, "a@example.com", SecretKind::Password, "new")
        .await
        .unwrap_err();

    assert!(matches!(err, Error::Other(_)), "{err}");
    assert_eq!(vault.bytes(), before);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_writers_at_once_both_keep_their_secrets() {
    const WRITERS: usize = 8;
    const EACH: usize = 20;
    let vault = Arc::new(TestVault::new());
    let ids: Vec<uuid::Uuid> = (0..WRITERS).map(|_| uuid::Uuid::new_v4()).collect();

    let mut tasks = Vec::new();
    for (writer, id) in ids.iter().copied().enumerate() {
        let vault = vault.clone();
        tasks.push(tokio::spawn(async move {
            for n in 0..EACH {
                let kind = [SecretKind::RefreshToken, SecretKind::AccessToken][n % 2];
                vault
                    .store(id, "a@example.com", kind, &format!("{writer}-{n}"))
                    .await
                    .unwrap();
                vault
                    .store_app(&format!("app-{writer}-{n}"), "Alcedo", "v")
                    .await
                    .unwrap();
            }
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }

    // A fresh store reads the file itself, not anything kept in memory.
    let fresh = vault.reopen(&KEY_A);
    for (writer, id) in ids.iter().copied().enumerate() {
        let last_refresh = format!("{writer}-{}", EACH - 2);
        let last_access = format!("{writer}-{}", EACH - 1);
        let refresh = fresh.get(id, SecretKind::RefreshToken).await.unwrap();
        let access = fresh.get(id, SecretKind::AccessToken).await.unwrap();
        assert_eq!(refresh.as_deref(), Some(last_refresh.as_str()));
        assert_eq!(access.as_deref(), Some(last_access.as_str()));
        for n in 0..EACH {
            let app = fresh.get_app(&format!("app-{writer}-{n}")).await.unwrap();
            assert_eq!(
                app.as_deref(),
                Some("v"),
                "writer {writer} lost app secret {n}"
            );
        }
    }
}

#[tokio::test]
async fn the_next_write_sets_an_unreadable_vault_aside() {
    let vault = TestVault::new();
    let (old, new) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
    store_one(&vault, old).await;
    let mut bad = vault.bytes();
    let last = bad.len() - 1;
    bad[last] ^= 0x01;
    std::fs::write(&vault.path, &bad).unwrap();

    vault
        .store(new, "b@example.com", SecretKind::Password, "after sign-in")
        .await
        .expect("a write after signing in again");

    let mut aside = vault.path.as_os_str().to_owned();
    aside.push(".unreadable-1");
    assert_eq!(
        std::fs::read(PathBuf::from(aside)).unwrap(),
        bad,
        "the old vault was not kept"
    );
    assert_eq!(
        vault
            .get(new, SecretKind::Password)
            .await
            .unwrap()
            .as_deref(),
        Some("after sign-in")
    );
    assert_eq!(
        vault.get(old, SecretKind::RefreshToken).await.unwrap(),
        None
    );
}

#[tokio::test]
async fn a_vault_too_large_to_read_back_is_never_written() {
    let vault = TestVault::new();
    let id = uuid::Uuid::new_v4();
    store_one(&vault, id).await;
    let before = vault.bytes();
    let huge = "x".repeat(16 * 1024 * 1024);

    let err = vault
        .store(id, "a@example.com", SecretKind::PgpSecretKey, &huge)
        .await
        .unwrap_err();

    assert!(matches!(err, Error::Other(_)), "{err}");
    assert_eq!(vault.bytes(), before);
}

#[test]
fn set_aside_takes_the_first_free_name() {
    let folder = temp_folder();
    let path = folder.path().join(FILE_NAME);
    let aside = |n: u32| folder.path().join(format!("{FILE_NAME}.unreadable-{n}"));
    std::fs::write(aside(1), b"older").unwrap();
    std::fs::write(&path, b"bad").unwrap();

    assert_eq!(set_aside(&path).unwrap(), aside(2));
    assert_eq!(std::fs::read(aside(1)).unwrap(), b"older");
    assert_eq!(std::fs::read(aside(2)).unwrap(), b"bad");
    assert!(!path.exists());
}

#[tokio::test]
async fn a_read_error_changes_nothing() {
    // A folder where the vault should be: it cannot be read, and that is an
    // I/O error, not an unreadable vault, so nothing is set aside.
    let vault = TestVault::new();
    std::fs::create_dir(&vault.path).unwrap();
    let id = uuid::Uuid::new_v4();

    let read = vault.get(id, SecretKind::Password).await.unwrap_err();
    let write = vault
        .store(id, "a@example.com", SecretKind::Password, SECRET)
        .await
        .unwrap_err();

    assert!(matches!(read, Error::Other(_)), "{read}");
    assert!(matches!(write, Error::Other(_)), "{write}");
    assert!(vault.path.is_dir());
    assert_eq!(std::fs::read_dir(vault._folder.path()).unwrap().count(), 1);
}

#[tokio::test]
async fn no_file_until_the_first_write() {
    let folder = temp_folder();
    let path = folder.path().join("not").join("yet").join(FILE_NAME);
    let store = VaultStore::open(path.clone(), key(&KEY_A)).unwrap();
    let id = uuid::Uuid::new_v4();

    assert_eq!(store.get(id, SecretKind::Password).await.unwrap(), None);
    store.delete(id, SecretKind::Password).await.unwrap();
    store.delete_app("app-kind").await.unwrap();
    assert!(!path.exists(), "a read or an empty delete wrote a file");

    store_one(&store, id).await;
    assert!(
        path.is_file(),
        "the first write makes the vault and its folders"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn the_vault_is_private_to_the_user() {
    use std::os::unix::fs::PermissionsExt;
    let folder = temp_folder();
    let path = folder.path().join("Alcedo").join(FILE_NAME);
    let store = VaultStore::open(path.clone(), key(&KEY_A)).unwrap();
    store_one(&store, uuid::Uuid::new_v4()).await;

    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&path), 0o600);
    assert_eq!(mode(path.parent().unwrap()), 0o700);
}

#[tokio::test]
async fn the_file_holds_no_secret_or_address_in_clear() {
    let vault = TestVault::new();
    let id = uuid::Uuid::new_v4();
    vault
        .store(id, "someone@example.com", SecretKind::Password, SECRET)
        .await
        .unwrap();
    let bytes = vault.bytes();
    let has = |needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);

    assert!(!has(SECRET.as_bytes()));
    assert!(!has(b"someone@example.com"));
    assert!(!has(b"password"));
    assert!(!has(id.as_bytes()));
    assert_eq!(&bytes[..8], b"ALCVAULT");
    assert_eq!(u16::from_le_bytes([bytes[8], bytes[9]]), VERSION);
}

#[test]
fn a_key_must_be_32_bytes_and_never_prints() {
    assert_eq!(
        VaultKey::from_slice(&[1; 31]).unwrap_err(),
        WrongKeyLength(31)
    );
    assert_eq!(
        VaultKey::from_slice(&[1; 33]).unwrap_err(),
        WrongKeyLength(33)
    );
    let key = VaultKey::from_slice(&[0xAB; 32]).unwrap();
    let shown = format!("{key:?}");
    assert_eq!(shown, "VaultKey(<redacted>)");
}

#[test]
fn only_an_unreadable_vault_means_sign_in_again() {
    let unreadable: Error = VaultError::Unreadable(Unreadable::FailedCheck).into();
    assert_sign_in_again(&unreadable);
    for other in [
        VaultError::io(
            "write",
            &std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        ),
        VaultError::NoRandom,
        VaultError::Stopped,
    ] {
        let err: Error = other.into();
        assert!(matches!(err, Error::Other(_)), "{err}");
    }
}

/// The engine puts up the "sign in again" banner only for errors
/// `is_auth_failure` accepts (an `Auth` error whose text does not look like a
/// network blip), so every reason must pass it.
#[test]
fn every_unreadable_vault_puts_up_the_sign_in_banner() {
    for why in [
        Unreadable::TooShort,
        Unreadable::TooLarge,
        Unreadable::NotAVault,
        Unreadable::UnknownVersion(2),
        Unreadable::FailedCheck,
        Unreadable::BadContents,
    ] {
        let err: Error = VaultError::Unreadable(why).into();
        assert!(alcedo_core::is_auth_failure(&err), "{err}");
    }
}

#[test]
fn contents_round_trip_and_keep_unknown_kinds() {
    let mut contents = Contents::default();
    let id = uuid::Uuid::new_v4();
    contents.by_account.insert(
        (id, "a_kind_from_a_newer_version".into()),
        zeroize::Zeroizing::new("ü ✓".into()),
    );
    contents
        .by_app
        .insert("app".into(), zeroize::Zeroizing::new(String::new()));
    let encoded = contents.encode();
    assert_eq!(
        encoded.len(),
        encoded.capacity(),
        "the buffer grew while encoding"
    );

    let back = Contents::decode(&encoded).unwrap();
    let value = &back.by_account[&(id, "a_kind_from_a_newer_version".to_string())];
    assert_eq!(value.as_str(), "ü ✓");
    assert_eq!(back.by_app["app"].as_str(), "");
}

#[test]
fn malformed_contents_are_refused() {
    let mut contents = Contents::default();
    contents
        .by_app
        .insert("app".into(), zeroize::Zeroizing::new("value".into()));
    let encoded = contents.encode();

    let mut longer = encoded.to_vec();
    longer.push(0);
    assert!(
        Contents::decode(&longer).is_err(),
        "trailing bytes were accepted"
    );
    for len in 0..encoded.len() {
        assert!(
            Contents::decode(&encoded[..len]).is_err(),
            "cut at {len} accepted"
        );
    }
}
