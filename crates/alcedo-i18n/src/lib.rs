//! Translated UI text through the system gettext in glibc, linked dynamically.
//!
//! That is the Linux back end. Windows and macOS have no glibc, so there
//! Alcedo reads the compiled catalogues itself (see `portable` and [`mo`]):
//! [`init_with_dir`] picks the first of the user's preferred languages that
//! has one. Without it (as after [`init`]) their text stays in English.
//!
//! Each crate that shows text declares its gettext domain once at its root:
//!
//! ```ignore
//! const I18N_DOMAIN: &str = "alcedo";
//! ```
//!
//! and then uses the macros, which look that constant up in the calling crate.
//! `scripts/i18n.py extract` finds strings by the macro names `tr!`, `trs!`,
//! `trc!`, `trf!`, `ntr!` and `n_!`, so the first argument must be a plain
//! string literal. Write whole sentences with named `{placeholders}` and use `ntr!`
//! for anything counted; never join translated pieces, and never compare or
//! store translated text.

#![cfg_attr(not(test), deny(clippy::too_many_lines))]

use std::collections::HashMap;
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Where installed catalogues live. Packaging sets `ALCEDO_INSTALL_LOCALEDIR`
/// at build time (the Flatpak uses `/app/share/locale`). It is a different name
/// from the run-time `ALCEDO_LOCALEDIR`, so a developer's override never ends
/// up compiled into a release build.
const DEFAULT_LOCALE_DIR: &str = match option_env!("ALCEDO_INSTALL_LOCALEDIR") {
    Some(dir) => dir,
    None => "/usr/share/locale",
};

/// gettext separates a message context from its msgid with EOT.
const CONTEXT_SEPARATOR: char = '\u{4}';

#[cfg(target_os = "linux")]
mod glibc;
mod language;
pub mod mo;
#[cfg(any(not(target_os = "linux"), test))]
mod portable;
#[cfg(test)]
mod test_mo;

#[cfg(target_os = "linux")]
use glibc as backend;
#[cfg(not(target_os = "linux"))]
use portable as backend;

pub use language::pick_language;
pub use mo::{Catalogue, MoError, parse_mo};

/// Why an app's text stays in English after [`init`].
#[derive(Debug, thiserror::Error)]
pub enum InitError {
    #[error("the locale directory {0:?} is not usable text")]
    LocaleDirNotText(PathBuf),
    #[error("{0:?} is not a valid gettext domain")]
    BadDomain(String),
    #[error("gettext could not bind the {0} text domain")]
    BindFailed(String),
    #[error("the desktop locale is not installed (see `locale -a`)")]
    LocaleUnavailable,
}

