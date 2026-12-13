//! The accent colours, as libadwaita defines them (its `--accent-blue` …
//! `--accent-slate`). `Default` is libadwaita's blue (decision 4: GNOME's
//! "Default" is the desktop's own accent, which Windows and macOS do not
//! give). The Appearance tab's swatches and the live accent (task 5.6) read
//! this one table.
//!
//! GNOME captures from Ubuntu show Ubuntu's patched set instead (its blue is
//! `#0073e5`); these are libadwaita's own, as a GNOME session elsewhere and
//! the Flatpak runtime show them.

use crate::contract::{AccentColor, AccentPaintDto, ThemeName};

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

/// An sRGB colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }

    /// This colour at `alpha` (0 to 1) over nothing, as CSS.
    fn with_alpha(self, alpha: f32) -> String {
        format!("rgba({}, {}, {}, {alpha})", self.0, self.1, self.2)
    }

    /// `share` (0 to 1) of this colour laid over `under`, opaque.
    fn over(self, under: Rgb, share: f32) -> Rgb {
        let mix = |top: u8, bottom: u8| {
            (f32::from(bottom) + (f32::from(top) - f32::from(bottom)) * share).round() as u8
        };
        Rgb(
            mix(self.0, under.0),
            mix(self.1, under.1),
            mix(self.2, under.2),
        )
    }
}

/// One accent as libadwaita draws it.
struct Tones {
    /// `--accent-bg-color` (the swatch).
    bg: Rgb,
    /// `--accent-color` on a light and on a dark theme: libadwaita's
    /// "standalone" colour, the swatch with its OKLab lightness held at most
    /// 0.5 (light) or at least 0.85 (dark), for text and links. Taken from
    /// `adw_accent_color_to_standalone_rgba` (libadwaita 1.9.1).
    on_light: Rgb,
    on_dark: Rgb,
}

fn tones(accent: AccentColor) -> Tones {
    let (bg, on_light, on_dark) = match accent {
        AccentColor::Default | AccentColor::Blue => (
            Rgb(0x35, 0x84, 0xe4),
            Rgb(0x04, 0x61, 0xbe),
            Rgb(0x81, 0xd0, 0xff),
        ),
        AccentColor::Teal => (
            Rgb(0x21, 0x90, 0xa4),
            Rgb(0x00, 0x71, 0x84),
            Rgb(0x7b, 0xdf, 0xf4),
        ),
        AccentColor::Green => (
            Rgb(0x3a, 0x94, 0x4a),
            Rgb(0x15, 0x77, 0x2e),
            Rgb(0x8d, 0xe6, 0x98),
        ),
        AccentColor::Yellow => (
            Rgb(0xc8, 0x88, 0x00),
            Rgb(0x90, 0x53, 0x00),
            Rgb(0xff, 0xc0, 0x57),
        ),
        AccentColor::Orange => (
            Rgb(0xed, 0x5b, 0x00),
            Rgb(0xb6, 0x22, 0x00),
            Rgb(0xff, 0x9c, 0x5b),
        ),
        AccentColor::Red => (
            Rgb(0xe6, 0x2d, 0x42),
            Rgb(0xc0, 0x00, 0x23),
            Rgb(0xff, 0x88, 0x8c),
        ),
        AccentColor::Pink => (
            Rgb(0xd5, 0x61, 0x99),
            Rgb(0xa2, 0x32, 0x6c),
            Rgb(0xff, 0xa0, 0xd8),
        ),
        AccentColor::Purple => (
            Rgb(0x91, 0x41, 0xac),
            Rgb(0x89, 0x39, 0xa4),
            Rgb(0xfb, 0xa7, 0xff),
        ),
        AccentColor::Slate => (
            Rgb(0x6f, 0x83, 0x96),
            Rgb(0x52, 0x66, 0x78),
            Rgb(0xbb, 0xd1, 0xe5),
        ),
    };
    Tones {
        bg,
        on_light,
        on_dark,
    }
}

/// The accent's colour (the swatch), `#rrggbb`.
pub fn accent_hex(accent: AccentColor) -> String {
    tones(accent).bg.hex()
}

/// The accent's text and link colour on `theme` (libadwaita's
/// `--accent-color`).
pub fn accent_text(accent: AccentColor, theme: ThemeName) -> Rgb {
    let tones = tones(accent);
    match theme {
        ThemeName::Light => tones.on_light,
        ThemeName::Dark => tones.on_dark,
    }
}

/// libadwaita's `--view-bg-color`: what a selected row is tinted over.
pub fn view_background(theme: ThemeName) -> Rgb {
    match theme {
        ThemeName::Light => Rgb(0xff, 0xff, 0xff),
        ThemeName::Dark => Rgb(0x1d, 0x1d, 0x20),
    }
}

