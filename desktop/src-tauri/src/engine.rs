//! Which mail engine runs, and starting it: the real `SyncRuntime` on the
//! user's mail store, or the `MockEngine` on fixture data (`ALCEDO_MOCK`).

use alcedo_app::mock::AUTH_REQUIRED_MODE;
use alcedo_app::mock_engine::{MockEngine, MockFixture};
use alcedo_core::{SyncEvent, UiCommand};
use alcedo_oauth::secrets::{self, MemoryStore, SecretStore};
use alcedo_store::{StoreError, StoreHandle};
use alcedo_sync::{SyncExtensions, SyncRuntime};
use chrono::Utc;
use tokio::runtime::Handle;

use crate::{local_files, settings_store};

/// Messages in the `ALCEDO_MOCK=large` inbox.
const LARGE_FIXTURE_MESSAGES: usize = 50_000;

/// Which engine to start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineChoice {
    /// The user's real accounts and mail store.
    Real,
    Mock(MockKind),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MockKind {
    /// Demo data, the same as the GNOME app's mock mode.
    Standard,
    /// One inbox of 50,000 messages.
    Large,
    /// The hostile mails, with their tracker addresses moved to `tracker`
    /// when given (a local request counter in the sandbox test).
    Hostile { tracker: Option<String> },
    /// Demo data whose server refuses every sync, for the error toast check.
    SyncError,
    /// Demo data whose server refuses every send.
    SendError,
    /// Demo data whose server refuses every draft save.
    DraftError,
    /// Demo data whose server refuses the stored sign-in of two accounts
    /// (the Microsoft one and the password one), for the sign-in banner.
    AuthRequired,
}

impl EngineChoice {
    /// From `ALCEDO_MOCK` (`1`, `large`, `hostile`, `sync-error`, `send-error`,
    /// `draft-error` or `auth-required`) and, for `hostile`,
    /// `ALCEDO_MOCK_TRACKER`. Unset means the real engine.
    pub fn from_env(mock: Option<&str>, tracker: Option<&str>) -> Self {
        let Some(mock) = mock else {
            return Self::Real;
        };
        let kind = match mock {
            "large" => MockKind::Large,
            "hostile" => MockKind::Hostile {
                tracker: tracker.filter(|t| !t.is_empty()).map(str::to_string),
            },
            "sync-error" => MockKind::SyncError,
            "send-error" => MockKind::SendError,
            "draft-error" => MockKind::DraftError,
            AUTH_REQUIRED_MODE => MockKind::AuthRequired,
            "1" | "" | "standard" => MockKind::Standard,
            other => {
                tracing::warn!(
                    value = other,
                    "unknown ALCEDO_MOCK value; using the demo data"
                );
                MockKind::Standard
            }
        };
        Self::Mock(kind)
    }

    pub fn is_mock(&self) -> bool {
        matches!(self, Self::Mock(_))
    }
}

/// The two ends of the engine's channels the bridge holds.
pub struct EngineLink {
    pub events: flume::Receiver<SyncEvent>,
    pub commands: flume::Sender<UiCommand>,
    /// Whether the store held accounts when the engine started; decides the
    /// first run's list mode.
    pub has_accounts: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// Another Alcedo app holds the mail store.
    #[error("Alcedo is already running")]
    AlreadyRunning,
    #[error("could not open the mail store: {0}")]
    StoreFailed(StoreError),
}

/// Start the chosen engine on `runtime`. The real engine opens the mail store
/// first; mock engines never touch it.
pub fn start(choice: &EngineChoice, runtime: &Handle) -> Result<EngineLink, StartError> {
    let (event_tx, event_rx) = flume::unbounded::<SyncEvent>();
    let (cmd_tx, cmd_rx) = flume::unbounded::<UiCommand>();
    let has_accounts = match choice {
        EngineChoice::Real => {
            let store = StoreHandle::try_open_xdg().map_err(classify_store_error)?;
            let has_accounts = store_has_accounts(&store, runtime);
            SyncRuntime::start(
                runtime.clone(),
                store,
                event_tx,
                cmd_rx,
                cmd_tx.clone(),
                SyncExtensions::default(),
            );
            has_accounts
        }
        EngineChoice::Mock(kind) => {
            let mut fixture = fixture(kind);
            // Queued sends live in the throwaway config folder, so one queued
            // before a kill is still there at the next start.
            fixture.compose.queued_sends_file =
                local_files::mock_queued_sends_file(settings_store::config_dir().as_deref());
            let has_accounts = !fixture.accounts.is_empty();
            MockEngine::start(runtime.clone(), event_tx, cmd_rx, fixture);
            has_accounts
        }
    };
    Ok(EngineLink {
        events: event_rx,
        commands: cmd_tx,
        has_accounts,
    })
}

/// The secret store a run must use, or `None` to keep the system's default
/// (the Secret Service keyring on Linux, as in the GNOME app). Every demo run
/// keeps its secrets in memory, so no demo can reach the user's keyring.
pub fn secret_store_for(choice: &EngineChoice) -> Option<Box<dyn SecretStore>> {
    match choice {
        EngineChoice::Real => None,
        EngineChoice::Mock(_) => Some(Box::new(MemoryStore::new())),
    }
}

/// Install the run's secret store. Call it before [`start`]: the engine reads
/// secrets as soon as it runs.
///
/// # Panics
/// If a store is already in use. That cannot happen at start-up, and a demo
/// run must stop rather than fall back to the system keyring.
pub fn install_secret_store(choice: &EngineChoice) {
    let Some(store) = secret_store_for(choice) else {
        return;
    };
    secrets::install(store).expect("a demo run keeps its secrets in memory, never in the keyring");
}

