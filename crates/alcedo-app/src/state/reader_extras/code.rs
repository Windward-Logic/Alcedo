//! The verification-code box and its Copy (Phase 7, task 7.6).

use alcedo_core::MessageId;

use crate::contract::CodeBoxDto;
use crate::state::{AppState, IntentError, Outcome};

/// Codes copied, by message.
#[derive(Debug, Default)]
pub struct CodeBoxes {}

pub(in crate::state) fn dto(_state: &AppState, _id: MessageId) -> Option<CodeBoxDto> {
    None
}

pub(in crate::state) fn copy(
    _state: &mut AppState,
    _id: MessageId,
    _out: &mut Outcome,
) -> Result<(), IntentError> {
    Err(IntentError::NotYet { what: "Copy code" })
}
