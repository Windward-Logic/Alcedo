//! Browser sign-in as the screen sees it: a new account from the add-account
//! dialog, or an account the engine knows signed in again. The state's owner
//! runs the provider's flow ([`Effect::StartSignIn`]), stops it
//! ([`Effect::CancelSignIn`]) and hands back how it ended through
//! [`AppState::sign_in_finished`]. The tokens go from that call into the
//! engine command and nowhere else: no patch, snapshot or effect holds them.
//!
//! **One per place** ([`SignInPlace`]). GNOME keeps one flag per place (the
//! add-account dialog's `submitting`, the account page's `oauth_in_flight`,
//! the offline banner's `oauth_reauth_in_flight`), so a sign-in waiting in
//! the browser in one place blocks none of the others. A second one in the
//! same place is not started and the first runs on: the banner's button
//! does nothing then, as GNOME's; the dialog and the page say "A browser
//! sign-in is already running".
//!
//! **Numbers.** Each sign-in gets the next number. A cancelled one may still
//! report its end (the stop and the end can cross); an end whose number is
//! no running sign-in's changes nothing.

use std::collections::{BTreeMap, BTreeSet};

use alcedo_core::{AccountDraft, AccountId, AuthMethod, OAuthProvider, OAuthTokens, UiCommand};
use alcedo_i18n::tr;

use super::{
    AppState, Effect, IntentError, Outcome, account_page, adding_account, auth_banner, notices,
    preferences,
};
use crate::account_drafts::{account_identity, oauth_account_draft, sign_in_again_update};
use crate::account_validation::validation_text;
use crate::contract::{PatchKind, SignInDto, SignInPlace, SignInProvider, SignInStateDto};

/// Why a browser sign-in gave no tokens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInFailure {
    /// The flow ended with this text to show (the provider refused, no
    /// client is set up, the five minutes ran out).
    Refused(String),
    /// The flow stopped without an answer.
    Interrupted,
}

/// The browser sign-ins of the screen, one per place. Owned by [`AppState`].
#[derive(Default)]
pub(super) struct SignIns {
    /// Number of the last sign-in started, in any place.
    last: u32,
    running: BTreeMap<SignInPlace, Running>,
    /// What the screen shows of each place: its running sign-in, or how its
    /// last one ended, until another starts there or it is put away.
    shown: BTreeMap<SignInPlace, SignInDto>,
}

struct Running {
    id: u32,
    purpose: Purpose,
}

enum Purpose {
    /// The add-account dialog's: this draft gets the tokens.
    NewAccount(Box<AccountDraft>),
    /// An account signed in again: an update with the new tokens.
    Again(AccountId),
}

impl AppState {
    /// The browser sign-in `sign_in` ended with `result`: a new account is
    /// added, an account gets its new tokens, or the screen says why not.
    pub fn sign_in_finished(
        &mut self,
        sign_in: u32,
        result: Result<OAuthTokens, SignInFailure>,
    ) -> Outcome {
        let mut out = self.sign_in_ended(sign_in, result);
        auth_banner::refresh(self, &mut out);
        out
    }

    fn sign_in_ended(
        &mut self,
        sign_in: u32,
        result: Result<OAuthTokens, SignInFailure>,
    ) -> Outcome {
        let mut out = Outcome::default();
        let Some(place) = place_of(self, sign_in) else {
            return out;
        };
        let Some(running) = self.sign_ins.running.remove(&place) else {
            return out;
        };
        let (account, ended) = match running.purpose {
            Purpose::NewAccount(draft) => {
                let email = draft.email.clone();
                let ended = add_account(*draft, result, &mut out);
                // The add-account dialog shows how its own sign-in ended.
                let in_dialog = match &ended {
                    SignInStateDto::Failed { message } => Err(message.clone()),
                    _ => Ok(email),
                };
                if adding_account::sign_in_ended(self, sign_in, in_dialog, &mut out) {
                    show(self, place, None, &mut out);
                    return out;
                }
                (None, ended)
            }
            // The account page's "Sign in again" ends on its page.
            Purpose::Again(_) if account_page::owns_sign_in(self, sign_in) => {
                account_page::sign_in_ended(self, sign_in, result, &mut out);
                show(self, place, None, &mut out);
                preferences::refresh(self, &mut out);
                return out;
            }
            // The sign-in banner's: how it failed is a toast (GNOME's
            // `OAuthReauthFailed`).
            Purpose::Again(account) => {
                let Some(ended) = sign_in_again(self, account, result, &mut out) else {
                    show(self, place, None, &mut out);
                    return out;
                };
                if let SignInStateDto::Failed { message } = &ended {
                    tracing::info!(account = ?account, "sign-in banner: signing in again failed");
                    notices::say(self, message.clone(), &mut out);
                }
                (Some(account), ended)
            }
        };
        let ended = SignInDto {
            place,
            account,
            state: ended,
        };
        show(self, place, Some(ended), &mut out);
        out
    }

