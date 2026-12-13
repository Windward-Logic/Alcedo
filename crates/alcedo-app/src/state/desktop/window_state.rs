//! The main window: whether the person is looking at it (notifications,
//! 6.5a), its close button (close to tray, 6.3), and its size, place and
//! maximised state for the next start (6.9a).

use crate::state::{AppState, Outcome};

/// Something the main window did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MainWindowEvent {
    Focused {
        focused: bool,
    },
    /// Its close button, or the system's close.
    CloseRequested,
    /// Logical pixels; meaningless on Wayland.
    Moved {
        x: i32,
        y: i32,
    },
    /// Logical pixels, and whether it is maximised now (there is no event
    /// of its own for that).
    Resized {
        width: u32,
        height: u32,
        maximized: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowCall {
    /// Show it (from the tray, hidden, or minimised) and give it the keyboard.
    Present,
    /// Hide it (close to tray); the app runs on.
    Hide,
}

/// What the state knows of the main window.
#[derive(Debug, Default)]
pub(in crate::state) struct WindowState {
    focused: bool,
}

pub(super) fn on_event(state: &mut AppState, event: MainWindowEvent, _out: &mut Outcome) {
    match event {
        MainWindowEvent::Focused { focused } => state.desktop.window.focused = focused,
        MainWindowEvent::CloseRequested => {
            tracing::debug!("main window close: close to tray not built yet (6.3)");
        }
        MainWindowEvent::Moved { .. } | MainWindowEvent::Resized { .. } => {
            tracing::debug!(?event, "main window state: not built yet (6.9a)");
        }
    }
}

/// The person is at the main window: it has the keyboard. GNOME's
/// notifications stay away then (`mail/notify.rs`).
#[allow(dead_code, reason = "the notification rule (6.5a) reads it")]
pub(in crate::state) fn is_attended(state: &AppState) -> bool {
    state.desktop.window.focused
}
