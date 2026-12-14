//! The back end for systems without glibc (Windows, macOS): catalogues read
//! by [`crate::mo`] from the folder the app passes to `init_with_dir`. Until
//! one is loaded (and after `init`, which takes no folder), every lookup gives
//! the English text.
//!
//! Compiled on Linux too, only so its tests run there.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use crate::mo::{Catalogue, MAX_MO_BYTES, parse_mo};
use crate::{InitError, pick_language};

/// The catalogues loaded so far. Written by `init_with_dir` at start-up and
/// read by every lookup; the lock is held only for one lookup and its copy.
static LOADED: RwLock<Catalogues> = RwLock::new(Catalogues::new());

pub(crate) fn init(_domain: &str) -> Result<(), InitError> {
    Ok(())
}

/// Load `domain`'s catalogue for the first of `preferred` that has one in
/// `dir`, and say which language that is. `None` (English) when none has
/// one, or when the chosen file cannot be read or is not a valid catalogue.
pub(crate) fn init_with_dir(
    domain: &str,
    dir: &Path,
    preferred: &[String],
) -> Result<Option<String>, InitError> {
    let Some((language, catalogue)) = load_catalogue(domain, dir, preferred)? else {
        return Ok(None);
    };
    LOADED
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .insert(domain, catalogue);
    Ok(Some(language))
}

pub(crate) fn translate(domain: &str, msgid: &str) -> String {
    let loaded = LOADED.read().unwrap_or_else(|e| e.into_inner());
    loaded.translate(domain, msgid)
}

pub(crate) fn translate_plural(domain: &str, singular: &str, plural: &str, count: u64) -> String {
    let loaded = LOADED.read().unwrap_or_else(|e| e.into_inner());
    loaded.translate_plural(domain, singular, plural, count)
}

/// The catalogue to use and its language, read from `dir`; see
/// [`init_with_dir`]. The domain becomes part of a path, so it is checked.
fn load_catalogue(
    domain: &str,
    dir: &Path,
    preferred: &[String],
) -> Result<Option<(String, Catalogue)>, InitError> {
    if !is_plain_domain(domain) {
        return Err(InitError::BadDomain(domain.to_string()));
    }
    let Some(language) = pick_language(preferred, |name| {
        catalogue_path(dir, name, domain).is_file()
    }) else {
        return Ok(None);
    };
    let catalogue = read_capped(&catalogue_path(dir, &language, domain))
        .ok()
        .and_then(|bytes| parse_mo(&bytes).ok());
    Ok(catalogue.map(|catalogue| (language, catalogue)))
}

/// gettext's layout: `<dir>/<language>/LC_MESSAGES/<domain>.mo`.
fn catalogue_path(dir: &Path, language: &str, domain: &str) -> PathBuf {
    dir.join(language)
        .join("LC_MESSAGES")
        .join(format!("{domain}.mo"))
}