    /// Every place's sign-in on screen, in place order.
    pub(super) fn sign_ins_dto(&self) -> Vec<SignInDto> {
        self.sign_ins.shown.values().cloned().collect()
    }
}

/// `Intent::SignIn`: GNOME's checks before the browser (the address belongs
/// to this provider and is an address), then the flow, in the add-account
/// place. One already running there: the main window says so.
pub(super) fn start(
    state: &mut AppState,
    provider: SignInProvider,
    email: &str,
    name: &str,
    out: &mut Outcome,
) {
    if is_running_at(state, SignInPlace::AddAccount) {
        notices::say(state, already_running(), out);
        return;
    }
    let provider = OAuthProvider::from(provider);
    match new_account_draft(provider, email, name) {
        Ok(draft) => {
            begin_new_account(state, provider, draft, out);
        }
        Err(message) => refuse(state, message, out),
    }
}

/// The new account a browser sign-in of `email` with `provider` is for,
/// named `name`, after GNOME's add-dialog checks before the browser. The
/// refusal is core's fixed English text.
pub(super) fn new_account_draft(
    provider: OAuthProvider,
    email: &str,
    name: &str,
) -> Result<AccountDraft, &'static str> {
    let mut draft = oauth_account_draft(provider, email)?;
    (draft.display_name, draft.username) = account_identity(name, "", &draft.email);
    draft.validate_oauth_email()?;
    Ok(draft)
}

/// Run the browser sign-in that gives `draft` its tokens, in the
/// add-account place. Returns its number; `None` when one runs there already
/// (the caller says so where it shows).
pub(super) fn begin_new_account(
    state: &mut AppState,
    provider: OAuthProvider,
    draft: AccountDraft,
    out: &mut Outcome,
) -> Option<u32> {
    if is_running_at(state, SignInPlace::AddAccount) {
        return None;
    }
    let email = draft.email.clone();
    let purpose = Purpose::NewAccount(Box::new(draft));
    Some(begin(
        state,
        SignInPlace::AddAccount,
        provider,
        email,
        purpose,
        out,
    ))
}

/// Sign `account` in again with its own provider and address, in `place`
/// (the banner or the account page). Returns the sign-in's number; `None`
/// when one runs in that place already (the caller decides what to say).
pub(super) fn start_again(
    state: &mut AppState,
    place: SignInPlace,
    account: AccountId,
    out: &mut Outcome,
) -> Result<Option<u32>, IntentError> {
    let account = state
        .accounts
        .iter()
        .find(|known| known.id == account)
        .ok_or(IntentError::UnknownAccount)?;
    let AuthMethod::OAuth2 { provider } = account.auth else {
        return Err(IntentError::NotBrowserSignIn);
    };
    let (id, email) = (account.id, account.email.clone());
    if is_running_at(state, place) {
        return Ok(None);
    }
    Ok(Some(begin(
        state,
        place,
        provider,
        email,
        Purpose::Again(id),
        out,
    )))
}

/// `Intent::CancelSignIn`: stop the sign-in running in `place`, or put away
/// how the last one there ended. The other places' run on.
pub(super) fn cancel(state: &mut AppState, place: SignInPlace, out: &mut Outcome) {
    if let Some(running) = state.sign_ins.running.remove(&place) {
        tracing::info!(sign_in = running.id, ?place, "browser sign-in cancelled");
        out.effects.push(Effect::CancelSignIn {
            sign_in: running.id,
        });
    }
    show(state, place, None, out);
}

/// Stop the sign-in `sign_in` if it still runs (the add-account dialog or
/// the account page that started it closed).
pub(super) fn stop(state: &mut AppState, sign_in: u32, out: &mut Outcome) {
    if let Some(place) = place_of(state, sign_in) {
        cancel(state, place, out);
    }
}

/// `account` was removed: its sign-in again stops (in a real run its local
/// listener closes at once, rather than waiting out its five minutes), and
/// how one ended for it goes from the screen. GNOME lets the flow run on.
pub(super) fn account_removed(state: &mut AppState, account: AccountId, out: &mut Outcome) {
    let places: BTreeSet<SignInPlace> = state
        .sign_ins
        .running
        .iter()
        .filter(|(_, running)| matches!(running.purpose, Purpose::Again(id) if id == account))
        .map(|(place, _)| *place)
        .chain(
            state
                .sign_ins
                .shown
                .iter()
                .filter(|(_, shown)| shown.account == Some(account))
                .map(|(place, _)| *place),
        )
        .collect();
    for place in places {
        if state.sign_ins.running.contains_key(&place) {
            tracing::info!(account = ?account, ?place, "account removed: its sign-in stops");
        }
        cancel(state, place, out);
    }
}