/// Every accent CSS variable for `theme`. The shares are the ones the
/// stylesheet used for blue before (light: the swatch at 16 % for a tint,
/// 18 % for a selected row, 22 % for a badge; dark: the text colour at 20 %
/// and 25 %, a selected row 25 % of the swatch), so Default looks as before.
pub fn accent_paint(accent: AccentColor, theme: ThemeName) -> AccentPaintDto {
    let tones = tones(accent);
    let text = accent_text(accent, theme);
    let view = view_background(theme);
    // GNOME's `apply_accent_color`: yellow alone gets dark text.
    let accent_fg = if accent == AccentColor::Yellow {
        "rgba(0, 0, 0, 0.8)".to_string()
    } else {
        "#ffffff".to_string()
    };
    let (accent_soft, selected_row, badge_bg) = match theme {
        ThemeName::Light => (
            tones.bg.with_alpha(0.16),
            tones.bg.over(view, 0.18),
            tones.bg.with_alpha(0.22),
        ),
        ThemeName::Dark => (
            text.with_alpha(0.2),
            tones.bg.over(view, 0.25),
            text.with_alpha(0.25),
        ),
    };
    AccentPaintDto {
        accent: tones.bg.hex(),
        accent_fg,
        accent_soft,
        selected_row: selected_row.hex(),
        badge_bg,
        badge_fg: text.hex(),
        link: text.hex(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const THEMES: [ThemeName; 2] = [ThemeName::Light, ThemeName::Dark];

    /// WCAG relative luminance.
    fn luminance(colour: Rgb) -> f64 {
        let channel = |value: u8| {
            let c = f64::from(value) / 255.0;
            if c <= 0.039_28 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(colour.0) + 0.7152 * channel(colour.1) + 0.0722 * channel(colour.2)
    }

    fn contrast(a: Rgb, b: Rgb) -> f64 {
        let (light, dark) = {
            let (x, y) = (luminance(a), luminance(b));
            if x > y { (x, y) } else { (y, x) }
        };
        (light + 0.05) / (dark + 0.05)
    }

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
        for theme in THEMES {
            assert_eq!(
                accent_paint(AccentColor::Default, theme),
                accent_paint(AccentColor::Blue, theme)
            );
        }
    }

    #[test]
    fn the_swatches_are_libadwaitas_accent_colours() {
        // libadwaita's `--accent-blue` … `--accent-slate`, in the tab's order
        // (the swatches of `06`, upstream colours; see the module comment).
        let expected = [
            "#3584e4", "#3584e4", "#2190a4", "#3a944a", "#c88800", "#ed5b00", "#e62d42", "#d56199",
            "#9141ac", "#6f8396",
        ];
        let shown: Vec<String> = ACCENT_COLORS.iter().map(|a| accent_hex(*a)).collect();
        assert_eq!(shown, expected);
    }

    #[test]
    fn named_accents_are_distinct_colours() {
        let named = &ACCENT_COLORS[1..];
        for (at, accent) in named.iter().enumerate() {
            let hex = accent_hex(*accent);
            assert!(
                named[at + 1..]
                    .iter()
                    .all(|other| accent_hex(*other) != hex),
                "{accent:?} shares its colour"
            );
        }
    }

    #[test]
    fn yellow_alone_gets_dark_text_on_the_accent() {
        for accent in ACCENT_COLORS {
            for theme in THEMES {
                let fg = accent_paint(accent, theme).accent_fg;
                if accent == AccentColor::Yellow {
                    assert_eq!(fg, "rgba(0, 0, 0, 0.8)");
                } else {
                    assert_eq!(fg, "#ffffff", "{accent:?}");
                }
            }
        }
    }

    #[test]
    fn links_in_every_accent_are_readable_on_the_reader() {
        for accent in ACCENT_COLORS {
            for theme in THEMES {
                let ratio = contrast(accent_text(accent, theme), view_background(theme));
                assert!(ratio >= 4.5, "{accent:?} on {theme:?}: {ratio:.2}");
            }
        }
    }

    /// Within `slack` per channel of `#rrggbb`.
    fn near(hex: &str, expected: &str, slack: u8) -> bool {
        let channels = |text: &str| {
            (0..3)
                .map(|at| u8::from_str_radix(&text[1 + at * 2..3 + at * 2], 16).unwrap())
                .collect::<Vec<_>>()
        };
        channels(hex)
            .iter()
            .zip(channels(expected))
            .all(|(a, b)| a.abs_diff(b) <= slack)
    }

    #[test]
    fn default_blue_keeps_the_stylesheets_tints() {
        // What `styles.css` held by hand before the accent became live.
        let light = accent_paint(AccentColor::Default, ThemeName::Light);
        assert_eq!(light.accent, "#3584e4");
        assert_eq!(light.accent_soft, "rgba(53, 132, 228, 0.16)");
        assert_eq!(light.badge_bg, "rgba(53, 132, 228, 0.22)");
        assert!(
            near(&light.selected_row, "#dbe8f8", 3),
            "{}",
            light.selected_row
        );
        let dark = accent_paint(AccentColor::Default, ThemeName::Dark);
        assert!(
            near(&dark.selected_row, "#26384f", 3),
            "{}",
            dark.selected_row
        );
    }

    #[test]
    fn a_selected_row_takes_the_accents_hue() {
        // 18 % of green over white; 25 % of red over the dark view.
        assert_eq!(
            accent_paint(AccentColor::Green, ThemeName::Light).selected_row,
            "#dcecde"
        );
        assert_eq!(
            accent_paint(AccentColor::Red, ThemeName::Dark).selected_row,
            "#4f2129"
        );
    }

    #[test]
    fn the_link_is_libadwaitas_standalone_accent() {
        let blue = accent_paint(AccentColor::Default, ThemeName::Light);
        assert_eq!(blue.link, "#0461be");
        let yellow = accent_paint(AccentColor::Yellow, ThemeName::Dark);
        assert_eq!(yellow.link, "#ffc057");
        assert_eq!(yellow.badge_fg, yellow.link);
    }
}
