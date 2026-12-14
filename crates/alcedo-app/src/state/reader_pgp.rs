//! The reader's OpenPGP banner, its details dialog and the Autocrypt offer
//! (Phase 7, task 7.5). The status of each message is in its `LoadedBody`;
//! an offer is kept by message id, with its armoured key, in Rust only.

use alcedo_core::MessageId;

use super::{AppState, IntentError, Outcome};
use crate::contract::{MessageAction, PgpBannerDto};

/// What the banner keeps between intents, by message.
#[derive(Debug, Default)]
pub(super) struct ReaderPgp {}

/// The banner of message `id`: its status, else an offer.
pub(super) fn banner_dto(_state: &AppState, _id: MessageId) -> Option<PgpBannerDto> {
    None
}

/// "Use key", "Show details" and its close, for message `id`.
pub(super) fn act(
    _state: &mut AppState,
    _id: MessageId,
    _action: MessageAction,
    _out: &mut Outcome,
) -> Result<(), IntentError> {
    Err(IntentError::NotYet {
        what: "the reader's OpenPGP banner",
    })
}

/// A message's sender offered a key through Autocrypt. The armoured key is
/// kept by message; the page is only told the address and the fingerprint.
pub(super) fn autocrypt_offer(
    _state: &mut AppState,
    _message: MessageId,
    _email: String,
    _fingerprint: String,
    _armored: String,
    _out: &mut Outcome,
) {
}
