//! The sign-in banner above the mail (GNOME's `adw::Banner` in the mail
//! window), shared by both apps: its words, and which account its one button
//! acts on.
//!
//! **Several accounts at once (GNOME's rule).** One banner names every
//! account that must sign in again (up to three by name, then two and a
//! count). Its one button acts on one account: the one whose folder is chosen
//! when it is among them, else the first in the folder pane's order. With one
//! account the button is the bare verb; with several it names its account.
//! When every notice is the locked keyring, signing in would not help, so the
//! banner says to unlock it and has no button.

use alcedo_core::{AccountId, is_keyring_auth_message};
use alcedo_i18n::{ntr, tr, trf};

/// What one offline account asks of the person before it can reconnect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignInStep {
    /// Approve access again in the browser (Google, Microsoft).
    Browser,
    /// Type the account password again in the account editor.
    Password,
}

/// An account that must sign in again, as the banner needs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OfflineAccount<'a> {
    pub id: AccountId,
    pub label: &'a str,
    pub step: SignInStep,
}

/// Everything the banner is drawn from.
#[derive(Clone, Copy, Debug)]
pub struct Offline<'a> {
    /// The known accounts that must sign in again, in the folder pane's order.
    pub accounts: &'a [OfflineAccount<'a>],
    /// How many sign-in notices there are, counting any for an account that
    /// is not known (yet).
    pub notices: usize,
    /// Every notice is the locked keyring ([`keyring_locked`]).
    pub keyring_locked: bool,
    /// The account whose folder is chosen, if any.
    pub selected: Option<AccountId>,
    /// A browser sign-in started from the banner is running.
    pub signing_in: bool,
}

/// What the banner shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Banner {
    pub title: String,
    /// `None` when nothing the person can press would help.
    pub button: Option<BannerButton>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BannerButton {
    /// The account pressing it acts on.
    pub account: AccountId,
    pub step: SignInStep,
    pub label: String,
    /// The browser sign-in runs: the button says "Waiting for browser…".
    pub is_waiting: bool,
}

impl Offline<'_> {
    /// The banner, or `None` when no account must sign in.
    pub fn banner(&self) -> Option<Banner> {
        if self.notices == 0 {
            return None;
        }
        Some(Banner {
            title: self.title(),
            button: self.button(),
        })
    }

    /// The account the button acts on (GNOME's `primary_broken_account_id`).
    pub fn target(&self) -> Option<&OfflineAccount<'_>> {
        self.selected
            .and_then(|selected| self.accounts.iter().find(|account| account.id == selected))
            .or_else(|| self.accounts.first())
    }

    fn title(&self) -> String {
        if self.accounts.is_empty() {
            return unnamed_offline_banner_title(self.notices, self.keyring_locked);
        }
        let names: Vec<String> = self
            .accounts
            .iter()
            .map(|account| account.label.to_string())
            .collect();
        offline_banner_title(&names, self.keyring_locked)
    }

    fn button(&self) -> Option<BannerButton> {
        if self.keyring_locked {
            return None;
        }
        let target = self.target()?;
        let label = if self.signing_in {
            tr!("Waiting for browser…")
        } else {
            sign_in_button_label(target.step, self.accounts.len(), target.label)
        };
        Some(BannerButton {
            account: target.id,
            step: target.step,
            label,
            is_waiting: self.signing_in,
        })
    }
}

/// Whether every sign-in notice is the locked keyring, so unlocking it (not
/// signing in) brings the accounts back.
pub fn keyring_locked<'a>(messages: impl IntoIterator<Item = &'a str>) -> bool {
    let mut any = false;
    for message in messages {
        if !is_keyring_auth_message(message) {
            return false;
        }
        any = true;
    }
    any
}

const BUTTON_NAME_MAX_CHARS: usize = 14;

/// Banner button text that says what pressing it does.
///
/// With one account offline the verb is enough. With several, the button acts
/// on one of them, so it names that account.
pub fn sign_in_button_label(step: SignInStep, offline_count: usize, account_name: &str) -> String {
    if offline_count <= 1 {
        return match step {
            SignInStep::Browser => tr!("Sign in"),
            SignInStep::Password => tr!("Update password"),
        };
    }
    let name = shorten(account_name);
    match step {
        SignInStep::Browser => trf!("Sign in to {account}", account = name),
        SignInStep::Password => trf!("Fix {account}", account = name),
    }
}

