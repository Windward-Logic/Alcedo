//! The Windows and macOS calls the Alcedo desktop app makes outside Tauri:
//! notifications with buttons, the clipboard, the network state and the
//! preferred display languages (8.2).
//!
//! Each module belongs to one Phase 6 task (6.5b: toasts, macOS
//! notifications, clipboard; 6.8: network). On Linux the crate holds only
//! the plain-text rules of the notification modules and the network states,
//! so their tests run there: the desktop app uses GTK, gio and D-Bus on
//! Linux. Only `cargo check` for `x86_64-pc-windows-gnu` and
//! `x86_64-apple-darwin` reaches the system calls on the build machine; they
//! are never run there.

#[cfg(any(windows, target_os = "macos"))]
pub mod clipboard;
#[cfg(target_os = "macos")]
pub mod network_macos;
pub mod network_state;
#[cfg(windows)]
pub mod network_windows;
#[cfg(any(target_os = "macos", test))]
pub mod notify_macos;
#[cfg(any(windows, test))]
pub mod toast_windows;
#[cfg(any(windows, target_os = "macos", test))]
pub mod ui_languages;
