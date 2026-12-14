//! What a message shows beyond its body (Phase 7): Unsubscribe, the
//! verification code and reactions, and the one function that gathers every
//! area's part into [`ReaderExtrasDto`]. Each area keeps its state by message
//! id, never in "the open reader", so a message window has its own.

pub mod code;
pub mod reactions;
pub mod unsubscribe;

use alcedo_core::{Envelope, MessageId};
use chrono::{DateTime, FixedOffset};

use super::reader::ReaderSlot;
use super::{AppState, Outcome, invites, raw_source, reader_pgp};
use crate::contract::ReaderExtrasDto;
use crate::mail_document::MailBody;

/// Each area's share of the state, owned by [`AppState`].
#[derive(Debug, Default)]
#[allow(dead_code, reason = "each area reads its part once task 7.6 builds it")]
pub(super) struct ReaderExtras {
    pub unsubscribe: unsubscribe::Unsubscribing,
    pub code: code::CodeBoxes,
    pub reactions: reactions::Reactions,
}

/// Everything the reader of message `id` shows besides the body.
pub(super) fn extras_dto(state: &AppState, id: MessageId) -> ReaderExtrasDto {
    ReaderExtrasDto {
        pgp: reader_pgp::banner_dto(state, id),
        invite: invites::banner_dto(state, id),
        code: code::dto(state, id),
        reactions: reactions::dto(state, id),
        unsubscribe: unsubscribe::dto(state, id),
        options: raw_source::options(state, id),
    }
}

/// The body of message `id` arrived for a reader that shows it. The areas
/// note what they need from the mail as it came, and the body the reader
/// keeps is returned (a reaction's has its original added).
pub(in crate::state) fn body_arrived(
    state: &mut AppState,
    id: MessageId,
    mail: MailBody,
    out: &mut Outcome,
) -> MailBody {
    code::detect(state, id, &mail);
    reactions::compose_body(state, id, mail, out)
}

/// A body arrived for message `id`, whether or not a reader shows it: a
/// reaction waiting for the message it points at takes it.
pub(in crate::state) fn any_body_arrived(
    state: &mut AppState,
    id: MessageId,
    html: &str,
    text: &str,
    out: &mut Outcome,
) {
    reactions::target_body_arrived(state, id, html, text, out);
}

/// The envelope of `id` as a reader shows it: the list's row, else the one a
/// message window kept.
pub(super) fn envelope_of_message(state: &AppState, id: MessageId) -> Option<&Envelope> {
    state.list.find(id).or_else(|| {
        state
            .window_readers
            .get(&id)
            .and_then(|reader| reader.pinned.as_ref())
    })
}

/// The time of the call being handled, in the user's zone (the state reads
/// no clock of its own).
pub(super) fn now(state: &AppState) -> DateTime<FixedOffset> {
    state.utc_now().with_timezone(&state.zone)
}

/// Tell the page every reader that shows `id` changed.
pub(super) fn readers_changed(state: &AppState, id: MessageId, out: &mut Outcome) {
    let now = now(state);
    if state.reader.as_ref().is_some_and(|reader| reader.id == id) {
        state.patch_slot(ReaderSlot::Main, &now, out);
    }
    if state.window_readers.contains_key(&id) {
        state.patch_slot(ReaderSlot::Window(id), &now, out);
    }
}
