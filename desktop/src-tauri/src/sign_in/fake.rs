//! The browser sign-in of a demo run: it opens no browser and no local
//! listener, reads no OAuth settings and calls no provider. What it does
//! depends on the address only, so a test or a by-eye run can try each ending:
//!
//! - [`REFUSED_SIGN_IN_EMAIL`]: the provider refuses, as when the person
//!   denies access in the browser;
//! - [`WAITING_SIGN_IN_EMAIL`]: waits for the browser until it is cancelled;
//! - any other address: signed in at once with fixture tokens, which the demo
//!   engine accepts like real ones.

use alcedo_app::state::SignInFailure;
use alcedo_core::{Error, OAuthProvider, OAuthTokens};
use alcedo_oauth::OpenAuthUrl;
use alcedo_oauth::flow::BoxFuture;

use super::SignInBackend;

/// The provider refuses this address's sign-in.
pub const REFUSED_SIGN_IN_EMAIL: &str = "refused-sign-in@example.com";
/// This address's sign-in waits for the browser until it is cancelled.
pub const WAITING_SIGN_IN_EMAIL: &str = "waits-for-browser@example.com";
/// The fixture tokens. Not secrets, but no patch, log or reply may carry them
/// all the same: tests look for this text.
pub const FAKE_ACCESS_TOKEN: &str = "fixture-access-token-5e1f0c";
pub const FAKE_REFRESH_TOKEN: &str = "fixture-refresh-token-9b27d4";
/// What a provider says when the person denies access
/// (`alcedo_oauth::loopback`'s "oauth error: …").
const REFUSAL: &str = "oauth error: access_denied";

/// The demo's sign-in.
pub struct FakeSignIn;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ending {
    SignedIn,
    Refused,
    Waits,
}

fn ending_for(email: &str) -> Ending {
    let email = email.trim();
    if email.eq_ignore_ascii_case(REFUSED_SIGN_IN_EMAIL) {
        Ending::Refused
    } else if email.eq_ignore_ascii_case(WAITING_SIGN_IN_EMAIL) {
        Ending::Waits
    } else {
        Ending::SignedIn
    }
}

impl SignInBackend for FakeSignIn {
    fn sign_in(
        &self,
        provider: OAuthProvider,
        email: &str,
        _open_page: OpenAuthUrl,
    ) -> BoxFuture<'static, Result<OAuthTokens, SignInFailure>> {
        let ending = ending_for(email);
        // Microsoft reports the sign-in name, which picks the SMTP login.
        let sign_in_name = (provider == OAuthProvider::Microsoft).then(|| email.trim().to_string());
        Box::pin(async move {
            match ending {
                Ending::SignedIn => Ok(OAuthTokens {
                    access_token: FAKE_ACCESS_TOKEN.to_string(),
                    refresh_token: Some(FAKE_REFRESH_TOKEN.to_string()),
                    expires_in: Some(3600),
                    sign_in_name,
                }),
                Ending::Refused => Err(SignInFailure::Refused(
                    Error::Auth(REFUSAL.to_string()).to_string(),
                )),
                Ending::Waits => std::future::pending().await,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use super::*;

    /// An opener that records being called; the fake must never call it.
    fn watched_opener() -> (OpenAuthUrl, Arc<AtomicBool>) {
        let called = Arc::new(AtomicBool::new(false));
        let opener: OpenAuthUrl = Box::new({
            let called = called.clone();
            move |_| called.store(true, Ordering::SeqCst)
        });
        (opener, called)
    }

    #[tokio::test]
    async fn any_other_address_is_signed_in_with_the_fixture_tokens() {
        for provider in [OAuthProvider::Google, OAuthProvider::Microsoft] {
            let (opener, called) = watched_opener();
            let tokens = FakeSignIn
                .sign_in(provider, "sam@company.example", opener)
                .await
                .expect("signed in");
            assert_eq!(tokens.access_token, FAKE_ACCESS_TOKEN);
            assert_eq!(tokens.refresh_token.as_deref(), Some(FAKE_REFRESH_TOKEN));
            assert!(!called.load(Ordering::SeqCst), "the fake opened a page");
        }
    }

    #[tokio::test]
    async fn only_microsoft_reports_a_sign_in_name() {
        let (opener, _) = watched_opener();
        let microsoft = FakeSignIn
            .sign_in(OAuthProvider::Microsoft, "sam@company.example", opener)
            .await
            .unwrap();
        assert_eq!(
            microsoft.sign_in_name.as_deref(),
            Some("sam@company.example")
        );
        let (opener, _) = watched_opener();
        let google = FakeSignIn
            .sign_in(OAuthProvider::Google, "sam@company.example", opener)
            .await
            .unwrap();
        assert_eq!(google.sign_in_name, None);
    }

    #[tokio::test]
    async fn the_refused_address_is_refused_like_a_denied_browser_sign_in() {
        let (opener, called) = watched_opener();
        let refused = FakeSignIn
            .sign_in(
                OAuthProvider::Microsoft,
                " Refused-Sign-In@Example.com ",
                opener,
            )
            .await;
        assert_eq!(
            refused.unwrap_err(),
            SignInFailure::Refused("auth: oauth error: access_denied".into())
        );
        assert!(!called.load(Ordering::SeqCst));
    }

    #[tokio::test(start_paused = true)]
    async fn the_waiting_address_waits_until_it_is_dropped() {
        let (opener, called) = watched_opener();
        let waiting = FakeSignIn.sign_in(OAuthProvider::Google, WAITING_SIGN_IN_EMAIL, opener);
        // Ten minutes of paused time: longer than the real flow's five.
        let ended = tokio::time::timeout(Duration::from_secs(600), waiting).await;
        assert!(ended.is_err(), "the waiting sign-in ended by itself");
        assert!(!called.load(Ordering::SeqCst));
    }
}
