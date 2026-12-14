//! The look in effect (task 5.6), from the settings and the system's answer:
//! the theme `color-scheme` resolves to, what each window's root gets, and
//! the colours the mail canvas (reader and Markdown preview) is painted in.
//! Pure: the page reports whether the system is dark, and applies what this
//! gives back.

use crate::accent_colors::{accent_paint, accent_text, view_background};
use crate::contract::{AppearanceDto, ColorScheme, SettingsDto, ThemeName};
use crate::reader_body::CanvasPaint;

/// GNOME's `AdwStyleManager` with `color-scheme`: `system` follows the
/// desktop, `light` and `dark` hold whatever it says.
pub fn resolve_theme(scheme: ColorScheme, system_dark: bool) -> ThemeName {
    match scheme {
        ColorScheme::Light => ThemeName::Light,
        ColorScheme::Dark => ThemeName::Dark,
        ColorScheme::System if system_dark => ThemeName::Dark,
        ColorScheme::System => ThemeName::Light,
    }
}

/// The theme the native window frame (title bar, borders) takes. `Some` for
/// a forced scheme; `None` for `system`, which means the frame follows the
/// desktop and is never pinned, so a later switch of the desktop still reaches
/// it. (GNOME's `AdwStyleManager` does the same for its windows.)
pub fn frame_theme(scheme: ColorScheme) -> Option<ThemeName> {
    match scheme {
        ColorScheme::Light => Some(ThemeName::Light),
        ColorScheme::Dark => Some(ThemeName::Dark),
        ColorScheme::System => None,
    }
}

/// The desktop's answer as a window can give it when the app starts, before
/// the page has reported: what the window itself shows, but only while the
/// window follows the desktop. A forced frame shows the forced theme, which
/// says nothing about the desktop.
pub fn desktop_is_dark_at_start(scheme: ColorScheme, window_is_dark: bool) -> Option<bool> {
    frame_theme(scheme).is_none().then_some(window_is_dark)
}

/// What every window applies.
pub fn appearance_of(settings: &SettingsDto, system_dark: bool) -> AppearanceDto {
    let theme = resolve_theme(settings.color_scheme, system_dark);
    AppearanceDto {
        theme,
        accent: accent_paint(settings.accent_color, theme),
        application_font_px: settings.application_font_size,
    }
}