/// Banner title when accounts are offline but none can be named.
pub fn unnamed_offline_banner_title(count: usize, keyring_locked: bool) -> String {
    if keyring_locked {
        ntr!(
            "{n} account is offline because the keyring is locked.",
            "{n} accounts are offline because the keyring is locked.",
            count
        )
    } else {
        ntr!(
            "{n} account is offline. Sign in again to reconnect.",
            "{n} accounts are offline. Sign in again to reconnect.",
            count
        )
    }
}

fn shorten(name: &str) -> String {
    if name.chars().count() <= BUTTON_NAME_MAX_CHARS {
        return name.to_string();
    }
    let kept: String = name.chars().take(BUTTON_NAME_MAX_CHARS - 1).collect();
    format!("{kept}…")
}

/// Banner title for mail accounts that cannot sign in.
///
/// One to three names are listed. More than that names the first two and says
/// where to see the rest. Each case is one whole sentence, so every language
/// can phrase it.
pub fn offline_banner_title(names: &[String], keyring_locked: bool) -> String {
    let count = names.len();
    if count == 0 {
        return String::new();
    }
    if count > 3 {
        let (first, second) = first_two(names);
        return if keyring_locked {
            // TRANSLATORS: {n} is four or more; {first} and {second} are account names.
            ntr!(
                "{n} account is offline because the keyring is locked, including {first} and {second}. Open the account menu above the folder list to see the rest. Alcedo will reconnect after you unlock it.",
                "{n} accounts are offline because the keyring is locked, including {first} and {second}. Open the account menu above the folder list to see the rest. Alcedo will reconnect after you unlock it.",
                count,
                first = first,
                second = second
            )
        } else {
            // TRANSLATORS: {n} is four or more; {first} and {second} are account names.
            ntr!(
                "{n} account is offline, including {first} and {second}. Open the account menu above the folder list to see the rest, then sign in again.",
                "{n} accounts are offline, including {first} and {second}. Open the account menu above the folder list to see the rest, then sign in again.",
                count,
                first = first,
                second = second
            )
        };
    }
    let who = join_names(names);
    if keyring_locked {
        // TRANSLATORS: {names} is one to three account names, already joined.
        ntr!(
            "{names} is offline because the keyring is locked. Unlock it and Alcedo will reconnect.",
            "{names} are offline because the keyring is locked. Unlock it and Alcedo will reconnect.",
            count,
            names = who
        )
    } else {
        // TRANSLATORS: {names} is one to three account names, already joined.
        ntr!(
            "{names} is offline. Sign in again to reconnect.",
            "{names} are offline. Sign in again to reconnect.",
            count,
            names = who
        )
    }
}

fn join_names(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        // TRANSLATORS: two account names in a list.
        [first, second] => trf!("{first} and {second}", first = first, second = second),
        // TRANSLATORS: {list} is two or more names separated by ", "; {last} is the final name.
        [rest @ .., last] => trf!("{list}, and {last}", list = rest.join(", "), last = last),
    }
}

