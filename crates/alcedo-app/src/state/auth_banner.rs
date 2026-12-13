//! The sign-in banner above the mail, and its button (GNOME's offline banner,
//! `mail/accounts.rs` `paint_auth_banner` and `ReconnectBrokenAccount`). Its
//! words and which account it acts on are [`crate::auth_banner`]'s rules,
//! shared with GNOME.
//!
//! - A browser account (Google, Microsoft) signs in again in the browser
//!   (4.4's flow); the engine then gets the account with its new tokens. While
//!   the banner's own flow runs the button says "Waiting for browser…"; a
//!   press then does nothing (GNOME's `oauth_reauth_in_flight`). A sign-in
//!   from the add-account dialog or an account page is not the banner's and
//!   blocks nothing here. How it failed is a toast.
//! - A password account opens its page in the Preferences window, at the
//!   password, where Save sends the new one; another account's page open
//!   then goes first (asking when it holds changes).
//! - The banner goes when the engine saves the account (`AccountUpdated`, as
//!   GNOME) or the account syncs again. A save the server still refuses
//!   brings it back.
//! - The account it acts on is the chosen one (the shown folder's, or the
//!   last folder's when Everything is shown) when that one must sign in.
//!
//! The banner is redrawn after every event and intent ([`refresh`]); a patch
//! goes out only when what it shows changed.

use alcedo_core::AuthMethod;
use alcedo_i18n::tr;

use super::{AppState, IntentError, Outcome, composing, notices, preferences, sign_in};
use crate::auth_banner::{Banner, Offline, OfflineAccount, SignInStep, keyring_locked};
use crate::contract::{AuthBannerButtonDto, AuthBannerDto, PatchKind, SignInPlace};

/// The banner as last sent.
#[derive(Debug, Default)]
pub(super) struct ShownBanner(Option<AuthBannerDto>);

/// Bring the banner up to date and send it if it changed.
pub(super) fn refresh(state: &mut AppState, out: &mut Outcome) {
    let dto = state.auth_banner_dto();
    if state.auth_banner.0 == dto {
        return;
    }
    state.auth_banner.0 = dto.clone();
    out.patch(PatchKind::AuthBanner { banner: dto });
}

/// The banner's button (GNOME's `ReconnectBrokenAccount`).
pub(super) fn press(state: &mut AppState, out: &mut Outcome) -> Result<(), IntentError> {
    let Some(button) = state.banner().and_then(|banner| banner.button) else {
        return Ok(());
    };
    match button.step {
        SignInStep::Password => {
            tracing::info!(account = ?button.account, "sign-in banner: the account's page, at its password");
            preferences::open_account_at_password(state, button.account, out)?;
        }
        SignInStep::Browser => {
            // GNOME's `oauth_reauth_in_flight`: a press while the banner's own
            // sign-in waits does nothing. Other places' sign-ins do not count.
            if sign_in::is_running_at(state, SignInPlace::Banner) {
                return Ok(());
            }
            tracing::info!(account = ?button.account, "sign-in banner: signing in again");
            sign_in::start_again(state, SignInPlace::Banner, button.account, out)?;
            notices::say(state, tr!("Opening browser for sign-in…"), out);
        }
    }
    Ok(())
}

impl AppState {
    fn banner(&self) -> Option<Banner> {
        let ordered = self.ordered_accounts();
        let offline: Vec<OfflineAccount<'_>> = ordered
            .iter()
            .filter(|account| self.auth_required.contains_key(&account.id))
            .map(|account| OfflineAccount {
                id: account.id,
                label: account.label(),
                step: match account.auth {
                    AuthMethod::OAuth2 { .. } => SignInStep::Browser,
                    AuthMethod::Password => SignInStep::Password,
                },
            })
            .collect();
        Offline {
            accounts: &offline,
            notices: self.auth_required.len(),
            keyring_locked: keyring_locked(self.auth_required.values().map(String::as_str)),
            selected: composing::chosen_account(self),
            signing_in: sign_in::is_running_at(self, SignInPlace::Banner),
        }
        .banner()
    }

    pub(super) fn auth_banner_dto(&self) -> Option<AuthBannerDto> {
        let banner = self.banner()?;
        Some(AuthBannerDto {
            title: banner.title,
            button: banner.button.map(|button| AuthBannerButtonDto {
                label: button.label,
                is_waiting: button.is_waiting,
            }),
        })
    }
}
