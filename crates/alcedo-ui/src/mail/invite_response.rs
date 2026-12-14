//! Build and send calendar invite RSVP (METHOD:REPLY) messages. The reply
//! itself is the shared rule `alcedo_app::invite_reply`.

use super::MailModel;
use crate::extension::CalendarInvite;
use crate::meeting_rsvp::add_to_calendar_with_extension;
use alcedo_app::invite_reply::{InviteReplyFacts, build_invite_reply};
use alcedo_core::{ParticipationStatus, build_ics};
use alcedo_i18n::tr;

/// An RSVP reply waiting for its send to finish.
#[derive(Clone, Debug)]
pub(super) struct PendingInviteResponse {
    /// Organizer name (or address) for the "Response sent" toast.
    pub(super) organizer: String,
    pub(super) message_id: alcedo_core::MessageId,
    pub(super) status: ParticipationStatus,
}

#[derive(Clone, Debug)]
pub struct InviteResponsePayload {
    pub message_id: alcedo_core::MessageId,
    pub status: ParticipationStatus,
    pub ics: String,
}

impl MailModel {
    pub(super) fn send_invite_response(&mut self, payload: InviteResponsePayload) {
        if self.send_in_flight.get() {
            self.toasts.add_toast(crate::toast::plain(&tr!(
                "Wait until the current message finishes sending."
            )));
            return;
        }
        let InviteResponsePayload {
            message_id,
            status,
            ics,
        } = payload;
        let Some(envelope) = self.envelope_for(message_id).cloned() else {
            self.toasts.add_toast(crate::toast::plain(&tr!(
                "Couldn't send a response to this invitation"
            )));
            return;
        };
        let Some(account) = self
            .accounts
            .iter()
            .find(|a| a.id == envelope.account_id)
            .cloned()
        else {
            self.toasts.add_toast(crate::toast::plain(&tr!(
                "Couldn't send a response to this invitation"
            )));
            return;
        };
        let (in_reply_to, references) = self.threading_for_reply(message_id);
        let reply = {
            let planner = self.reply_planner_for(&envelope);
            let identities = self
                .identities
                .get(&envelope.account_id)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            build_invite_reply(InviteReplyFacts {
                envelope: &envelope,
                account: &account,
                identities,
                planner: &planner,
                ics: ics.as_bytes(),
                status,
                in_reply_to,
                references,
            })
        };
        let reply = match reply {
            Ok(reply) => reply,
            Err(err) => {
                self.toasts
                    .add_toast(crate::toast::plain(&err.user_message()));
                return;
            }
        };
        if matches!(
            status,
            ParticipationStatus::Accepted | ParticipationStatus::Tentative
        ) {
            let mut combined_ics = String::new();
            for d in &reply.answered {
                combined_ics.push_str(&build_ics(d));
            }
            let invite = CalendarInvite {
                drafts: reply.answered,
                ics: combined_ics,
                sha256: String::new(),
                filename: String::new(),
            };
            let banner = self.invite_banner(message_id);
            let anchor = banner.calendar_destination_anchor();
            if !add_to_calendar_with_extension(&anchor, &invite) {
                banner.open_invitation_file();
            }
        }
        self.invite_banner(message_id).mark_rsvp_in_progress();

        self.pending_invite_response = Some(PendingInviteResponse {
            organizer: reply.organizer,
            message_id,
            status,
        });
        if !self.queue_outgoing_send(reply.draft, None) {
            self.invite_response_not_sent();
        }
    }

    /// The reply did not go (refused, failed or taken back with Undo): forget
    /// it, so a later send is not taken for it, and let the banner's buttons be
    /// pressed again. The desktop app does the same (`invites::reply_not_sent`).
    pub(super) fn invite_response_not_sent(&mut self) {
        if let Some(response) = self.pending_invite_response.take() {
            self.invite_banner(response.message_id).mark_rsvp_idle();
        }
    }

    pub(super) fn invite_banner(
        &self,
        message_id: alcedo_core::MessageId,
    ) -> &crate::meeting_invite::MeetingBanner {
        if self.selected == Some(message_id) {
            &self.reader.meeting_banner
        } else if let Some(window) = self.message_windows.get(&message_id) {
            &window.reader.meeting_banner
        } else {
            &self.reader.meeting_banner
        }
    }
}
