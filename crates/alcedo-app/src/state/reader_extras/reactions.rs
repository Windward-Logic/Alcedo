//! Reaction chips, the react button and a reaction mail's original (Phase 7,
//! task 7.6). The original's HTML is prepared by the mail sanitiser like any
//! body and served at `/msg/<id>`; this area keeps its address only.

use alcedo_core::{MessageId, ReactionPerson};

use crate::contract::ReactionsDto;
use crate::state::{AppState, IntentError, Outcome};

/// What reactions each message has, and which reaction mails are known.
#[derive(Debug, Default)]
pub struct Reactions {}

pub(in crate::state) fn dto(_state: &AppState, _id: MessageId) -> ReactionsDto {
    ReactionsDto::default()
}

pub(in crate::state) fn react(
    _state: &mut AppState,
    _id: MessageId,
    _emoji: String,
    _out: &mut Outcome,
) -> Result<(), IntentError> {
    Err(IntentError::NotYet { what: "reactions" })
}

/// The engine listed who reacted to `target`.
pub(in crate::state) fn loaded(
    _state: &mut AppState,
    _target: MessageId,
    _people: Vec<ReactionPerson>,
    _out: &mut Outcome,
) {
}

/// A reaction mail that arrived, as the engine reported it.
#[derive(Debug)]
#[allow(dead_code, reason = "task 7.6 reads it")]
pub struct ReactionArrived {
    pub reaction: MessageId,
    pub target: Option<MessageId>,
    pub emoji: String,
    pub from_name: String,
    pub subject: String,
    /// The engine asks for a notification when the window is not attended.
    pub notify: bool,
}

/// A reaction mail arrived. GNOME skips the new-mail notification for it and
/// notifies "{name} reacted {emoji}" instead; the order of the two events is
/// pinned by task 7.6.
pub(in crate::state) fn received(
    _state: &mut AppState,
    _arrived: ReactionArrived,
    _out: &mut Outcome,
) {
}

/// The engine found the message a reaction points at.
pub(in crate::state) fn original_ready(
    _state: &mut AppState,
    _reaction: MessageId,
    _target: MessageId,
    _subject: String,
    _text: String,
    _html: String,
    _out: &mut Outcome,
) {
}
