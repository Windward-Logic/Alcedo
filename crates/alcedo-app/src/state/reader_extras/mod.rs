//! What a message shows beyond its body (Phase 7, task 7.6): Unsubscribe, the
//! verification code and reactions, and the one function that gathers every
//! area's part into [`ReaderExtrasDto`]. Each area keeps its state by message
//! id, never in "the open reader", so a message window has its own.

pub mod code;
pub mod reactions;
pub mod unsubscribe;

use alcedo_core::MessageId;

use super::{AppState, invites, raw_source, reader_pgp};
use crate::contract::ReaderExtrasDto;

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
