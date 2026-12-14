//! The account page's OpenPGP group (Phase 7, task 7.3): generate, import,
//! export, sign outgoing and remove, and the passphrase dialogs over them.
//!
//! A passphrase arrives once inside a `FormSecret` and goes straight into the
//! engine command; it is never kept here, in a patch, a log line or an error.
//! A key file is read by Rust and held, redacted, until the import dialog
//! answers. Until the task builds it, an intent answers
//! [`IntentError::NotYet`] and events are noted by name only.

use alcedo_core::{AccountId, PgpAccountState};

use super::{AppState, IntentError, Outcome};
use crate::contract::{AccountPgpDto, PgpAction};

/// What the OpenPGP group keeps between intents.
#[derive(Debug, Default)]
pub(super) struct PgpKeys {}

pub(super) fn act(
    _state: &mut AppState,
    _page: u32,
    _action: PgpAction,
    _out: &mut Outcome,
) -> Result<(), IntentError> {
    Err(IntentError::NotYet {
        what: "the account page's OpenPGP group",
    })
}

/// The group's rows for `account`'s page.
pub(super) fn account_dto(_state: &AppState, _account: AccountId) -> Option<Box<AccountPgpDto>> {
    None
}

/// The engine's word on an account's keys and sign switch.
pub(super) fn state_updated(_state: &mut AppState, _keys: PgpAccountState, _out: &mut Outcome) {}

/// The account's public key is ready to copy. The key itself is not passed on:
/// the clipboard call carries it, and nothing logs it.
pub(super) fn public_key_ready(
    _state: &mut AppState,
    _account: AccountId,
    _fingerprint: String,
    _armored: String,
    _out: &mut Outcome,
) {
}
