//! The unread badge on the app's icon and the request for attention (task
//! 6.4), by GNOME's rule (`alcedo-ui/src/notifications.rs` `apply_unread`,
//! `clear_attention`, `update_launcher`):
//!
//! - the count is the Inbox unread of every account, the tray's number
//!   (`tray::unified_unread`), never a second sum;
//! - `classify_unread_attention` says whether a change asks for attention:
//!   more unread while the main window is not attended does, unread falling
//!   to zero clears, anything else only updates the count;
//! - the first count is no news, and neither is an account's first count
//!   (as 6.5a's notifications);
//! - the main window getting the keyboard clears the request;
//! - the same count and request as last time sends nothing.

use super::tray::unified_unread;
use super::window_state::is_attended;
use crate::notifications::{UnreadAttention, classify_unread_attention};
use crate::state::{AppState, Effect, Outcome};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttentionCall {
    /// The badge shows `unread` (none at 0); `urgent` asks the dock or
    /// taskbar for attention, and not urgent takes the request back.
    Set { unread: u32, urgent: bool },
}

/// What the badge area keeps.
#[derive(Debug, Default)]
pub(in crate::state) struct Attention {
    /// The unread count when the rule last ran (GNOME's
    /// `last_unread_indicator`); none until the first count.
    last_count: Option<u32>,
    /// How many accounts had a count then.
    accounts_counted: usize,
    /// What the badge was last told.
    sent: Option<(u32, bool)>,
}

/// After every event and intent: tell the badge what changed, if anything.
pub(super) fn refresh(state: &mut AppState, out: &mut Outcome) {
    if state.unread.is_empty() {
        return;
    }
    let current = unified_unread(state);
    let accounts = state.unread.len();
    let attended = is_attended(state);
    let attention = &mut state.desktop.attention;

    let mut urgent = attention.sent.is_some_and(|(_, urgent)| urgent);
    if attention.last_count != Some(current) {
        let previous = if accounts > attention.accounts_counted {
            None
        } else {
            attention.last_count
        };
        urgent = classify_unread_attention(previous, current, attended)
            == UnreadAttention::DemandAttention;
        attention.last_count = Some(current);
    }
    attention.accounts_counted = accounts;
    if attended {
        // The person is looking: GNOME's `MainWindowActive`.
        urgent = false;
    }

    let wanted = (current, urgent);
    if attention.sent == Some(wanted) {
        return;
    }
    attention.sent = Some(wanted);
    out.effects
        .push(Effect::Platform(super::PlatformCall::Attention(
            AttentionCall::Set {
                unread: current,
                urgent,
            },
        )));
}
