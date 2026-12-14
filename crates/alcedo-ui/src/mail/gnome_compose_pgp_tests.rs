//! The Sign and Encrypt switches of a message that starts from an account with
//! a key. These drive a real `MailModel` on demo data.

use super::account_move_tests::{Harness, pump};
use super::*;

use alcedo_core::{PgpAccountState, PgpKeySource, PgpPeerInfo};

use crate::test_helpers::gtk_test_run;

/// An account with a key of its own and one known peer, as the engine reports
/// it.
fn pgp_state_with_a_key(account: AccountId) -> PgpAccountState {
    let info = |email: &str, source| PgpPeerInfo {
        email: email.to_string(),
        fingerprint: "aa".repeat(20),
        source,
        armored: None,
    };
    PgpAccountState {
        account_id: account,
        sign_outgoing: false,
        own: Some(info("alice@example.com", PgpKeySource::Own)),
        peers: vec![info("jordan@example.com", PgpKeySource::Import)],
    }
}

impl Harness {
    /// The first account gets a key (and signs by default, if asked) the way
    /// the engine reports it, after the window started.
    fn give_first_account_a_key(&self, sign_outgoing: bool) -> AccountId {
        let account = self.mail.model().accounts[0].id;
        let mut state = pgp_state_with_a_key(account);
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
fn a_mailto_launch_keeps_its_fields_in_the_new_message() {
    use crate::composer::{MailtoPrefill, set_mailto_launch, take_mailto_prefill};

    gtk_test_run(|| {
        let harness = Harness::launch();
        // What a `mailto:` launched from another program parks for the composer.
        set_mailto_launch(MailtoPrefill {
            to: "carol@example.com, dan@example.com".to_string(),
            cc: "erin@example.com".to_string(),
            bcc: String::new(),
            subject: "Lunch".to_string(),
            body: "See you at noon.".to_string(),
        });
        harness.new_message_like_the_app();
        let composer = harness.mail.model().composer.clone();
        let parked = take_mailto_prefill();

        assert_eq!(
            composer.to_field.strings(),
            ["carol@example.com", "dan@example.com"]
        );
        assert_eq!(composer.cc_field.strings(), ["erin@example.com"]);
        assert_eq!(composer.subject_entry.text(), "Lunch");
        assert!(
            composer
                .toolbar
                .body_text_for_send(&composer.body_view)
                .starts_with("See you at noon."),
        );
        assert!(parked.is_none(), "the link's fields are used up");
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

const NO_KEY_NOTE: &str = "Add an OpenPGP key to encrypt messages.";

#[test]
fn encrypt_stays_on_and_send_is_refused_when_from_moves_to_an_account_without_a_key() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        harness.give_first_account_a_key(false);
        harness.new_message_like_the_app();
        let composer = harness.mail.model().composer.clone();
        composer
            .to_field
            .set_from_strings(&["jordan@example.com".into()]);
        composer.press_encrypt(true);

        // The user picks the second account (the demo gives it no key).
        composer.account_dropdown.set_selected(1);
        pump();

        let (_, _, encrypt) = harness.switches();
        assert!(
            encrypt,
            "Encrypt is not switched off behind the user's back"
        );
        assert_eq!(
            crate::composer::ready_to_send(&composer)
                .unwrap_err()
                .to_string(),
            NO_KEY_NOTE
        );
        composer.press_encrypt(false);
        assert!(crate::composer::ready_to_send(&composer).is_ok());
    });
}

#[test]
fn encrypt_stays_on_and_send_is_refused_for_a_recipient_without_a_key() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        harness.give_first_account_a_key(false);
        harness.new_message_like_the_app();
        let composer = harness.mail.model().composer.clone();
        composer.press_encrypt(true);

        composer
            .to_field
            .set_from_strings(&["zed@example.com".into()]);
        pump();

        let (_, _, encrypt) = harness.switches();
        assert!(
            encrypt,
            "Encrypt is not switched off behind the user's back"
        );
        assert_eq!(
            crate::composer::ready_to_send(&composer)
                .unwrap_err()
                .to_string(),
            "Missing public keys for: zed@example.com"
        );
    });
}

impl Harness {
    /// Pops the inline message out into a window, as the toolbar does, and
    /// returns what the window's Sign and Encrypt switches show.
    fn pop_out_and_read_switches(&self) -> (bool, bool, bool) {
        let draft = crate::composer::compose_draft_from_widgets(&self.mail.model().composer);
        self.send(MailMsg::PopOutComposerWithDraft(draft));
        let model = self.mail.model();
        let window = model
            .composer_windows
            .values()
            .next()
            .expect("a message window is open");
        window.widgets.pgp_switches()
    }
}

#[test]
fn a_message_window_shows_the_switches_when_the_account_has_a_key() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        harness.give_first_account_a_key(false);
        harness.new_message_like_the_app();
        let (shown, _, _) = harness.pop_out_and_read_switches();
        assert!(shown, "Sign and Encrypt are drawn in the window too");
    });
}

#[test]
fn a_popped_out_draft_keeps_its_own_sign_choice() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        harness.give_first_account_a_key(true);
        harness.new_message_like_the_app();
        let composer = harness.mail.model().composer.clone();
        composer.set_sign_toggle_active(false);
        let (_, sign, _) = harness.pop_out_and_read_switches();
        assert!(!sign, "the user turned Sign off; the window keeps that");
    });
}

#[test]
fn a_popped_out_signed_draft_stays_signed() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        harness.give_first_account_a_key(false);
        harness.new_message_like_the_app();
        let composer = harness.mail.model().composer.clone();
        composer.set_sign_toggle_active(true);
        let (_, sign, _) = harness.pop_out_and_read_switches();
        assert!(sign, "the user turned Sign on; the window keeps that");
    });
}
