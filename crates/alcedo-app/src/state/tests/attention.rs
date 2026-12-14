//! The unread badge and attention on the desktop (task 6.4): GNOME's rule
//! (`apply_unread`, `clear_attention`, `update_launcher`) over the number the
//! tray shows.

use super::*;
use crate::state::desktop::PlatformCall;
use crate::state::desktop::PlatformEvent;
use crate::state::desktop::attention::AttentionCall;
use crate::state::desktop::window_state::MainWindowEvent;

/// An app that knows the demo's accounts but has heard no unread count yet.
struct Badge {
    state: AppState,
    accounts: Vec<AccountId>,
}

impl Badge {
    fn new() -> Self {
        let fixture = MockFixture::standard(base());
        let accounts: Vec<AccountId> = fixture.accounts.iter().map(|account| account.id).collect();
        assert!(accounts.len() >= 2, "the demo has two accounts");
        let mut state = AppState::new(config(), SettingsDto::default());
        for account in &fixture.accounts {
            state.apply_event(SyncEvent::AccountAdded(account.clone()), &base());
        }
        Self { state, accounts }
    }

    /// The engine says account `n` has `inbox` unread; what the badge was told.
    fn counts(&mut self, n: usize, inbox: u32) -> Vec<AttentionCall> {
        let out = self.state.apply_event(
            SyncEvent::UnreadCounts {
                account: self.accounts[n],
                inbox,
                total: inbox,
            },
            &base(),
        );
        calls(&out)
    }

    fn focus(&mut self, focused: bool) -> Vec<AttentionCall> {
        let out = self.state.platform_event(
            PlatformEvent::Window(MainWindowEvent::Focused { focused }),
            &base(),
        );
        calls(&out)
    }
}

fn calls(out: &Outcome) -> Vec<AttentionCall> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Platform(PlatformCall::Attention(call)) => Some(*call),
            _ => None,
        })
        .collect()
}

fn set(unread: u32, urgent: bool) -> Vec<AttentionCall> {
    vec![AttentionCall::Set { unread, urgent }]
}

#[test]
fn the_badge_shows_the_sum_of_every_inbox() {
    let mut badge = Badge::new();
    assert_eq!(
        badge.counts(0, 4),
        set(4, false),
        "the first count is no news"
    );
    assert_eq!(
        badge.counts(1, 3),
        set(7, false),
        "an account's first count is no news either"
    );
}

#[test]
fn no_badge_change_sends_nothing() {
    let mut badge = Badge::new();
    badge.counts(0, 4);
    assert_eq!(badge.counts(0, 4), [], "the same count again");
    assert_eq!(
        badge
            .state
            .apply_event(
                SyncEvent::FoldersUpdated {
                    account: badge.accounts[0],
                    folders: vec![],
                },
                &base()
            )
            .effects
            .iter()
            .filter(|effect| matches!(effect, Effect::Platform(PlatformCall::Attention(_))))
            .count(),
        0,
        "an event that is not about unread"
    );
    assert_eq!(badge.focus(true), [], "focus with nothing urgent");
    assert_eq!(badge.focus(false), [], "and losing it");
}

#[test]
fn more_unread_in_the_background_asks_for_attention() {
    let mut badge = Badge::new();
    badge.counts(0, 4);
    assert_eq!(badge.counts(0, 5), set(5, true));
    assert_eq!(badge.counts(0, 5), [], "still asking: nothing new to send");
}

#[test]
fn more_unread_while_the_window_has_the_keyboard_only_updates_the_count() {
    let mut badge = Badge::new();
    badge.counts(0, 4);
    badge.focus(true);
    assert_eq!(badge.counts(0, 6), set(6, false));
}

#[test]
fn focus_clears_attention() {
    let mut badge = Badge::new();
    badge.counts(0, 4);
    badge.counts(0, 5);
    assert_eq!(badge.focus(true), set(5, false), "the count stays");
    assert_eq!(badge.focus(false), [], "leaving asks for nothing");
    assert_eq!(badge.counts(0, 5), [], "and the count has not changed");
}

#[test]
fn reading_mail_in_the_background_drops_the_request_but_keeps_the_count() {
    // GNOME: a count that falls is a silent update, which sends "not urgent".
    let mut badge = Badge::new();
    badge.counts(0, 4);
    badge.counts(0, 5);
    assert_eq!(badge.counts(0, 4), set(4, false));
}

#[test]
fn unread_falling_to_zero_clears_the_badge() {
    let mut badge = Badge::new();
    badge.counts(0, 2);
    badge.counts(0, 3);
    assert_eq!(badge.counts(0, 0), set(0, false));
}

#[test]
fn a_second_accounts_first_count_does_not_ask_for_attention() {
    let mut badge = Badge::new();
    badge.counts(0, 5);
    assert_eq!(badge.counts(1, 2), set(7, false));
    assert_eq!(badge.counts(1, 3), set(8, true), "its next rise does");
}

#[test]
fn nothing_is_sent_before_the_first_count() {
    let mut badge = Badge::new();
    assert_eq!(badge.focus(true), []);
    assert_eq!(badge.focus(false), []);
}
