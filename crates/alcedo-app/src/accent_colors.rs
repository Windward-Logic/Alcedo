//! The accent colours, as libadwaita defines them (its `--accent-blue` …
//! `--accent-slate`). `Default` is libadwaita's blue (decision 4: GNOME's
//! "Default" is the desktop's own accent, which Windows and macOS do not
//! give). The Appearance tab's swatches use these; the live accent (task
//! 5.6) reads the same table.
//!
//! GNOME captures from Ubuntu show Ubuntu's patched set instead (its blue is
//! `#0073e5`); these are libadwaita's own, as a GNOME session elsewhere and
//! the Flatpak runtime show them.

use crate::contract::AccentColor;

/// Every accent in the order the Appearance tab shows them, `Default` first.
pub const ACCENT_COLORS: [AccentColor; 10] = [
    AccentColor::Default,
    AccentColor::Blue,
    AccentColor::Teal,
    AccentColor::Green,
    AccentColor::Yellow,
    AccentColor::Orange,
    AccentColor::Red,
    AccentColor::Pink,
    AccentColor::Purple,
    AccentColor::Slate,
];

/// The accent's colour, `#rrggbb`.
pub fn accent_hex(accent: AccentColor) -> &'static str {
    match accent {
        AccentColor::Default | AccentColor::Blue => "#3584e4",
        AccentColor::Teal => "#2190a4",
        AccentColor::Green => "#3a944a",
        AccentColor::Yellow => "#c88800",
        AccentColor::Orange => "#ed5b00",
        AccentColor::Red => "#e62d42",
        AccentColor::Pink => "#d56199",
        AccentColor::Purple => "#9141ac",
        AccentColor::Slate => "#6f8396",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_accent_is_listed_once_default_first() {
        assert_eq!(ACCENT_COLORS[0], AccentColor::Default);
        for (at, accent) in ACCENT_COLORS.iter().enumerate() {
            assert!(
                !ACCENT_COLORS[at + 1..].contains(accent),
                "{accent:?} twice"
            );
        }
    }

    #[test]
    fn default_is_libadwaitas_blue() {
        assert_eq!(accent_hex(AccentColor::Default), "#3584e4");
        assert_eq!(
            accent_hex(AccentColor::Default),
            accent_hex(AccentColor::Blue)
        );
    }

    #[test]
    fn named_accents_are_distinct_colours() {
        let named = &ACCENT_COLORS[1..];
        for (at, accent) in named.iter().enumerate() {
            let hex = accent_hex(*accent);
            assert!(hex.len() == 7 && hex.starts_with('#'), "{hex}");
            assert!(
                named[at + 1..]
                    .iter()
                    .all(|other| accent_hex(*other) != hex),
                "{accent:?} shares its colour"
            );
        }
    }
}
