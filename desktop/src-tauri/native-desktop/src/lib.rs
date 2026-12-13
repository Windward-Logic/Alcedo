//! The Windows and macOS calls the Alcedo desktop app makes outside Tauri:
//! notifications with buttons, the clipboard and the network state.
//!
//! Each module belongs to one Phase 6 task and is empty until that task
//! fills it (6.5b: toasts, macOS notifications, clipboard; 6.8: network).
//! On Linux the crate is empty: the desktop app uses GTK, gio and D-Bus there.
//! Only `cargo check` for `x86_64-pc-windows-gnu` and `x86_64-apple-darwin`
//! reaches this code on the build machine; it is never run there.

#[cfg(any(windows, target_os = "macos"))]
pub mod clipboard;
#[cfg(target_os = "macos")]
pub mod network_macos;
#[cfg(windows)]
pub mod network_windows;
#[cfg(target_os = "macos")]
pub mod notify_macos;
#[cfg(windows)]
pub mod toast_windows;
