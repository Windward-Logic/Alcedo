//! A reader for compiled gettext catalogues (`.mo` files), for systems with no
//! glibc gettext (Windows, macOS). Pure: it takes bytes and returns a
//! [`Catalogue`]; reading the file is the back end's job.
//!
//! The bytes are untrusted. Every count, offset and length is checked against
//! the input before use, the input is capped at [`MAX_MO_BYTES`], and the text
//! the catalogue keeps can never be more than the input's own size (with at
//! most `MAX_PLURAL_FORMS` forms per entry). Anything
//! wrong is an error, never a panic; the caller then keeps English.
//!
//! The layout is GNU gettext's: a 28-byte header (magic, revision, entry
//! count, original and translation table offsets, hash table size and offset),
//! then two tables of `(length, offset)` pairs. `scripts/i18n.py build_mo`
//! writes it little-endian; either byte order is read. The hash table is not
//! used: lookups go through a `HashMap`.

use std::collections::HashMap;

/// The largest catalogue read. The biggest shipped one is far below 1 MiB.
pub const MAX_MO_BYTES: usize = 8 * 1024 * 1024;

/// The most entries a catalogue may hold. The GNOME app has about 1,500.
pub const MAX_MO_ENTRIES: u32 = 100_000;

const MAGIC: u32 = 0x9504_12de;
const HEADER_BYTES: usize = 28;
/// One table entry: a 32-bit length and a 32-bit offset.
const TABLE_ENTRY_BYTES: usize = 8;
/// Separates a plural msgid from its plural, and the translated forms.
const NUL: char = '\0';
/// The most plural forms kept per entry (gettext's languages need at most 6).
const MAX_PLURAL_FORMS: usize = 6;

/// Why a catalogue could not be read. Any of them means English.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MoError {
    #[error("the catalogue is {size} bytes, more than the {MAX_MO_BYTES}-byte limit")]
    TooLarge { size: usize },
    #[error("the file is not a gettext catalogue (bad magic number or too short)")]
    NotMo,
    #[error("catalogue revision {0:#x} is not supported")]
    UnsupportedRevision(u32),
    #[error("the catalogue claims {0} entries, more than the {MAX_MO_ENTRIES} limit")]
    TooManyEntries(u32),
    #[error("the catalogue's {0} reaches past the end of the file")]
    OutOfBounds(&'static str),
    #[error("the catalogue's strings add up to more than the file holds")]
    StringsTooLong,
    #[error("entry {0} of the catalogue is not UTF-8")]
    NotUtf8(u32),
}

/// How a language picks the singular or plural form. Two rows cover every
/// shipped language (`PLURAL_FORMS` in `scripts/i18n.py`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluralRule {
    /// `n != 1`: English, German, Spanish, Italian, and any language not
    /// listed.
    SingularForOne,
    /// `n > 1`: French, where zero is singular too.
    SingularUpToOne,
}

impl PluralRule {
    /// The rule for a language tag such as `fr` or `fr_CA`.
    pub fn for_language(language: &str) -> Self {
        match primary_subtag(language) {
            "fr" => Self::SingularUpToOne,
            _ => Self::SingularForOne,
        }
    }

    /// The index of the form to use for `count`: 0 singular, 1 plural.
    pub fn form_index(self, count: u64) -> usize {
        let plural = match self {
            Self::SingularForOne => count != 1,
            Self::SingularUpToOne => count > 1,
        };
        usize::from(plural)
    }
}

/// A parsed catalogue: translations by msgid (with `context\u{4}` in front
/// when there is a context), plural entries by their singular.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalogue {
    /// Each translation's forms; one for a plain entry. Never empty.
    messages: HashMap<String, Vec<String>>,
    /// The header's `Language:` value, if it has one.
    language: Option<String>,
}

impl Catalogue {
    /// The language the header names (`Language: de`), if any.
    pub fn language(&self) -> Option<&str> {
        self.language.as_deref()
    }

