//! Starting a message while another is being written. These drive a real
//! `MailModel` on demo data.

use super::account_move_tests::Harness;
use super::*;

use crate::test_helpers::gtk_test_run;

#[test]
fn write_to_over_an_open_draft_keeps_the_draft_and_adds_the_address() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        harness.send(MailMsg::Compose);
        let composer = harness.mail.model().composer.clone();
        composer
            .to_field
            .set_from_strings(&["bob@example.com".to_string()]);
        composer.subject_entry.set_text("Lunch");

        harness.send(MailMsg::ComposeMailto("carol@example.com".to_string()));

        assert_eq!(composer.subject_entry.text(), "Lunch");
        assert_eq!(
            composer.to_field.strings(),
            ["bob@example.com", "carol@example.com"]
        );
    });
}
