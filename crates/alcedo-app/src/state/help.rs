//! Help, the keyboard shortcuts dialog and About.
//!
//! - F1, "Help" and every "?" button open the help window at a section
//!   ([`Effect::OpenHelp`]), in the theme in effect; an extension's page may
//!   name a section an extension added too ([`HelpPageSections`]). The window
//!   itself
//!   belongs to the host. Once it was opened, a change of theme (a setting,
//!   or the system's when the setting follows it) loads it again in the new
//!   theme at the last section ([`Effect::ReloadHelp`]), as GNOME re-themes
//!   its open help window.
//! - The keyboard shortcuts dialog and About are dialogs over the main
//!   window, as GNOME's `adw::ShortcutsDialog` and `adw::AboutDialog`; they
//!   open and close here. The shortcuts dialog lists every command with a
//!   key, the user's own keys included, and follows a change while open.

use alcedo_i18n::tr;

use super::{AppState, Effect, Outcome, appearance};
use crate::actions::{Overrides, shortcut_sections};
use crate::contract::{
    AboutDialogDto, HelpPlace, HelpTopic, PatchKind, ShortcutsDialogDto, THIRD_PARTY_LICENSES_PATH,
    ThemeName, ThirdPartyLicensesDto,
};
use crate::help_sections::HelpPageSections;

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
    /// The help window's last section and the theme it was loaded in, once
    /// it was opened. The host may have closed it since; a reload of a
    /// window that is gone does nothing there.
    help_window: Option<(HelpPlace, ThemeName)>,
    /// The sections extensions added to the page the host serves.
    sections: HelpPageSections,
}

/// The help window at `topic`; the overview when none is named.
pub(super) fn open_help(state: &mut AppState, topic: Option<HelpTopic>, out: &mut Outcome) {
    open_at(state, HelpPlace::Topic(topic.unwrap_or_default()), out);
}

/// The help window at the section `anchor` names, if the page has it. Other
/// text (it comes from an extension's page) opens nothing and is not logged.
pub(super) fn open_help_section(state: &mut AppState, anchor: &str, out: &mut Outcome) {
    match state.help.sections.place(anchor) {
        Some(place) => open_at(state, place, out),
        None => tracing::debug!(
            length = anchor.len(),
            "help asked for at a section the page does not have"
        ),
    }
}

fn open_at(state: &mut AppState, place: HelpPlace, out: &mut Outcome) {
    let theme = appearance::appearance(state).theme;
    tracing::debug!(section = place.anchor(), "help asked for");
    state.help.help_window = Some((place.clone(), theme));
    out.effects.push(Effect::OpenHelp { place, theme });
}

/// An opened help window follows a change of theme.
fn follow_theme(state: &mut AppState, out: &mut Outcome) {
    let Some((place, shown)) = &state.help.help_window else {
        return;
    };
    let theme = appearance::appearance(state).theme;
    if theme == *shown {
        return;
    }
    let place = place.clone();
    state.help.help_window = Some((place.clone(), theme));
    out.effects.push(Effect::ReloadHelp { place, theme });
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

/// Send each dialog that changed; reload help in a new theme.
pub(super) fn refresh(state: &mut AppState, out: &mut Outcome) {
    follow_theme(state, out);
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
    /// The sections extensions added to the help page the host serves, so
    /// an extension's page may open Help at one of them
    /// ([`Intent::OpenHelpSection`](crate::contract::Intent::OpenHelpSection)).
    /// Without this call only the bundled topics open.
    pub fn with_help_sections(mut self, sections: HelpPageSections) -> Self {
        self.help.sections = sections;
        self
    }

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
            third_party: self
                .config
                .has_third_party_licenses
                .then(|| ThirdPartyLicensesDto {
                    title: tr!("Third-Party Licenses"),
                    url: format!("{}{THIRD_PARTY_LICENSES_PATH}", self.config.mail_origin),
                }),
        })
    }
}
