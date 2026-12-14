//! The engine's text and the app's language, set up first at start-up
//! (decisions 9 and 12): the catalogues ship in the app's resource folder
//! (`<resource_dir>/locale/<lang>/LC_MESSAGES/alcedo.mo`), never in
//! `/usr/share/locale`, which another package owns. `ALCEDO_LOCALEDIR`
//! (development, e2e) wins. On Linux glibc picks the language from the
//! environment; on Windows and macOS the system's preferred languages do.
//! The language found becomes [`UiLanguage`] for every window.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use alcedo_app::contract::UiLanguage;
use alcedo_i18n::InitError;
use tauri::{Env, PackageInfo};

/// What setting up the text found, kept until logging is set up.
#[derive(Debug)]
pub(crate) enum TextSetup {
    /// Catalogues bound; the language in use, `None` for English.
    Ready(Option<String>),
    /// Neither `ALCEDO_LOCALEDIR` nor a resource folder: English.
    NoFolder,
    /// The text domain could not be set up: English.
    Failed(InitError),
}

impl TextSetup {
    /// The language every window shows; English unless a catalogue is in use.
    pub(crate) fn ui_language(&self) -> UiLanguage {
        match self {
            Self::Ready(language) => UiLanguage::from_catalogue_language(language.as_deref()),
            Self::NoFolder | Self::Failed(_) => UiLanguage::En,
        }
    }

    /// Log the outcome once logging is set up.
    pub(crate) fn report(&self) {
        match self {
            Self::Ready(Some(language)) => tracing::info!(language, "text language chosen"),
            Self::Ready(None) => {
                tracing::info!("text stays in English: no catalogue for the language")
            }
            Self::NoFolder => {
                tracing::warn!("no folder for translations; Alcedo's text stays in English")
            }
            Self::Failed(err) => tracing::warn!(%err, "Alcedo's text stays in English"),
        }
    }
}

/// Bind the engine's text domain to this app's catalogues and find the
/// language. Call while the process has one thread: it calls setlocale.
pub(crate) fn set_up_text(domain: &str, package: &PackageInfo) -> TextSetup {
    let resources = tauri::utils::platform::resource_dir(package, &Env::default()).ok();
    let Some(dir) = catalogue_dir(std::env::var_os("ALCEDO_LOCALEDIR"), resources.as_deref())
    else {
        return TextSetup::NoFolder;
    };
    match alcedo_i18n::init_with_dir(domain, &dir, &preferred_languages()) {
        Ok(language) => TextSetup::Ready(language),
        Err(err) => TextSetup::Failed(err),
    }
}

/// `ALCEDO_LOCALEDIR` when set and not empty, else `locale` in the resource
/// folder, else none.
fn catalogue_dir(override_dir: Option<OsString>, resources: Option<&Path>) -> Option<PathBuf> {
    override_dir
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| resources.map(|dir| dir.join("locale")))
}

/// The system's preferred display languages, most wanted first.
#[cfg(any(windows, target_os = "macos"))]
fn preferred_languages() -> Vec<String> {
    native_desktop::ui_languages::preferred_ui_languages()
}

/// None on Linux: glibc reads `LANGUAGE`, `LC_ALL`, `LC_MESSAGES` and `LANG`.
#[cfg(not(any(windows, target_os = "macos")))]
fn preferred_languages() -> Vec<String> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_folder_is_the_override_else_the_resource_folder() {
        let resources = Path::new("/usr/lib/alcedo-desktop");
        let cases = [
            (Some("/dev/locale"), Some(resources), Some("/dev/locale")),
            (Some("/dev/locale"), None, Some("/dev/locale")),
            (
                None,
                Some(resources),
                Some("/usr/lib/alcedo-desktop/locale"),
            ),
            (
                Some(""),
                Some(resources),
                Some("/usr/lib/alcedo-desktop/locale"),
            ),
            (None, None, None),
        ];
        for (override_dir, resources, expected) in cases {
            assert_eq!(
                catalogue_dir(override_dir.map(OsString::from), resources),
                expected.map(PathBuf::from),
                "{override_dir:?} {resources:?}"
            );
        }
    }

    #[test]
    fn only_a_catalogue_in_use_changes_the_language_from_english() {
        let cases = [
            (TextSetup::Ready(Some("de".into())), UiLanguage::De),
            (TextSetup::Ready(Some("fr".into())), UiLanguage::Fr),
            (TextSetup::Ready(None), UiLanguage::En),
            (TextSetup::NoFolder, UiLanguage::En),
            (
                TextSetup::Failed(InitError::LocaleUnavailable),
                UiLanguage::En,
            ),
        ];
        for (setup, expected) in cases {
            assert_eq!(setup.ui_language(), expected, "{setup:?}");
        }
    }
}
