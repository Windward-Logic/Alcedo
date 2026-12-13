//! The Preferences search (libadwaita's, `search_enabled(true)` in GNOME's
//! `preferences.rs`): every tab's rows (Accounts and Keyboard included) whose
//! group title, title or subtitle holds the typed text, in tab order, each
//! with where it is ("Composing → Messages").
//!
//! Text is compared as libadwaita compares it: case folded and Unicode
//! decomposed (NFKD), then as a plain substring. The marks a decomposition
//! leaves are dropped as well, so "editeur" finds "Éditeur" and "é" finds
//! "e": accents never decide a match. Pure; the state lists the items.

use icu_normalizer::DecomposingNormalizerBorrowed;
use unicode_general_category::{GeneralCategory, get_general_category};

use crate::contract::{PreferencesTab, PreferencesTarget, SearchResultDto};

/// Longer text is cut to this many characters before it is searched.
pub const MAX_QUERY_CHARS: usize = 200;

/// One row the search can find.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchItem {
    pub tab: PreferencesTab,
    /// The tab's name, as its bar shows it.
    pub tab_label: String,
    /// The group's title; empty for a group without one.
    pub group: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub target: PreferencesTarget,
}

impl SearchItem {
    /// The result as the page shows it.
    pub fn result(&self) -> SearchResultDto {
        SearchResultDto {
            title: self.title.clone(),
            path: if self.group.is_empty() {
                self.tab_label.clone()
            } else {
                format!("{} → {}", self.tab_label, self.group)
            },
        }
    }
}

/// `text` as the search compares it: no case, no accents.
pub fn comparable(text: &str) -> String {
    let folded = text.to_lowercase().replace('ß', "ss");
    DecomposingNormalizerBorrowed::new_nfkd()
        .normalize(&folded)
        .chars()
        .filter(|c| get_general_category(*c) != GeneralCategory::NonspacingMark)
        .collect()
}

/// The text the search uses: at most [`MAX_QUERY_CHARS`] characters.
pub fn bounded_query(query: &str) -> String {
    query.chars().take(MAX_QUERY_CHARS).collect()
}

/// The items that match `query`, in the order given. Empty text matches
/// nothing (the tabs show instead), nor does text that folds to none.
pub fn search<'a>(items: &'a [SearchItem], query: &str) -> Vec<&'a SearchItem> {
    let wanted = comparable(&bounded_query(query));
    // Accent marks alone fold to no text, which every row holds.
    if wanted.is_empty() {
        return Vec::new();
    }
    let holds = |text: &str| comparable(text).contains(&wanted);
    items
        .iter()
        .filter(|item| {
            holds(&item.group) || holds(&item.title) || item.subtitle.as_deref().is_some_and(holds)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(group: &str, title: &str, subtitle: Option<&str>) -> SearchItem {
        SearchItem {
            tab: PreferencesTab::General,
            tab_label: "General".to_string(),
            group: group.to_string(),
            title: title.to_string(),
            subtitle: subtitle.map(str::to_string),
            target: PreferencesTarget::AddAccount,
        }
    }

    fn found(items: &[SearchItem], query: &str) -> Vec<String> {
        search(items, query)
            .into_iter()
            .map(|item| item.title.clone())
            .collect()
    }

    #[test]
    fn case_and_accents_do_not_matter() {
        let items = [
            item("Apparence", "Éditeur", None),
            item("Datenschutz", "Straße", None),
            item("", "Plain", None),
        ];
        assert_eq!(found(&items, "editeur"), ["Éditeur"]);
        assert_eq!(found(&items, "ÉDIT"), ["Éditeur"]);
        assert_eq!(found(&items, "strasse"), ["Straße"]);
        assert_eq!(found(&items, "STRASSE"), ["Straße"]);
        assert_eq!(found(&items, "pláin"), ["Plain"]);
    }

    #[test]
    fn the_group_title_and_the_subtitle_are_searched_too() {
        let items = [
            item("Font size", "Application", None),
            item("Messages", "Undo send", Some("Wait before sending")),
            item("Messages", "Default format", None),
        ];
        assert_eq!(found(&items, "font"), ["Application"]);
        assert_eq!(found(&items, "wait"), ["Undo send"]);
        assert_eq!(found(&items, "mess"), ["Undo send", "Default format"]);
    }

    #[test]
    fn no_text_finds_nothing_and_unmatched_text_neither() {
        let items = [item("Group", "Row", None)];
        assert!(found(&items, "").is_empty());
        assert!(found(&items, "zzz").is_empty());
    }

    /// Review finding: a query of accent marks alone folds to no text,
    /// which every row "contains".
    #[test]
    fn a_query_of_accent_marks_alone_finds_nothing() {
        let items = [item("Group", "Row", None), item("Other", "Second", None)];
        assert!(found(&items, "\u{301}").is_empty());
        assert!(found(&items, "\u{301}\u{308}").is_empty());
    }

    #[test]
    fn a_long_query_is_cut() {
        let long = "a".repeat(MAX_QUERY_CHARS + 50);
        assert_eq!(bounded_query(&long).chars().count(), MAX_QUERY_CHARS);
    }

    #[test]
    fn a_result_says_where_its_row_is() {
        let mut row = item("Messages", "Undo send", None);
        row.tab_label = "Composing".to_string();
        assert_eq!(row.result().path, "Composing → Messages");
        row.group.clear();
        assert_eq!(row.result().path, "Composing");
    }
}
