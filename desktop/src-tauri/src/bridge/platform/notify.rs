//! New-mail notifications: the server's answers in, show and withdraw out
//! (tasks 6.5a, 6.5b). Never the title or body in a log: they are the
//! sender's name and the subject.

use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::notifying::{NotificationEvent, NotifyCall};
use chrono::{DateTime, Local};

use super::to_state;
use crate::bridge::{Bridge, Host};

pub(super) fn on_event<H: Host>(
    bridge: &mut Bridge<H>,
    event: NotificationEvent,
    now: &DateTime<Local>,
) {
    to_state(bridge, PlatformEvent::Notification(event), now);
}

pub(super) fn carry_out<H: Host>(bridge: &mut Bridge<H>, call: NotifyCall) {
    let notifier = &mut bridge.platform.notifier;
    match call {
        NotifyCall::Show(request) => {
            tracing::info!(
                notification = request.notification,
                buttons = request.actions.len(),
                "showing a new-mail notification"
            );
            notifier.show(&request);
        }
        NotifyCall::Withdraw { notification } => {
            tracing::debug!(notification, "withdrawing a notification");
            notifier.withdraw(notification);
        }
        NotifyCall::WithdrawAll => {
            tracing::debug!("withdrawing every notification");
            notifier.withdraw_all();
        }
    }
}
