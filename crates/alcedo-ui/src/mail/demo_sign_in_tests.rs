//! The demo never starts a real sign-in. `ALCEDO_MOCK=auth-required` shows the
//! offline banner, whose "Sign in" would otherwise open the system browser on
//! the provider's page from demo data.

use super::account_move_tests::Harness;
use super::*;

use crate::test_helpers::gtk_test_run;

#[test]
fn the_demo_banners_sign_in_starts_no_browser_sign_in() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        let bob = harness.mail.model().accounts[1].clone();
        assert!(matches!(bob.auth, AuthMethod::OAuth2 { .. }));
        harness.send(MailMsg::Sync(SyncEvent::AuthRequired {
            account: bob.id,
            message: "auth: microsoft token refresh failed: invalid_grant".into(),
        }));

        harness.send(MailMsg::ReconnectBrokenAccount);

        assert!(
            !harness.mail.model().oauth_reauth_in_flight,
            "the demo started a browser sign-in"
        );
        assert!(
            harness.sign_in_backend.calls().is_empty(),
            "the demo reached the sign-in backend: {:?}",
            harness.sign_in_backend.calls()
        );
    });
}
