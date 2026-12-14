//! The Sign and Encrypt switches of a message that starts from an account with
//! a key. These drive a real `MailModel` on demo data.

use super::account_move_tests::Harness;
use super::*;

use alcedo_app::mock_extras::demo_pgp_state;

use crate::test_helpers::gtk_test_run;

impl Harness {
    /// The first account gets a key (and signs by default, if asked) the way
    /// the engine reports it, after the window started.
    fn give_first_account_a_key(&self, sign_outgoing: bool) -> AccountId {
        let account = self.mail.model().accounts[0].id;
        let mut state = demo_pgp_state(account);
        state.sign_outgoing = sign_outgoing;
        self.send(MailMsg::Sync(SyncEvent::PgpState(state)));
        account
    }

    /// "New Message" as the app window asks for it (`AppMsg::Compose`).
    fn new_message_like_the_app(&self) {
        self.send(MailMsg::Compose);
        self.send(MailMsg::ShowComposer);
    }

    /// (row drawn, Sign on, Encrypt on)
    fn switches(&self) -> (bool, bool, bool) {
        self.mail.model().composer.pgp_switches()
    }
}

#[test]
fn new_message_shows_the_switches_when_the_account_has_a_key() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        harness.give_first_account_a_key(false);
        harness.new_message_like_the_app();
        let (shown, _, _) = harness.switches();
        assert!(
            shown,
            "Sign and Encrypt are drawn for an account with a key"
        );
    });
}

#[test]
fn new_message_starts_signed_when_the_account_signs_by_default() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        harness.give_first_account_a_key(true);
        harness.new_message_like_the_app();
        let (_, sign, _) = harness.switches();
        assert!(sign, "the account's Sign default survives the new draft");
    });
}