/// Called before any window, from the main thread. A store that cannot list
/// its accounts counts as having some, so an existing user is never switched
/// to the grouped list by a read error.
fn store_has_accounts(store: &StoreHandle, runtime: &Handle) -> bool {
    match runtime.block_on(store.list_accounts()) {
        Ok(accounts) => !accounts.is_empty(),
        Err(err) => {
            tracing::warn!(%err, "could not list accounts at start; assuming some exist");
            true
        }
    }
}

fn fixture(kind: &MockKind) -> MockFixture {
    let now = Utc::now();
    match kind {
        MockKind::Standard => MockFixture::standard(now),
        MockKind::SyncError => MockFixture {
            refuse_sync: true,
            ..MockFixture::standard(now)
        },
        MockKind::SendError => {
            let mut fixture = MockFixture::standard(now);
            fixture.compose.refuse_sends = true;
            fixture
        }
        MockKind::DraftError => {
            let mut fixture = MockFixture::standard(now);
            fixture.compose.refuse_draft_saves = true;
            fixture
        }
        MockKind::AuthRequired => MockFixture::auth_required(now),
        MockKind::Large => MockFixture::large(LARGE_FIXTURE_MESSAGES, now),
        MockKind::Hostile { tracker: None } => MockFixture::hostile(now),
        MockKind::Hostile {
            tracker: Some(origin),
        } => MockFixture::hostile_reaching(now, origin),
    }
}

fn classify_store_error(err: StoreError) -> StartError {
    match err {
        StoreError::AlreadyOpen { .. } => StartError::AlreadyRunning,
        other => StartError::StoreFailed(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The real start's check, on a throwaway store and a runtime built the
    /// way `main` builds one, called from outside it as `main` does.
    #[test]
    fn a_store_reports_whether_it_holds_accounts() {
        let dir = tempfile::tempdir().unwrap();
        let store = StoreHandle::try_open_path(&dir.path().join("mail.db")).unwrap();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        assert!(!store_has_accounts(&store, runtime.handle()));

        let account = MockFixture::standard(Utc::now()).accounts.remove(0);
        runtime.block_on(store.upsert_account(&account)).unwrap();

        assert!(store_has_accounts(&store, runtime.handle()));
    }

    #[test]
    fn unset_mock_variable_starts_the_real_engine() {
        assert_eq!(
            EngineChoice::from_env(None, Some("http://x")),
            EngineChoice::Real
        );
    }

    #[test]
    fn mock_values_pick_their_fixture() {
        assert_eq!(
            EngineChoice::from_env(Some("1"), None),
            EngineChoice::Mock(MockKind::Standard)
        );
        assert_eq!(
            EngineChoice::from_env(Some("large"), None),
            EngineChoice::Mock(MockKind::Large)
        );
        assert_eq!(
            EngineChoice::from_env(Some("send-error"), None),
            EngineChoice::Mock(MockKind::SendError)
        );
        assert_eq!(
            EngineChoice::from_env(Some("draft-error"), None),
            EngineChoice::Mock(MockKind::DraftError)
        );
        assert_eq!(
            EngineChoice::from_env(Some("auth-required"), None),
            EngineChoice::Mock(MockKind::AuthRequired)
        );
        assert_eq!(
            EngineChoice::from_env(Some("hostile"), Some("http://127.0.0.1:18080")),
            EngineChoice::Mock(MockKind::Hostile {
                tracker: Some("http://127.0.0.1:18080".into())
            })
        );
    }

    #[test]
    fn the_failing_kinds_make_the_server_refuse_what_they_name() {
        assert!(fixture(&MockKind::SendError).compose.refuse_sends);
        assert!(!fixture(&MockKind::SendError).compose.refuse_draft_saves);
        assert!(fixture(&MockKind::DraftError).compose.refuse_draft_saves);
        assert!(!fixture(&MockKind::Standard).compose.refuse_sends);
    }

    #[test]
    fn the_auth_required_kind_starts_with_two_accounts_that_must_sign_in_again() {
        let auth_required = fixture(&MockKind::AuthRequired);
        let refused: Vec<&str> = auth_required
            .accounts
            .iter()
            .filter(|account| {
                auth_required
                    .account_state
                    .needs_sign_in
                    .contains_key(&account.id)
            })
            .map(|account| account.email.as_str())
            .collect();
        assert_eq!(refused, ["bob@outlook.com", "carol@yahoo.com"]);
        assert!(
            fixture(&MockKind::Standard)
                .account_state
                .needs_sign_in
                .is_empty()
        );
    }

    #[test]
    fn every_demo_run_keeps_its_secrets_in_memory() {
        let demos = [
            MockKind::Standard,
            MockKind::Large,
            MockKind::Hostile { tracker: None },
            MockKind::SyncError,
            MockKind::SendError,
            MockKind::DraftError,
            MockKind::AuthRequired,
        ];
        for kind in demos {
            let store = secret_store_for(&EngineChoice::Mock(kind.clone()));
            assert_eq!(store.map(|s| s.name()), Some("memory"), "{kind:?}");
        }
    }

    #[test]
    fn a_real_run_keeps_the_systems_secret_store() {
        assert!(secret_store_for(&EngineChoice::Real).is_none());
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

    #[test]
    fn unknown_mock_value_still_never_opens_the_real_store() {
        assert!(EngineChoice::from_env(Some("yes please"), None).is_mock());
    }
}
