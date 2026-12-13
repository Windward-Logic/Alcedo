//! The look following a change (task 5.6). After a setting changes or the
//! system switches light and dark, every window gets the new appearance, the
//! open message is prepared again when its look changed (GNOME's
//! `ApplyTheme`, `ReaderFontSizeChanged`), and an open Markdown preview is
//! rendered again (GNOME's `apply_font_size` reloads the preview).

use chrono::{DateTime, TimeZone};

use super::{AppState, Outcome, composing};
use crate::appearance::{appearance_of, canvas_paint};
use crate::contract::{AppearanceDto, PatchKind, SettingsDto};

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
