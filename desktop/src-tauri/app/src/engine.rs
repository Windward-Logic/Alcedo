//! Which mail engine runs, and starting it: the real `SyncRuntime` on the
//! user's mail store, or the `MockEngine` on fixture data (`ALCEDO_MOCK`).

use alcedo_app::mock::{AUTH_REQUIRED_MODE, SERVER_RULES_MODE};
use alcedo_app::mock_engine::{MockEngine, MockFixture, SyncRefusal};
use alcedo_app::mock_extras::EXTRAS_MODE;
use alcedo_core::{SyncEvent, UiCommand};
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
    /// Demo data whose every sync loses its connection ("connection
    /// reset"), a network failure, for the network checks.
    NetworkError,
    /// Demo data whose server refuses every send.
    SendError,
    /// Demo data whose server refuses every draft save.
    DraftError,
    /// Demo data whose server refuses the stored sign-in of two accounts
    /// (the Microsoft one and the password one), for the sign-in banner.
    AuthRequired,
    /// Demo data whose first account's server runs another mail program's
    /// filters, for the server-rules screens.
    ServerRules,
    /// Demo data plus five inbox mails and an OpenPGP key for the first
    /// account, for the signing, reaction, code and unsubscribe screens.
    Extras,
}

impl EngineChoice {
    /// From `ALCEDO_MOCK` (`1`, `large`, `hostile`, `sync-error`,
    /// `network-error`, `send-error`, `draft-error`, `auth-required`,
    /// `server-rules` or `extras`) and, for `hostile`,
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
            "network-error" => MockKind::NetworkError,
            "send-error" => MockKind::SendError,
            "draft-error" => MockKind::DraftError,
            AUTH_REQUIRED_MODE => MockKind::AuthRequired,
            SERVER_RULES_MODE => MockKind::ServerRules,
            EXTRAS_MODE => MockKind::Extras,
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
/// first and runs the app's `extensions`; mock engines never touch the store
/// and run no extension. `mark_trash_read` is the user's setting.
pub fn start(
    choice: &EngineChoice,
    runtime: &Handle,
    extensions: SyncExtensions,
    mark_trash_read: bool,
) -> Result<EngineLink, StartError> {
    match choice {
        EngineChoice::Real => {
            let store = StoreHandle::try_open_xdg().map_err(classify_store_error)?;
            Ok(start_real(store, runtime, extensions, mark_trash_read))
        }
        EngineChoice::Mock(kind) => {
            if !extensions.commands.is_empty() || extensions.server_rules.is_some() {
                tracing::info!(
                    extensions = extensions.commands.len(),
                    "the demo engine runs no sync extension"
                );
            }
            Ok(start_mock(kind, runtime, mark_trash_read))
        }
    }
}

/// The real engine on an open `store`.
fn start_real(
    store: StoreHandle,
    runtime: &Handle,
    extensions: SyncExtensions,
    mark_trash_read: bool,
) -> EngineLink {
    let (event_tx, event_rx) = flume::unbounded::<SyncEvent>();
    let (cmd_tx, cmd_rx) = flume::unbounded::<UiCommand>();
    let has_accounts = store_has_accounts(&store, runtime);
    tracing::info!(
        extensions = extensions.commands.len(),
        server_rules = extensions.server_rules.is_some(),
        "starting the mail engine"
    );
    SyncRuntime::start(
        runtime.clone(),
        store,
        event_tx,
        cmd_rx,
        cmd_tx.clone(),
        extensions,
        mark_trash_read,
    );
    EngineLink {
        events: event_rx,
        commands: cmd_tx,
        has_accounts,
    }
}

fn start_mock(kind: &MockKind, runtime: &Handle, mark_trash_read: bool) -> EngineLink {
    let (event_tx, event_rx) = flume::unbounded::<SyncEvent>();
    let (cmd_tx, cmd_rx) = flume::unbounded::<UiCommand>();
    let mut fixture = fixture(kind);
    fixture.mark_trash_read = mark_trash_read;
    // Queued sends live in the throwaway config folder, so one queued
    // before a kill is still there at the next start.
    fixture.compose.queued_sends_file =
        local_files::mock_queued_sends_file(settings_store::config_dir().as_deref());
    let has_accounts = !fixture.accounts.is_empty();
    MockEngine::start_with_deliveries(runtime.clone(), event_tx, cmd_rx, e2e_deliveries(), fixture);
    EngineLink {
        events: event_rx,
        commands: cmd_tx,
        has_accounts,
    }
}

/// New mail an e2e check asks the demo for (debug builds only).
#[cfg(debug_assertions)]
fn e2e_deliveries() -> Option<flume::Receiver<alcedo_app::mock_engine::MockDelivery>> {
    crate::e2e_deliver::deliveries()
}

#[cfg(not(debug_assertions))]
fn e2e_deliveries() -> Option<flume::Receiver<alcedo_app::mock_engine::MockDelivery>> {
    None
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
            refuse_sync: Some(SyncRefusal::Server),
            ..MockFixture::standard(now)
        },
        MockKind::NetworkError => MockFixture {
            refuse_sync: Some(SyncRefusal::Network),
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
        MockKind::ServerRules => MockFixture::server_rules(now),
        MockKind::Extras => MockFixture::extras(now),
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

    /// Records that the engine started it.
    struct StartRecorder(flume::Sender<()>);

    impl alcedo_sync::SyncExtension for StartRecorder {
        fn name(&self) -> &'static str {
            "recorder"
        }

        fn start(
            &self,
            _ctx: alcedo_sync::SyncContext,
        ) -> alcedo_sync::server_rules::BoxFuture<'_, ()> {
            let _ = self.0.send(());
            Box::pin(std::future::ready(()))
        }

