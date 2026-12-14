//! The reader's OpenPGP banner, its details dialog and the Autocrypt offer
//! (Phase 7, task 7.5), as GNOME's `pgp_banner.rs`.
//!
//! - **Words** come from `alcedo_core::pgp_copy::pgp_banner_copy` (decision
//!   7), so the banner says what GNOME says; the page draws them.
//! - **The status** of a message is in its `LoadedBody`; an offer is kept by
//!   message id, with its armoured key, in [`pgp_keys`]. As in GNOME, an
//!   offer on a message with no status of its own is the whole banner
//!   ("{email} shared an OpenPGP key via Autocrypt."); on a message that
//!   has a status the banner is the status with "Use key" beside it.
//! - **Show details** is open per message and drawn by the page as a dialog;
//!   an invalid signature has none (there is no key to describe).

use std::collections::HashSet;

use alcedo_core::MessageId;
use alcedo_core::pgp_copy::{PgpBannerCopy, PgpDetails, pgp_banner_copy};
use alcedo_i18n::{tr, trf};

use super::reader_extras::readers_changed;
use super::{AppState, IntentError, Outcome, pgp_keys};
use crate::contract::{MessageAction, PgpBannerDto, PgpBannerKind, PgpDetailsDto};

/// What the banner keeps between intents, by message.
#[derive(Debug, Default)]
pub(super) struct ReaderPgp {
    /// Messages whose "OpenPGP Details" dialog is open.
    details_open: HashSet<MessageId>,
}

/// The banner of message `id`: its status, else an offer.
pub(super) fn banner_dto(state: &AppState, id: MessageId) -> Option<PgpBannerDto> {
    let reader = state.reader_of(id)?;
    let status = reader.body.as_ref().map(|body| &body.pgp);
    let copy = status.and_then(pgp_banner_copy);
    let offer = pgp_keys::offer_email(state, id);
    let accept_label = offer.map(|_| tr!("Use key"));
    match (copy, offer) {
        (None, None) => None,
        (None, Some(email)) => Some(PgpBannerDto {
            kind: PgpBannerKind::AutocryptOffer,
            title: trf!(
                "{email} shared an OpenPGP key via Autocrypt.",
                email = email
            ),
            is_warning: false,
            details_label: None,
            accept_label,
            details: None,
        }),
        (Some(copy), _) => Some(status_banner(
            copy,
            accept_label,
            state.reader_pgp.details_open.contains(&id),
        )),
    }
}

fn status_banner(
    copy: PgpBannerCopy,
    accept_label: Option<String>,
    details_open: bool,
) -> PgpBannerDto {
    let details_label = copy.details.is_some().then(|| tr!("Show details"));
    PgpBannerDto {
        kind: PgpBannerKind::Status,
        title: copy.title,
        is_warning: copy.warning,
        details_label,
        accept_label,
        details: copy.details.filter(|_| details_open).map(details_dto),
    }
}

fn details_dto(details: PgpDetails) -> PgpDetailsDto {
    PgpDetailsDto {
        title: tr!("OpenPGP Details"),
        verdict_label: tr!("Verdict"),
        verdict: details.verdict.to_string(),
        signer_label: tr!("Signer"),
        signer: details.signer,
        fingerprint_label: tr!("Fingerprint"),
        fingerprint: details.fingerprint,
        close_label: tr!("Close"),
    }
}

/// "Use key", "Show details" and its close, for message `id`.
pub(super) fn act(
    state: &mut AppState,
    id: MessageId,
    action: MessageAction,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    match action {
        MessageAction::AcceptAutocrypt => pgp_keys::accept_autocrypt(state, id, out),
        MessageAction::ShowPgpDetails => show_details(state, id, out)?,
        MessageAction::ClosePgpDetails => {
            if state.reader_pgp.details_open.remove(&id) {
                readers_changed(state, id, out);
            }
        }
        _ => {
            return Err(IntentError::NotYet {
                what: "the reader's OpenPGP banner",
            });
        }
    }
    Ok(())
}

/// Open the details of a message that has some; a stale press (the message
/// is gone, or has nothing to describe) is refused.
fn show_details(state: &mut AppState, id: MessageId, out: &mut Outcome) -> Result<(), IntentError> {
    let has_details = state
        .reader_of(id)
        .and_then(|reader| reader.body.as_ref())
        .and_then(|body| pgp_banner_copy(&body.pgp))
        .is_some_and(|copy| copy.details.is_some());
    if !has_details {
        return Err(IntentError::UnknownMessage);
    }
    // What no reader shows any more is forgotten.
    let mut open = std::mem::take(&mut state.reader_pgp.details_open);
    open.retain(|message| state.reader_of(*message).is_some());
    open.insert(id);
    state.reader_pgp.details_open = open;
    readers_changed(state, id, out);
    Ok(())
}

/// A message's sender offered a key through Autocrypt. The armoured key is
/// kept by message; the page is only told the address.
pub(super) fn autocrypt_offer(
    state: &mut AppState,
    message: MessageId,
    email: String,
    armored: String,
    out: &mut Outcome,
) {
    // Kept with the account's keys (task 7.3, decision 6).
    pgp_keys::keep_autocrypt_offer(state, message, email, armored);
    readers_changed(state, message, out);
}
