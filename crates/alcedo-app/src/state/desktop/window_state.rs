//! The main window: whether the person is looking at it (notifications,
//! 6.5a), its close button (close to tray, 6.3), and its size, place and
//! maximised state for the next start (6.9a). Its moves and resizes stay in
//! the desktop's bridge while they come, many a second during a drag; the
//! bridge hands over what changed ([`AppState::remember_window`]) when it
//! saves.

use crate::appearance::desktop_is_dark_at_start;
use crate::contract::ThemeName;
use crate::state::desktop::PlatformCall;
use crate::state::{AppState, Effect, Outcome, appearance, settings};
use crate::window_state::{Placing, WindowChanges, WindowMode};

/// Something the main window did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MainWindowEvent {
    /// It was built, in a window system that does or does not let the app
    /// place it.
    Opened {
        placing: Placing,
        /// What the window shows (dark or light) before the page has said
        /// anything; with the setting on System it is the desktop's answer.
        window_is_dark: bool,
    },
    Focused {
        focused: bool,
    },
    /// Its close button, or the system's close.
    CloseRequested,
    /// It is gone (closed with a pop-out or a message window still open, so
    /// the app runs on). Anything that needs it builds it again.
    Closed,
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
    /// Build it again, at the size and place it had, and show it: it was
    /// closed while a pop-out or a message window kept the app running.
    Rebuild,
    /// Every window's frame (title bar) takes this theme; `None` follows the
    /// desktop's own choice ([`crate::appearance::frame_theme`]).
    FrameTheme(Option<ThemeName>),
}

/// The effect that gives every window's frame `theme`.
pub(in crate::state) fn frame_theme_call(theme: Option<ThemeName>) -> Effect {
    Effect::Platform(PlatformCall::Window(WindowCall::FrameTheme(theme)))
}

/// Ask the desktop to bring the main window forward, or to build it again
/// when it was closed: a pop-out wants Preferences, a notification was
/// clicked, a second launch came, the tray says Show. Only the main window
/// shows those.
pub(in crate::state) fn present(state: &AppState, out: &mut Outcome) {
    let call = if state.desktop.window.is_open {
        WindowCall::Present
    } else {
        WindowCall::Rebuild
    };
    out.effects
        .push(Effect::Platform(PlatformCall::Window(call)));
}

/// Whether the main window exists (hidden to the tray counts: it is built).
/// A toast for it has nowhere to show when it does not, and is dropped, as
/// GNOME drops one with no window.
pub(in crate::state) fn is_open(state: &AppState) -> bool {
    state.desktop.window.is_open
}

/// Hide the main window (close to tray). Hidden, it is not attended, even
/// before (or without) the window system's own focus-out.
pub(in crate::state) fn hide(state: &mut AppState, out: &mut Outcome) {
    state.desktop.window.focused = false;
    out.effects
        .push(Effect::Platform(PlatformCall::Window(WindowCall::Hide)));
}

/// What the state knows of the main window.
#[derive(Debug)]
pub(in crate::state) struct WindowState {
    focused: bool,
    /// Built, and not closed since. True before the first `Opened`, so a
    /// toast at start-up is kept.
    is_open: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            focused: false,
            is_open: true,
        }
    }
}

pub(super) fn on_event(state: &mut AppState, event: MainWindowEvent, out: &mut Outcome) {
    match event {
        // The size and place go to the bridge's tracker; what the window
        // shows is the desktop's answer before the page has asked anything.
        MainWindowEvent::Opened { window_is_dark, .. } => {
            state.desktop.window.is_open = true;
            let scheme = state.settings.color_scheme;
            if let Some(dark) = desktop_is_dark_at_start(scheme, window_is_dark) {
                let now = state.utc_now();
                appearance::set_system_dark(state, dark, &now, out);
            }
        }
        MainWindowEvent::Focused { focused } => state.desktop.window.focused = focused,
        MainWindowEvent::CloseRequested => super::tray::on_close_requested(state, out),
        MainWindowEvent::Closed => {
            state.desktop.window.is_open = false;
            state.desktop.window.focused = false;
        }
        // The bridge keeps these until it saves (see the top of this file).
        MainWindowEvent::Moved { .. } | MainWindowEvent::Resized { .. } => {}
    }
}

/// The person is at the main window: it has the keyboard. GNOME's
/// notifications stay away then (`mail/notify.rs`). Only the main window
/// counts, as in GNOME (`is_attending_main`): a focused message window or
/// pop-out does not, and the shell sends focus events for the main window only.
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
