//! The documents extensions show in frames of their pages (`ExtOutcome::documents`).
//!
//! **Kept here, served by the desktop.** Each extension has a few documents
//! (`DOCUMENTS_PER_EXTENSION_MAX`, the oldest dropped), each at most
//! `DOCUMENT_MAX_BYTES`. The desktop's protocol handler reads them through
//! [`AppState::extension_document`], as it reads photos and message sources,
//! and serves one at `/ext/<extension>/<id>?k=<key>`.
//!
//! **The key** is made from the run's secret key, the extension, the id and
//! the document's bytes. A mail document or another extension's page cannot
//! guess it; new bytes mean a new address, so a frame reloads exactly when
//! the document changed and an address of the old bytes answers nothing.
//!
//! Nothing here logs a document's text or its address: the notes of an event
//! are private.

use std::collections::{HashMap, VecDeque};

use alcedo_html::title_links_with_address;
use sha2::{Digest, Sha256};

use super::{AppState, Outcome};
use crate::contract::PatchKind;
use crate::extension_rules::{
    DOCUMENT_MAX_BYTES, DOCUMENT_PATH_PREFIX, DOCUMENTS_PER_EXTENSION_MAX, ExtDocument,
    is_document_id,
};

/// Hex characters of a document's key, as a mail document's.
const KEY_HEX_LEN: usize = 32;

/// Why a document is not kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Refused {
    /// The extension's name or the document's id is not a path segment of
    /// the allowed form.
    BadName,
    TooLarge,
}

/// One kept document.
#[derive(Debug)]
struct Stored {
    id: String,
    key: String,
    html: String,
}

/// The documents of every extension. Owned by [`AppState`] alone.
#[derive(Debug, Default)]
pub(super) struct ExtensionDocuments {
    /// Oldest first, so the front is the one dropped.
    by_extension: HashMap<String, VecDeque<Stored>>,
}

impl ExtensionDocuments {
    /// Keep `document` of `extension`, in place of one with the same id, and
    /// return the key its address carries. The same id does not count twice.
    /// Its links get the address they open as their title, as a mail's do; the
    /// size is checked before that.
    pub(super) fn keep(
        &mut self,
        run_key: &str,
        extension: &str,
        mut document: ExtDocument,
    ) -> Result<String, Refused> {
        if !is_document_id(extension) || !is_document_id(&document.id) {
            return Err(Refused::BadName);
        }
        if document.html.len() > DOCUMENT_MAX_BYTES {
            return Err(Refused::TooLarge);
        }
        document.html = title_links_with_address(&document.html);
        let key = document_key(run_key, extension, &document);
        let kept = self.by_extension.entry(extension.to_string()).or_default();
        kept.retain(|stored| stored.id != document.id);
        while kept.len() >= DOCUMENTS_PER_EXTENSION_MAX {
            kept.pop_front();
        }
        kept.push_back(Stored {
            id: document.id,
            key: key.clone(),
            html: document.html,
        });
        Ok(key)
    }

    /// The key and the HTML of the document `id` of `extension`, matched
    /// exactly.
    fn find(&self, extension: &str, id: &str) -> Option<(&str, &str)> {
        self.by_extension
            .get(extension)?
            .iter()
            .find(|stored| stored.id == id)
            .map(|stored| (stored.key.as_str(), stored.html.as_str()))
    }
}

/// SHA-256 of what makes the address, cut to [`KEY_HEX_LEN`] hex characters.
/// Each part is length-prefixed, so one cannot run into the next.
fn document_key(run_key: &str, extension: &str, document: &ExtDocument) -> String {
    let mut hash = Sha256::new();
    hash.update(b"alcedo extension document\0");
    for part in [run_key, extension, &document.id, &document.html] {
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part.as_bytes());
    }
    hash.finalize()[..KEY_HEX_LEN / 2]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Keep what `extension`'s rules gave and tell its page where each document
/// is. One that fails the check is dropped with a log line that names the
/// extension and the reason, never the text.
pub(super) fn keep_all(
    state: &mut AppState,
    extension: &str,
    documents: Vec<ExtDocument>,
    out: &mut Outcome,
) {
    for document in documents {
        let id = document.id.clone();
        let bytes = document.html.len();
        let run_key = state.config.avatar_key.as_str();
        match state.extension_documents.keep(run_key, extension, document) {
            Ok(key) => out.patch(PatchKind::ExtensionDocument {
                extension: extension.to_string(),
                id: id.clone(),
                url: format!(
                    "{}{DOCUMENT_PATH_PREFIX}{extension}/{id}?k={key}",
                    state.config.mail_origin
                ),
            }),
            Err(Refused::BadName) => {
                tracing::warn!(
                    extension,
                    "an extension's document has a name not allowed; dropped"
                );
            }
            Err(Refused::TooLarge) => {
                tracing::warn!(
                    extension,
                    bytes,
                    "an extension's document is too large; dropped"
                );
            }
        }
    }
}

