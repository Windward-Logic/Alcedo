//! The main window's events, told to the bridge as platform events: focus,
//! close asked, moved and resized (each with how it is shown now). The help
//! window goes with it. The state and the bridge's window area decide (6.3,
//! 6.9a); only the close is stopped here while close to tray is on, since it
//! cannot wait for them.

use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::window_state::MainWindowEvent;
use alcedo_app::window_state::WindowMode;
use tauri::{Manager, PhysicalPosition, PhysicalSize, WebviewWindow, WindowEvent};

use crate::bridge::BridgeHandle;
use crate::main_window_rebuild::MainWindowRebuild;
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
        if let WindowEvent::Destroyed = event {
            // Gone, not hidden: a pop-out or message window keeps the app
            // running, and the next thing that needs this window builds it.
            bridge.platform(PlatformEvent::Window(MainWindowEvent::Closed));
        }
        if let Some(event) = main_window_event(&main, event) {
            if let Some(rebuild) = main.app_handle().try_state::<MainWindowRebuild>() {
                rebuild.follow(&event);
            }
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
            let (x, y) = restorable_position(window, *position)?;
            Some(MainWindowEvent::Moved {
                x,
                y,
                mode: mode(window),
            })
        }
        WindowEvent::Resized(size) => {
            let (width, height) = restorable_size(window, *size)?;
            Some(MainWindowEvent::Resized {
                width,
                height,
                mode: mode(window),
            })
        }
        _ => None,
    }
}

/// The size in logical pixels, as the window builder's `inner_size` takes it
/// back. On Linux tao's event carries GTK's whole frame, its shadow and title
/// bar included (+52×89 px under GNOME), while the builder sets the size
/// without them, so a saved window grew at each start. GTK's own
/// `gtk_window_get_size` is the one meant to be saved and given back.
#[cfg(target_os = "linux")]
fn restorable_size(window: &WebviewWindow, _event: PhysicalSize<u32>) -> Option<(u32, u32)> {
    use gtk::prelude::GtkWindowExt;
    let (width, height) = window.gtk_window().ok()?.size();
    Some((u32::try_from(width).ok()?, u32::try_from(height).ok()?))
}

/// The size in logical pixels: tao's is the inner size there, as the builder
/// takes it (read from source, not run).
#[cfg(not(target_os = "linux"))]
fn restorable_size(window: &WebviewWindow, event: PhysicalSize<u32>) -> Option<(u32, u32)> {
    let logical = event.to_logical::<f64>(window.scale_factor().ok()?);
    Some((logical.width.round() as u32, logical.height.round() as u32))
}

/// The place in logical pixels, as the window builder's `position` takes it
/// back: on Linux GTK's own `gtk_window_get_position`, the twin of the
/// `gtk_window_move` the builder calls (tao's event has the frame's corner,
/// shadow included). Meaningless on Wayland, where nothing keeps it.
#[cfg(target_os = "linux")]
fn restorable_position(
    window: &WebviewWindow,
    _event: PhysicalPosition<i32>,
) -> Option<(i32, i32)> {
    use gtk::prelude::GtkWindowExt;
    Some(window.gtk_window().ok()?.position())
}

/// The place in logical pixels: tao's is the outer position there, as the
/// builder takes it (read from source, not run).
#[cfg(not(target_os = "linux"))]
fn restorable_position(window: &WebviewWindow, event: PhysicalPosition<i32>) -> Option<(i32, i32)> {
    let logical = event.to_logical::<f64>(window.scale_factor().ok()?);
    Some((logical.x.round() as i32, logical.y.round() as i32))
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
