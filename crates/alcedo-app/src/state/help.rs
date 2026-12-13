//! Help, the keyboard shortcuts dialog and About.
//!
//! - F1, "Help" and every "?" button open the help window at a section
//!   ([`Effect::OpenHelp`]); the window itself belongs to the host (5.8).
//! - The keyboard shortcuts dialog and About are dialogs over the main
//!   window, as GNOME's `adw::ShortcutsDialog` and `adw::AboutDialog`; they
//!   open and close here. The shortcuts dialog lists every command with a
//!   key, the user's own keys included, and follows a change while open.

use alcedo_i18n::tr;

use super::{AppState, Effect, Outcome};
use crate::actions::{Overrides, shortcut_sections};
use crate::contract::{AboutDialogDto, HelpTopic, PatchKind, ShortcutsDialogDto};

/// What GNOME's About says (`.license("GPL-3.0-or-later")`).
const LICENSE: &str = "GPL-3.0-or-later";
const LICENSE_URL: &str = "https://www.gnu.org/licenses/gpl-3.0.html";

#[derive(Debug, Default)]
pub(super) struct HelpDialogs {
    shortcuts_open: bool,
    about_open: bool,
    /// The dialogs as last sent.
    shown_shortcuts: Option<ShortcutsDialogDto>,
    shown_about: Option<AboutDialogDto>,
}

/// The help window at `topic`; the overview when none is named.
pub(super) fn open_help(topic: Option<HelpTopic>, out: &mut Outcome) {
    let topic = topic.unwrap_or_default();
    tracing::debug!(topic = topic.anchor(), "help asked for");
    out.effects.push(Effect::OpenHelp { topic });
}

pub(super) fn open_shortcuts(state: &mut AppState) {
    state.help.shortcuts_open = true;
}

pub(super) fn close_shortcuts(state: &mut AppState) {
    state.help.shortcuts_open = false;
}

pub(super) fn open_about(state: &mut AppState) {
    state.help.about_open = true;
}

pub(super) fn close_about(state: &mut AppState) {
    state.help.about_open = false;
}

/// Send each dialog that changed.
pub(super) fn refresh(state: &mut AppState, out: &mut Outcome) {
    let shortcuts = state.shortcuts_dto();
    if state.help.shown_shortcuts != shortcuts {
        state.help.shown_shortcuts = shortcuts.clone();
        out.patch(PatchKind::Shortcuts { dialog: shortcuts });
    }
    let about = state.about_dto();
    if state.help.shown_about != about {
        state.help.shown_about = about.clone();
        out.patch(PatchKind::About { dialog: about });
    }
}

impl AppState {
    pub(super) fn shortcuts_dto(&self) -> Option<ShortcutsDialogDto> {
        self.help.shortcuts_open.then(|| ShortcutsDialogDto {
            title: tr!("Keyboard Shortcuts"),
            close: tr!("Close"),
            sections: shortcut_sections(&Overrides::saved(
                &self.settings.keyboard_shortcut_overrides,
            )),
        })
    }

    pub(super) fn about_dto(&self) -> Option<AboutDialogDto> {
        self.help.about_open.then(|| AboutDialogDto {
            title: tr!("About"),
            // A name, not a word: never translated.
            name: "Alcedo".to_string(),
            version: self.config.version.clone(),
            close: tr!("Close"),
            legal: tr!("Legal"),
            back: tr!("Back"),
            license: LICENSE.to_string(),
            license_url: LICENSE_URL.to_string(),
        })
    }
}
