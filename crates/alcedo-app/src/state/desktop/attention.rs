//! The unread badge on the app's icon and the urgency hint (task 6.4), by
//! GNOME's `classify_unread_attention`.

use crate::state::{AppState, Outcome};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttentionCall {
    /// The badge shows `unread` (none at 0); `urgent` asks the dock or
    /// taskbar for attention.
    Set { unread: u32, urgent: bool },
}

/// What the badge area keeps. Nothing until 6.4.
#[derive(Debug, Default)]
pub(in crate::state) struct Attention;

pub(super) fn refresh(_state: &mut AppState, _out: &mut Outcome) {}
