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
//! - **The page's switches are what is sent.** The user's choice is kept as
//!   chosen, and what a message does ([`effective`]) is worked out from it
//!   and from the keys each time it is drawn, saved or sent, so it cannot
//!   disagree with the screen. (GNOME switches Encrypt off for good when a
//!   recipient has no key; here it comes back if that recipient is removed,
//!   and it is shown on again when it does.)
//! - **No silent downgrade:** a Send that turns a typed address into a chip
//!   without a key would switch Encrypt off between the press and the send;
//!   that Send is refused with the note ([`encrypting`]).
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

/// What the message does when it is sent: (sign, encrypt).
pub(super) fn effective(state: &AppState, composer: &Composer) -> (bool, bool) {
    let keys = pgp_keys::account_keys(state, composer.account);
    match readiness(keys, composer) {
        Readiness::NoKey => (false, false),
        Readiness::Ready => (composer.pgp.sign, composer.pgp.encrypt),
        Readiness::Missing(_) => (composer.pgp.sign, false),
    }
}

/// The switches as drawn; `None` while the account has no key.
pub(super) fn dto(state: &AppState, composer: &Composer) -> Option<Box<ComposerPgpDto>> {
    let keys = pgp_keys::account_keys(state, composer.account);
    let readiness = readiness(keys, composer);
    let (sign, encrypt) = effective(state, composer);
    let note = match &readiness {
        Readiness::NoKey => return None,
        Readiness::Ready => None,
        Readiness::Missing(emails) => Some(trf!(
            "Missing public keys for: {recipients}",
            recipients = emails.join(", ")
        )),
    };
    Some(Box::new(ComposerPgpDto {
        sign,
        encrypt,
        can_encrypt: readiness == Readiness::Ready,
        sign_label: tr!("Sign this message"),
        encrypt_label: tr!("Encrypt this message"),
        note,
        // GNOME words only the note; nothing says "this will be signed".
        disclosure: Vec::new(),
    }))
}

/// Whether the message would be encrypted if it were sent now.
pub(super) fn encrypting(state: &AppState, id: u32) -> bool {
    state
        .composing
        .get(id)
        .is_some_and(|composer| effective(state, composer).1)
}

/// The refusal a Send that would lose its encryption gets: the note.
pub(super) fn missing_keys_note(state: &AppState, id: u32) -> Option<String> {
    let composer = state.composing.get(id)?;
    let keys = pgp_keys::account_keys(state, composer.account);
    match readiness(keys, composer) {
        Readiness::Missing(emails) => Some(trf!(
            "Missing public keys for: {recipients}",
            recipients = emails.join(", ")
        )),
        _ => None,
    }
}

/// The page's Sign or Encrypt switch. A stale press (no key now, or
/// Encrypt while a recipient has none: its switch is disabled) is ignored.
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
        (ComposerChange::Encrypt { on }, Readiness::Ready) => composer.pgp.encrypt = *on,
        // No key, or a recipient without one: the switch is disabled.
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
