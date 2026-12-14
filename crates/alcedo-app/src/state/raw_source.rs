//! The "Message Source" dialog (Phase 7, tasks 7.4 and 7.7): View Source,
//! Save to File… and the `/raw/<id>` address the dialog's frame loads. The
//! bytes stay in Rust; the page gets the address only.

use alcedo_core::MessageId;

use super::{AppState, IntentError, Outcome};
use crate::contract::{MessageAction, ReaderOptionDto, SourceViewerDto};

/// What the viewer keeps between intents.
#[derive(Debug, Default)]
pub(super) struct RawSource {}

pub(super) fn act(
    _state: &mut AppState,
    _id: MessageId,
    _action: MessageAction,
    _out: &mut Outcome,
) -> Result<(), IntentError> {
    Err(IntentError::NotYet {
        what: "the message source",
    })
}

/// The viewer open over the main window.
pub(super) fn dto(_state: &AppState) -> Option<Box<SourceViewerDto>> {
    None
}

/// The viewer open over message `id`'s own window.
pub(super) fn window_dto(_state: &AppState, _id: MessageId) -> Option<Box<SourceViewerDto>> {
    None
}

/// The ⋮ menu's items for message `id` (View Source, Save to File…).
pub(super) fn options(_state: &AppState, _id: MessageId) -> Vec<ReaderOptionDto> {
    Vec::new()
}

/// The engine sent the message's raw bytes.
pub(super) fn raw_ready(_state: &mut AppState, _id: MessageId, _raw: Vec<u8>, _out: &mut Outcome) {}
