//! The header's Unsubscribe button and its question (Phase 7, task 7.6).

use alcedo_core::MessageId;

use crate::contract::UnsubscribeDto;
use crate::state::{AppState, IntentError, Outcome};

/// Which messages are being unsubscribed from, or were.
#[derive(Debug, Default)]
pub struct Unsubscribing {}

pub(in crate::state) fn dto(_state: &AppState, _id: MessageId) -> UnsubscribeDto {
    UnsubscribeDto::default()
}

pub(in crate::state) fn act(
    _state: &mut AppState,
    _id: MessageId,
    _out: &mut Outcome,
) -> Result<(), IntentError> {
    Err(IntentError::NotYet {
        what: "Unsubscribe",
    })
}

/// The engine's word on a one-click unsubscribe.
pub(in crate::state) fn finished(
    _state: &mut AppState,
    _id: MessageId,
    _ok: bool,
    _message: String,
    _out: &mut Outcome,
) {
}
