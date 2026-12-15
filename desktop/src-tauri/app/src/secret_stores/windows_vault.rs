//! The Windows store: every secret in the vault file
//! `%LOCALAPPDATA%\Alcedo\secrets.vault` (`secret_vault`), sealed with one
//! random 32-byte key that Credential Manager holds as the credential
//! `dev.alcedo.Mail/vault-key`.
//!
//! The key rules ([`open_vault`]), tested on any system against a fake
//! [`SecretItems`]:
//! - a saved key opens the vault (a vault that does not open with it is the
//!   vault's own "sign in again" case);
//! - no saved key and no vault (first use): a new random key is saved, and
//!   the vault is created at the first write;
//! - no saved key but a vault (the key was lost, e.g. the credential was
//!   deleted): the old vault cannot be read any more, so it is set aside
//!   (`secrets.vault.unreadable-<n>`, never overwritten), a new key is saved,
//!   and every account signs in again;
//! - a saved key of the wrong length is a lost key;
//! - a key that cannot be read (any error but "not found") changes nothing:
//!   no set-aside, no new key, so a passing failure cannot cost the vault.
//!
//! Only [`system_store`]'s Credential Manager line is Windows-only.

use std::path::{Path, PathBuf};

use alcedo_oauth::secrets::SecretStore;
use native_secrets::{NativeError, SecretItems};
use zeroize::Zeroizing;

use super::unavailable::UnavailableStore;
use crate::secret_vault::{self, KEY_LEN, VaultError, VaultKey, VaultStore};

/// The vault key's item name (target `dev.alcedo.Mail/vault-key`).
pub const VAULT_KEY_ITEM: &str = "vault-key";

/// The app's folder in `%LOCALAPPDATA%`. Windows paths ignore case, so this
/// is the folder the mail store uses (`alcedo`).
const VAULT_FOLDER: &str = "Alcedo";

/// A fresh vault key's bytes, wiped when dropped. `Debug` prints no byte.
pub struct KeyBytes(Zeroizing<[u8; KEY_LEN]>);

impl KeyBytes {
    pub fn new(bytes: [u8; KEY_LEN]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    pub fn as_slice(&self) -> &[u8] {
        self.0.as_slice()
    }
}

impl std::fmt::Debug for KeyBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("KeyBytes(<redacted>)")
    }
}

/// The vault's path under the user's local data folder (`%LOCALAPPDATA%`).
pub fn vault_path(data_local_dir: &Path) -> PathBuf {
    data_local_dir
        .join(VAULT_FOLDER)
        .join(secret_vault::FILE_NAME)
}

/// Why the vault could not be opened. Holds no key, no secret and no path.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OpenVaultError {
    #[error("the vault key could not be read: {0}")]
    KeyUnreadable(NativeError),
    #[error("could not check for an old secrets vault: {0}")]
    CheckVault(std::io::ErrorKind),
    #[error("the old secrets vault could not be set aside: {0}")]
    SetAside(VaultError),
    #[error("a new vault key could not be made: {0}")]
    NewKey(VaultError),
    #[error("the new vault key could not be saved: {0}")]
    KeyNotSaved(NativeError),
    #[error("the secrets vault could not be opened: {0}")]
    Open(VaultError),
}

/// Open the vault at `path`, its key in `keys`, by the rules above.
/// `new_key` makes a random key when one is needed.
pub fn open_vault(
    path: &Path,
    keys: &dyn SecretItems,
    new_key: &mut dyn FnMut() -> Result<KeyBytes, VaultError>,
) -> Result<VaultStore, OpenVaultError> {
    let saved = keys
        .read(VAULT_KEY_ITEM)
        .map_err(OpenVaultError::KeyUnreadable)?;
    let key = match saved.map(|bytes| VaultKey::from_slice(&bytes)) {
        Some(Ok(key)) => key,
        Some(Err(damaged)) => {
            tracing::warn!(%damaged, "the saved vault key is damaged; making a new one");
            replace_lost_key(path, keys, new_key)?
        }
        None => replace_lost_key(path, keys, new_key)?,
    };
    VaultStore::open(path.to_path_buf(), key).map_err(OpenVaultError::Open)
}

