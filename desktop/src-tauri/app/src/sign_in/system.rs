//! A real run's browser sign-in: the provider's flow from `alcedo-oauth`
//! (`oauth_flow`), with its client from the OAuth settings file or this
//! build's built-in Microsoft client (`ALCEDO_MICROSOFT_CLIENT_ID` at build
//! time). Google needs its client in `oauth.toml`, as in the GNOME app.

use std::path::PathBuf;

use alcedo_app::state::SignInFailure;
use alcedo_core::{OAuthProvider, OAuthTokens};
use alcedo_oauth::flow::BoxFuture;
use alcedo_oauth::{OpenAuthUrl, load_oauth_config_at, oauth_flow};

use super::SignInBackend;

pub struct SystemBrowserSignIn {
    /// The settings file to read at each sign-in (`None`: none, only the
    /// built-in client).
    oauth_settings: Option<PathBuf>,
}

impl SystemBrowserSignIn {
    pub fn new(oauth_settings: Option<PathBuf>) -> Self {
        Self { oauth_settings }
    }
}

impl SignInBackend for SystemBrowserSignIn {
    fn sign_in(
        &self,
        provider: OAuthProvider,
        _email: &str,
        open_page: OpenAuthUrl,
    ) -> BoxFuture<'static, Result<OAuthTokens, SignInFailure>> {
        let oauth_settings = self.oauth_settings.clone();
        Box::pin(async move {
            // Read at each sign-in, as GNOME does, so an edit needs no restart.
            let settings = tokio::task::spawn_blocking(move || {
                load_oauth_config_at(oauth_settings.as_deref())
            })
            .await
            .map_err(|_| SignInFailure::Interrupted)?
            .map_err(|err| SignInFailure::Refused(err.to_string()))?;
            let flow = oauth_flow(provider);
            let client = flow
                .client_config(&settings)
                .map_err(SignInFailure::Refused)?;
            flow.sign_in(&client, open_page)
                .await
                .map_err(|err| SignInFailure::Refused(err.to_string()))
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    /// Only cases that stop before the flow: a missing or incomplete Google
    /// client. Nothing here binds a listener or opens a browser.
    async fn google_sign_in_with(settings: &str) -> (SignInFailure, bool) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("oauth.toml");
        std::fs::write(&file, settings).unwrap();
        let opened = Arc::new(AtomicBool::new(false));
        let opener: OpenAuthUrl = Box::new({
            let opened = opened.clone();
            move |_| opened.store(true, Ordering::SeqCst)
        });
        let failure = SystemBrowserSignIn::new(Some(file))
            .sign_in(OAuthProvider::Google, "sam@gmail.com", opener)
            .await
            .expect_err("no usable Google client");
        (failure, opened.load(Ordering::SeqCst))
    }

    #[tokio::test]
    async fn google_without_a_client_says_what_to_add_and_opens_nothing() {
        let (failure, opened) = google_sign_in_with("[microsoft]\nclient_id = \"id\"\n").await;
        let SignInFailure::Refused(message) = failure else {
            panic!("refused");
        };
        assert!(message.contains("Add Google client_id"), "{message}");
        assert!(!opened);
    }

    #[tokio::test]
    async fn google_without_its_secret_says_what_to_add_and_opens_nothing() {
        let (failure, opened) = google_sign_in_with("[google]\nclient_id = \"id\"\n").await;
        let SignInFailure::Refused(message) = failure else {
            panic!("refused");
        };
        assert!(message.contains("client_secret"), "{message}");
        assert!(!opened);
    }

    #[tokio::test]
    async fn a_broken_settings_file_is_an_error_not_the_built_in_client() {
        let (failure, opened) = google_sign_in_with("[google\n").await;
        let SignInFailure::Refused(message) = failure else {
            panic!("refused");
        };
        assert!(message.contains("parse oauth config"), "{message}");
        assert!(!opened);
    }
}
