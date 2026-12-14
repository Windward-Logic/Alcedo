//! The main window's events in, present and hide out (tasks 6.3, 6.9a).
//! Its moves and resizes are followed here while they come, many times a
//! second during a drag, so the state sees none of that; what is worth
//! keeping (`alcedo_app::window_state::WindowTracker`) is saved once, at
//! exit ([`flush`]), as the size was before Phase 6. An app that is killed
//! keeps what the file had.

use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::window_state::{MainWindowEvent, WindowCall};
use alcedo_app::window_state::WindowTracker;
use chrono::{DateTime, Local};

use super::to_state;
use crate::bridge::{Bridge, Host};

/// What the bridge keeps of the main window.
#[derive(Default)]
pub(super) struct WindowBridge {
    tracker: WindowTracker,
}

pub(super) fn on_event<H: Host>(
    bridge: &mut Bridge<H>,
    event: MainWindowEvent,
    now: &DateTime<Local>,
) {
    match event {
        MainWindowEvent::Opened { placing, .. } => {
            tracing::debug!(?placing, "main window opened");
            bridge.desktop.window.tracker = WindowTracker::new(placing);
            // The state takes what the window shows, as the desktop's answer.
            to_state(bridge, PlatformEvent::Window(event), now);
        }
        MainWindowEvent::Resized {
            width,
            height,
            mode,
        } => bridge.desktop.window.tracker.resized(width, height, mode),
        MainWindowEvent::Moved { x, y, mode } => bridge.desktop.window.tracker.moved(x, y, mode),
        other => to_state(bridge, PlatformEvent::Window(other), now),
    }
}

pub(super) fn carry_out<H: Host>(bridge: &mut Bridge<H>, call: WindowCall) {
    match call {
        WindowCall::Present => {
            tracing::info!("bringing the main window forward");
            bridge.platform.main_window.present();
        }
        WindowCall::Rebuild => {
            tracing::info!("building the main window again");
            bridge.platform.main_window.rebuild();
        }
        WindowCall::Hide => {
            tracing::info!("hiding the main window");
            bridge.platform.main_window.hide();
        }
        WindowCall::FrameTheme(theme) => {
            tracing::debug!(?theme, "window frame theme");
            bridge.platform.main_window.set_frame_theme(theme);
        }
    }
}

/// Uses only what the events carried: it runs while the main thread waits
/// for it at exit, so asking the window anything here would never return.
pub(super) fn flush<H: Host>(bridge: &mut Bridge<H>) {
    let changes = bridge.desktop.window.tracker.take();
    if changes.is_empty() {
        return;
    }
    tracing::debug!(
        size = ?changes.size,
        maximized = ?changes.maximized,
        has_position = changes.position.is_some(),
        "remembering the main window"
    );
    let outcome = bridge.state.remember_window(changes);
    bridge.carry_out(outcome);
}
