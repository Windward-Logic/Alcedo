//! The one place real back ends are made. Called only by start-up
//! (`startup.rs`); `guard_tests.rs` holds both to that, so no test can reach
//! a real tray, notification server, opener, clipboard or dialog.
//!
//! Seams whose task has not built them yet get [`NotBuilt`], which does
//! nothing and says so once at debug. Each task changes its own line here.

use tauri::AppHandle;

use super::choose::{Backend, Choices};
use super::clipboard::SystemClipboard;
use super::fakes::Recording;
use super::main_window::TauriMainWindow;
use super::not_built::NotBuilt;
use super::save_dialog::SystemSaveDialog;
use super::{Platform, PlatformSink};

/// The back ends `choices` names. `recording` is the log the fakes of this
/// run write to (an e2e run's opener, save dialog and clipboard);
/// `_events` is where back ends that hear the OS will report (6.3, 6.5b,
/// 6.8).
pub fn build(
    app: &AppHandle,
    choices: &Choices,
    recording: &Recording,
    _events: PlatformSink,
) -> Platform {
    Platform {
        tray: match choices.tray {
            Backend::Real => Box::new(NotBuilt::new("tray", "6.3")),
            Backend::Recording => recording.seam(),
        },
        notifier: match choices.notifier {
            Backend::Real => Box::new(NotBuilt::new("notifications", "6.5b")),
            Backend::Recording => recording.seam(),
        },
        opener: match choices.opener {
            Backend::Real => Box::new(NotBuilt::new("opening files", "6.7a")),
            Backend::Recording => recording.seam(),
        },
        save_dialog: match choices.save_dialog {
            Backend::Real => Box::new(SystemSaveDialog::new(app.clone())),
            Backend::Recording => recording.seam(),
        },
        clipboard: match choices.clipboard {
            Backend::Real => Box::new(SystemClipboard::new(app.clone())),
            Backend::Recording => recording.seam(),
        },
        badge: match choices.badge {
            Backend::Real => Box::new(NotBuilt::new("unread badge", "6.4")),
            Backend::Recording => recording.seam(),
        },
        network: match choices.network {
            Backend::Real => Box::new(NotBuilt::new("network monitor", "6.8")),
            Backend::Recording => recording.seam(),
        },
        // Present and hide are Tauri's own calls, the same in every run.
        main_window: Box::new(TauriMainWindow::new(app.clone())),
    }
}
