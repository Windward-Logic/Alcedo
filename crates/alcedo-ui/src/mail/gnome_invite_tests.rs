//! The invite banner's buttons after a reply that did not go out. These drive
//! a real `MailModel` on demo data.

use super::account_move_tests::Harness;
use super::invite_response::PendingInviteResponse;
use super::*;

use alcedo_core::ParticipationStatus;

use crate::test_helpers::gtk_test_run;

impl Harness {
    /// An invite reply held for Undo, with its banner buttons locked as
    /// `send_invite_response` leaves them.
    fn hold_invite_reply_for_undo(&self, message: MessageId) {
        let mut parts = self.mail.state().get_mut();
        let model = &mut parts.model;
        let account = model.accounts[0].id;
        model.pending_send_draft = Some(ComposeDraft {
            account_id: account,
            to: vec!["organizer@example.com".to_string()],
            cc: Vec::new(),
            bcc: Vec::new(),
            subject: String::new(),
            body_text: String::new(),
            format: ComposeFormat::Plain,
            request_mdn: false,
            tracking_pixel_url: None,
            attachments: Vec::new(),
            inlines: Vec::new(),
            collect_outgoing_contacts: false,
            in_reply_to: None,
            references: None,
            thread_id: None,
            approve_contact_email: None,
            sign: false,
            encrypt: false,
            autocrypt_header: None,
            identity_id: None,
            custom_from: None,
            imap_draft: None,
            reaction_emoji: None,
        });
        model.pending_invite_response = Some(PendingInviteResponse {
            organizer: "Organizer".to_string(),
            message_id: message,
            status: ParticipationStatus::Accepted,
        });
        model.invite_banner(message).mark_rsvp_in_progress();
        model.hold_send_for_undo(30);
    }

    fn invite_buttons_enabled(&self, message: MessageId) -> bool {
        self.mail
            .model()
            .invite_banner(message)
            .rsvp_buttons_enabled()
    }
}

#[test]
fn undoing_an_invite_reply_brings_the_banner_buttons_back() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        let message = harness.mail.model().envelopes[0].id;
        harness.hold_invite_reply_for_undo(message);
        assert!(!harness.invite_buttons_enabled(message));

        harness.send(MailMsg::UndoSend);

        assert!(harness.invite_buttons_enabled(message));
        assert!(
            harness.mail.model().pending_invite_response.is_none(),
            "a later send must not be taken for the reply"
        );
    });
}
