//! "Use key" on a sender's offered OpenPGP key. These drive a real
//! `MailModel` on demo data.

use super::account_move_tests::Harness;
use super::*;

use crate::test_helpers::gtk_test_run;

const SENDER: &str = "sender@example.com";

#[test]
fn use_key_removes_only_that_accounts_offer_of_the_address() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        let model = harness.mail.model();
        let first = model.accounts[0].id;
        let second = model.accounts[1].id;
        let message_of = |account| {
            model
                .envelopes
                .iter()
                .find(|env| env.account_id == account)
                .expect("a demo message")
                .id
        };
        let (of_first, of_second) = (message_of(first), message_of(second));
        drop(model);
        for message_id in [of_first, of_second] {
            harness.send(MailMsg::Sync(SyncEvent::PgpAutocryptOffer {
                message_id,
                email: SENDER.to_string(),
                fingerprint: "aa".to_string(),
                armored: "key".to_string(),
            }));
        }

        harness.send(MailMsg::PgpAcceptPeer {
            account: first,
            email: SENDER.to_string(),
            armored: "key".to_string(),
        });

        let model = harness.mail.model();
        assert!(!model.autocrypt_by_message.contains_key(&of_first));
        assert!(
            model.autocrypt_by_message.contains_key(&of_second),
            "the other account has not accepted the key"
        );
    });
}
