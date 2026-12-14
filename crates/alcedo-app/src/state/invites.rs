//! Meeting invites in the reader (Phase 7, tasks 7.4 and 7.7): the banner,
//! the replies and Add to calendar. The rules (who the reply goes to, its
//! text) are `alcedo-app`'s `invite_reply` and `invite_banner`, shared with
//! GNOME. Descriptions are plain text in the DTO.

use alcedo_core::MessageId;

use super::{AppState, IntentError, Outcome};
use crate::contract::{InviteBannerDto, MessageAction};

/// What the banners keep between intents, by message.
#[derive(Debug, Default)]
pub(super) struct Invites {}

pub(super) fn banner_dto(_state: &AppState, _id: MessageId) -> Option<InviteBannerDto> {
    None
}

pub(super) fn act(
    _state: &mut AppState,
    _id: MessageId,
    _action: MessageAction,
    _out: &mut Outcome,
) -> Result<(), IntentError> {
    Err(IntentError::NotYet {
        what: "meeting invites",
    })
}