/// No usable key: set any old vault aside (it can no longer be read), then
/// save a new key. A vault is set aside before the key is saved, so a failed
/// set-aside leaves both as they were.
fn replace_lost_key(
    path: &Path,
    keys: &dyn SecretItems,
    new_key: &mut dyn FnMut() -> Result<KeyBytes, VaultError>,
) -> Result<VaultKey, OpenVaultError> {
    let has_old_vault = path
        .try_exists()
        .map_err(|err| OpenVaultError::CheckVault(err.kind()))?;
    if has_old_vault {
        secret_vault::set_aside(path).map_err(OpenVaultError::SetAside)?;
        tracing::warn!(
            "the vault key is missing, so the old secrets vault was set aside; accounts must sign in again"
        );
    }
    let bytes = new_key().map_err(OpenVaultError::NewKey)?;
    keys.write(VAULT_KEY_ITEM, bytes.as_slice())
        .map_err(OpenVaultError::KeyNotSaved)?;
    tracing::info!("saved a new vault key");
    VaultKey::from_slice(bytes.as_slice()).map_err(|_| OpenVaultError::NewKey(VaultError::Key))
}

/// A random vault key from the system's random source (aws-lc).
pub fn random_key() -> Result<KeyBytes, VaultError> {
    let mut key = KeyBytes::new([0; KEY_LEN]);
    aws_lc_rs::rand::fill(key.0.as_mut_slice()).map_err(|_| VaultError::NoRandom)?;
    Ok(key)
}

/// The run's store: the vault under `data_local_dir`, or, when it cannot be
/// opened, a store that refuses every call with the reason (never memory:
/// sign-ins kept there would be lost at quit).
pub fn store_in(
    data_local_dir: Option<&Path>,
    keys: &dyn SecretItems,
    new_key: &mut dyn FnMut() -> Result<KeyBytes, VaultError>,
) -> Box<dyn SecretStore> {
    let Some(data_local_dir) = data_local_dir else {
        tracing::error!("no local data folder, so the secrets vault cannot be opened");
        return Box::new(UnavailableStore::new(
            "this system has no local data folder",
        ));
    };
    match open_vault(&vault_path(data_local_dir), keys, new_key) {
        Ok(store) => Box::new(store),
        Err(err) => {
            tracing::error!(%err, "the secrets vault cannot be used");
            Box::new(UnavailableStore::new(err.to_string()))
        }
    }
}

/// The run's vault store (Windows).
#[cfg(windows)]
pub fn system_store() -> Box<dyn SecretStore> {
    let keys = native_secrets::credential_manager::CredentialManager::new(
        alcedo_oauth::secrets::APPLICATION,
    );
    let dirs = directories::BaseDirs::new();
    store_in(
        dirs.as_ref().map(|d| d.data_local_dir()),
        &keys,
        &mut random_key,
    )
}

/// There is no Credential Manager here; `store_plan` only picks the vault on
/// Windows.
#[cfg(not(windows))]
pub fn system_store() -> Box<dyn SecretStore> {
    Box::new(UnavailableStore::new(
        "this system has no Credential Manager",
    ))
}

#[cfg(test)]
mod tests {
    use alcedo_oauth::secrets::SecretKind;

    use super::super::fake_items::FakeItems;
    use super::*;

    const OLD_KEY: [u8; KEY_LEN] = [0x5a; KEY_LEN];
    const NEW_KEY: [u8; KEY_LEN] = [0xc3; KEY_LEN];
    const SECRET: &str = "correct horse battery staple";

    /// A folder standing in for `%LOCALAPPDATA%`, deleted when dropped.
    struct LocalData {
        folder: tempfile::TempDir,
    }

