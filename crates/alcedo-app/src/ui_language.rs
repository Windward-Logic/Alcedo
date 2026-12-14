//! The one language decision: the language `alcedo_i18n::init_with_dir`
//! set the engine's text up in becomes the page's [`UiLanguage`], so both
//! halves of a window speak the same language.

use crate::contract::UiLanguage;

impl UiLanguage {
    /// The page's language for the engine's catalogue language, as its
    /// folder names it (`de`, `pt_BR`); `None` is English. A catalogue the
    /// page has no text for (a language added to the engine first) shows the
    /// page in English.
    pub fn from_catalogue_language(language: Option<&str>) -> Self {
        let primary = language
            .and_then(|tag| tag.split(['_', '-', '.', '@']).next())
            .unwrap_or_default();
        match primary.to_ascii_lowercase().as_str() {
            "de" => Self::De,
            "es" => Self::Es,
            "fr" => Self::Fr,
            "it" => Self::It,
            _ => Self::En,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_language_picks_the_page_language() {
        let cases = [
            (None, UiLanguage::En),
            (Some("de"), UiLanguage::De),
            (Some("es"), UiLanguage::Es),
            (Some("fr_CA"), UiLanguage::Fr),
            (Some("it-IT"), UiLanguage::It),
            (Some("pt_BR"), UiLanguage::En),
            (Some(""), UiLanguage::En),
        ];
        for (language, expected) in cases {
            assert_eq!(
                UiLanguage::from_catalogue_language(language),
                expected,
                "{language:?}"
            );
        }
    }
}
