//! The main window's events in, present and hide out (tasks 6.3, 6.9a).
//! Its size and place are kept here while they change, many times a second
//! during a drag, so the state sees none of that; the size is saved once, at
//! exit (as before Phase 6), and the place from 6.9a.

use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::window_state::{MainWindowEvent, WindowCall};
use chrono::{DateTime, Local};

use super::to_state;
use crate::bridge::{Bridge, Host};

/// What the bridge keeps of the main window.
#[derive(Default)]
pub(super) struct WindowBridge {
    /// The latest size (logical pixels), saved by [`flush`].
    pending_size: Option<(u32, u32)>,
    /// The latest place (logical pixels).
    #[allow(dead_code, reason = "6.9a saves it with the size")]
    pending_position: Option<(i32, i32)>,
}

pub(super) fn on_event<H: Host>(
    bridge: &mut Bridge<H>,
    event: MainWindowEvent,
    now: &DateTime<Local>,
) {
    match event {
        MainWindowEvent::Resized { width, height, .. } => {
            bridge.desktop.window.pending_size = Some((width, height));
        }
        MainWindowEvent::Moved { x, y } => {
            bridge.desktop.window.pending_position = Some((x, y));
        }
        other => to_state(bridge, PlatformEvent::Window(other), now),
    }
}

pub(super) fn carry_out<H: Host>(bridge: &mut Bridge<H>, call: WindowCall) {
    match call {
        WindowCall::Present => {
            tracing::info!("bringing the main window forward");
            bridge.platform.main_window.present();
        }
        WindowCall::Hide => {
            tracing::info!("hiding the main window");
            bridge.platform.main_window.hide();
        }
    }
}

pub(super) fn flush<H: Host>(bridge: &mut Bridge<H>) {
    if let Some((width, height)) = bridge.desktop.window.pending_size.take() {
        tracing::debug!(width, height, "remembering the window size");
        let outcome = bridge.state.remember_window_size(width, height);
        bridge.carry_out(outcome);
    }
}
