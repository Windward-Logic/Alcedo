//! The composer's Sign and Encrypt switches (Phase 7, task 7.5), as GNOME's
//! `composer.rs` `refresh_pgp_disclosure` and `bind_composer_from_choice`.
//!
//! - **Shown only when the From account has its own key.** Without one both
//!   are off and not drawn.
//! - **Sign starts from the account's "Sign outgoing mail"**, when a message
//!   starts or moves to another account (it never turns Sign off).
//! - **Encrypt works only when every recipient has a public key** (decision
//!   8, `recipient_encrypt_ready`); otherwise it is off and the note says
//!   "Missing public keys for: …".
//! - **What the user chose stays chosen.** Encrypt can only be turned on while
//!   every recipient has a key, but a recipient added afterwards does not
//!   switch it off behind the user's back (GNOME does, and a Send pressed in
//!   the same moment then goes out in the clear): the switch stays on, the
//!   note says who has no key, and **Send is refused** until the user adds
//!   the key, removes the recipient or turns Encrypt off ([`send_refusal`]).
//!   The recipients are checked at Send, after what was typed became chips.
//! - Drafts keep both flags, as GNOME's `draft.sign`.
//!
//! Nothing here touches a key or a passphrase: the state holds only the
//! public facts the engine reports ([`PgpAccountState`]).

use alcedo_core::{AccountId, EncryptReadiness, PgpAccountState, recipient_encrypt_ready};
use alcedo_i18n::{tr, trf};

use super::composing::Composer;
use super::{AppState, IntentError, Outcome, composing, pgp_keys};
use crate::contract::{ComposerChange, ComposerPgpDto};

/// What the user chose on the two switches of one message.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct PgpChoice {
    pub sign: bool,
    pub encrypt: bool,
}

/// What the account's keys allow a message to do.
#[derive(Debug, PartialEq, Eq)]
enum Readiness {
    /// The account has no key of its own: no switches.
    NoKey,
    Ready,
    /// These recipients have no public key.
    Missing(Vec<String>),
}

fn readiness(keys: Option<&PgpAccountState>, composer: &Composer) -> Readiness {
    let Some(keys) = keys.filter(|keys| keys.own.is_some()) else {
        return Readiness::NoKey;
    };
    match recipient_encrypt_ready(&composer.recipient_texts(), &keys.peers, true) {
        EncryptReadiness::Ready => Readiness::Ready,
        EncryptReadiness::Missing(emails) => Readiness::Missing(emails),
        EncryptReadiness::MissingOwn => Readiness::NoKey,
    }
}

/// The switches of a message that starts from `account`.
pub(super) fn starting(state: &AppState, account: AccountId) -> PgpChoice {
    PgpChoice {
        sign: signs_by_default(state, account),
        encrypt: false,
    }
}

/// The account has a key and signs everything it sends (GNOME's
/// `bind_composer_from_choice` turns Sign on then, and never off).
pub(super) fn signs_by_default(state: &AppState, account: AccountId) -> bool {
    pgp_keys::account_keys(state, account)
        .is_some_and(|keys| keys.own.is_some() && keys.sign_outgoing)
}

/// What the message does when it is sent: (sign, encrypt). Without a key of
/// its own nothing is signed or encrypted; a missing recipient key is not
/// taken as "no encryption" here but refused at Send ([`send_refusal`]).
pub(super) fn effective(state: &AppState, composer: &Composer) -> (bool, bool) {
    let has_key =
        pgp_keys::account_keys(state, composer.account).is_some_and(|keys| keys.own.is_some());
    (
        has_key && composer.pgp.sign,
        has_key && composer.pgp.encrypt,
    )
}

/// The switches as drawn; `None` while the account has no key.
pub(super) fn dto(state: &AppState, composer: &Composer) -> Option<Box<ComposerPgpDto>> {
    let keys = pgp_keys::account_keys(state, composer.account);
    let readiness = readiness(keys, composer);
    let (sign, encrypt) = effective(state, composer);
    let note = match &readiness {
        Readiness::NoKey => return None,
        Readiness::Ready => None,
        Readiness::Missing(emails) => Some(missing_note(emails)),
    };
    Some(Box::new(ComposerPgpDto {
        sign,
        encrypt,
        // Left on while it is on, so the user can turn it off again.
        can_encrypt: readiness == Readiness::Ready || composer.pgp.encrypt,
        sign_label: tr!("Sign this message"),
        encrypt_label: tr!("Encrypt this message"),
        note,
        // GNOME words only the note; nothing says "this will be signed".
        disclosure: Vec::new(),
    }))
}

/// Why a message set to be encrypted cannot go now: the recipients with no
/// public key, in the words of the note.
pub(super) fn send_refusal(state: &AppState, composer: &Composer) -> Option<String> {
    if !composer.pgp.encrypt {
        return None;
    }
    match readiness(pgp_keys::account_keys(state, composer.account), composer) {
        Readiness::Missing(emails) => Some(missing_note(&emails)),
        Readiness::NoKey | Readiness::Ready => None,
    }
}

fn missing_note(emails: &[String]) -> String {
    trf!(
        "Missing public keys for: {recipients}",
        recipients = emails.join(", ")
    )
}

/// The page's Sign or Encrypt switch. A stale press (no key now, or turning
/// Encrypt on while a recipient has no key: its switch is disabled) is
/// ignored; turning Encrypt off always works.
pub(super) fn set(
    state: &mut AppState,
    id: u32,
    change: &ComposerChange,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let ready = {
        let composer = state
            .composing
            .get(id)
            .ok_or(IntentError::UnknownComposer)?;
        readiness(pgp_keys::account_keys(state, composer.account), composer)
    };
    let composer = composing::known(state, id)?;
    match (change, ready) {
        (ComposerChange::Sign { on }, Readiness::Ready | Readiness::Missing(_)) => {
            composer.pgp.sign = *on;
        }
        (ComposerChange::Encrypt { on: true }, Readiness::Ready)
        | (ComposerChange::Encrypt { on: false }, Readiness::Ready | Readiness::Missing(_)) => {
            composer.pgp.encrypt = matches!(change, ComposerChange::Encrypt { on: true });
        }
        // No key, or Encrypt on for a recipient without one: disabled.
        _ => {}
    }
    composing::patch(state, id, out);
    composing::changed(state, id, out);
    Ok(())
}

/// The engine reported `account`'s keys: its messages are drawn again, and
/// saved, since what they would do may have changed.
pub(super) fn keys_changed(state: &AppState, account: AccountId, out: &mut Outcome) {
    let ids: Vec<u32> = state
        .composing
        .all()
        .filter(|composer| composer.account == account)
        .map(|composer| composer.id)
        .collect();
    for id in ids {
        composing::patch(state, id, out);
    }
}
