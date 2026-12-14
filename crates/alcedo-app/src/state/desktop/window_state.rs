//! The main window: whether the person is looking at it (notifications,
//! 6.5a), its close button (close to tray, 6.3), and its size, place and
//! maximised state for the next start (6.9a). Its moves and resizes stay in
//! the desktop's bridge while they come, many a second during a drag; the
//! bridge hands over what changed ([`AppState::remember_window`]) when it
//! saves.

use crate::state::{AppState, Outcome, settings};
use crate::window_state::{Placing, WindowChanges, WindowMode};

/// Something the main window did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MainWindowEvent {
    /// It was built, in a window system that does or does not let the app
    /// place it.
    Opened {
        placing: Placing,
    },
    Focused {
        focused: bool,
    },
    /// Its close button, or the system's close.
    CloseRequested,
    /// Logical pixels; meaningless on Wayland.
    Moved {
        x: i32,
        y: i32,
        mode: WindowMode,
    },
    /// Logical pixels, and how it is shown now (there is no event of its own
    /// for maximising).
    Resized {
        width: u32,
        height: u32,
        mode: WindowMode,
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

pub(super) fn on_event(state: &mut AppState, event: MainWindowEvent, out: &mut Outcome) {
    match event {
        MainWindowEvent::Focused { focused } => state.desktop.window.focused = focused,
        MainWindowEvent::CloseRequested => super::tray::on_close_requested(state, out),
        // The bridge keeps these until it saves (see the top of this file).
        MainWindowEvent::Opened { .. }
        | MainWindowEvent::Moved { .. }
        | MainWindowEvent::Resized { .. } => {}
    }
}

/// The person is at the main window: it has the keyboard. GNOME's
/// notifications stay away then (`mail/notify.rs`).
pub(in crate::state) fn is_attended(state: &AppState) -> bool {
    state.desktop.window.focused
}

impl AppState {
    /// Remember the main window's `changes` for the next start: written
    /// once, and only when they change what the file has.
    pub fn remember_window(&mut self, changes: WindowChanges) -> Outcome {
        let mut out = Outcome::default();
        let mut remembered = self.settings.clone();
        changes.apply_to(&mut remembered);
        let remembered = remembered.normalized();
        if remembered != self.settings {
            self.settings = remembered;
            settings::save(self, &mut out);
        }
        out
    }
}