fn first_two(names: &[String]) -> (&str, &str) {
    (
        names.first().map(String::as_str).unwrap_or(""),
        names.get(1).map(String::as_str).unwrap_or(""),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADA: AccountId = AccountId(uuid::Uuid::from_u128(1));
    const BEN: AccountId = AccountId(uuid::Uuid::from_u128(2));

    fn offline<'a>(accounts: &'a [OfflineAccount<'a>]) -> Offline<'a> {
        Offline {
            accounts,
            notices: accounts.len(),
            keyring_locked: false,
            selected: None,
            signing_in: false,
        }
    }

    fn two() -> [OfflineAccount<'static>; 2] {
        [
            OfflineAccount {
                id: ADA,
                label: "Ada",
                step: SignInStep::Browser,
            },
            OfflineAccount {
                id: BEN,
                label: "Ben",
                step: SignInStep::Password,
            },
        ]
    }

    #[test]
    fn no_notice_means_no_banner() {
        assert_eq!(offline(&[]).banner(), None);
    }

    #[test]
    fn the_button_acts_on_the_first_account_unless_another_offline_one_is_chosen() {
        let accounts = two();
        let mut state = offline(&accounts);
        let button = state.banner().unwrap().button.unwrap();
        assert_eq!(
            (button.account, button.label.as_str()),
            (ADA, "Sign in to Ada")
        );

        state.selected = Some(BEN);
        let button = state.banner().unwrap().button.unwrap();
        assert_eq!((button.account, button.step), (BEN, SignInStep::Password));
        assert_eq!(button.label, "Fix Ben");

        state.selected = Some(AccountId(uuid::Uuid::from_u128(3)));
        assert_eq!(state.banner().unwrap().button.unwrap().account, ADA);
    }

    #[test]
    fn a_running_browser_sign_in_makes_the_button_wait() {
        let accounts = two();
        let mut state = offline(&accounts);
        state.signing_in = true;
        let button = state.banner().unwrap().button.unwrap();
        assert_eq!(button.label, "Waiting for browser…");
        assert!(button.is_waiting);
    }

    #[test]
    fn a_locked_keyring_has_no_button() {
        let accounts = two();
        let mut state = offline(&accounts);
        state.keyring_locked = true;
        let banner = state.banner().unwrap();
        assert!(
            banner.title.contains("keyring is locked"),
            "{}",
            banner.title
        );
        assert_eq!(banner.button, None);
    }

    #[test]
    fn notices_for_accounts_not_known_yet_are_counted_without_a_button() {
        let state = Offline {
            notices: 2,
            ..offline(&[])
        };
        let banner = state.banner().unwrap();
        assert_eq!(
            banner.title,
            "2 accounts are offline. Sign in again to reconnect."
        );
        assert_eq!(banner.button, None);
    }

    #[test]
    fn the_keyring_is_locked_only_when_every_notice_says_so() {
        let locked = "Could not read the password: the keyring is locked";
        assert!(!keyring_locked([]));
        assert!(keyring_locked([locked, locked]));
        assert!(!keyring_locked([locked, "The server refused the password"]));
    }

    fn names(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_string()).collect()
    }

    #[test]
    fn single_offline_account_button_is_the_bare_verb() {
        assert_eq!(
            sign_in_button_label(SignInStep::Browser, 1, "Gmail"),
            "Sign in"
        );
        assert_eq!(
            sign_in_button_label(SignInStep::Password, 1, "Gmail"),
            "Update password"
        );
    }

    #[test]
    fn several_offline_accounts_button_names_the_target() {
        assert_eq!(
            sign_in_button_label(SignInStep::Browser, 2, "Gmail"),
            "Sign in to Gmail"
        );
        assert_eq!(
            sign_in_button_label(SignInStep::Password, 3, "Work"),
            "Fix Work"
        );
    }

    #[test]
    fn long_account_names_are_shortened_in_the_button() {
        assert_eq!(
            sign_in_button_label(SignInStep::Browser, 2, "Windward Logic Consulting"),
            "Sign in to Windward Logi…"
        );
    }

    #[test]
    fn unnamed_title_still_says_why_the_accounts_are_offline() {
        assert_eq!(
            unnamed_offline_banner_title(2, true),
            "2 accounts are offline because the keyring is locked."
        );
        assert_eq!(
            unnamed_offline_banner_title(2, false),
            "2 accounts are offline. Sign in again to reconnect."
        );
    }

    #[test]
    fn one_account_is_named() {
        let title = offline_banner_title(&names(&["Tesla"]), false);
        assert_eq!(title, "Tesla is offline. Sign in again to reconnect.");
    }

    #[test]
    fn two_accounts_are_both_named() {
        let title = offline_banner_title(&names(&["Tesla", "CodeInfusion"]), false);
        assert_eq!(
            title,
            "Tesla and CodeInfusion are offline. Sign in again to reconnect."
        );
    }

    #[test]
    fn many_accounts_name_two_and_point_at_the_menu() {
        let title = offline_banner_title(
            &names(&["Tesla", "CodeInfusion", "Work", "Personal"]),
            false,
        );
        assert_eq!(
            title,
            "4 accounts are offline, including Tesla and CodeInfusion. Open the account menu above the folder list to see the rest, then sign in again."
        );
    }

    #[test]
    fn keyring_lock_says_to_unlock_instead_of_signing_in() {
        let title = offline_banner_title(&names(&["Tesla", "CodeInfusion"]), true);
        assert_eq!(
            title,
            "Tesla and CodeInfusion are offline because the keyring is locked. Unlock it and Alcedo will reconnect."
        );
    }
}
