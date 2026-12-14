//! Message size labels for the list's Size column (attachment chips use
//! `compose_attachments::format_part_size`, as GNOME's chips do).
//!
//! Same output as GLib's `g_format_size` with default flags, which the GNOME
//! list uses: decimal units (1 kB = 1000 bytes), one decimal place. The unit
//! names and decimal point stay English until translations reach the desktop
//! app.

use alcedo_i18n::ntr;

/// Shown when the size is not known yet (the engine reports 0).
const UNKNOWN_SIZE: &str = "—";
const UNITS: [&str; 6] = ["kB", "MB", "GB", "TB", "PB", "EB"];
const STEP: f64 = 1000.0;

/// Label for a whole message; sizes of zero or less are not known yet.
pub fn format_message_size(bytes: i64) -> String {
    match u64::try_from(bytes) {
        Ok(bytes) if bytes > 0 => format_size(bytes),
        _ => UNKNOWN_SIZE.to_string(),
    }
}

/// Label for a byte count.
pub fn format_size(bytes: u64) -> String {
    if bytes < STEP as u64 {
        return ntr!("{n} byte", "{n} bytes", bytes);
    }
    let mut value = bytes as f64 / STEP;
    let mut unit = 0;
    while value >= STEP && unit + 1 < UNITS.len() {
        value /= STEP;
        unit += 1;
    }
    // GLib separates number and unit with a no-break space.
    format!("{value:.1}\u{a0}{}", UNITS[unit])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Expected strings are what `glib::format_size` returns for these inputs.
    #[test]
    fn matches_glib_format_size() {
        assert_eq!(format_size(1), "1 byte");
        assert_eq!(format_size(999), "999 bytes");
        assert_eq!(format_size(1000), "1.0\u{a0}kB");
        assert_eq!(format_size(1050), "1.1\u{a0}kB");
        assert_eq!(format_size(1536), "1.5\u{a0}kB");
        assert_eq!(format_size(48_213), "48.2\u{a0}kB");
        assert_eq!(format_size(999_999), "1000.0\u{a0}kB");
        assert_eq!(format_size(1_048_576), "1.0\u{a0}MB");
        assert_eq!(format_size(2_500_000_000), "2.5\u{a0}GB");
    }

    #[test]
    fn unknown_message_size_shows_a_dash() {
        assert_eq!(format_message_size(0), "—");
        assert_eq!(format_message_size(-5), "—");
        assert_eq!(format_message_size(1000), "1.0\u{a0}kB");
    }
}
