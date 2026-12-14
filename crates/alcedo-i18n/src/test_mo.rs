//! Test-only: writes `.mo` bytes the way `scripts/i18n.py build_mo` does
//! (entries sorted by key bytes, tables then strings, each string followed by
//! a NUL), in either byte order. The shipped catalogues themselves are read
//! in `tests/mo_reader.rs`, so this writer's assumptions are checked there.

/// One catalogue entry, as its raw key and value.
pub(crate) struct Entry {
    key: String,
    value: String,
}

impl Entry {
    /// The header entry naming `language`.
    pub(crate) fn header(language: &str) -> Self {
        Self {
            key: String::new(),
            value: format!(
                "Content-Type: text/plain; charset=UTF-8\nLanguage: {language}\n\
                 Plural-Forms: nplurals=2; plural=(n != 1);\n"
            ),
        }
    }

    pub(crate) fn plain(msgid: &str, msgstr: &str) -> Self {
        Self {
            key: msgid.to_string(),
            value: msgstr.to_string(),
        }
    }

    pub(crate) fn plural(singular: &str, plural: &str, forms: &[&str]) -> Self {
        Self {
            key: format!("{singular}\0{plural}"),
            value: forms.join("\0"),
        }
    }
}

pub(crate) fn build_mo(entries: &[Entry], big_endian: bool) -> Vec<u8> {
    let mut sorted: Vec<&Entry> = entries.iter().collect();
    sorted.sort_by(|a, b| a.key.as_bytes().cmp(b.key.as_bytes()));
    let word = |value: usize| {
        let value = u32::try_from(value).expect("test catalogue fits in 32 bits");
        if big_endian {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        }
    };
    let count = sorted.len();
    let id_table = 28;
    let str_table = id_table + count * 8;
    let id_data = str_table + count * 8;
    let ids_len: usize = sorted.iter().map(|e| e.key.len() + 1).sum();
    let str_data = id_data + ids_len;

    let mut out = Vec::new();
    for value in [0x9504_12de, 0, count, id_table, str_table, 0, 0] {
        out.extend(word(value));
    }
    let mut at = id_data;
    for entry in &sorted {
        out.extend(word(entry.key.len()));
        out.extend(word(at));
        at += entry.key.len() + 1;
    }
    let mut at = str_data;
    for entry in &sorted {
        out.extend(word(entry.value.len()));
        out.extend(word(at));
        at += entry.value.len() + 1;
    }
    for text in sorted
        .iter()
        .map(|e| &e.key)
        .chain(sorted.iter().map(|e| &e.value))
    {
        out.extend(text.as_bytes());
        out.push(0);
    }
    out
}
