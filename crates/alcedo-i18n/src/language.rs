//! Which catalogue to use for the user's preferred languages, on systems
//! where Alcedo decides (Windows, macOS). On Linux glibc decides.

/// The first of `preferred` that has a catalogue, as the catalogue folder's
/// name (`de` or `pt_BR`), or `None` for English.
///
/// Each entry may be an OS tag (`de-DE`, `zh-Hans-CN`), a POSIX locale
/// (`de_DE.UTF-8@euro`) or a `LANGUAGE`-style list (`pt:de`). For each tag
/// the region's catalogue is tried first, then the language's. English is
/// the built-in language: a tag for English, `C` or `POSIX` ends the search
/// with `None`, so someone who lists English before German keeps English
/// (unlike glibc, which would go on to German). Tags that are not plain
/// ASCII letters are
/// skipped, so nothing else ever reaches `is_available` (and from there a
/// path).
pub fn pick_language(preferred: &[String], is_available: impl Fn(&str) -> bool) -> Option<String> {
    let tags = preferred.iter().flat_map(|entry| entry.split(':'));
    for tag in tags {
        let Some(tag) = LanguageTag::parse(tag) else {
            continue;
        };
        if tag.is_english() {
            return None;
        }
        let regional = tag
            .region
            .map(|region| format!("{}_{region}", tag.language));
        if let Some(name) = regional.filter(|name| is_available(name)) {
            return Some(name);
        }
        if is_available(&tag.language) {
            return Some(tag.language);
        }
    }
    None
}

/// A language tag reduced to what picks a catalogue: a lower-case language
/// and an upper-case region, both ASCII letters only.
struct LanguageTag {
    language: String,
    region: Option<String>,
}

impl LanguageTag {
    /// `None` for an empty tag or one whose language is not 2–8 ASCII
    /// letters (`C` and `POSIX` are kept, to be read as English).
    fn parse(tag: &str) -> Option<Self> {
        // The codeset and modifier (`.UTF-8`, `@euro`) say nothing about
        // which catalogue to use.
        let tag = tag.split(['.', '@']).next().unwrap_or_default();
        let mut subtags = tag.split(['_', '-']);
        let language = subtags.next().filter(|s| is_letters(s, 1..=8))?;
        // The first two-letter subtag after the language is the region; a
        // script (`Hans`) or variant is passed over.
        let region = subtags
            .find(|s| is_letters(s, 2..=2))
            .map(str::to_ascii_uppercase);
        Some(Self {
            language: language.to_ascii_lowercase(),
            region,
        })
    }

    fn is_english(&self) -> bool {
        matches!(self.language.as_str(), "en" | "c" | "posix")
    }
}

fn is_letters(text: &str, lengths: std::ops::RangeInclusive<usize>) -> bool {
    lengths.contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphabetic())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHIPPED: [&str; 5] = ["de", "es", "fr", "it", "pt_BR"];

    fn pick(preferred: &[&str]) -> Option<String> {
        let preferred: Vec<String> = preferred.iter().map(|s| s.to_string()).collect();
        pick_language(&preferred, |name| SHIPPED.contains(&name))
    }

    #[test]
    fn picks_the_first_preferred_language_with_a_catalogue() {
        let cases: &[(&[&str], Option<&str>)] = &[
            (&["de-DE"], Some("de")),
            (&["de_DE.UTF-8@euro"], Some("de")),
            (&["pt:de"], Some("de")),
            (&["pt-BR"], Some("pt_BR")),
            (&["ja-JP", "fr-CA", "de"], Some("fr")),
            (&["zh-Hans-CN", "it-IT"], Some("it")),
            (&["DE-de"], Some("de")),
            (&["C.UTF-8"], None),
            (&["POSIX"], None),
            (&[""], None),
            (&[], None),
            (&["en-US", "de-DE"], None),
            (&["en_GB:de"], None),
            (&["ja", "ko"], None),
            (&["../de", "d/e", "de\0"], None),
        ];
        for (preferred, expected) in cases {
            assert_eq!(pick(preferred).as_deref(), *expected, "{preferred:?}");
        }
    }
}