/// The directory to read catalogues from: `ALCEDO_LOCALEDIR` at run time (for
/// development and tests), else the install location.
pub fn locale_dir() -> PathBuf {
    std::env::var_os("ALCEDO_LOCALEDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_LOCALE_DIR))
}

/// Apply the user's locale and point gettext at `domain`'s catalogues.
///
/// Call at the very start of the program, before any thread is spawned:
/// `setlocale` is not thread-safe, and threads may format text before GTK
/// would set the locale itself. The language comes from `LANGUAGE`, `LC_ALL`,
/// `LC_MESSAGES` and `LANG`. Calling it again for another domain is fine.
/// Logging may not be set up yet, so the caller reports the error.
/// Outside Linux this always succeeds and text stays in English.
pub fn init(domain: &str) -> Result<(), InitError> {
    backend::init(domain)
}

/// Like [`init`], with `domain`'s catalogues in `dir`
/// (`<dir>/<language>/LC_MESSAGES/<domain>.mo`), for an app that carries
/// its own. Returns the language in use, as its catalogue folder names it
/// (`de`); `None` means English.
///
/// On Linux glibc chooses from the environment, as for [`init`], and
/// `preferred` is not used: the answer is the `Language:` of the catalogue
/// glibc loaded. Elsewhere the first of `preferred` (the system's preferred
/// languages, most wanted first) with a catalogue is used; see
/// [`pick_language`]. A catalogue that cannot be read or is not valid
/// (see [`parse_mo`]) leaves the text in English. Call it as early as
/// [`init`], for the same reasons.
pub fn init_with_dir(
    domain: &str,
    dir: &Path,
    preferred: &[String],
) -> Result<Option<String>, InitError> {
    backend::init_with_dir(domain, dir, preferred)
}

/// Translate `msgid` in `domain`; returns it unchanged when there is no
/// translation.
pub fn translate(domain: &str, msgid: &str) -> String {
    backend::translate(domain, msgid)
}

/// Translate `msgid` within a context that tells translators how it is used
/// (for example a button versus a heading).
pub fn translate_in_context(domain: &str, context: &str, msgid: &str) -> String {
    let key = format!("{context}{CONTEXT_SEPARATOR}{msgid}");
    let translated = translate(domain, &key);
    if translated == key {
        msgid.to_string()
    } else {
        translated
    }
}

/// Pick the singular or plural form for `count` in the user's language.
pub fn translate_plural(domain: &str, singular: &str, plural: &str, count: u64) -> String {
    backend::translate_plural(domain, singular, plural, count)
}

/// Translations already leaked by [`translate_static`], by domain and English
/// text. Guarded by a mutex; the critical section only does a map lookup or
/// insert (the gettext lookup for a new entry runs inside it, once per text).
type StaticCache = HashMap<(&'static str, &'static str), &'static str>;
static STATIC_TRANSLATIONS: Mutex<Option<StaticCache>> = Mutex::new(None);

/// Like [`translate`], for APIs that take `&'static str` (menu labels,
/// empty-state text, help navigation). Each distinct text is leaked once and
/// then reused, so memory is bounded by the number of such literals, not by
/// how often the UI is rebuilt. The language cannot change while the app runs.
pub fn translate_static(domain: &'static str, msgid: &'static str) -> &'static str {
    let mut guard = STATIC_TRANSLATIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let cache = guard.get_or_insert_with(HashMap::new);
    cache
        .entry((domain, msgid))
        .or_insert_with(|| Box::leak(translate(domain, msgid).into_boxed_str()))
}

