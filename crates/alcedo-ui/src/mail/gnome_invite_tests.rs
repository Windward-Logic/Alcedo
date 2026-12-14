//! The invite banner's buttons after a reply that did not go out. These drive
//! a real `MailModel` on demo data.

use super::account_move_tests::Harness;
use super::compose::new_message_draft;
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
        model.pending_send_draft = Some(new_message_draft(
            account,
            vec!["organizer@example.com".to_string()],
            ComposeFormat::Plain,
            None,
        ));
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
