//! Where each [`MessageAction`] goes: one line per action to the area that
//! owns it, so a task changes its own file and this one by nothing.

use chrono::{DateTime, TimeZone};

use alcedo_core::MessageId;

use super::reader_extras::{code, reactions, unsubscribe};
use super::{AppState, IntentError, Outcome, invites, message_windows, raw_source, reader_pgp};
use crate::contract::MessageAction;

pub(super) fn act<Tz: TimeZone>(
    state: &mut AppState,
    id: MessageId,
    action: MessageAction,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    match action {
        MessageAction::Unsubscribe => unsubscribe::act(state, id, out),
        MessageAction::CopyCode => code::copy(state, id, out),
        MessageAction::React { emoji } => reactions::react(state, id, emoji, out),
        MessageAction::InviteReply { .. }
        | MessageAction::ChangeInviteReply
        | MessageAction::AddToCalendar => invites::act(state, id, action, out),
        MessageAction::ViewSource | MessageAction::SaveSource | MessageAction::CloseSource => {
            raw_source::act(state, id, action, out)
        }
        MessageAction::OpenWindow
        | MessageAction::CloseWindow
        | MessageAction::Compose
        | MessageAction::Reply { .. }
        | MessageAction::Forward => message_windows::act(state, id, action, now, out),
        MessageAction::AcceptAutocrypt
        | MessageAction::ShowPgpDetails
        | MessageAction::ClosePgpDetails => reader_pgp::act(state, id, action, out),
    }
}
