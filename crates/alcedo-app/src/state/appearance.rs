//! The look following a change (task 5.6). After a setting changes or the
//! system switches light and dark, every window gets the new appearance, the
//! open message is prepared again when its look changed (GNOME's
//! `ApplyTheme`, `ReaderFontSizeChanged`), and an open Markdown preview is
//! rendered again (GNOME's `apply_font_size` reloads the preview).

use chrono::{DateTime, TimeZone};

use super::desktop::window_state::frame_theme_call;
use super::{AppState, Outcome, composing};
use crate::appearance::{appearance_of, canvas_paint, frame_theme};
use crate::contract::{AppearanceDto, PatchKind, SettingsDto, ThemeName};

/// What the look depended on before a change.
pub(super) struct Before {
    settings: SettingsDto,
    system_dark: bool,
}

impl Before {
    pub(super) fn take(state: &AppState) -> Self {
        Self {
            settings: state.settings.clone(),
            system_dark: state.system_dark,
        }
    }

    /// The settings are still what they were.
    pub(super) fn has_settings(&self, settings: &SettingsDto) -> bool {
        self.settings == *settings
    }
}

/// The appearance every window applies now.
pub(super) fn appearance(state: &AppState) -> AppearanceDto {
    appearance_of(&state.settings, state.system_dark)
}

/// The system answered light or dark (on start and on each switch).
pub(super) fn set_system_dark<Tz: TimeZone>(
    state: &mut AppState,
    dark: bool,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    let before = Before::take(state);
    state.system_dark = dark;
    follow(state, &before, now, out);
}

/// Send what changed since `before` to every window and to the documents.
pub(super) fn follow<Tz: TimeZone>(
    state: &mut AppState,
    before: &Before,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    follow_frame(state, before, out);
    let was = appearance_of(&before.settings, before.system_dark);
    let is = appearance(state);
    if was != is {
        out.patch(PatchKind::Appearance {
            appearance: Box::new(is),
        });
    }
    let (old, new) = (&before.settings, &state.settings);
    let paint_changed =
        canvas_paint(old, before.system_dark) != canvas_paint(new, state.system_dark);
    let reader_changed = paint_changed
        || old.reader_font_size != new.reader_font_size
        || old.list_density != new.list_density;
    let previews_changed = paint_changed || old.editor_font_size != new.editor_font_size;
    if reader_changed {
        state.refresh_document(now, out);
    }
    if previews_changed {
        composing::refresh_previews(state, out);
    }
}

impl AppState {
    /// The theme every window's frame takes now ([`frame_theme`]): the desktop
    /// gives it to a window it opens later.
    pub fn frame_theme(&self) -> Option<ThemeName> {
        frame_theme(self.settings.color_scheme)
    }
}

/// Tell the desktop when the frame theme changed. While a theme is forced, a
/// change of what the page says the system is also tells it again: the
/// desktop's own switch can undo a forced theme (tao's portal watcher
/// applies it to every window), and telling it twice changes nothing.
fn follow_frame(state: &AppState, before: &Before, out: &mut Outcome) {
    let now = state.frame_theme();
    let was = frame_theme(before.settings.color_scheme);
    let undone = now.is_some() && before.system_dark != state.system_dark;
    if now != was || undone {
        out.effects.push(frame_theme_call(now));
    }
}
