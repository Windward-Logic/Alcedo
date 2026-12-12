//! The mail window's one way to start a provider's browser sign-in: the
//! add-account dialog, the account page's "Sign in again" row and the offline
//! banner all come here. The demo (`ALCEDO_MOCK`) starts none: it reads no
//! OAuth settings, opens no local listener and no browser.

use std::sync::Arc;

use alcedo_core::{Error, OAuthProvider, OAuthTokens};
use alcedo_i18n::tr;
use alcedo_oauth::flow::BoxFuture;
use alcedo_oauth::{ProviderOAuthConfig, oauth_flow};
use tokio::runtime::Handle;
use tokio::sync::oneshot;

use crate::add_account::{launch_auth_url, oauth_provider_config};

/// What a real sign-in needs from outside the app: the OAuth settings and the
/// provider's flow in the system browser. Tests give a fake.
pub(crate) trait SignInBackend: Send + Sync {
    /// This provider's client, or a message saying what to configure.
    fn client_config(&self, provider: OAuthProvider) -> Result<ProviderOAuthConfig, String>;

    /// Run the provider's sign-in in the system browser.
    fn sign_in(
        &self,
        provider: OAuthProvider,
        config: ProviderOAuthConfig,
    ) -> BoxFuture<'static, Result<OAuthTokens, Error>>;
}

/// `oauth.toml` (or the built-in client) and the system browser.
struct SystemBrowser;

impl SignInBackend for SystemBrowser {
    fn client_config(&self, provider: OAuthProvider) -> Result<ProviderOAuthConfig, String> {
        oauth_provider_config(&provider)
    }

    fn sign_in(
        &self,
        provider: OAuthProvider,
        config: ProviderOAuthConfig,
    ) -> BoxFuture<'static, Result<OAuthTokens, Error>> {
        Box::pin(async move {
            oauth_flow(provider)
                .sign_in(&config, Box::new(launch_auth_url))
                .await
        })
    }
}

/// How a request to sign in began.
pub enum SignInStart {
    /// The demo: nothing was started; the caller stops here.
    Demo,
    /// No client is configured for the provider; the text says what to add.
    NoClient(String),
    /// The browser sign-in is running.
    Started(SignInTask),
}

/// A browser sign-in running on the Tokio runtime.
pub struct SignInTask(oneshot::Receiver<Result<OAuthTokens, Error>>);

impl SignInTask {
    /// The tokens, or why there are none. Await it on the GTK thread.
    pub async fn finish(self) -> Result<OAuthTokens, Error> {
        self.0
            .await
            .unwrap_or_else(|_| Err(Error::Auth(tr!("OAuth sign-in was interrupted"))))
    }
}

/// Starts browser sign-ins for the mail window. Cheap to clone.
#[derive(Clone)]
pub struct BrowserSignIn {
    is_demo: bool,
    runtime: Handle,
    backend: Arc<dyn SignInBackend>,
}

impl BrowserSignIn {
    /// Real sign-in in the system browser, or none at all in the demo.
    pub fn new(is_demo: bool, runtime: Handle) -> Self {
        Self::with_backend(is_demo, runtime, Arc::new(SystemBrowser))
    }

    pub(crate) fn with_backend(
        is_demo: bool,
        runtime: Handle,
        backend: Arc<dyn SignInBackend>,
    ) -> Self {
        Self {
            is_demo,
            runtime,
            backend,
        }
    }

    /// Start signing in to `provider`. In the demo this only logs: demo
    /// accounts are not real, and the provider's page must never open from
    /// one.
    pub fn begin(&self, provider: OAuthProvider) -> SignInStart {
        if self.is_demo {
            tracing::info!("Sign in (mock — no browser)");
            return SignInStart::Demo;
        }
        let config = match self.backend.client_config(provider) {
            Ok(config) => config,
            Err(message) => return SignInStart::NoClient(message),
        };
        let signing_in = self.backend.sign_in(provider, config);
        let (tx, rx) = oneshot::channel();
        self.runtime.spawn(async move {
            let _ = tx.send(signing_in.await);
        });
        SignInStart::Started(SignInTask(rx))
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use std::sync::Mutex;

    use super::*;

    /// A backend that only counts what it was asked, and never signs in.
    #[derive(Default)]
    pub(crate) struct RecordingBackend {
        calls: Mutex<Vec<&'static str>>,
    }

    impl RecordingBackend {
        pub(crate) fn calls(&self) -> Vec<&'static str> {
            self.calls.lock().expect("calls").clone()
        }

        fn record(&self, call: &'static str) {
            self.calls.lock().expect("calls").push(call);
        }
    }

    impl SignInBackend for RecordingBackend {
        fn client_config(&self, _provider: OAuthProvider) -> Result<ProviderOAuthConfig, String> {
            self.record("client_config");
            Ok(ProviderOAuthConfig {
                client_id: "test-client".into(),
                client_secret: None,
            })
        }

        fn sign_in(
            &self,
            _provider: OAuthProvider,
            _config: ProviderOAuthConfig,
        ) -> BoxFuture<'static, Result<OAuthTokens, Error>> {
            self.record("sign_in");
            Box::pin(async { Err(Error::Auth("test backend: no sign-in".into())) })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::RecordingBackend;
    use super::*;

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("tokio runtime")
    }

    #[test]
    fn the_demo_starts_no_sign_in_and_reads_no_settings() {
        let runtime = runtime();
        let backend = Arc::new(RecordingBackend::default());
        let sign_in = BrowserSignIn::with_backend(true, runtime.handle().clone(), backend.clone());

        let started = sign_in.begin(OAuthProvider::Microsoft);

        assert!(matches!(started, SignInStart::Demo));
        assert!(backend.calls().is_empty(), "{:?}", backend.calls());
    }

    #[test]
    fn a_real_run_reads_the_settings_and_starts_the_flow() {
        let runtime = runtime();
        let backend = Arc::new(RecordingBackend::default());
        let sign_in = BrowserSignIn::with_backend(false, runtime.handle().clone(), backend.clone());

        let SignInStart::Started(task) = sign_in.begin(OAuthProvider::Google) else {
            panic!("a real run starts the sign-in");
        };
        let finished = runtime.block_on(task.finish());

        assert_eq!(backend.calls(), ["client_config", "sign_in"]);
        assert!(finished.is_err());
    }
}
