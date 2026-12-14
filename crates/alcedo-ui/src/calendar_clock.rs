//! System clock format (12h / 24h) and time-of-day formatting.

use std::cell::Cell;

use alcedo_app::invite_banner::{self, ClockStyle};
use chrono::{DateTime, TimeZone};
use relm4::gtk::gio;
use relm4::gtk::prelude::*;

thread_local! {
    static CLOCK_24H: Cell<bool> = const { Cell::new(true) };
    static SETTINGS_HOOKED: Cell<bool> = const { Cell::new(false) };
}

fn ensure_interface_settings() -> Option<gio::Settings> {
    let source = gio::SettingsSchemaSource::default()?;
    source.lookup("org.gnome.desktop.interface", true)?;
    Some(gio::Settings::new("org.gnome.desktop.interface"))
}

fn refresh_from_settings(s: &gio::Settings) {
    CLOCK_24H.set(s.string("clock-format").as_str() == "24h");
}

/// Whether the desktop uses 24-hour time (`false` = 12-hour AM/PM).
pub fn use_24h() -> bool {
    SETTINGS_HOOKED.with(|hooked| {
        if !hooked.get() {
            hooked.set(true);
            if let Some(settings) = ensure_interface_settings() {
                refresh_from_settings(&settings);
                let changed = settings.connect_changed(Some("clock-format"), move |s, _| {
                    refresh_from_settings(s);
                });
                let _ = changed;
            } else {
                CLOCK_24H.set(true);
            }
        }
    });
    CLOCK_24H.with(|c| c.get())
}

/// Format wall clock parts using the given mode (shared rule:
/// `alcedo_app::invite_banner::format_clock`).
pub fn format_clock(hour: u32, minute: u32, use_24h: bool) -> String {
    invite_banner::format_clock(hour, minute, ClockStyle::from_24h(use_24h))
}

/// The desktop's clock style, as `org.gnome.desktop.interface` sets it.
pub fn clock_style() -> ClockStyle {
    ClockStyle::from_24h(use_24h())
}

/// Format a zoned instant for display using system clock style.
pub fn format_time_of_day<Z: TimeZone>(dt: &DateTime<Z>) -> String {
    invite_banner::format_time_of_day(dt, clock_style())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_clock_24h_and_12h() {
        assert_eq!(format_clock(15, 30, true), "15:30");
        assert_eq!(format_clock(15, 30, false), "3:30 PM");
        assert_eq!(format_clock(0, 0, false), "12:00 AM");
        assert_eq!(format_clock(12, 0, false), "12:00 PM");
    }
}
