//! Which secret store a run uses, and installing it at start-up.
//!
//! - Every demo run (`ALCEDO_MOCK`), on every system: the memory store, so a
//!   demo never reaches the system's keyring.
//! - A real run inside an end-to-end sandbox of a debug build, on a database
//!   inside that sandbox ([`sandbox_allows_memory`]): the memory store, so
//!   the run never reaches the owner's keyring. A release build never does.
//! - A real run on Linux: nothing is installed, so the Secret Service keyring
//!   (oo7) stays the default, as in the GNOME app.
//! - A real run on macOS: the Keychain, one item per secret ([`keychain`]).
//! - A real run on Windows: the secrets vault in `%LOCALAPPDATA%`, its key in
//!   Credential Manager ([`windows_vault`]).
//!
//! The choice is a pure function of the run and the system ([`store_plan`]),
//! tested on any system. Only the two lines that build the real macOS and
//! Windows stores are compiled for those systems alone.

#[cfg(test)]
mod fake_items;
pub mod keychain;
pub mod unavailable;
pub mod windows_vault;

use std::path::{Path, PathBuf};

use alcedo_oauth::secrets::{self, MemoryStore, SecretStore};

use crate::engine::EngineChoice;

/// The system the app runs on, as far as secrets are concerned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Linux,
    Mac,
    Windows,
    /// Any other system: keeps the oauth crate's default (memory).
    Other,
}

impl Os {
    /// The system this build is for.
    pub fn current() -> Self {
        if cfg!(target_os = "linux") {
            Self::Linux
        } else if cfg!(target_os = "macos") {
            Self::Mac
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Other
        }
    }
}

/// The store a run uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorePlan {
    /// Secrets for this run only (every demo run).
    Memory,
    /// Install nothing: the oauth crate's default stays (oo7 on Linux).
    SystemDefault,
    /// The macOS Keychain.
    Keychain,
    /// The Windows secrets vault, its key in Credential Manager.
    WindowsVault,
}

/// The store for `choice` on `os`. A demo run gets the memory store on every
/// system, checked before the system.
pub fn store_plan(choice: &EngineChoice, os: Os) -> StorePlan {
    if choice.is_mock() {
        return StorePlan::Memory;
    }
    match os {
        Os::Linux | Os::Other => StorePlan::SystemDefault,
        Os::Mac => StorePlan::Keychain,
        Os::Windows => StorePlan::WindowsVault,
    }
}

/// Whether a real run may keep its secrets in memory: only a debug build,
/// with `sandbox` an existing end-to-end sandbox folder and the database
/// `db` inside it. Both paths are expected in canonical form (see
/// [`SandboxEnv::from_process`]); a `..` in `db` is refused.
pub fn sandbox_allows_memory(is_debug: bool, sandbox: Option<&Path>, db: Option<&Path>) -> bool {
    let (true, Some(sandbox), Some(db)) = (is_debug, sandbox, db) else {
        return false;
    };
    let has_parent_step = db
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir));
    !has_parent_step && db.starts_with(sandbox) && db != sandbox
}

/// The run's sandbox settings as read from the environment.
#[derive(Debug, Default, PartialEq, Eq)]
struct SandboxEnv {
    sandbox: Option<PathBuf>,
    db: Option<PathBuf>,
}

impl SandboxEnv {
    /// `ALCEDO_E2E_SANDBOX` (kept only when it names an existing folder) and
    /// `ALCEDO_DB`, both made canonical. A release build reads neither, so
    /// no setting can reach the memory store there.
    fn from_process() -> Self {
        if !cfg!(debug_assertions) {
            return Self::default();
        }
        let sandbox = std::env::var_os("ALCEDO_E2E_SANDBOX")
            .map(PathBuf::from)
            .and_then(|p| p.canonicalize().ok())
            .filter(|p| p.is_dir());
        // The database may not exist yet, so resolve its folder.
        // Read as the store reads it (a value that is not UTF-8 counts as
        // unset), so the two never disagree about which database is open.
        let db = std::env::var("ALCEDO_DB")
            .ok()
            .map(PathBuf::from)
            .and_then(|p| {
                let name = p.file_name()?.to_owned();
                let parent = p
                    .parent()
                    .filter(|d| !d.as_os_str().is_empty())
                    .unwrap_or(Path::new("."));
                Some(parent.canonicalize().ok()?.join(name))
            });
        Self { sandbox, db }
    }

    fn allows_memory(&self) -> bool {
        sandbox_allows_memory(
            cfg!(debug_assertions),
            self.sandbox.as_deref(),
            self.db.as_deref(),
        )
    }
}

/// Whether this run is an end-to-end run on a database inside its sandbox:
/// a debug build, `ALCEDO_E2E_SANDBOX` an existing folder and `ALCEDO_DB` in
/// it (the test that keeps secrets in memory). Test switches that are safe
/// away from the person's own mail store read it.
#[cfg(debug_assertions)]
pub(crate) fn is_sandboxed_database_run() -> bool {
    SandboxEnv::from_process().allows_memory()
}

/// Install the run's secret store. Call it before `engine::start`: the
/// engine reads secrets as soon as it runs.
///
/// # Panics
/// If a store is already in use. That cannot happen at start-up (this is the
/// first secret call), and a run must stop rather than keep secrets in a
/// store it did not choose (a demo in the keyring, or a real run in memory).
pub fn install_secret_store(choice: &EngineChoice) {
    let mut plan = store_plan(choice, Os::current());
    if SandboxEnv::from_process().allows_memory() {
        plan = StorePlan::Memory;
    }
    tracing::info!(?plan, "choosing the secret store");
    let Some(store) = build(plan) else {
        return;
    };
    secrets::install(store).expect("the run's secret store is installed before any secret call");
}

