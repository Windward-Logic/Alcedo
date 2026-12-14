//! A network error that answers the person's own save is shown, even in the
//! first half minute after start, when background network errors are hidden.
//! These drive a real `MailModel` on demo data.

use super::account_move_tests::Harness;
use super::*;

use crate::test_helpers::gtk_test_run;

const RESET: &str = "imap: io: Connection reset by peer (os error 104)";

impl Harness {
    fn first_account(&self) -> AccountId {
        self.mail.model().accounts[0].id
    }

    fn network_error(&self, account: AccountId) {
        self.send(MailMsg::Sync(SyncEvent::Error {
            account: Some(account),
            message: RESET.to_string(),
        }));
    }

    /// A network error was shown as a toast for `account` (the model notes it
    /// once per outage).
    fn network_error_was_shown(&self, account: AccountId) -> bool {
        self.mail
            .model()
            .network_error_toasted
            .contains(&Some(account))
    }
}

#[test]
fn a_network_error_right_after_a_rule_save_is_shown() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        let account = harness.first_account();
        harness.send(MailMsg::ReorderMessageRules {
            account,
            ids: Vec::new(),
        });

        harness.network_error(account);

        assert!(harness.network_error_was_shown(account));
    });
}

#[test]
fn a_network_error_with_no_save_before_it_stays_hidden_at_start() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        let account = harness.first_account();

        harness.network_error(account);

        assert!(!harness.network_error_was_shown(account));
    });
}

#[test]
fn a_save_for_one_account_does_not_show_another_accounts_network_error() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        let account = harness.first_account();
        let other = harness.mail.model().accounts[1].id;
        harness.send(MailMsg::ReorderMessageRules {
            account,
            ids: Vec::new(),
        });

        harness.network_error(other);

        assert!(!harness.network_error_was_shown(other));
    });
}
