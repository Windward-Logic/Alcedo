//! New-mail notifications and their buttons (tasks 6.5a and 6.5b), by
//! GNOME's rules: one per new unseen Inbox message, none while the main
//! window is attended, never more than the sender's name and the subject.

use alcedo_core::SyncEvent;

use crate::state::{AppState, Outcome};

/// A notification's button, from the fixed set this app offers. The
/// banner itself is `Default`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationAction {
    Default,
    Copy,
    MarkRead,
    Delete,
}

/// Something the notification server said about a notification this run
/// showed. `notification` is this run's own number for it, never the
/// server's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationEvent {
    Action {
        notification: u32,
        action: NotificationAction,
    },
    Closed {
        notification: u32,
    },
}

/// One notification to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationRequest {
    /// This run's number for it.
    pub notification: u32,
    pub title: String,
    pub body: String,
    /// Its buttons, after the banner's own `Default`.
    pub actions: Vec<NotificationAction>,
    /// The newest one is shown at normal priority, older ones at low.
    pub is_prominent: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotifyCall {
    Show(NotificationRequest),
    Withdraw { notification: u32 },
    WithdrawAll,
}

/// What the notification area keeps. Nothing until 6.5a.
#[derive(Debug, Default)]
pub(in crate::state) struct Notifying;

pub(super) fn on_event(_state: &mut AppState, event: NotificationEvent, _out: &mut Outcome) {
    tracing::debug!(?event, "notification event: not built yet (6.5a)");
}

pub(super) fn engine_event(_state: &mut AppState, event: &SyncEvent, _out: &mut Outcome) {
    if let SyncEvent::EnvelopesAppended { envelopes, .. } = event {
        tracing::debug!(
            count = envelopes.len(),
            "new mail for notifications: not built yet (6.5a)"
        );
    }
}
