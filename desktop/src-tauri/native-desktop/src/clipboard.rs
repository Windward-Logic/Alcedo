//! Copying text to the system clipboard on Windows (Win32) and macOS
//! (`NSPasteboard`).
//!
//! Read from docs/source, not run: only `cargo check` for each system
//! reaches this file on the build machine.

/// Why the text did not reach the clipboard.
#[derive(Debug, PartialEq, Eq)]
pub enum ClipboardError {
    /// Another program holds the clipboard open.
    Busy,
    /// The system refused the text.
    Refused,
}

impl std::fmt::Display for ClipboardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Busy => "another program holds the clipboard",
            Self::Refused => "the system refused the text",
        })
    }
}

impl std::error::Error for ClipboardError {}

/// Puts `text` on the clipboard as plain text (`CF_UNICODETEXT`). Call it
/// from the app's main thread.
#[cfg(windows)]
pub fn copy_text(text: &str) -> Result<(), ClipboardError> {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
    };
    use windows_sys::Win32::System::Ole::CF_UNICODETEXT;

    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    // SAFETY: the clipboard is opened and closed in this block; the memory
    // is either handed to the system (SetClipboardData took it) or freed.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return Err(ClipboardError::Busy);
        }
        let outcome = (|| {
            if EmptyClipboard() == 0 {
                return Err(ClipboardError::Refused);
            }
            let memory = GlobalAlloc(GMEM_MOVEABLE, wide.len() * size_of::<u16>());
            if memory.is_null() {
                return Err(ClipboardError::Refused);
            }
            let target = GlobalLock(memory).cast::<u16>();
            if target.is_null() {
                GlobalFree(memory);
                return Err(ClipboardError::Refused);
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), target, wide.len());
            GlobalUnlock(memory);
            if SetClipboardData(u32::from(CF_UNICODETEXT), memory).is_null() {
                GlobalFree(memory);
                return Err(ClipboardError::Refused);
            }
            Ok(())
        })();
        CloseClipboard();
        outcome
    }
}

/// Puts `text` on the general pasteboard as a string. Call it from the
/// app's main thread.
#[cfg(target_os = "macos")]
pub fn copy_text(text: &str) -> Result<(), ClipboardError> {
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
    use objc2_foundation::NSString;

    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    // SAFETY: a framework constant, valid for the whole run.
    let kind = unsafe { NSPasteboardTypeString };
    if board.setString_forType(&NSString::from_str(text), kind) {
        Ok(())
    } else {
        Err(ClipboardError::Refused)
    }
}
