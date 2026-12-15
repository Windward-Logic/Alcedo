//! The tray icon on Windows and macOS, through Tauri's own tray (spike S4;
//! the `tray-icon` feature is on for those two systems only). The same menu
//! and title as on Linux; no overlay icon (the badge, task 6.4, shows the
//! count on the taskbar or Dock).
//!
//! **Read from Tauri 2.13's source, not compiled or run here** (this file is
//! built only for Windows and macOS, and no cross check reaches the desktop
//! crate): an owner's by-hand step.
//!
//! **Threads.** Menus and tray icons belong to the main thread, so every
//! call is queued there and the bridge never waits; the icon is kept in a
//! slot only the main thread touches.

use std::sync::{Arc, Mutex, PoisonError};

use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::tray::{TrayEvent, TrayLabels};
use tauri::AppHandle;
use tauri::menu::{Menu, MenuEvent, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use super::choose::APP_ID;
use super::{PlatformSink, Tray};

const SHOW: &str = "show";
const QUIT: &str = "quit";

pub struct TauriTray {
    app: AppHandle,
    events: PlatformSink,
    /// The icon while it shows; touched on the main thread only.
    icon: Arc<Mutex<Option<TrayIcon>>>,
}

impl TauriTray {
    pub fn new(app: AppHandle, events: PlatformSink) -> Self {
        Self {
            app,
            events,
            icon: Arc::default(),
        }
    }

    /// Run `act` on the main thread with the icon's slot.
    fn on_main_thread(
        &self,
        what: &'static str,
        act: impl FnOnce(&AppHandle, &mut Option<TrayIcon>) + Send + 'static,
    ) {
        let app = self.app.clone();
        let icon = self.icon.clone();
        let queued = self.app.run_on_main_thread(move || {
            let mut slot = icon.lock().unwrap_or_else(PoisonError::into_inner);
            act(&app, &mut slot);
        });
        if let Err(err) = queued {
            tracing::debug!(%err, what, "the app is closing");
        }
    }
}

impl Tray for TauriTray {
    fn start(&mut self, labels: &TrayLabels, unread: u32) {
        let labels = labels.clone();
        let events = self.events.clone();
        self.on_main_thread("start the tray", move |app, slot| {
            if let Some(icon) = slot.as_ref() {
                set_title(icon, unread);
                return;
            }
            match build(app, &labels, unread, events) {
                Ok(icon) => *slot = Some(icon),
                Err(err) => tracing::warn!(%err, "failed to start system tray"),
            }
        });
    }

    fn set_unread(&mut self, unread: u32) {
        self.on_main_thread("tray count", move |_, slot| {
            if let Some(icon) = slot.as_ref() {
                set_title(icon, unread);
            }
        });
    }

    fn stop(&mut self) {
        self.on_main_thread("stop the tray", |app, slot| {
            if let Some(icon) = slot.take() {
                // The icon goes when its last handle does.
                app.remove_tray_by_id(icon.id());
            }
        });
    }
}

/// The icon with "Show Alcedo" and "Quit"; a left click shows the window,
/// a right click (Windows) or any click (macOS menu bar) opens the menu.
fn build(
    app: &AppHandle,
    labels: &TrayLabels,
    unread: u32,
    events: PlatformSink,
) -> tauri::Result<TrayIcon> {
    let show = MenuItem::with_id(app, SHOW, &labels.show, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT, &labels.quit, true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;
    let on_menu = events.clone();
    let mut builder = TrayIconBuilder::with_id(APP_ID)
        .tooltip(alcedo_app::tray::title(unread))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |_, event: MenuEvent| {
            let click = match event.id().as_ref() {
                SHOW => TrayEvent::ShowWindow,
                QUIT => TrayEvent::Quit,
                _ => return,
            };
            on_menu(PlatformEvent::Tray(click));
        })
        .on_tray_icon_event(move |_, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                events(PlatformEvent::Tray(TrayEvent::Activate));
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)
}

fn set_title(icon: &TrayIcon, unread: u32) {
    if let Err(err) = icon.set_tooltip(Some(alcedo_app::tray::title(unread))) {
        tracing::debug!(%err, "the tray kept its old title");
    }
}
