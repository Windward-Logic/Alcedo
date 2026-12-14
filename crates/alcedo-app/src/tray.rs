//! The tray icon shared by the GNOME and desktop apps (moved from GNOME's
//! `alcedo-ui/src/tray.rs`): what it says (the title with the unread count,
//! the overlay icon, the menu's words) and, on Linux with the `tray` feature,
//! GNOME's StatusNotifierItem (ksni) behind it.
//!
//! The texts are pure and built everywhere, so the desktop's state and its
//! Windows/macOS tray use the same words. The ksni part takes everything
//! app-specific as parameters (id, icon name and pictures, theme folder, and
//! where clicks go), so GNOME and the desktop each pass their own.

use alcedo_i18n::{ntr, trs};

#[cfg(all(target_os = "linux", feature = "tray"))]
mod sni;
#[cfg(all(target_os = "linux", feature = "tray"))]
pub use sni::{AlcedoTray, OnTrayClick, TrayHandle, TrayLook, TrayPixmap, spawn};

/// The small icon shown over the tray icon while mail is unread.
pub const UNREAD_OVERLAY_ICON: &str = "mail-unread-symbolic";

/// A click on the tray icon or its menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayEvent {
    /// A left click on the icon.
    Activate,
    /// "Show Alcedo".
    ShowWindow,
    Quit,
}

/// The words of the tray's menu, in the user's language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayLabels {
    pub show: String,
    pub quit: String,
}

impl TrayLabels {
    /// "Show Alcedo" and "Quit", translated.
    pub fn translated() -> Self {
        Self {
            show: trs!("Show Alcedo").into(),
            quit: trs!("Quit").into(),
        }
    }
}

/// The tray icon's title: "Alcedo", with the unread count while there is
/// unread mail.
pub fn title(unread: u32) -> String {
    if unread > 0 {
        // TRANSLATORS: tray icon title.
        ntr!("Alcedo ({n} unread)", "Alcedo ({n} unread)", unread)
    } else {
        "Alcedo".into()
    }
}

/// The overlay icon's name: [`UNREAD_OVERLAY_ICON`] while mail is unread,
/// none (empty) otherwise.
pub fn overlay_icon_name(unread: u32) -> &'static str {
    if unread > 0 { UNREAD_OVERLAY_ICON } else { "" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_names_the_unread_count_only_when_there_is_one() {
        assert_eq!(title(0), "Alcedo");
        assert_eq!(title(1), "Alcedo (1 unread)");
        assert_eq!(title(12), "Alcedo (12 unread)");
    }

    #[test]
    fn the_overlay_shows_only_while_mail_is_unread() {
        assert_eq!(overlay_icon_name(0), "");
        assert_eq!(overlay_icon_name(1), "mail-unread-symbolic");
        assert_eq!(overlay_icon_name(400), UNREAD_OVERLAY_ICON);
    }

    #[test]
    fn the_menu_offers_show_and_quit() {
        assert_eq!(
            TrayLabels::translated(),
            TrayLabels {
                show: "Show Alcedo".into(),
                quit: "Quit".into(),
            }
        );
    }
}
