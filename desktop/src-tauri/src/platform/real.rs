//! The one place real back ends are made. Called only by start-up
//! (`startup.rs`); `guard_tests.rs` holds both to that, so no test can reach
//! a real tray, notification server, opener, clipboard or dialog.
//!
//! Seams whose task has not built them yet get [`NotBuilt`], which does
//! nothing and says so once at debug. Each task changes its own line here.

use tauri::{AppHandle, Manager};

use super::badge_tauri::TauriBadge;
use super::choose::{Backend, Choices};
use super::clipboard::SystemClipboard;
use super::close_to_tray::{HidesOnClose, WithHideOnClose};
use super::e2e_backends::E2eSwitches;
use super::fakes::Recording;
use super::main_window::TauriMainWindow;
use super::not_built::NotBuilt;
use super::opener::SystemOpener;
use super::save_dialog::SystemSaveDialog;
use super::{Clipboard, NetworkMonitor, Notifier, Platform, PlatformSink, Tray};

/// The back ends `choices` names. An e2e run's opener, save dialog and
/// clipboard write to the files `e2e` names, else to `recording`; `e2e` can
/// also fix its network state. `events` is where back ends that hear the OS
/// report (the tray, notifications, the network).
pub fn build(
    app: &AppHandle,
    choices: &Choices,
    recording: &Recording,
    e2e: &E2eSwitches,
    events: PlatformSink,
) -> Platform {
    // The main window's close handler reads it (`main_window_events.rs`).
    let hides_on_close = HidesOnClose::default();
    app.manage(hides_on_close.clone());
    let tray: Box<dyn Tray> = match choices.tray {
        Backend::Real => real_tray(app, events.clone()),
        Backend::Recording => recording.seam(),
    };
    // On Linux a notification click's activation token goes from the
    // notifier to the clipboard and the main window.
    #[cfg(target_os = "linux")]
    let activation =
        std::sync::Arc::new(super::linux::clipboard_claim::Activation::new(app.clone()));
    #[cfg(not(target_os = "linux"))]
    let activation = ();
    Platform {
        tray: Box::new(WithHideOnClose::new(tray, hides_on_close)),
        notifier: match choices.notifier {
            Backend::Real => real_notifier(events.clone(), &activation),
            Backend::Recording => recording.seam(),
        },
        opener: match choices.opener {
            Backend::Real => Box::new(SystemOpener),
            Backend::Recording => e2e.opener().unwrap_or_else(|| recording.seam()),
        },
        save_dialog: match choices.save_dialog {
            Backend::Real => Box::new(SystemSaveDialog::new(app.clone())),
            Backend::Recording => e2e.save_dialog().unwrap_or_else(|| recording.seam()),
        },
        clipboard: match choices.clipboard {
            Backend::Real => real_clipboard(app, &activation),
            Backend::Recording => e2e.clipboard().unwrap_or_else(|| recording.seam()),
        },
        badge: match choices.badge {
            Backend::Real => real_badge(app),
            Backend::Recording => recording.seam(),
        },
        network: match choices.network {
            Backend::Real => e2e
                .network()
                .unwrap_or_else(|| real_network(events.clone())),
            Backend::Recording => recording.seam(),
        },
        // Present and hide are Tauri's own calls, the same in every run.
        main_window: Box::new(TauriMainWindow::new(app.clone())),
    }
}

#[cfg(target_os = "linux")]
fn real_tray(app: &AppHandle, events: PlatformSink) -> Box<dyn Tray> {
    Box::new(super::linux::tray::KsniTray::new(app, events))
}

#[cfg(any(windows, target_os = "macos"))]
fn real_tray(app: &AppHandle, events: PlatformSink) -> Box<dyn Tray> {
    Box::new(super::tray_tauri::TauriTray::new(app.clone(), events))
}

#[cfg(target_os = "linux")]
fn real_network(events: PlatformSink) -> Box<dyn NetworkMonitor> {
    Box::new(super::linux::network::GioNetwork::new(events))
}

#[cfg(any(windows, target_os = "macos"))]
fn real_network(events: PlatformSink) -> Box<dyn NetworkMonitor> {
    Box::new(super::network::NativeNetwork::new(events))
}

#[cfg(target_os = "linux")]
type Activation = std::sync::Arc<super::linux::clipboard_claim::Activation>;
#[cfg(not(target_os = "linux"))]
type Activation = ();

#[cfg(target_os = "linux")]
fn real_notifier(events: PlatformSink, activation: &Activation) -> Box<dyn Notifier> {
    Box::new(super::linux::notifications::FreedesktopNotifier::new(
        events,
        activation.clone(),
    ))
}

#[cfg(windows)]
fn real_notifier(events: PlatformSink, _activation: &Activation) -> Box<dyn Notifier> {
    Box::new(super::native_notifier::ToastNotifier::new(events))
}

#[cfg(target_os = "macos")]
fn real_notifier(events: PlatformSink, _activation: &Activation) -> Box<dyn Notifier> {
    Box::new(super::native_notifier::MacNotifier::new(events))
}

#[cfg(target_os = "linux")]
fn real_clipboard(app: &AppHandle, activation: &Activation) -> Box<dyn Clipboard> {
    Box::new(SystemClipboard::new(app.clone(), activation.clone()))
}

#[cfg(not(target_os = "linux"))]
fn real_clipboard(app: &AppHandle, _activation: &Activation) -> Box<dyn Clipboard> {
    Box::new(SystemClipboard::new(app.clone()))
}

/// The count on the dock by Unity's launcher signal, and the window's own
/// request for attention.
#[cfg(target_os = "linux")]
fn real_badge(app: &AppHandle) -> Box<dyn super::Badge> {
    Box::new(super::linux::launcher::UnityBadge::new(
        app.clone(),
        Box::new(TauriBadge::new(app.clone())),
    ))
}

/// The taskbar overlay (Windows), the Dock label (macOS) and the request for
/// attention.
#[cfg(any(windows, target_os = "macos"))]
fn real_badge(app: &AppHandle) -> Box<dyn super::Badge> {
    Box::new(TauriBadge::new(app.clone()))
}
