//! The main window's events, told to the bridge as platform events: focus,
//! close asked, moved and resized (each with how it is shown now). The help
//! window goes with it. The state and the bridge's window area decide (6.3,
//! 6.9a); only the close is stopped here while close to tray is on, since it
//! cannot wait for them.

use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::window_state::MainWindowEvent;
use alcedo_app::window_state::WindowMode;
use tauri::{Manager, WebviewWindow, WindowEvent};

use crate::bridge::BridgeHandle;
use crate::platform::close_to_tray::HidesOnClose;
use crate::windows;

pub fn forward(window: &WebviewWindow, bridge: BridgeHandle) {
    let main = window.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Destroyed = event
            && let Err(err) = windows::close_help_window(main.app_handle())
        {
            tracing::warn!(%err, "the help window could not close");
        }
        if let Some(event) = main_window_event(&main, event) {
            bridge.platform(PlatformEvent::Window(event));
        }
    });
}

/// The event in logical pixels, or `None` for one the app does not follow.
fn main_window_event(window: &WebviewWindow, event: &WindowEvent) -> Option<MainWindowEvent> {
    match event {
        WindowEvent::Focused(focused) => Some(MainWindowEvent::Focused { focused: *focused }),
        WindowEvent::CloseRequested { api, .. } => {
            // Close to tray: the close must be stopped now, before the state
            // answers it with "hide". Otherwise the window closes as it
            // always has; a pop-out keeps the app running.
            if hides_on_close(window) {
                api.prevent_close();
            }
            Some(MainWindowEvent::CloseRequested)
        }
        WindowEvent::Moved(position) => {
            let logical = position.to_logical::<f64>(window.scale_factor().ok()?);
            Some(MainWindowEvent::Moved {
                x: logical.x.round() as i32,
                y: logical.y.round() as i32,
                mode: mode(window),
            })
        }
        WindowEvent::Resized(size) => {
            let logical = size.to_logical::<f64>(window.scale_factor().ok()?);
            Some(MainWindowEvent::Resized {
                width: logical.width.round() as u32,
                height: logical.height.round() as u32,
                mode: mode(window),
            })
        }
        _ => None,
    }
}

/// How the window is shown now. There is no event for maximising (spike
/// S10), so each move and resize asks; a window that cannot say counts as
/// normal. Minimised first: a maximised window can be minimised too.
fn mode(window: &WebviewWindow) -> WindowMode {
    let asks = |answer: tauri::Result<bool>| answer.unwrap_or(false);
    if asks(window.is_minimized()) {
        WindowMode::Minimized
    } else if asks(window.is_fullscreen()) {
        WindowMode::Fullscreen
    } else if asks(window.is_maximized()) {
        WindowMode::Maximized
    } else {
        WindowMode::Normal
    }
}

/// Whether the tray is on, so the close hides the window (GTK's
/// `hide-on-close` in GNOME).
fn hides_on_close(window: &WebviewWindow) -> bool {
    window
        .app_handle()
        .try_state::<HidesOnClose>()
        .is_some_and(|flag| flag.is_on())
}