/// The mail canvas: libadwaita's view colours for the theme (the
/// stylesheet's `--view-bg` and `--view-fg`) and the accent's text colour for
/// links, as GNOME's reader takes `accent_color`.
pub fn canvas_paint(settings: &SettingsDto, system_dark: bool) -> CanvasPaint {
    let theme = resolve_theme(settings.color_scheme, system_dark);
    let (scheme, text) = match theme {
        ThemeName::Light => ("light", "#1e1e1e"),
        ThemeName::Dark => ("dark", "#ffffff"),
    };
    CanvasPaint {
        scheme,
        canvas: view_background(theme).hex(),
        text: text.to_string(),
        link: accent_text(settings.accent_color, theme).hex(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::AccentColor;

    fn with(scheme: ColorScheme, accent: AccentColor, app_px: u8) -> SettingsDto {
        SettingsDto {
            color_scheme: scheme,
            accent_color: accent,
            application_font_size: app_px,
            ..SettingsDto::default()
        }
    }

    #[test]
    fn system_follows_the_desktop_and_light_or_dark_hold() {
        assert_eq!(resolve_theme(ColorScheme::System, false), ThemeName::Light);
        assert_eq!(resolve_theme(ColorScheme::System, true), ThemeName::Dark);
        for system_dark in [false, true] {
            assert_eq!(
                resolve_theme(ColorScheme::Light, system_dark),
                ThemeName::Light
            );
            assert_eq!(
                resolve_theme(ColorScheme::Dark, system_dark),
                ThemeName::Dark
            );
        }
    }

    #[test]
    fn only_a_forced_scheme_pins_the_window_frame() {
        assert_eq!(frame_theme(ColorScheme::Light), Some(ThemeName::Light));
        assert_eq!(frame_theme(ColorScheme::Dark), Some(ThemeName::Dark));
        assert_eq!(frame_theme(ColorScheme::System), None);
    }

    #[test]
    fn the_window_speaks_for_the_desktop_only_while_it_follows_it() {
        assert_eq!(
            desktop_is_dark_at_start(ColorScheme::System, true),
            Some(true)
        );
        assert_eq!(
            desktop_is_dark_at_start(ColorScheme::System, false),
            Some(false)
        );
        for forced in [ColorScheme::Light, ColorScheme::Dark] {
            assert_eq!(desktop_is_dark_at_start(forced, true), None);
        }
    }

    #[test]
    fn the_appearance_carries_the_theme_accent_and_text_size() {
        let shown = appearance_of(&with(ColorScheme::Dark, AccentColor::Green, 18), false);
        assert_eq!(shown.theme, ThemeName::Dark);
        assert_eq!(
            shown.accent,
            accent_paint(AccentColor::Green, ThemeName::Dark)
        );
        assert_eq!(shown.application_font_px, 18);
    }

    #[test]
    fn the_canvas_is_the_themes_view_and_links_take_the_accent() {
        let light = canvas_paint(&with(ColorScheme::Light, AccentColor::Default, 14), true);
        assert_eq!(
            (
                light.scheme,
                light.canvas.as_str(),
                light.text.as_str(),
                light.link.as_str()
            ),
            ("light", "#ffffff", "#1e1e1e", "#0461be")
        );
        let dark = canvas_paint(&with(ColorScheme::System, AccentColor::Orange, 14), true);
        assert_eq!(
            (
                dark.scheme,
                dark.canvas.as_str(),
                dark.text.as_str(),
                dark.link.as_str()
            ),
            ("dark", "#1d1d20", "#ffffff", "#ff9c5b")
        );
    }

    /// A variable's value in the stylesheet's light (`:root`) or dark block.
    fn stylesheet_value(dark: bool, name: &str) -> String {
        let css = include_str!("../../../desktop/src/styles.css");
        let block = if dark {
            let at = css
                .find(":root[data-theme='dark'] {")
                .expect("styles.css has a dark block");
            &css[at..]
        } else {
            &css[css.find(":root {").expect("styles.css has a root block")..]
        };
        let block = &block[..block.find('}').expect("the block ends")];
        let key = format!("{name}:");
        let at = block
            .find(&key)
            .unwrap_or_else(|| panic!("{name} in the block, dark: {dark}"));
        let rest = &block[at + key.len()..];
        rest[..rest.find(';').expect("value ends")]
            .trim()
            .to_string()
    }

    #[test]
    fn the_stylesheet_agrees_with_rust_before_the_first_snapshot() {
        for (dark, scheme, theme) in [
            (false, ColorScheme::Light, ThemeName::Light),
            (true, ColorScheme::Dark, ThemeName::Dark),
        ] {
            let paint = canvas_paint(&with(scheme, AccentColor::Default, 14), false);
            assert_eq!(paint.canvas, stylesheet_value(dark, "--view-bg"));
            assert_eq!(paint.text, stylesheet_value(dark, "--view-fg"));
            let accent = accent_paint(AccentColor::Default, theme);
            for (name, value) in [
                ("--accent-soft", &accent.accent_soft),
                ("--selected-row", &accent.selected_row),
                ("--badge-bg", &accent.badge_bg),
                ("--badge-fg", &accent.badge_fg),
                ("--link", &accent.link),
            ] {
                assert_eq!(&stylesheet_value(dark, name), value, "{name}, dark: {dark}");
            }
        }
        let light = accent_paint(AccentColor::Default, ThemeName::Light);
        assert_eq!(stylesheet_value(false, "--accent"), light.accent);
        assert_eq!(stylesheet_value(false, "--accent-fg"), light.accent_fg);
    }
}
