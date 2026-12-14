//! The tray icon and close to tray (task 6.3), as GNOME's `app.rs`
//! (`apply_close_to_tray`, `RefreshCloseToTray`, `UnifiedUnread`, `Quit`):
//! the icon exists exactly while "Close to tray" is on, following the setting
//! live; its title carries the Inbox unread count; a left click and "Show
//! Alcedo" bring the main window back; closing the main window hides it while
//! the setting is on; "Quit" (from the tray or the app's menu) withdraws the
//! notifications, takes the icon away and ends the app.

use crate::state::desktop::PlatformCall;
use crate::state::desktop::notifying::NotifyCall;
use crate::state::desktop::window_state::WindowCall;
use crate::state::{AppState, Effect, Outcome};
pub use crate::tray::{TrayEvent, TrayLabels};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayCall {
    /// Show the icon with this many unread.
    Start {
        labels: TrayLabels,
        unread: u32,
    },
    SetUnread {
        unread: u32,
    },
    /// Take the icon away.
    Stop,
}

/// What the tray area keeps.
#[derive(Debug, Default)]
pub(in crate::state) struct TrayArea {
    /// The unread count last sent to the icon, while it is shown.
    shown: Option<u32>,
    /// Quit was asked: the icon stays away while the app ends.
    is_quitting: bool,
}

pub(super) fn on_event(state: &mut AppState, event: TrayEvent, out: &mut Outcome) {
    match event {
        TrayEvent::Activate | TrayEvent::ShowWindow => {
            out.effects
                .push(Effect::Platform(PlatformCall::Window(WindowCall::Present)));
        }
        TrayEvent::Quit => quit(state, out),
    }
}

/// The app ends, as GNOME's `AppMsg::Quit`: the notifications are
/// withdrawn and the icon goes before the app quits. The bridge saves what it
/// still holds (the window size) on its way out.
pub(in crate::state) fn quit(state: &mut AppState, out: &mut Outcome) {
    let tray = &mut state.desktop.tray;
    tray.is_quitting = true;
    out.effects.push(Effect::Platform(PlatformCall::Notify(
        NotifyCall::WithdrawAll,
    )));
    if tray.shown.take().is_some() {
        out.effects
            .push(Effect::Platform(PlatformCall::Tray(TrayCall::Stop)));
    }
    out.effects.push(Effect::Quit);
}

/// The main window's close button: it hides the window while "Close to
/// tray" is on (GTK's `hide-on-close` in GNOME), with or without a tray
/// watcher; pop-out windows stay as they are. Otherwise the window closes as
/// it always has, which the desktop does by itself.
pub(super) fn on_close_requested(state: &mut AppState, out: &mut Outcome) {
    if state.settings.close_to_tray {
        out.effects
            .push(Effect::Platform(PlatformCall::Window(WindowCall::Hide)));
    }
}

/// After every event and intent: start or stop the icon as the setting says,
/// and send the unread count when it changed.
pub(super) fn refresh(state: &mut AppState, out: &mut Outcome) {
    let unread = unified_unread(state);
    let wants_icon = state.settings.close_to_tray;
    let tray = &mut state.desktop.tray;
    if tray.is_quitting {
        return;
    }
    let call = match (wants_icon, tray.shown) {
        (true, None) => TrayCall::Start {
            labels: TrayLabels::translated(),
            unread,
        },
        (true, Some(shown)) if shown != unread => TrayCall::SetUnread { unread },
        (false, Some(_)) => TrayCall::Stop,
        _ => return,
    };
    tray.shown = wants_icon.then_some(unread);
    out.effects.push(Effect::Platform(PlatformCall::Tray(call)));
}

/// Unread mail in every account's Inbox, as GNOME's `unified_unread`.
pub(in crate::state) fn unified_unread(state: &AppState) -> u32 {
    state
        .unread
        .values()
        .fold(0, |sum: u32, (inbox, _)| sum.saturating_add(*inbox))
}
