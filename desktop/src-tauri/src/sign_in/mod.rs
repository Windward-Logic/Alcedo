//! Who runs a browser sign-in: the provider's flow in the system browser on
//! a real run, a fake that opens nothing on a demo run (`ALCEDO_MOCK`). The
//! bridge is given one [`SignInSetup`] at start-up and runs it on its own task
//! (see `bridge::Bridge::start_sign_in`).

mod fake;
mod system;

use std::path::PathBuf;
use std::sync::Arc;

use alcedo_app::state::SignInFailure;
use alcedo_core::{OAuthProvider, OAuthTokens};
use alcedo_oauth::OpenAuthUrl;
use alcedo_oauth::flow::BoxFuture;

use crate::engine::EngineChoice;

pub use fake::FakeSignIn;
#[cfg(test)]
pub use fake::{
    FAKE_ACCESS_TOKEN, FAKE_REFRESH_TOKEN, REFUSED_SIGN_IN_EMAIL, WAITING_SIGN_IN_EMAIL,
};
pub use system::SystemBrowserSignIn;

/// Signs an address in with a provider. Object-safe; the future owns all it
/// needs, so the bridge can run it on a task of its own and stop it by
/// dropping it (a real flow's local listener closes then).
pub trait SignInBackend: Send + Sync {
    /// Sign `email` in with `provider`. `open_page` asks the bridge to show
    /// the provider's page in the browser; the bridge checks the address.
    fn sign_in(
        &self,
        provider: OAuthProvider,
        email: &str,
        open_page: OpenAuthUrl,
    ) -> BoxFuture<'static, Result<OAuthTokens, SignInFailure>>;
}

/// What the bridge signs in with.
#[derive(Clone)]
pub struct SignInSetup {
    pub backend: Arc<dyn SignInBackend>,
    /// Whether a page the flow asks for may open in the system browser. Only
    /// a real run's: a demo opens nothing even if its flow asked.
    pub opens_browser: bool,
}

/// Which sign-in a run uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignInPlan {
    /// The fake: no browser, no listener, no network.
    Fake,
    /// The provider's flow in the system browser.
    SystemBrowser,
}

/// Every demo run signs in with the fake; only the real engine reaches a
/// provider.
pub fn sign_in_plan(choice: &EngineChoice) -> SignInPlan {
    if choice.is_mock() {
        SignInPlan::Fake
    } else {
        SignInPlan::SystemBrowser
    }
}

/// The sign-in of the run `choice`. `oauth_settings` is the OAuth settings
/// file a real run reads (`local_files::oauth_config_file`); the fake reads
/// none.
pub fn sign_in_setup(choice: &EngineChoice, oauth_settings: Option<PathBuf>) -> SignInSetup {
    match sign_in_plan(choice) {
        SignInPlan::Fake => SignInSetup {
            backend: Arc::new(FakeSignIn::held_by(e2e_hold())),
            opens_browser: false,
        },
        SignInPlan::SystemBrowser => SignInSetup {
            backend: Arc::new(SystemBrowserSignIn::new(oauth_settings)),
            opens_browser: true,
        },
    }
}

/// The e2e check's hold on the demo's sign-ins (debug builds only).
#[cfg(debug_assertions)]
fn e2e_hold() -> Option<PathBuf> {
    crate::e2e_sign_in_hold::hold_file()
}

#[cfg(not(debug_assertions))]
fn e2e_hold() -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::MockKind;

    fn every_demo() -> Vec<MockKind> {
        vec![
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
    fn every_demo_run_signs_in_with_the_fake_and_opens_no_browser() {
        for kind in every_demo() {
            let choice = EngineChoice::Mock(kind.clone());
            assert_eq!(sign_in_plan(&choice), SignInPlan::Fake, "{kind:?}");
            let setup = sign_in_setup(&choice, Some(PathBuf::from("/nowhere/oauth.toml")));
            assert!(!setup.opens_browser, "{kind:?}");
        }
    }

    #[test]
    fn every_value_of_the_mock_variable_is_a_demo_run() {
        for value in [
            "1",
            "",
            "standard",
            "large",
            "hostile",
            "sync-error",
            "send-error",
            "draft-error",
            "auth-required",
            "something-new",
        ] {
            let choice = EngineChoice::from_env(Some(value), None);
            assert_eq!(sign_in_plan(&choice), SignInPlan::Fake, "{value:?}");
        }
    }

    /// The demo's backend answers at once with the fixture tokens and never
    /// asks for a page: it is the fake, not the provider's flow.
    #[tokio::test]
    async fn a_demo_runs_the_fake_flow() {
        let setup = sign_in_setup(&EngineChoice::Mock(MockKind::Standard), None);
        let opener: OpenAuthUrl = Box::new(|_| panic!("a demo asked to open a page"));
        let tokens = setup
            .backend
            .sign_in(OAuthProvider::Microsoft, "sam@company.example", opener)
            .await
            .expect("signed in");
        assert_eq!(tokens.access_token, FAKE_ACCESS_TOKEN);
    }

    #[test]
    fn only_a_real_run_signs_in_in_the_system_browser() {
        let setup = sign_in_setup(&EngineChoice::Real, None);
        assert_eq!(sign_in_plan(&EngineChoice::Real), SignInPlan::SystemBrowser);
        assert!(setup.opens_browser);
    }
}