    /// How many translations it holds, the header not counted.
    pub fn len(&self) -> usize {
        self.messages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// The translation of `msgid`, or `None` when there is none. The empty
    /// msgid (the header) has none.
    pub fn translate(&self, msgid: &str) -> Option<&str> {
        let forms = self.messages.get(msgid)?;
        forms.first().map(String::as_str).filter(|t| !t.is_empty())
    }

    /// The form of `singular`'s translation for `count`, or `None` when there
    /// is no translation or it lacks that form.
    pub fn translate_plural(&self, singular: &str, count: u64) -> Option<&str> {
        let forms = self.messages.get(singular)?;
        forms
            .get(self.plural_rule().form_index(count))
            .map(String::as_str)
            .filter(|t| !t.is_empty())
    }

    /// The plural rule for the header's language; `n != 1` without one.
    pub fn plural_rule(&self) -> PluralRule {
        self.language
            .as_deref()
            .map_or(PluralRule::SingularForOne, PluralRule::for_language)
    }
}

/// Parse a compiled catalogue. See the module comment for what is checked.
pub fn parse_mo(bytes: &[u8]) -> Result<Catalogue, MoError> {
    if bytes.len() > MAX_MO_BYTES {
        return Err(MoError::TooLarge { size: bytes.len() });
    }
    let reader = Reader::new(bytes)?;
    let revision = reader.word(4).ok_or(MoError::NotMo)?;
    // GNU gettext reads major revisions 0 and 1 (1 adds system-dependent
    // strings, which this reader does not need).
    if revision >> 16 > 1 {
        return Err(MoError::UnsupportedRevision(revision));
    }
    let count = reader.word(8).ok_or(MoError::NotMo)?;
    if count > MAX_MO_ENTRIES {
        return Err(MoError::TooManyEntries(count));
    }
    let originals = reader.table(12, count, "original string table")?;
    let translations = reader.table(16, count, "translation table")?;

    // Overlapping strings could make a small file expand into far more text
    // than it holds; a real catalogue never shares bytes between strings.
    let mut budget = bytes.len();
    let mut messages = HashMap::with_capacity(count as usize);
    let mut language = None;
    for index in 0..count {
        let original = reader.string(originals, index, &mut budget)?;
        let translation = reader.string(translations, index, &mut budget)?;
        let original = std::str::from_utf8(original).map_err(|_| MoError::NotUtf8(index))?;
        let translation = std::str::from_utf8(translation).map_err(|_| MoError::NotUtf8(index))?;
        // A plural entry's msgid is `singular\0plural`; it is found by the
        // singular, as `dngettext` finds it.
        let key = original.split(NUL).next().unwrap_or_default();
        if key.is_empty() {
            language = header_language(translation);
            continue;
        }
        // Capped: a run of NULs would otherwise make one String per byte.
        let forms = translation
            .split(NUL)
            .take(MAX_PLURAL_FORMS)
            .map(str::to_string)
            .collect();
        messages.insert(key.to_string(), forms);
    }
    Ok(Catalogue { messages, language })
}

/// The `Language:` line of a catalogue header, if it has a non-empty one.
pub(crate) fn header_language(header: &str) -> Option<String> {
    header
        .lines()
        .find_map(|line| line.strip_prefix("Language:"))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// The part of a language tag before any region, codeset or modifier:
/// `pt` for `pt_BR.UTF-8@euro` or `pt-BR`.
pub(crate) fn primary_subtag(tag: &str) -> &str {
    tag.split(['_', '-', '.', '@']).next().unwrap_or_default()
}

/// A string table: where it starts and how many entries it has. Both are
/// checked against the input when it is made.
#[derive(Clone, Copy)]
struct Table {
    start: usize,
    count: u32,
}

/// Reads 32-bit words in the file's byte order, every access bounds-checked.
struct Reader<'a> {
    bytes: &'a [u8],
    big_endian: bool,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Result<Self, MoError> {
        if bytes.len() < HEADER_BYTES {
            return Err(MoError::NotMo);
        }
        let little = Self {
            bytes,
            big_endian: false,
        };
        match little.word(0) {
            Some(MAGIC) => Ok(little),
            Some(word) if word.swap_bytes() == MAGIC => Ok(Self {
                bytes,
                big_endian: true,
            }),
            _ => Err(MoError::NotMo),
        }
    }

    /// The 32-bit word at `at`, or `None` past the end.
    fn word(&self, at: usize) -> Option<u32> {
        let end = at.checked_add(4)?;
        let raw: [u8; 4] = self.bytes.get(at..end)?.try_into().ok()?;
        Some(if self.big_endian {
            u32::from_be_bytes(raw)
        } else {
            u32::from_le_bytes(raw)
        })
    }

    /// The table whose offset is the header word at `header_at`, checked to
    /// lie wholly inside the input.
    fn table(&self, header_at: usize, count: u32, what: &'static str) -> Result<Table, MoError> {
        let start = self.word(header_at).ok_or(MoError::NotMo)? as usize;
        let end = (count as usize)
            .checked_mul(TABLE_ENTRY_BYTES)
            .and_then(|size| start.checked_add(size))
            .ok_or(MoError::OutOfBounds(what))?;
        if end > self.bytes.len() {
            return Err(MoError::OutOfBounds(what));
        }
        Ok(Table { start, count })
    }

    /// Entry `index` of `table`, taken from `budget` (the bytes of text the
    /// catalogue may still hold).
    fn string(&self, table: Table, index: u32, budget: &mut usize) -> Result<&'a [u8], MoError> {
        debug_assert!(index < table.count);
        // In range: `table` was checked to hold `count` entries.
        let at = table.start + index as usize * TABLE_ENTRY_BYTES;
        let (Some(length), Some(offset)) = (self.word(at), self.word(at + 4)) else {
            return Err(MoError::OutOfBounds("string table"));
        };
        let (length, offset) = (length as usize, offset as usize);
        let text = offset
            .checked_add(length)
            .and_then(|end| self.bytes.get(offset..end))
            .ok_or(MoError::OutOfBounds("string"))?;
        *budget = budget.checked_sub(length).ok_or(MoError::StringsTooLong)?;
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_mo::{Entry, build_mo};

    fn sample() -> Vec<Entry> {
        vec![
            Entry::header("de"),
            Entry::plain("Inbox", "Posteingang"),
            Entry::plain("button\u{4}Open", "Öffnen"),
            Entry::plural(
                "{n} message",
                "{n} messages",
                &["{n} Nachricht", "{n} Nachrichten"],
            ),
        ]
    }

    #[test]
    fn reads_plain_context_and_plural_entries_in_either_byte_order() {
        for big_endian in [false, true] {
            let catalogue = parse_mo(&build_mo(&sample(), big_endian)).expect("parses");
            assert_eq!(catalogue.language(), Some("de"));
            assert_eq!(catalogue.len(), 3);
            assert_eq!(catalogue.translate("Inbox"), Some("Posteingang"));
            assert_eq!(catalogue.translate("button\u{4}Open"), Some("Öffnen"));
            assert_eq!(catalogue.translate("Open"), None);
            assert_eq!(
                catalogue.translate_plural("{n} message", 1),
                Some("{n} Nachricht")
            );
            assert_eq!(
                catalogue.translate_plural("{n} message", 0),
                Some("{n} Nachrichten")
            );
            assert_eq!(catalogue.translate("{n} message"), Some("{n} Nachricht"));
        }
    }

    #[test]
    fn the_header_is_never_a_translation() {
        let catalogue = parse_mo(&build_mo(&sample(), false)).unwrap();
        assert_eq!(catalogue.translate(""), None);
    }

    #[test]
    fn french_uses_the_singular_for_zero_and_one() {
        let entries = vec![
            Entry::header("fr"),
            Entry::plural("{n} item", "{n} items", &["{n} élément", "{n} éléments"]),
        ];
        let catalogue = parse_mo(&build_mo(&entries, false)).unwrap();
        assert_eq!(
            catalogue.translate_plural("{n} item", 0),
            Some("{n} élément")
        );
        assert_eq!(
            catalogue.translate_plural("{n} item", 1),
            Some("{n} élément")
        );
        assert_eq!(
            catalogue.translate_plural("{n} item", 2),
            Some("{n} éléments")
        );
    }

    #[test]
    fn a_missing_or_empty_plural_form_is_untranslated() {
        let entries = vec![
            Entry::header("de"),
            Entry::plural("{n} file", "{n} files", &["{n} Datei"]),
            Entry::plural("{n} key", "{n} keys", &["", "{n} Schlüssel"]),
        ];
        let catalogue = parse_mo(&build_mo(&entries, false)).unwrap();
        assert_eq!(catalogue.translate_plural("{n} file", 2), None);
        assert_eq!(catalogue.translate_plural("{n} key", 1), None);
        assert_eq!(
            catalogue.translate_plural("{n} key", 2),
            Some("{n} Schlüssel")
        );
    }

    #[test]
    fn plural_rule_is_by_language_and_defaults_to_not_one() {
        assert_eq!(
            PluralRule::for_language("fr_CA"),
            PluralRule::SingularUpToOne
        );
        assert_eq!(PluralRule::for_language("de"), PluralRule::SingularForOne);
        let no_language = vec![Entry::plural("{n} a", "{n} b", &["x", "y"])];
        let catalogue = parse_mo(&build_mo(&no_language, false)).unwrap();
        assert_eq!(catalogue.language(), None);
        assert_eq!(catalogue.translate_plural("{n} a", 0), Some("y"));
    }

    /// Writes a little-endian word into `bytes` at `at`.
    fn poke(bytes: &mut [u8], at: usize, value: u32) {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    #[test]
    fn hostile_files_are_errors_not_panics() {
        let good = build_mo(&sample(), false);
        let count_at = 8;
        let originals_at = 12;
        // The first original entry's length and offset.
        let first_original = u32::from_le_bytes(good[12..16].try_into().unwrap()) as usize;

        let mut huge_count = good.clone();
        poke(&mut huge_count, count_at, u32::MAX);
        let mut count_past_tables = good.clone();
        poke(&mut count_past_tables, count_at, 5_000);
        let mut table_past_end = good.clone();
        poke(&mut table_past_end, originals_at, u32::MAX - 3);
        let mut offset_past_end = good.clone();
        poke(&mut offset_past_end, first_original + 4, u32::MAX);
        let mut length_past_end = good.clone();
        poke(&mut length_past_end, first_original, good.len() as u32);
        let mut bad_revision = good.clone();
        poke(&mut bad_revision, 4, 2 << 16);
        let mut not_utf8 = good.clone();
        let inbox_at = good.windows(5).position(|w| w == b"Inbox").unwrap();
        not_utf8[inbox_at] = 0xff;

        let cases: Vec<(&str, Vec<u8>, MoError)> = vec![
            ("empty", Vec::new(), MoError::NotMo),
            ("truncated header", good[..20].to_vec(), MoError::NotMo),
            ("wrong magic", vec![0u8; 64], MoError::NotMo),
            ("huge count", huge_count, MoError::TooManyEntries(u32::MAX)),
            (
                "count past the tables",
                count_past_tables,
                MoError::OutOfBounds("original string table"),
            ),
            (
                "table offset past the end",
                table_past_end,
                MoError::OutOfBounds("original string table"),
            ),
            (
                "string offset past the end",
                offset_past_end,
                MoError::OutOfBounds("string"),
            ),
            (
                "string length past the end",
                length_past_end,
                MoError::OutOfBounds("string"),
            ),
            (
                "future revision",
                bad_revision,
                MoError::UnsupportedRevision(2 << 16),
            ),
            ("not UTF-8", not_utf8, MoError::NotUtf8(1)),
            (
                "truncated strings",
                good[..good.len() - 10].to_vec(),
                MoError::OutOfBounds("string"),
            ),
        ];
        for (name, bytes, expected) in cases {
            assert_eq!(parse_mo(&bytes), Err(expected), "{name}");
        }
    }

    #[test]
    fn over_the_size_cap_is_refused_before_reading() {
        let mut bytes = build_mo(&sample(), false);
        bytes.resize(MAX_MO_BYTES + 1, 0);
        assert_eq!(
            parse_mo(&bytes),
            Err(MoError::TooLarge {
                size: MAX_MO_BYTES + 1
            })
        );
    }

    #[test]
    fn strings_sharing_bytes_cannot_grow_past_the_file() {
        // Many entries all pointing at one long string: each fits in the file,
        // together they would hold far more text than the file does.
        let long = "x".repeat(4096);
        let mut bytes = build_mo(&[Entry::plain(&long, &long)], false);
        let count = 64u32;
        let table_bytes = count as usize * TABLE_ENTRY_BYTES;
        let original = bytes[28..36].to_vec();
        let originals_at = bytes.len();
        bytes.extend(original.iter().copied().cycle().take(table_bytes));
        let translations_at = bytes.len();
        bytes.extend(original.iter().copied().cycle().take(table_bytes));
        poke(&mut bytes, 8, count);
        poke(&mut bytes, 12, originals_at as u32);
        poke(&mut bytes, 16, translations_at as u32);
        assert_eq!(parse_mo(&bytes), Err(MoError::StringsTooLong));
    }

    #[test]
    fn a_translation_of_nul_bytes_keeps_only_a_few_forms() {
        // Each NUL would otherwise become a form of its own: a 24-byte String
        // per input byte, far more memory than the file holds.
        let nuls = "\0".repeat(1024 * 1024);
        let bytes = build_mo(&[Entry::plain("Inbox", &nuls)], false);
        let catalogue = parse_mo(&bytes).expect("parses");
        assert!(catalogue.messages["Inbox"].len() <= MAX_PLURAL_FORMS);
        assert_eq!(catalogue.translate("Inbox"), None);
    }

    #[test]
    fn primary_subtag_drops_region_codeset_and_modifier() {
        assert_eq!(primary_subtag("pt_BR.UTF-8@euro"), "pt");
        assert_eq!(primary_subtag("de-DE"), "de");
        assert_eq!(primary_subtag(""), "");
    }
}