        fn handle_command(
            &self,
            _payload: serde_json::Value,
            _ctx: alcedo_sync::SyncContext,
        ) -> alcedo_sync::server_rules::BoxFuture<'_, ()> {
            Box::pin(std::future::ready(()))
        }
    }

    /// The real engine, on a throwaway store with no account (so it reads no
    /// secret), runs the extensions it is given.
    #[test]
    fn engine_starts_the_given_sync_extensions() {
        let dir = tempfile::tempdir().unwrap();
        let store = StoreHandle::try_open_path(&dir.path().join("mail.db")).unwrap();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let (started_tx, started_rx) = flume::bounded(1);
        let extensions = SyncExtensions {
            commands: vec![std::sync::Arc::new(StartRecorder(started_tx))],
            ..SyncExtensions::default()
        };

        let _link = start_real(store, runtime.handle(), extensions, true);

        started_rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the engine started the extension");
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
            EngineChoice::from_env(Some("network-error"), None),
            EngineChoice::Mock(MockKind::NetworkError)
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
            EngineChoice::from_env(Some("server-rules"), None),
            EngineChoice::Mock(MockKind::ServerRules)
        );
        assert_eq!(
            EngineChoice::from_env(Some("hostile"), Some("http://127.0.0.1:18080")),
            EngineChoice::Mock(MockKind::Hostile {
                tracker: Some("http://127.0.0.1:18080".into())
            })
        );
    }

    #[test]
    fn only_the_network_error_kind_refuses_syncs_as_a_dropped_connection() {
        let refusal = |kind| fixture(&kind).refuse_sync;
        assert_eq!(refusal(MockKind::SyncError), Some(SyncRefusal::Server));
        assert_eq!(refusal(MockKind::NetworkError), Some(SyncRefusal::Network));
        assert_eq!(refusal(MockKind::Standard), None);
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
    fn only_the_server_rules_kind_has_a_server_script_and_only_for_the_first_account() {
        let server_rules = fixture(&MockKind::ServerRules);
        let scripted: Vec<_> = server_rules.server_scripts.keys().copied().collect();
        assert_eq!(scripted, [server_rules.accounts[0].id]);
        assert!(fixture(&MockKind::Standard).server_scripts.is_empty());
    }

    #[test]
    fn unknown_mock_value_still_never_opens_the_real_store() {
        assert!(EngineChoice::from_env(Some("yes please"), None).is_mock());
    }
}
