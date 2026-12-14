//! The look every window applies (task 5.6): the theme Rust resolved from the
//! `color-scheme` setting and the system's answer, the accent's colours, and
//! the application text size. The page sets them on its root and works out
//! nothing itself.

use serde::{Deserialize, Serialize};

/// The theme in effect: `color-scheme` with `system` answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum ThemeName {
    Light,
    Dark,
}

/// The language the app's text is in, decided once in Rust at start-up
/// (`ui_language`): the engine's catalogue and the page's text agree, and
/// the page never asks the browser.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum UiLanguage {
    #[default]
    En,
    De,
    Es,
    Fr,
    It,
}

/// What the page sets on each window's root: `data-theme`, the accent's CSS
/// variables, and the root text size every `rem` is measured from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AppearanceDto {
    pub theme: ThemeName,
    pub accent: AccentPaintDto,
    /// GNOME's `application-font-size`, in pixels.
    pub application_font_px: u8,
}

/// The accent's colours for the theme in effect, each a CSS colour Rust made
/// from its own table (`#rrggbb` or `rgba(…)`), one per CSS variable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AccentPaintDto {
    /// `--accent`: libadwaita's `--accent-bg-color`.
    pub accent: String,
    /// `--accent-fg`: text on the accent (dark on yellow, as GNOME's).
    pub accent_fg: String,
    /// `--accent-soft`: a pressed or active button's tint.
    pub accent_soft: String,
    /// `--selected-row`: a selected list row (opaque).
    pub selected_row: String,
    /// `--badge-bg` and `--badge-fg`: the unread counts.
    pub badge_bg: String,
    pub badge_fg: String,
    /// `--link`: libadwaita's `--accent-color`, which GNOME's reader also
    /// uses for links.
    pub link: String,
}
