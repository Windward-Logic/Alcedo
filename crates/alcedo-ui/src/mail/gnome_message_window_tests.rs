//! A message window and the account its message belongs to. These drive a real
//! `MailModel` on demo data.

use super::account_move_tests::Harness;
use super::*;

use crate::test_helpers::gtk_test_run;

impl Harness {
    /// The first listed message of the account at `index`.
    fn first_message_of(&self, index: usize) -> (AccountId, MessageId) {
        let model = self.mail.model();
        let account = model.accounts[index].id;
        let id = model
            .envelopes
            .iter()
            .find(|env| env.account_id == account)
            .expect("a demo message")
            .id;
        (account, id)
    }

    fn has_message_window(&self, id: MessageId) -> bool {
        self.mail.model().message_windows.contains_key(&id)
    }
}

#[test]
fn a_message_window_closes_when_its_account_is_removed_and_stays_for_another() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        let (removed, of_removed) = harness.first_message_of(1);
        let (_, of_other) = harness.first_message_of(0);
        harness.send(MailMsg::OpenMessageWindow(of_removed));
        harness.send(MailMsg::OpenMessageWindow(of_other));
        assert!(harness.has_message_window(of_removed) && harness.has_message_window(of_other));

        harness.send(MailMsg::RemoveAccount(removed));

        assert!(!harness.has_message_window(of_removed), "its mail is gone");
        assert!(harness.has_message_window(of_other));
    });
}