fn build(plan: StorePlan) -> Option<Box<dyn SecretStore>> {
    match plan {
        StorePlan::SystemDefault => None,
        StorePlan::Memory => Some(Box::new(MemoryStore::new())),
        StorePlan::Keychain => Some(keychain::system_store()),
        StorePlan::WindowsVault => Some(windows_vault::system_store()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::MockKind;

    const EVERY_OS: [Os; 4] = [Os::Linux, Os::Mac, Os::Windows, Os::Other];

    fn every_demo() -> [MockKind; 7] {
        [
            MockKind::Standard,
            MockKind::Large,
            MockKind::Hostile { tracker: None },
            MockKind::SyncError,
            MockKind::SendError,
            MockKind::DraftError,
            MockKind::AuthRequired,
        ]
    }

    #[test]
    fn every_demo_run_keeps_its_secrets_in_memory_on_every_system() {
        for os in EVERY_OS {
            for kind in every_demo() {
                let choice = EngineChoice::Mock(kind.clone());
                assert_eq!(
                    store_plan(&choice, os),
                    StorePlan::Memory,
                    "{kind:?} on {os:?}"
                );
            }
        }
    }

    #[test]
    fn memory_secrets_only_inside_the_sandbox_in_debug() {
        let sandbox = Path::new("/tmp/box");
        let inside = Path::new("/tmp/box/mail.db");
        let outside = Path::new("/home/me/.local/share/alcedo/mail.db");
        // (debug?, sandbox set?, db, expected)
        let table: [(bool, bool, Option<&Path>, bool); 8] = [
            (true, true, Some(inside), true),
            (false, true, Some(inside), false),
            (true, false, Some(inside), false),
            (true, true, Some(outside), false),
            (true, true, None, false),
            (true, true, Some(Path::new("/tmp/box/../x/mail.db")), false),
            (true, true, Some(Path::new("/tmp/box2/mail.db")), false),
            (true, true, Some(sandbox), false),
        ];
        for (debug, has_sandbox, db, expected) in table {
            let got = sandbox_allows_memory(debug, has_sandbox.then_some(sandbox), db);
            assert_eq!(
                got, expected,
                "debug={debug} sandbox={has_sandbox} db={db:?}"
            );
        }
    }

    #[test]
    fn a_demo_store_is_the_memory_store() {
        let store = build(StorePlan::Memory);
        assert_eq!(store.map(|s| s.name()), Some("memory"));
    }

    #[test]
    fn a_real_run_on_linux_keeps_the_systems_secret_store() {
        assert_eq!(
            store_plan(&EngineChoice::Real, Os::Linux),
            StorePlan::SystemDefault
        );
        assert!(build(StorePlan::SystemDefault).is_none());
    }

    #[test]
    fn a_real_run_on_macos_uses_the_keychain() {
        assert_eq!(
            store_plan(&EngineChoice::Real, Os::Mac),
            StorePlan::Keychain
        );
    }

    #[test]
    fn a_real_run_on_windows_uses_the_vault() {
        assert_eq!(
            store_plan(&EngineChoice::Real, Os::Windows),
            StorePlan::WindowsVault
        );
    }

    #[test]
    fn a_real_run_elsewhere_keeps_the_default() {
        assert_eq!(
            store_plan(&EngineChoice::Real, Os::Other),
            StorePlan::SystemDefault
        );
    }

    /// Every error the desktop's own stores can send, as the engine passes
    /// it on, must end a waiting Save: a Save on macOS or Windows reads and
    /// writes the account's secrets through them.
    #[tokio::test]
    async fn every_secret_store_refusal_ends_a_save() {
        use crate::secret_vault::{Unreadable, VaultError};
        use alcedo_app::account_refusals::is_account_update_refusal;
        use alcedo_core::Error;

        let unavailable = unavailable::UnavailableStore::new("Credential Manager read failed")
            .get(uuid::Uuid::nil(), secrets::SecretKind::Password)
            .await
            .expect_err("an unavailable store refuses");
        let vault = [
            VaultError::Unreadable(Unreadable::BadContents),
            VaultError::Io {
                op: "write",
                kind: std::io::ErrorKind::PermissionDenied,
            },
            VaultError::Key,
            VaultError::Seal,
            VaultError::NoRandom,
            VaultError::TooLarge,
            VaultError::TooManySetAside,
            VaultError::Stopped,
        ]
        .map(Error::from);
        let errors = std::iter::once(unavailable)
            .chain([Error::Other(keychain::CALL_STOPPED.into())])
            .chain(vault);
        for error in errors {
            let text = error.to_string();
            assert!(is_account_update_refusal(&text), "{text}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn this_build_is_for_linux() {
        assert_eq!(Os::current(), Os::Linux);
    }

    /// The only test in this binary that touches the run's store. It proves a
    /// demo start-up puts the memory store in use, so the keyring store
    /// (the default) can never be built in that run.
    #[test]
    fn a_demo_start_up_puts_the_memory_store_in_use() {
        assert_eq!(
            secrets::store_in_use(),
            None,
            "a store was picked before start-up"
        );
        install_secret_store(&EngineChoice::from_env(Some("1"), None));
        assert_eq!(secrets::store_in_use(), Some("memory"));
    }
}
