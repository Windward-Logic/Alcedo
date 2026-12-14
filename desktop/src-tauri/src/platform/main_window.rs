//! The main window through Tauri's own calls (every system).

use tauri::{AppHandle, Manager};

use super::MainWindow;
use crate::windows::{self, MAIN_WINDOW};
use alcedo_app::contract::ThemeName;

pub struct TauriMainWindow {
    app: AppHandle,
}

impl TauriMainWindow {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }

    /// Run `act` on the main window, on the main thread; nothing once it is
    /// gone.
    fn on_main_window(
        &self,
        what: &'static str,
        act: fn(&tauri::WebviewWindow) -> tauri::Result<()>,
    ) {
        let app = self.app.clone();
        let queued = self.app.run_on_main_thread(move || {
            let Some(window) = app.get_webview_window(MAIN_WINDOW) else {
                tracing::debug!(what, "no main window");
                return;
            };
            if let Err(err) = act(&window) {
                tracing::warn!(%err, what, "the main window did not follow");
            }
        });
        if let Err(err) = queued {
            tracing::debug!(%err, what, "the app is closing");
        }
    }
}

impl MainWindow for TauriMainWindow {
    fn present(&mut self) {
        self.on_main_window("present", |window| {
            window.show()?;
            window.unminimize()?;
            window.set_focus()
        });
    }

    fn hide(&mut self) {
        self.on_main_window("hide", |window| window.hide());
    }

    fn rebuild(&mut self) {
        let app = self.app.clone();
        let handle = app.clone();
        let queued = app.run_on_main_thread(move || crate::startup::rebuild_main_window(&handle));
        if let Err(err) = queued {
            tracing::debug!(%err, "the app is closing");
        }
    }

    fn set_frame_theme(&mut self, theme: Option<ThemeName>) {
        let app = self.app.clone();
        let handle = app.clone();
        let queued = app.run_on_main_thread(move || {
            if let Err(err) = windows::set_frame_theme(&handle, theme) {
                tracing::warn!(%err, "the window frames did not follow the theme");
            }
        });
        if let Err(err) = queued {
            tracing::debug!(%err, "the app is closing");
        }
    }

    /// Asks the window system, so it waits on the main thread; the state's
    /// own record of the focus (`window_state`) is the cheap answer.
    fn is_attended(&self) -> bool {
        self.app
            .get_webview_window(MAIN_WINDOW)
            .is_some_and(|window| {
                window.is_visible().unwrap_or(false) && window.is_focused().unwrap_or(false)
            })
    }
}