impl AppState {
    /// The key and the HTML of the document `id` of `extension`. The
    /// protocol handler compares the key it is given with this one.
    pub fn extension_document(&self, extension: &str, id: &str) -> Option<(&str, &str)> {
        self.extension_documents.find(extension, id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(id: &str, html: &str) -> ExtDocument {
        ExtDocument {
            id: id.to_string(),
            html: html.to_string(),
        }
    }

    #[test]
    fn documents_are_capped_in_size_and_number() {
        let mut store = ExtensionDocuments::default();
        let big = "x".repeat(DOCUMENT_MAX_BYTES);
        assert!(store.keep("run", "echo", document("big", &big)).is_ok());
        let too_big = "x".repeat(DOCUMENT_MAX_BYTES + 1);
        assert_eq!(
            store.keep("run", "echo", document("huge", &too_big)),
            Err(Refused::TooLarge)
        );
        assert!(
            store.find("echo", "huge").is_none(),
            "nothing was cut short"
        );

        for n in 0..DOCUMENTS_PER_EXTENSION_MAX + 3 {
            store
                .keep("run", "echo", document(&format!("d{n}"), "<p>x</p>"))
                .unwrap();
        }
        let kept = store.by_extension["echo"].len();
        assert_eq!(kept, DOCUMENTS_PER_EXTENSION_MAX);
        assert!(
            store.find("echo", "big").is_none(),
            "the oldest was dropped"
        );
        assert!(
            store.find("echo", "d0").is_none(),
            "so were the next oldest"
        );
        assert!(store.find("echo", "d18").is_some(), "the newest is kept");

        // Another extension's documents are its own.
        store
            .keep("run", "other", document("d0", "<p>y</p>"))
            .unwrap();
        assert_eq!(
            store.by_extension["echo"].len(),
            DOCUMENTS_PER_EXTENSION_MAX
        );
        assert_eq!(
            store.find("other", "d0").map(|(_, html)| html),
            Some("<p>y</p>")
        );
    }

    #[test]
    fn the_same_id_takes_the_place_of_the_old_document() {
        let mut store = ExtensionDocuments::default();
        for n in 0..DOCUMENTS_PER_EXTENSION_MAX {
            store
                .keep("run", "echo", document(&format!("d{n}"), "<p>x</p>"))
                .unwrap();
        }
        let first = store
            .keep("run", "echo", document("d3", "<p>one</p>"))
            .unwrap();
        let second = store
            .keep("run", "echo", document("d3", "<p>two</p>"))
            .unwrap();

        assert_eq!(
            store.by_extension["echo"].len(),
            DOCUMENTS_PER_EXTENSION_MAX
        );
        assert!(
            store.find("echo", "d0").is_some(),
            "no other was pushed out"
        );
        let (key, html) = store.find("echo", "d3").unwrap();
        assert_eq!((key, html), (second.as_str(), "<p>two</p>"));
        assert_ne!(first, second, "new bytes, a new address");
    }

    #[test]
    fn a_document_id_outside_the_pattern_is_refused() {
        let mut store = ExtensionDocuments::default();
        let long = "a".repeat(65);
        let ids = [
            "",
            "a/b",
            "..",
            "a.b",
            "a b",
            "a?k=1",
            "a%2f",
            "é",
            "a\u{0}",
            "a\n",
            long.as_str(),
        ];
        for id in ids {
            assert_eq!(
                store.keep("run", "echo", document(id, "<p>x</p>")),
                Err(Refused::BadName),
                "{id:?}"
            );
        }
        // The extension's name is a path segment too.
        for name in ["", "a/b", "..", "a:b", "a b"] {
            assert_eq!(
                store.keep("run", name, document("ok", "<p>x</p>")),
                Err(Refused::BadName),
                "{name:?}"
            );
        }
        for id in ["a", "A-z_0", &"a".repeat(64)] {
            assert!(store.keep("run", "echo", document(id, "")).is_ok(), "{id}");
        }
        assert!(store.find("echo", "a/b").is_none());
    }

    #[test]
    fn the_key_follows_the_run_the_extension_the_id_and_the_bytes() {
        let key = |run: &str, extension: &str, id: &str, html: &str| {
            document_key(run, extension, &document(id, html))
        };
        let base = key("run", "echo", "a", "<p>x</p>");
        assert_eq!(base.len(), KEY_HEX_LEN);
        assert!(
            base.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        assert_eq!(base, key("run", "echo", "a", "<p>x</p>"), "stable");
        for other in [
            key("run2", "echo", "a", "<p>x</p>"),
            key("run", "echo2", "a", "<p>x</p>"),
            key("run", "echo", "b", "<p>x</p>"),
            key("run", "echo", "a", "<p>y</p>"),
            // The parts cannot run into each other.
            key("ru", "necho", "a", "<p>x</p>"),
        ] {
            assert_ne!(base, other);
        }
    }
}
