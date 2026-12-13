//! The network state (task 6.8): the status bar's icon, and whether an
//! engine error is worth a toast.

use crate::state::{AppState, Outcome};

/// GNOME's five network states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkLevel {
    Online,
    Limited,
    Portal,
    Local,
    Offline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkEvent {
    /// The system's network state, at start and on each change.
    Changed { level: NetworkLevel },
}

/// What the network area keeps. Nothing until 6.8.
#[derive(Debug, Default)]
pub(in crate::state) struct Network;

pub(super) fn on_event(_state: &mut AppState, event: NetworkEvent, _out: &mut Outcome) {
    tracing::debug!(?event, "network state: not built yet (6.8)");
}

/// Until 6.8 the desktop has no network monitor, so the network counts as
/// up (what `engine_error` assumed before).
pub(super) fn is_up(_state: &AppState) -> bool {
    true
}
