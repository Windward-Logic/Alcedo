//! The process's AppUserModelID on Windows.
//!
//! Read from docs/source, not run: only `cargo check` for
//! `x86_64-pc-windows-gnu` reaches this file on the build machine.
//!
//! Windows groups taskbar buttons and files toasts under an AppUserModelID.
//! The installer puts one on the Start-menu shortcut (`BUNDLEID`, Tauri's
//! `shell.nsh` `SetLnkAppUserModelId`), but tao, wry and tauri set none for
//! the process, so a start from anywhere else (a mailto link, the program
//! run without the installer) would get one Windows makes up. Setting the
//! same id here keeps the windows and the toasts under the shortcut's name
//! and icon.

/// Why the id was not set: the `HRESULT` the call returned.
#[derive(Debug, PartialEq, Eq)]
pub struct AppUserModelIdError(pub i32);

impl std::fmt::Display for AppUserModelIdError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // `{:08x}` on an i32 prints its two's-complement bits, as HRESULTs are written.
        write!(
            f,
            "the AppUserModelID was refused (HRESULT 0x{:08x})",
            self.0
        )
    }
}

impl std::error::Error for AppUserModelIdError {}

/// Sets this process's AppUserModelID to `id`. Call it at start-up, before
/// the first window: Windows reads it when a window first shows.
#[cfg(windows)]
pub fn set_for_process(id: &str) -> Result<(), AppUserModelIdError> {
    use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;

    let wide: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
    // SAFETY: `wide` is NUL-terminated UTF-16 that outlives the call, which
    // copies it.
    let result = unsafe { SetCurrentProcessExplicitAppUserModelID(wide.as_ptr()) };
    if result < 0 {
        return Err(AppUserModelIdError(result));
    }
    Ok(())
}
