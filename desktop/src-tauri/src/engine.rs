//! Which mail engine runs, and starting it: the real `SyncRuntime` on the
//! user's mail store, or the `MockEngine` on fixture data (`ALCEDO_MOCK`).

use alcedo_app::mock_engine::{MockEngine, MockFixture};
use alcedo_core::{SyncEvent, UiCommand};
use alcedo_store::{StoreError, StoreHandle};
use alcedo_sync::{SyncExtensions, SyncRuntime};
use chrono::Utc;
use tokio::runtime::Handle;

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
}

impl EngineChoice {
    /// From `ALCEDO_MOCK` (`1`, `large` or `hostile`) and, for `hostile`,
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
    match choice {
        EngineChoice::Real => {
            let store = StoreHandle::try_open_xdg().map_err(classify_store_error)?;
            SyncRuntime::start(
                runtime.clone(),
                store,
                event_tx,
                cmd_rx,
                cmd_tx.clone(),
                SyncExtensions::default(),
            );
        }
        EngineChoice::Mock(kind) => {
            MockEngine::start(runtime.clone(), event_tx, cmd_rx, fixture(kind));
        }
    }
    Ok(EngineLink {
        events: event_rx,
        commands: cmd_tx,
    })
}

fn fixture(kind: &MockKind) -> MockFixture {
    let now = Utc::now();
    match kind {
        MockKind::Standard => MockFixture::standard(now),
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
            EngineChoice::from_env(Some("hostile"), Some("http://127.0.0.1:18080")),
            EngineChoice::Mock(MockKind::Hostile {
                tracker: Some("http://127.0.0.1:18080".into())
            })
        );
    }

    #[test]
    fn unknown_mock_value_still_never_opens_the_real_store() {
        assert!(EngineChoice::from_env(Some("yes please"), None).is_mock());
    }
}
