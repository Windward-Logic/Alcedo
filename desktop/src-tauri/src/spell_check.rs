//! Spell checking in the message body. WebView2 and WKWebView check the
//! spelling of editable text by themselves, in the system's languages.
//! WebKitGTK does only once its web context is told to, and only in the
//! languages it is given, with the Enchant dictionaries installed on the
//! system; this tells it, once, at start. Whether a field is checked is the
//! page's `spellcheck` attribute, which follows GNOME's `spell-check-inline`.

/// The dictionaries to ask WebKitGTK for: GNOME's `spell-check-language` when
/// one is set (`en_US`), else the user's own languages as GLib lists them
/// (`en_US.UTF-8`, `en_US`, `en`, `C`), without the encoded forms and `C`.
/// A language with no dictionary installed is skipped by WebKitGTK.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn chosen_languages(setting: &str, system: &[String]) -> Vec<String> {
    let language = setting.trim();
    if is_language_name(language) {
        return vec![language.to_string()];
    }
    system
        .iter()
        .map(|name| name.trim())
        .filter(|name| is_language_name(name) && !matches!(*name, "C" | "POSIX"))
        .map(str::to_string)
        .collect()
}

fn is_language_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '@'))
}

/// Turn WebKitGTK's spell checker on for the window's web context.
#[cfg(target_os = "linux")]
pub fn enable(window: &tauri::WebviewWindow, setting: &str) -> tauri::Result<()> {
    use webkit2gtk::{WebContextExt, WebViewExt};

    let system: Vec<String> = gtk::glib::language_names()
        .into_iter()
        .map(|name| name.to_string())
        .collect();
    let languages = chosen_languages(setting, &system);
    window.with_webview(move |webview| {
        let Some(context) = webview.inner().context() else {
            tracing::warn!("no web context; spell checking stays off");
            return;
        };
        let names: Vec<&str> = languages.iter().map(String::as_str).collect();
        context.set_spell_checking_languages(&names);
        context.set_spell_checking_enabled(true);
        tracing::debug!(languages = names.len(), "spell checking on");
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn system(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn an_empty_setting_takes_the_users_languages_without_encodings_or_c() {
        let names = system(&["de_DE.UTF-8", "de_DE", "de.UTF-8", "de", "C"]);
        assert_eq!(chosen_languages("", &names), ["de_DE", "de"]);
        assert_eq!(chosen_languages("  ", &names), ["de_DE", "de"]);
        assert!(chosen_languages("", &system(&["C", "POSIX"])).is_empty());
    }

    #[test]
    fn a_set_language_is_asked_for_and_nonsense_is_not() {
        let names = system(&["en_US", "en"]);
        assert_eq!(chosen_languages(" de_DE ", &names), ["de_DE"]);
        assert_eq!(chosen_languages("sr@latin", &names), ["sr@latin"]);
        assert_eq!(chosen_languages("en_US,../x", &names), ["en_US", "en"]);
    }
}