/// A domain name that is one plain file name: ASCII letters, digits, `-`,
/// `_` and `.`, not starting with a dot.
fn is_plain_domain(domain: &str) -> bool {
    !domain.is_empty()
        && !domain.starts_with('.')
        && domain
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// The file's bytes, but never more than one byte over the cap, so a huge
/// file is refused by `parse_mo` without being read whole.
fn read_capped(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_MO_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Catalogues by domain. Apps load one or two domains, so a list is enough.
struct Catalogues {
    by_domain: Vec<(String, Catalogue)>,
}

impl Catalogues {
    const fn new() -> Self {
        Self {
            by_domain: Vec::new(),
        }
    }

    fn insert(&mut self, domain: &str, catalogue: Catalogue) {
        self.by_domain.retain(|(name, _)| name != domain);
        self.by_domain.push((domain.to_string(), catalogue));
    }

    fn get(&self, domain: &str) -> Option<&Catalogue> {
        self.by_domain
            .iter()
            .find(|(name, _)| name == domain)
            .map(|(_, catalogue)| catalogue)
    }

    fn translate(&self, domain: &str, msgid: &str) -> String {
        self.get(domain)
            .and_then(|catalogue| catalogue.translate(msgid))
            .unwrap_or(msgid)
            .to_string()
    }

    /// The catalogue's form, else English, which picks the singular only for
    /// exactly one.
    fn translate_plural(&self, domain: &str, singular: &str, plural: &str, count: u64) -> String {
        let english = if count == 1 { singular } else { plural };
        self.get(domain)
            .and_then(|catalogue| catalogue.translate_plural(singular, count))
            .unwrap_or(english)
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_mo::{Entry, build_mo};

    const DOMAIN: &str = "alcedo";

    fn strings(tags: &[&str]) -> Vec<String> {
        tags.iter().map(|tag| tag.to_string()).collect()
    }

    fn write_catalogue(dir: &Path, language: &str, bytes: &[u8]) {
        let path = catalogue_path(dir, language, DOMAIN);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn german() -> Vec<u8> {
        build_mo(
            &[
                Entry::header("de"),
                Entry::plain("Inbox", "Posteingang"),
                Entry::plain("button\u{4}Open", "Öffnen"),
                Entry::plural(
                    "{n} message",
                    "{n} messages",
                    &["{n} Nachricht", "{n} Nachrichten"],
                ),
            ],
            false,
        )
    }

    fn loaded(dir: &Path, preferred: &[&str]) -> (Option<String>, Catalogues) {
        let mut catalogues = Catalogues::new();
        let found = load_catalogue(DOMAIN, dir, &strings(preferred)).unwrap();
        let language = found.map(|(language, catalogue)| {
            catalogues.insert(DOMAIN, catalogue);
            language
        });
        (language, catalogues)
    }

    #[test]
    fn without_a_catalogue_text_is_english() {
        assert!(init(DOMAIN).is_ok());
        let catalogues = Catalogues::new();
        assert_eq!(catalogues.translate(DOMAIN, "Open"), "Open");
        assert_eq!(catalogues.translate_plural(DOMAIN, "one", "many", 1), "one");
        assert_eq!(
            catalogues.translate_plural(DOMAIN, "one", "many", 0),
            "many"
        );
        assert_eq!(
            catalogues.translate_plural(DOMAIN, "one", "many", 2),
            "many"
        );
    }

    #[test]
    fn loads_the_preferred_language_and_translates_with_it() {
        let dir = tempfile::tempdir().unwrap();
        write_catalogue(dir.path(), "de", &german());
        let (language, catalogues) = loaded(dir.path(), &["ja-JP", "de-AT"]);
        assert_eq!(language.as_deref(), Some("de"));
        assert_eq!(catalogues.translate(DOMAIN, "Inbox"), "Posteingang");
        assert_eq!(catalogues.translate(DOMAIN, "Outbox"), "Outbox");
        assert_eq!(catalogues.translate(DOMAIN, ""), "");
        assert_eq!(catalogues.translate("other-domain", "Inbox"), "Inbox");
        assert_eq!(
            catalogues.translate_plural(DOMAIN, "{n} message", "{n} messages", 1),
            "{n} Nachricht"
        );
        assert_eq!(
            catalogues.translate_plural(DOMAIN, "{n} message", "{n} messages", 5),
            "{n} Nachrichten"
        );
        assert_eq!(
            catalogues.translate_plural(DOMAIN, "{n} file", "{n} files", 5),
            "{n} files"
        );
    }

    #[test]
    fn a_bad_or_missing_catalogue_is_english() {
        let dir = tempfile::tempdir().unwrap();
        let mut truncated = german();
        truncated.truncate(40);
        write_catalogue(dir.path(), "fr", &truncated);
        let mut oversized = german();
        oversized.resize(MAX_MO_BYTES + 100, 0);
        write_catalogue(dir.path(), "it", &oversized);
        for preferred in [&["fr"][..], &["it"], &["es"], &[]] {
            let (language, catalogues) = loaded(dir.path(), preferred);
            assert_eq!(language, None, "{preferred:?}");
            assert_eq!(catalogues.translate(DOMAIN, "Inbox"), "Inbox");
        }
    }

    #[test]
    fn english_first_keeps_english_even_with_a_catalogue_later() {
        let dir = tempfile::tempdir().unwrap();
        write_catalogue(dir.path(), "de", &german());
        assert_eq!(loaded(dir.path(), &["en-US", "de-DE"]).0, None);
    }

    #[test]
    fn a_domain_that_is_not_a_plain_file_name_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        for domain in ["", "../alcedo", "a/b", ".hidden", "a\\b"] {
            assert!(
                matches!(
                    load_catalogue(domain, dir.path(), &strings(&["de"])),
                    Err(InitError::BadDomain(_))
                ),
                "{domain:?}"
            );
        }
    }

    #[test]
    fn the_process_wide_catalogues_serve_lookups_after_init_with_dir() {
        // A domain no other test uses, so the shared state cannot race.
        let domain = "portable-backend-test";
        let dir = tempfile::tempdir().unwrap();
        let path = catalogue_path(dir.path(), "de", domain);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, german()).unwrap();
        let language = init_with_dir(domain, dir.path(), &strings(&["de_CH"])).unwrap();
        assert_eq!(language.as_deref(), Some("de"));
        assert_eq!(translate(domain, "Inbox"), "Posteingang");
        assert_eq!(
            translate_plural(domain, "{n} message", "{n} messages", 2),
            "{n} Nachrichten"
        );
        assert_eq!(
            init_with_dir(domain, dir.path(), &strings(&["fr"])).unwrap(),
            None
        );
    }

    #[test]
    fn loading_again_replaces_a_domain_catalogue() {
        let mut catalogues = Catalogues::new();
        let first = parse_mo(&german()).unwrap();
        let second = parse_mo(&build_mo(&[Entry::plain("Inbox", "Eingang")], false)).unwrap();
        catalogues.insert(DOMAIN, first);
        catalogues.insert(DOMAIN, second);
        assert_eq!(catalogues.by_domain.len(), 1);
        assert_eq!(catalogues.translate(DOMAIN, "Inbox"), "Eingang");
    }
}
