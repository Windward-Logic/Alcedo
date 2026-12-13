//! The main window's events, told to the bridge as platform events: focus,
//! close asked, moved, resized (with whether it is maximised). The help
//! window goes with it. Nothing here decides: the state and the bridge's
//! window area do (6.3, 6.9a).

use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::window_state::MainWindowEvent;
use tauri::{Manager, WebviewWindow, WindowEvent};

use crate::bridge::BridgeHandle;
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
/// Close is not stopped here: the window closes as before until 6.3 decides
/// (close to tray).
fn main_window_event(window: &WebviewWindow, event: &WindowEvent) -> Option<MainWindowEvent> {
    match event {
        WindowEvent::Focused(focused) => Some(MainWindowEvent::Focused { focused: *focused }),
        WindowEvent::CloseRequested { .. } => Some(MainWindowEvent::CloseRequested),
        WindowEvent::Moved(position) => {
            let logical = position.to_logical::<f64>(window.scale_factor().ok()?);
            Some(MainWindowEvent::Moved {
                x: logical.x.round() as i32,
                y: logical.y.round() as i32,
            })
        }
        WindowEvent::Resized(size) => {
            let logical = size.to_logical::<f64>(window.scale_factor().ok()?);
            Some(MainWindowEvent::Resized {
                width: logical.width.round() as u32,
                height: logical.height.round() as u32,
                maximized: window.is_maximized().unwrap_or(false),
            })
        }
        _ => None,
    }
}