/// Whether a browser sign-in runs in `place`.
pub(super) fn is_running_at(state: &AppState, place: SignInPlace) -> bool {
    state.sign_ins.running.contains_key(&place)
}

/// What a refused second sign-in in one place says.
pub(super) fn already_running() -> String {
    tr!("A browser sign-in is already running")
}

/// The place whose running sign-in is `sign_in`.
fn place_of(state: &AppState, sign_in: u32) -> Option<SignInPlace> {
    state
        .sign_ins
        .running
        .iter()
        .find(|(_, running)| running.id == sign_in)
        .map(|(place, _)| *place)
}

fn begin(
    state: &mut AppState,
    place: SignInPlace,
    provider: OAuthProvider,
    email: String,
    purpose: Purpose,
    out: &mut Outcome,
) -> u32 {
    let sign_ins = &mut state.sign_ins;
    sign_ins.last = sign_ins.last.wrapping_add(1);
    let id = sign_ins.last;
    let account = match &purpose {
        Purpose::Again(account) => Some(*account),
        Purpose::NewAccount(_) => None,
    };
    sign_ins.running.insert(place, Running { id, purpose });
    tracing::info!(sign_in = id, ?place, "browser sign-in starts");
    out.effects.push(Effect::StartSignIn {
        sign_in: id,
        place,
        provider,
        email,
    });
    let waiting = SignInDto {
        place,
        account,
        state: SignInStateDto::WaitingForBrowser,
    };
    show(state, place, Some(waiting), out);
    id
}

/// A new account's sign-in ended: with tokens that pass core's checks, the
/// engine adds the account (GNOME's `validate_oauth_auth` before
/// `SubmitAddAccount`).
fn add_account(
    mut draft: AccountDraft,
    result: Result<OAuthTokens, SignInFailure>,
    out: &mut Outcome,
) -> SignInStateDto {
    let tokens = match result {
        Ok(tokens) => tokens,
        Err(failure) => return failed(failure),
    };
    draft.oauth_tokens = Some(tokens);
    if let Err(message) = draft.validate_oauth_auth() {
        return SignInStateDto::Failed {
            message: validation_text(message),
        };
    }
    out.commands.push(UiCommand::AddAccount(draft));
    SignInStateDto::SignedIn
}

/// An account's new sign-in ended: with tokens, the engine updates the
/// account with them and nothing else (GNOME's offline banner). `None` when
/// the account went meanwhile: there is nothing to show then.
fn sign_in_again(
    state: &AppState,
    account: AccountId,
    result: Result<OAuthTokens, SignInFailure>,
    out: &mut Outcome,
) -> Option<SignInStateDto> {
    let known = state.accounts.iter().find(|known| known.id == account)?;
    let tokens = match result {
        Ok(tokens) => tokens,
        Err(failure) => return Some(failed(failure)),
    };
    out.commands.push(UiCommand::UpdateAccount {
        id: account,
        update: sign_in_again_update(known, tokens),
    });
    Some(SignInStateDto::SignedIn)
}

fn failed(failure: SignInFailure) -> SignInStateDto {
    SignInStateDto::Failed {
        message: failure_text(failure),
    }
}

/// What to say about a sign-in that gave no tokens.
pub(super) fn failure_text(failure: SignInFailure) -> String {
    match failure {
        SignInFailure::Refused(message) => message,
        SignInFailure::Interrupted => tr!("OAuth sign-in was interrupted"),
    }
}

/// A check before the browser failed: nothing starts, the screen says why.
fn refuse(state: &mut AppState, message: &str, out: &mut Outcome) {
    let refused = SignInDto {
        place: SignInPlace::AddAccount,
        account: None,
        state: SignInStateDto::Failed {
            message: validation_text(message),
        },
    };
    show(state, SignInPlace::AddAccount, Some(refused), out);
}

/// What `place` shows now; a patch with every place's when it changed.
fn show(state: &mut AppState, place: SignInPlace, shown: Option<SignInDto>, out: &mut Outcome) {
    let shown_now = &mut state.sign_ins.shown;
    if shown_now.get(&place) == shown.as_ref() {
        return;
    }
    match shown {
        Some(shown) => shown_now.insert(place, shown),
        None => shown_now.remove(&place),
    };
    out.patch(PatchKind::SignInProgress {
        sign_ins: state.sign_ins_dto(),
    });
}