    impl LocalData {
        fn new() -> Self {
            let folder = tempfile::Builder::new()
                .prefix("alcedo-vault-key-test-")
                .tempdir()
                .expect("temp folder");
            Self { folder }
        }

        fn dir(&self) -> &Path {
            self.folder.path()
        }

        fn vault(&self) -> PathBuf {
            vault_path(self.dir())
        }

        fn set_aside_copy(&self) -> PathBuf {
            let mut name = self.vault().into_os_string();
            name.push(".unreadable-1");
            PathBuf::from(name)
        }

        /// A vault holding `SECRET` for a new account, sealed with `key`.
        async fn write_vault(&self, key: &[u8; KEY_LEN]) -> uuid::Uuid {
            let store = VaultStore::open(self.vault(), VaultKey::from_slice(key).unwrap()).unwrap();
            let id = uuid::Uuid::new_v4();
            store
                .store(id, "a@example.com", SecretKind::Password, SECRET)
                .await
                .unwrap();
            id
        }
    }

    /// A key maker that hands out `NEW_KEY` and counts its calls.
    struct KeyMaker {
        calls: usize,
    }

    impl KeyMaker {
        fn new() -> Self {
            Self { calls: 0 }
        }

        fn make(&mut self) -> Result<KeyBytes, VaultError> {
            self.calls += 1;
            Ok(KeyBytes::new(NEW_KEY))
        }
    }

    fn open(
        local: &LocalData,
        keys: &FakeItems,
        maker: &mut KeyMaker,
    ) -> Result<VaultStore, OpenVaultError> {
        open_vault(&local.vault(), keys, &mut || maker.make())
    }

    #[test]
    fn the_vault_lives_in_the_apps_local_data_folder() {
        let local = Path::new(r"C:\Users\me\AppData\Local");
        assert_eq!(
            vault_path(local),
            local.join("Alcedo").join("secrets.vault")
        );
    }

