//! The unread count and the request for attention through Tauri's own window
//! calls (every system, spike S7 and decision 15):
//!
//! - Windows: a taskbar overlay icon, a red disc with the number 1 to 9, or
//!   "9+" from ten up (`set_badge_count` is unsupported there). The pictures
//!   are in `icons/overlay/`; see [`overlay_image`] for how they were made.
//! - macOS: the Dock tile's badge label (the number).
//! - The request for attention (`request_user_attention`) on all three: the
//!   taskbar button flashes on Windows, the Dock icon bounces once on macOS,
//!   and on Linux it is the window's urgency hint, which GNOME Shell on X11
//!   shows as "Alcedo is ready" (GNOME sets it too). Linux gets its count
//!   from `linux/launcher.rs` and uses only this part.
//!
//! **Windows and macOS parts: read from Tauri 2.13's source, not compiled or
//! run here** (no cross check reaches the desktop crate); an owner's by-hand
//! step. What is not tied to either system (which picture, that each picture
//! decodes) is compiled and tested on Linux.
//!
//! **Threads.** Window calls belong to the main thread, so each is queued
//! there and the bridge never waits.

use tauri::image::Image;
use tauri::{AppHandle, Manager, UserAttentionType};

use super::Badge;
use crate::windows::MAIN_WINDOW;

/// Which overlay picture shows for an unread count.
#[cfg_attr(
    not(windows),
    allow(
        dead_code,
        reason = "only the Windows overlay icon uses it; tests run it everywhere"
    )
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Overlay {
    Digit(u8),
    NinePlus,
}

/// No picture at zero, the digit up to nine, "9+" beyond.
#[cfg_attr(
    not(windows),
    allow(
        dead_code,
        reason = "only the Windows overlay icon uses it; tests run it everywhere"
    )
)]
fn overlay_for(unread: u32) -> Option<Overlay> {
    match unread {
        0 => None,
        1..=9 => u8::try_from(unread).ok().map(Overlay::Digit),
        _ => Some(Overlay::NinePlus),
    }
}

/// The picture for `overlay`. Made once with ImageMagick: a 32 x 32 pixel
/// transparent canvas, a disc of #d93025 (radius 15), the text in white
/// DejaVu Sans Bold centred (24 pt for a digit, 17 pt for "9+"), saved as
/// 8-bit RGBA PNG. 32 pixels so the 16-pixel overlay slot is sharp at 200 %.
/// `include_image!` reads the PNG at build time, so no image feature is
/// needed at run time.
#[cfg_attr(
    not(windows),
    allow(
        dead_code,
        reason = "only the Windows overlay icon uses it; tests run it everywhere"
    )
)]
fn overlay_image(overlay: Overlay) -> Image<'static> {
    match overlay {
        Overlay::Digit(1) => tauri::include_image!("icons/overlay/overlay-1.png"),
        Overlay::Digit(2) => tauri::include_image!("icons/overlay/overlay-2.png"),
        Overlay::Digit(3) => tauri::include_image!("icons/overlay/overlay-3.png"),
        Overlay::Digit(4) => tauri::include_image!("icons/overlay/overlay-4.png"),
        Overlay::Digit(5) => tauri::include_image!("icons/overlay/overlay-5.png"),
        Overlay::Digit(6) => tauri::include_image!("icons/overlay/overlay-6.png"),
        Overlay::Digit(7) => tauri::include_image!("icons/overlay/overlay-7.png"),
        Overlay::Digit(8) => tauri::include_image!("icons/overlay/overlay-8.png"),
        // `overlay_for` makes no other digit; a stray one gets the widest.
        Overlay::Digit(9) => tauri::include_image!("icons/overlay/overlay-9.png"),
        Overlay::Digit(_) | Overlay::NinePlus => {
            tauri::include_image!("icons/overlay/overlay-9plus.png")
        }
    }
}

pub struct TauriBadge {
    app: AppHandle,
}

impl TauriBadge {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl Badge for TauriBadge {
    fn set(&mut self, unread: u32, urgent: bool) {
        let app = self.app.clone();
        let queued = self.app.run_on_main_thread(move || {
            let Some(window) = app.get_webview_window(MAIN_WINDOW) else {
                tracing::debug!("no main window for the badge");
                return;
            };
            show_count(&window, unread);
            let request = urgent.then_some(UserAttentionType::Informational);
            if let Err(err) = window.request_user_attention(request) {
                tracing::debug!(%err, "the window system did not take the attention request");
            }
        });
        if let Err(err) = queued {
            tracing::debug!(%err, "the app is closing");
        }
    }
}

#[cfg(windows)]
fn show_count(window: &tauri::WebviewWindow, unread: u32) {
    let icon = overlay_for(unread).map(overlay_image);
    if let Err(err) = window.set_overlay_icon(icon) {
        tracing::debug!(%err, "the taskbar did not take the overlay icon");
    }
}

#[cfg(target_os = "macos")]
fn show_count(window: &tauri::WebviewWindow, unread: u32) {
    let label = (unread > 0).then(|| unread.to_string());
    if let Err(err) = window.set_badge_label(label) {
        tracing::debug!(%err, "the Dock did not take the badge label");
    }
}

/// Linux's count is the launcher signal's, not the window's.
#[cfg(not(any(windows, target_os = "macos")))]
fn show_count(_window: &tauri::WebviewWindow, _unread: u32) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_overlay_at_zero_a_digit_to_nine_and_nine_plus_beyond() {
        assert_eq!(overlay_for(0), None);
        assert_eq!(overlay_for(1), Some(Overlay::Digit(1)));
        assert_eq!(overlay_for(9), Some(Overlay::Digit(9)));
        assert_eq!(overlay_for(10), Some(Overlay::NinePlus));
        assert_eq!(overlay_for(u32::MAX), Some(Overlay::NinePlus));
    }

    #[test]
    fn every_overlay_picture_is_a_square_rgba_image_that_is_not_blank() {
        let all = (1..=9).map(Overlay::Digit).chain([Overlay::NinePlus]);
        let mut seen = Vec::new();
        for overlay in all {
            let image = overlay_image(overlay);
            assert_eq!((image.width(), image.height()), (32, 32), "{overlay:?}");
            assert_eq!(image.rgba().len(), 32 * 32 * 4, "{overlay:?}");
            assert!(
                image.rgba().chunks(4).any(|pixel| pixel[3] > 0),
                "{overlay:?} is blank"
            );
            seen.push(image.rgba().to_vec());
        }
        let count = seen.len();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), count, "each picture is its own");
    }
}
