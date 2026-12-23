//! The desktop's operating-system surfaces, behind one small trait (a
//! "seam") each: the tray, notifications, the file opener, the save dialog,
//! the clipboard, the unread badge, the network state and the main window.
//!
//! **Who gets a real one.** [`choose`] decides per run (a pure rule, tested);
//! [`real::build`] makes the real back ends and is called only by start-up.
//! Tests and, where the table says so, e2e runs get the recording fakes of
//! [`fakes`]. `cargo test` runs on the owner's real session bus, so no test
//! may build a real one: `guard_tests.rs` fails if a real back end is made
//! anywhere but `real.rs`.
//!
//! **Ownership.** The bridge task owns the [`Platform`] and is its only
//! caller, so the seams take `&mut self` and need no lock. Back ends that
//! hear from the OS (a tray click, a notification button, a network change)
//! tell the bridge through the [`PlatformSink`] they were built with.
//!
//! Extension point: a task builds its real back end in its own file and
//! changes its one line in `real.rs`.

mod badge_tauri;
pub mod choose;
mod clipboard;
pub mod close_to_tray;
pub mod e2e_backends;
pub mod fakes;
#[cfg(test)]
mod guard_tests;
#[cfg(target_os = "linux")]
mod linux;
mod main_window;
#[cfg(any(windows, target_os = "macos"))]
mod native_notifier;
mod network;
mod opener;
pub mod real;
mod save_dialog;
#[cfg(any(windows, target_os = "macos"))]
mod tray_tauri;

/// Whether the display is Wayland (start-up's window placing asks it too).
#[cfg(target_os = "linux")]
pub(crate) use linux::clipboard_claim::is_wayland;
/// The text selected in the app and the browser's own search, for "Search the
/// web" (`search_menu.rs`).
#[cfg(target_os = "linux")]
pub(crate) use linux::{browser_search, primary_selection};

use std::path::{Path, PathBuf};
use std::sync::Arc;

use alcedo_app::contract::ThemeName;
use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::network::NetworkLevel;
use alcedo_app::state::desktop::notifying::NotificationRequest;
use alcedo_app::state::desktop::tray::TrayLabels;

/// Where a back end tells the bridge what the OS said; callable from any
/// thread. It holds the bridge weakly: once the bridge is gone, events drop.
pub type PlatformSink = Arc<dyn Fn(PlatformEvent) + Send + Sync>;

/// Told which file or folder a dialog chose (`None`: closed); from any
/// thread, once.
pub type PathChosen = Box<dyn FnOnce(Option<PathBuf>) + Send>;

/// The tray icon, while "Close to tray" is on.
pub trait Tray: Send {
    fn start(&mut self, labels: &TrayLabels, unread: u32);
    fn set_unread(&mut self, unread: u32);
    fn stop(&mut self);
}

/// What the notification server can draw.
#[allow(dead_code, reason = "the notification rule reads it (6.5a, 6.5b)")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NotifierCapabilities {
    pub shows_buttons: bool,
    pub shows_body: bool,
}

/// New-mail notifications. A back end keeps the server's own ids and speaks
/// of a notification by this run's number only.
pub trait Notifier: Send {
    fn show(&mut self, notification: &NotificationRequest);
    fn withdraw(&mut self, notification: u32);
    fn withdraw_all(&mut self);
    /// As last learnt from the server; never a call that waits on it.
    #[allow(dead_code, reason = "the notification rule reads it (6.5a, 6.5b)")]
    fn capabilities(&self) -> NotifierCapabilities;
}

/// Opens a file with the system's app for its type.
pub trait FileOpener: Send {
    fn open(&mut self, path: &Path);
}

/// What a chosen file will hold, so the dialog is titled and filtered as
/// GNOME's is for the same job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavePurpose {
    /// One attachment: "Save attachment", no filter.
    Attachment,
    /// A whole message: "Save message", an "Email message" `*.eml` filter.
    Message,
}

/// The system's dialogs to choose where files go. Each returns at once: the
/// dialog is the person's, and `done` hears how it ended.
pub trait SaveDialog: Send {
    /// Ask for a file name; `purpose` decides the dialog's title and filter.
    fn choose_file(&mut self, purpose: SavePurpose, suggested_name: &str, done: PathChosen);
    fn choose_folder(&mut self, done: PathChosen);
}

pub trait Clipboard: Send {
    fn copy_text(&mut self, text: &str);
}

/// The unread count on the app's icon, and asking for attention.
pub trait Badge: Send {
    fn set(&mut self, unread: u32, urgent: bool);
}

/// The system's network state; changes come through the [`PlatformSink`].
pub trait NetworkMonitor: Send {
    /// `None` while it is not known.
    fn current(&self) -> Option<NetworkLevel>;
}

/// The main window, as the tray, a notification or a second launch need it.
pub trait MainWindow: Send {
    /// Show it (hidden, minimised or behind) and give it the keyboard.
    fn present(&mut self);
    fn hide(&mut self);
    /// Build it again and show it: it was closed while a pop-out or a message
    /// window kept the app running.
    fn rebuild(&mut self);
    /// Every window's frame takes this theme (`None`: follow the desktop and
    /// pin nothing).
    fn set_frame_theme(&mut self, theme: Option<ThemeName>);
    #[allow(dead_code, reason = "the notification rule reads it (6.5a)")]
    fn is_attended(&self) -> bool;
}

/// One back end per seam, as [`choose`] picked them.
pub struct Platform {
    pub tray: Box<dyn Tray>,
    pub notifier: Box<dyn Notifier>,
    pub opener: Box<dyn FileOpener>,
    pub save_dialog: Box<dyn SaveDialog>,
    pub clipboard: Box<dyn Clipboard>,
    pub badge: Box<dyn Badge>,
    pub network: Box<dyn NetworkMonitor>,
    pub main_window: Box<dyn MainWindow>,
}