/// Replace each `{name}` in `template` with the matching value. Unknown names
/// are left as written. One pass over the template, so a value that itself
/// contains `{name}` is never substituted again.
pub fn fill(template: &str, args: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let name = &after[..close];
        match args.iter().find(|(key, _)| *key == name) {
            Some((_, value)) => out.push_str(&value.to_string()),
            None => {
                out.push('{');
                out.push_str(name);
                out.push('}');
            }
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

/// `tr!("Open")` is the translation of a fixed string in the calling crate's
/// `I18N_DOMAIN`.
// `crate::I18N_DOMAIN` deliberately names the calling crate's domain.
#[allow(clippy::crate_in_macro_def)]
#[macro_export]
macro_rules! tr {
    ($msgid:literal) => {
        $crate::translate(crate::I18N_DOMAIN, $msgid)
    };
}

/// `trs!("Open")` is [`tr!`] for APIs that need a `&'static str`.
// `crate::I18N_DOMAIN` deliberately names the calling crate's domain.
#[allow(clippy::crate_in_macro_def)]
#[macro_export]
macro_rules! trs {
    ($msgid:literal) => {
        $crate::translate_static(crate::I18N_DOMAIN, $msgid)
    };
}

/// `n_!("Unread")` marks text for translation without translating it, for
/// `const` and `static` tables built before the locale is known. Translate it
/// where it is shown with [`trm!`]; keep using the untranslated value as a key.
#[macro_export]
macro_rules! n_ {
    ($msgid:literal) => {
        $msgid
    };
}

/// `trm!(text)` translates a `&'static str` that was marked with [`n_!`].
// `crate::I18N_DOMAIN` deliberately names the calling crate's domain.
#[allow(clippy::crate_in_macro_def)]
#[macro_export]
macro_rules! trm {
    ($marked:expr) => {
        $crate::translate_static(crate::I18N_DOMAIN, $marked)
    };
}

/// `trc!("button", "Open")` translates with a context for translators.
// `crate::I18N_DOMAIN` deliberately names the calling crate's domain.
#[allow(clippy::crate_in_macro_def)]
#[macro_export]
macro_rules! trc {
    ($context:literal, $msgid:literal) => {
        $crate::translate_in_context(crate::I18N_DOMAIN, $context, $msgid)
    };
}

/// `trf!("Saved {name}.", name = value)` translates a sentence and then fills
/// its named placeholders, so word order can differ by language.
// `crate::I18N_DOMAIN` deliberately names the calling crate's domain.
#[allow(clippy::crate_in_macro_def)]
#[macro_export]
macro_rules! trf {
    ($msgid:literal $(, $name:ident = $value:expr)+ $(,)?) => {
        $crate::fill(
            &$crate::translate(crate::I18N_DOMAIN, $msgid),
            &[$((stringify!($name), &$value as &dyn ::std::fmt::Display)),+],
        )
    };
}

/// `ntr!("{n} message", "{n} messages", count)` picks the plural form for
/// `count` and fills `{n}` with it. Extra named values may follow `count`.
// `crate::I18N_DOMAIN` deliberately names the calling crate's domain.
#[allow(clippy::crate_in_macro_def)]
#[macro_export]
macro_rules! ntr {
    ($singular:literal, $plural:literal, $count:expr $(, $name:ident = $value:expr)* $(,)?) => {{
        let count: u64 = $count as u64;
        $crate::fill(
            &$crate::translate_plural(crate::I18N_DOMAIN, $singular, $plural, count),
            &[("n", &count as &dyn ::std::fmt::Display)
              $(, (stringify!($name), &$value as &dyn ::std::fmt::Display))*],
        )
    }};
}

/// The macros read the domain from the calling crate's root, as in any user crate.
#[cfg(test)]
const I18N_DOMAIN: &str = "alcedo-i18n-tests";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_named_placeholders_in_any_order() {
        let text = fill("{b} then {a}", &[("a", &1), ("b", &"two")]);
        assert_eq!(text, "two then 1");
    }

    #[test]
    fn leaves_unknown_and_unclosed_placeholders_as_written() {
        assert_eq!(fill("x {nope} y", &[("a", &1)]), "x {nope} y");
        assert_eq!(fill("x {open", &[("open", &1)]), "x {open");
    }

    #[test]
    fn does_not_substitute_inside_substituted_values() {
        let text = fill("{a} {b}", &[("a", &"{b}"), ("b", &"B")]);
        assert_eq!(text, "{b} B");
    }

    #[test]
    fn static_translation_is_cached_by_text_not_by_pointer() {
        // Two distinct allocations with the same text: identical literals could
        // share one address, which would hide a missing cache.
        let first_key: &'static str = Box::leak(String::from("Same static text").into_boxed_str());
        let second_key: &'static str = Box::leak(String::from("Same static text").into_boxed_str());
        let first = translate_static(crate::I18N_DOMAIN, first_key);
        let second = translate_static(crate::I18N_DOMAIN, second_key);
        assert_eq!(first, "Same static text");
        assert!(std::ptr::eq(first, second));
        assert!(!std::ptr::eq(second, second_key));
    }

    #[test]
    fn without_a_catalogue_text_comes_back_in_english() {
        assert_eq!(crate::tr!("No such key anywhere"), "No such key anywhere");
        assert_eq!(crate::trc!("button", "Open"), "Open");
        assert_eq!(crate::trf!("Hello {name}", name = "Ana"), "Hello Ana");
        assert_eq!(crate::ntr!("{n} item", "{n} items", 1), "1 item");
        assert_eq!(crate::ntr!("{n} item", "{n} items", 3), "3 items");
        assert_eq!(crate::ntr!("{n} item", "{n} items", 0), "0 items");
    }

    #[test]
    fn marked_text_is_kept_as_written_and_translated_on_use() {
        const MARKED: &str = crate::n_!("Marked text");
        assert_eq!(MARKED, "Marked text");
        assert_eq!(crate::trm!(MARKED), "Marked text");
    }

    #[test]
    fn text_with_a_nul_byte_is_returned_unchanged() {
        assert_eq!(translate(crate::I18N_DOMAIN, "a\0b"), "a\0b");
    }
}
