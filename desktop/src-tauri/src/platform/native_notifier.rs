//! New-mail notifications on Windows (toasts) and macOS
//! (`UNUserNotificationCenter`), over `native-desktop`.
//!
//! Written, not compiled: no cross check reaches the desktop crate (only
//! `native-desktop`, whose half of this is checked for both systems). Read
//! from docs/source, not run. A click is taken only with one of the fixed
//! action keys and for a number this run showed; the system's own ids are
//! the app's numbers here.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::notifying::{
    NotificationAction, NotificationEvent, NotificationRequest,
};

use super::{Notifier, NotifierCapabilities, PlatformSink};

/// This run's numbers on show, shared with the system's callback thread
/// (one short lock per show, withdraw or click).
type OnShow = Arc<Mutex<HashSet<u32>>>;

/// A click or close from the system, checked and passed to the app.
fn pass_on(events: &PlatformSink, on_show: &OnShow, number: u32, key: Option<&str>) {
    let is_ours = on_show
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .contains(&number);
    if !is_ours {
        tracing::debug!(
            notification = number,
            "a notification event not of this run"
        );
        return;
    }
    let event = match key {
        None => NotificationEvent::Closed {
            notification: number,
        },
        Some(key) => {
            let Some(action) = NotificationAction::from_key(key) else {
                tracing::debug!(
                    notification = number,
                    "a click with an action key not of this app"
                );
                return;
            };
            NotificationEvent::Action {
                notification: number,
                action,
            }
        }
    };
    events(PlatformEvent::Notification(event));
}

/// Its buttons as (key, label) pairs, after the banner's own click.
fn buttons(request: &NotificationRequest) -> Vec<(&'static str, &'static str)> {
    request
        .actions
        .iter()
        .filter_map(|action| Some((action.key(), action.label()?)))
        .collect()
}

#[cfg(windows)]
pub use windows_toasts::ToastNotifier;

#[cfg(windows)]
mod windows_toasts {
    use native_desktop::toast_windows::{Toast, ToastButton, ToastEvent, Toasts};

    use super::*;
    use crate::platform::choose::APP_ID;

    pub struct ToastNotifier {
        toasts: Toasts,
        on_show: OnShow,
    }

    impl ToastNotifier {
        pub fn new(events: PlatformSink) -> Self {
            let on_show = OnShow::default();
            let heard = Arc::clone(&on_show);
            let toasts = Toasts::new(APP_ID, move |event| match event {
                ToastEvent::Clicked { number, key } => pass_on(&events, &heard, number, Some(&key)),
                ToastEvent::Dismissed { number } => pass_on(&events, &heard, number, None),
            });
            Self { toasts, on_show }
        }
    }

    impl Notifier for ToastNotifier {
        fn show(&mut self, notification: &NotificationRequest) {
            let pairs = buttons(notification);
            let buttons: Vec<ToastButton<'_>> = pairs
                .iter()
                .map(|&(key, label)| ToastButton { key, label })
                .collect();
            let toast = Toast {
                number: notification.notification,
                title: &notification.title,
                body: &notification.body,
                buttons: &buttons,
                is_prominent: notification.is_prominent,
            };
            match self.toasts.show(&toast) {
                Ok(()) => {
                    self.on_show
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(notification.notification);
                }
                Err(err) => tracing::warn!(%err, "the toast was not shown"),
            }
        }

        fn withdraw(&mut self, notification: u32) {
            self.on_show
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&notification);
            if let Err(err) = self.toasts.withdraw(notification) {
                tracing::debug!(%err, notification, "withdrawing a toast");
            }
        }

        fn withdraw_all(&mut self) {
            self.on_show
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clear();
            if let Err(err) = self.toasts.withdraw_all() {
                tracing::debug!(%err, "withdrawing every toast");
            }
        }

        fn capabilities(&self) -> NotifierCapabilities {
            NotifierCapabilities {
                shows_buttons: true,
                shows_body: true,
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub use mac_notifications::MacNotifier;

#[cfg(target_os = "macos")]
mod mac_notifications {
    use native_desktop::notify_macos::{MacButton, MacEvent, MacNotification, MacNotifications};

    use super::*;

    /// `notifications` is `None` outside an app bundle (a `cargo run`
    /// binary), where the system has no notification center for the app.
    pub struct MacNotifier {
        notifications: Option<MacNotifications>,
        on_show: OnShow,
    }

    impl MacNotifier {
        pub fn new(events: PlatformSink) -> Self {
            let on_show = OnShow::default();
            let heard = Arc::clone(&on_show);
            let notifications = MacNotifications::new(move |event| match event {
                MacEvent::Clicked { number, key } => pass_on(&events, &heard, number, Some(&key)),
                MacEvent::Dismissed { number } => pass_on(&events, &heard, number, None),
            });
            if notifications.is_none() {
                tracing::info!("new-mail notifications need the app bundle: off for this run");
            }
            Self {
                notifications,
                on_show,
            }
        }
    }

    impl Notifier for MacNotifier {
        fn show(&mut self, notification: &NotificationRequest) {
            let Some(notifications) = &mut self.notifications else {
                return;
            };
            let pairs = buttons(notification);
            let buttons: Vec<MacButton<'_>> = pairs
                .iter()
                .map(|&(key, label)| MacButton { key, label })
                .collect();
            notifications.show(&MacNotification {
                number: notification.notification,
                title: &notification.title,
                body: &notification.body,
                buttons: &buttons,
                is_prominent: notification.is_prominent,
            });
            self.on_show
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(notification.notification);
        }

        fn withdraw(&mut self, notification: u32) {
            self.on_show
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&notification);
            if let Some(notifications) = &mut self.notifications {
                notifications.withdraw(notification);
            }
        }

        fn withdraw_all(&mut self) {
            self.on_show
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clear();
            if let Some(notifications) = &mut self.notifications {
                notifications.withdraw_all();
            }
        }

        fn capabilities(&self) -> NotifierCapabilities {
            let shown = self.notifications.is_some();
            NotifierCapabilities {
                shows_buttons: shown,
                shows_body: shown,
            }
        }
    }
}
