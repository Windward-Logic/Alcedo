//! Starting a message while another is being written. These drive a real
//! `MailModel` on demo data.

use super::account_move_tests::{Harness, find_widget, pump};
use super::*;
use crate::composer::{MailtoPrefill, set_mailto_launch, take_mailto_prefill};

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

/// A mail link in a message can name several addresses (`mailto:a@x?to=b@y`);
/// the reader hands them over as one comma list.
#[test]
fn a_mail_link_with_several_addresses_gives_one_recipient_each() {
    gtk_test_run(|| {
        let harness = Harness::launch();

        harness.send(MailMsg::ComposeMailto(
            "alice@example.com, bob@example.com".to_string(),
        ));

        let composer = harness.mail.model().composer.clone();
        assert_eq!(
            composer.to_field.strings(),
            ["alice@example.com", "bob@example.com"]
        );
    });
}

fn a_link_for_carol() -> MailtoPrefill {
    MailtoPrefill {
        to: "carol@example.com".to_string(),
        subject: "From a link".to_string(),
        ..MailtoPrefill::default()
    }
}

/// A message with a subject is open and a `mailto:` launch arrives; returns
/// once the "Discard draft?" question is on screen.
fn launch_a_link_over_a_draft(harness: &Harness) {
    // The parked link is a process-wide slot: start from an empty one.
    let _ = take_mailto_prefill();
    harness.send(MailMsg::Compose);
    harness
        .mail
        .model()
        .composer
        .subject_entry
        .set_text("Lunch");
    set_mailto_launch(a_link_for_carol());
    harness.send(MailMsg::Compose);
}

fn press_in_the_question(harness: &Harness, label: &str) {
    let dialog = harness
        .window
        .visible_dialog()
        .expect("the Discard draft? question is open");
    find_widget::<gtk::Button>(dialog.upcast_ref(), &|button| {
        button.label().is_some_and(|text| text == label)
    })
    .expect("answer button")
    .emit_clicked();
    pump();
}

#[test]
fn a_mailto_launch_over_a_draft_can_be_declined_and_leaves_no_parked_link() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        launch_a_link_over_a_draft(&harness);

        press_in_the_question(&harness, "Keep editing");

        let composer = harness.mail.model().composer.clone();
        assert_eq!(composer.subject_entry.text(), "Lunch");
        assert!(composer.to_field.strings().is_empty());
        assert!(
            take_mailto_prefill().is_none(),
            "the declined link must not reach a later message"
        );
    });
}

#[test]
fn a_mailto_launch_over_a_draft_can_replace_it_with_the_links_message() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        launch_a_link_over_a_draft(&harness);

        press_in_the_question(&harness, "Discard");

        let composer = harness.mail.model().composer.clone();
        assert_eq!(composer.subject_entry.text(), "From a link");
        assert_eq!(composer.to_field.strings(), ["carol@example.com"]);
        assert!(take_mailto_prefill().is_none());
    });
}

#[test]
fn a_mailto_launch_over_an_empty_composer_fills_it_without_asking() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        let _ = take_mailto_prefill();
        harness.send(MailMsg::Compose);
        set_mailto_launch(a_link_for_carol());

        harness.send(MailMsg::Compose);

        assert!(harness.window.visible_dialog().is_none());
        let composer = harness.mail.model().composer.clone();
        assert_eq!(composer.to_field.strings(), ["carol@example.com"]);
    });
}