    #[tokio::test]
    async fn first_use_saves_a_new_key_and_the_vault_uses_it() {
        let local = LocalData::new();
        let keys = FakeItems::default();
        let mut maker = KeyMaker::new();

        let store = open(&local, &keys, &mut maker).expect("open");

        assert_eq!(maker.calls, 1);
        assert_eq!(keys.value(VAULT_KEY_ITEM).as_deref(), Some(&NEW_KEY[..]));
        assert_eq!(keys.names(), [VAULT_KEY_ITEM]);
        let id = uuid::Uuid::new_v4();
        store
            .store(id, "a@example.com", SecretKind::Password, SECRET)
            .await
            .unwrap();
        drop(store);
        // The vault on disk opens with the saved key.
        let reopened =
            VaultStore::open(local.vault(), VaultKey::from_slice(&NEW_KEY).unwrap()).unwrap();
        assert_eq!(
            reopened
                .get(id, SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some(SECRET)
        );
        assert!(!local.set_aside_copy().exists());
    }

    #[tokio::test]
    async fn a_saved_key_opens_the_existing_vault() {
        let local = LocalData::new();
        let id = local.write_vault(&OLD_KEY).await;
        let before = std::fs::read(local.vault()).unwrap();
        let keys = FakeItems::with(VAULT_KEY_ITEM, &OLD_KEY);
        let mut maker = KeyMaker::new();

        let store = open(&local, &keys, &mut maker).expect("open");

        assert_eq!(
            store
                .get(id, SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some(SECRET)
        );
        assert_eq!(maker.calls, 0, "no new key while one is saved");
        assert_eq!(keys.writes(), 0);
        assert_eq!(keys.value(VAULT_KEY_ITEM).as_deref(), Some(&OLD_KEY[..]));
        assert_eq!(std::fs::read(local.vault()).unwrap(), before);
        assert!(!local.set_aside_copy().exists());
    }

    #[tokio::test]
    async fn a_lost_key_sets_the_old_vault_aside_and_never_overwrites_it() {
        let local = LocalData::new();
        let id = local.write_vault(&OLD_KEY).await;
        let old_bytes = std::fs::read(local.vault()).unwrap();
        let keys = FakeItems::default();
        let mut maker = KeyMaker::new();

        let store = open(&local, &keys, &mut maker).expect("open");

        // The old vault is kept, byte for byte, beside the new one.
        assert_eq!(std::fs::read(local.set_aside_copy()).unwrap(), old_bytes);
        assert!(!local.vault().exists(), "a new vault starts empty");
        assert_eq!(keys.value(VAULT_KEY_ITEM).as_deref(), Some(&NEW_KEY[..]));
        assert_eq!(maker.calls, 1);
        // The account must sign in again; signing in works.
        assert_eq!(store.get(id, SecretKind::Password).await.unwrap(), None);
        store
            .store(id, "a@example.com", SecretKind::Password, "new")
            .await
            .unwrap();
        assert_eq!(std::fs::read(local.set_aside_copy()).unwrap(), old_bytes);
        // The kept vault still opens with the old key (recovery by hand).
        let kept = VaultStore::open(
            local.set_aside_copy(),
            VaultKey::from_slice(&OLD_KEY).unwrap(),
        )
        .unwrap();
        assert_eq!(
            kept.get(id, SecretKind::Password).await.unwrap().as_deref(),
            Some(SECRET)
        );
    }

    #[tokio::test]
    async fn a_damaged_key_counts_as_lost() {
        let local = LocalData::new();
        local.write_vault(&OLD_KEY).await;
        let keys = FakeItems::with(VAULT_KEY_ITEM, &OLD_KEY[..5]);
        let mut maker = KeyMaker::new();

        open(&local, &keys, &mut maker).expect("open");

        assert!(local.set_aside_copy().exists());
        assert_eq!(keys.value(VAULT_KEY_ITEM).as_deref(), Some(&NEW_KEY[..]));
    }

    #[tokio::test]
    async fn a_key_that_cannot_be_read_changes_nothing() {
        let local = LocalData::new();
        local.write_vault(&OLD_KEY).await;
        let before = std::fs::read(local.vault()).unwrap();
        let keys = FakeItems::with(VAULT_KEY_ITEM, &OLD_KEY);
        keys.refuse_reads();
        let mut maker = KeyMaker::new();

        let err = open(&local, &keys, &mut maker).err().expect("refused");

        assert!(matches!(err, OpenVaultError::KeyUnreadable(_)), "{err}");
        assert_eq!(std::fs::read(local.vault()).unwrap(), before);
        assert!(!local.set_aside_copy().exists());
        assert_eq!(maker.calls, 0);
        assert_eq!(keys.writes(), 0);
        assert_eq!(keys.value(VAULT_KEY_ITEM).as_deref(), Some(&OLD_KEY[..]));
    }

    #[tokio::test]
    async fn a_vault_that_cannot_be_set_aside_keeps_the_key_and_the_vault_as_they_were() {
        let local = LocalData::new();
        local.write_vault(&OLD_KEY).await;
        let before = std::fs::read(local.vault()).unwrap();
        // Every set-aside name is taken, so setting aside fails.
        for n in 1..=100 {
            let mut name = local.vault().into_os_string();
            name.push(format!(".unreadable-{n}"));
            std::fs::write(PathBuf::from(name), b"older").unwrap();
        }
        let keys = FakeItems::default();
        let mut maker = KeyMaker::new();

        let err = open(&local, &keys, &mut maker).err().expect("refused");

        assert_eq!(err, OpenVaultError::SetAside(VaultError::TooManySetAside));
        assert_eq!(std::fs::read(local.vault()).unwrap(), before);
        assert_eq!(
            maker.calls, 0,
            "no key is made before the vault is out of the way"
        );
        assert_eq!(keys.writes(), 0);
    }

    #[tokio::test]
    async fn a_new_key_that_cannot_be_saved_opens_no_vault() {
        let local = LocalData::new();
        let keys = FakeItems::default();
        keys.refuse_writes();
        let mut maker = KeyMaker::new();

        let err = open(&local, &keys, &mut maker).err().expect("refused");

        assert!(matches!(err, OpenVaultError::KeyNotSaved(_)), "{err}");
        assert_eq!(keys.value(VAULT_KEY_ITEM), None);
        assert!(!local.vault().exists());
        // The next start tries again from the same place.
        let keys = FakeItems::default();
        open(&local, &keys, &mut maker).expect("open on the next start");
        assert_eq!(keys.value(VAULT_KEY_ITEM).as_deref(), Some(&NEW_KEY[..]));
    }

    #[tokio::test]
    async fn a_failed_random_source_saves_no_key() {
        let local = LocalData::new();
        let keys = FakeItems::default();

        let err = open_vault(&local.vault(), &keys, &mut || Err(VaultError::NoRandom))
            .err()
            .expect("refused");

        assert_eq!(err, OpenVaultError::NewKey(VaultError::NoRandom));
        assert_eq!(keys.writes(), 0);
    }

    #[tokio::test]
    async fn a_vault_that_cannot_be_opened_is_an_unavailable_store_not_memory() {
        let local = LocalData::new();
        let keys = FakeItems::default();
        keys.refuse_reads();
        let mut maker = KeyMaker::new();

        let store = store_in(Some(local.dir()), &keys, &mut || maker.make());
        assert_eq!(store.name(), "unavailable");
        let err = store
            .get(uuid::Uuid::new_v4(), SecretKind::Password)
            .await
            .unwrap_err();
        assert!(
            err.to_string().contains("the vault key could not be read"),
            "{err}"
        );

        let store = store_in(None, &keys, &mut || maker.make());
        assert_eq!(store.name(), "unavailable");
        assert_eq!(maker.calls, 0);
    }

    #[tokio::test]
    async fn the_vault_store_is_used_when_it_opens() {
        let local = LocalData::new();
        let keys = FakeItems::default();
        let mut maker = KeyMaker::new();

        let store = store_in(Some(local.dir()), &keys, &mut || maker.make());

        assert_eq!(store.name(), "vault");
    }

    #[test]
    fn errors_name_no_key_and_no_path() {
        let local = LocalData::new();
        let keys = FakeItems::with(VAULT_KEY_ITEM, &OLD_KEY[..5]);
        keys.refuse_writes();
        let err = open_vault(&local.vault(), &keys, &mut || Ok(KeyBytes::new(NEW_KEY)))
            .err()
            .expect("refused");
        let shown = format!("{err} {err:?}");
        assert!(
            !shown.contains(&local.dir().display().to_string()),
            "{shown}"
        );
        assert!(!shown.contains("90") && !shown.contains("195"), "{shown}");
    }

    #[test]
    fn a_random_key_is_32_fresh_bytes() {
        let a = random_key().unwrap();
        let b = random_key().unwrap();
        assert_eq!(a.as_slice().len(), KEY_LEN);
        assert_ne!(a.as_slice(), b.as_slice());
        assert_eq!(format!("{a:?}"), "KeyBytes(<redacted>)");
    }

    /// "Delete app data" in the Windows uninstaller (`windows/hooks.nsh`)
    /// must name this vault's folder and its key's credential, or it leaves
    /// the person's secrets behind.
    #[test]
    fn the_uninstaller_removes_this_vault_and_its_key() {
        let hooks = include_str!("../../../windows/hooks.nsh");
        let target = format!(
            "\"{}/{VAULT_KEY_ITEM}\"",
            alcedo_oauth::secrets::APPLICATION
        );
        assert!(hooks.contains(&target), "no credential {target}");
        // Windows paths ignore case.
        let folder = format!("RMDir /r \"$LOCALAPPDATA\\{VAULT_FOLDER}\"").to_lowercase();
        assert!(hooks.to_lowercase().contains(&folder), "no {folder}");
    }
}
