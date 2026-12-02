//! Labels that name a receipt or booking reference ("Zelle confirmation ID:",
//! "Confirmation No."), not a login code. The "confirmation" in them must not
//! count as a verification keyword, and the id printed after them is not a code.

use std::borrow::Cow;
use std::ops::Range;

const LEAD: &str = "confirmation";

/// What may follow [`LEAD`] (after optional whitespace) to make a reference label.
#[derive(Clone, Copy)]
enum Noun {
    /// A word that must end on a word boundary ("id", not "identity").
    Word(&'static str),
    /// A word that must be followed by `.`, `:` or `#`, so the prose
    /// "confirmation no longer needed" is not a label.
    Abbreviation(&'static str),
    /// A mark that may follow directly ("Confirmation#").
    Mark(&'static str),
}

const NOUNS: &[Noun] = &[
    Noun::Word("id"),
    Noun::Word("number"),
    Noun::Abbreviation("no"),
    Noun::Mark("#"),
];

/// A one-time code says when it stops working; a receipt reference does not.
/// A label followed by one of these is treated as naming a code.
const EXPIRY_CUES: &[&str] = &["expire", "valid for"];

/// How far past a label, in Unicode scalars, to look for an expiry cue.
const EXPIRY_LOOKAHEAD: usize = 64;

/// The reference labels found in one lowercased text.
pub(super) struct ReferenceLabels<'a> {
    text_lower: &'a str,
    spans: Vec<Range<usize>>,
}

impl<'a> ReferenceLabels<'a> {
    /// Finds every reference label in `text_lower` (ASCII-lowercased text).
    pub(super) fn find(text_lower: &'a str) -> Self {
        let spans = text_lower
            .match_indices(LEAD)
            .filter_map(|(at, _)| label_end(text_lower, at + LEAD.len()).map(|end| at..end))
            .filter(|span| !followed_by_expiry_cue(text_lower, span.end))
            .collect();
        Self { text_lower, spans }
    }

    /// The text with each label replaced by as many spaces as it has bytes,
    /// so byte offsets still line up with the original.
    pub(super) fn blanked(&self) -> Cow<'a, str> {
        if self.spans.is_empty() {
            return Cow::Borrowed(self.text_lower);
        }
        let mut out = String::with_capacity(self.text_lower.len());
        let mut copied = 0;
        for span in &self.spans {
            out.push_str(&self.text_lower[copied..span.start]);
            out.extend(std::iter::repeat_n(' ', span.len()));
            copied = span.end;
        }
        out.push_str(&self.text_lower[copied..]);
        Cow::Owned(out)
    }

    /// True when a label is the last thing before byte `start`, apart from
    /// whitespace, `:` and `-`: the token at `start` is the reference it names.
    pub(super) fn labels_token_at(&self, start: usize) -> bool {
        let before = self.text_lower[..start]
            .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, ':' | '-'));
        self.spans.iter().any(|span| span.end == before.len())
    }
}

/// `text_lower` with reference labels blanked. See [`ReferenceLabels::blanked`].
pub(super) fn blank_reference_labels(text_lower: &str) -> Cow<'_, str> {
    ReferenceLabels::find(text_lower).blanked()
}

/// Where the label that starts with [`LEAD`] ends, given the byte just past
/// [`LEAD`]. `None` when no reference noun follows.
fn label_end(text: &str, after_lead: usize) -> Option<usize> {
    let rest = &text[after_lead..];
    let noun_start = rest.len() - rest.trim_start().len();
    let rest = &rest[noun_start..];
    NOUNS.iter().find_map(|&noun| {
        let matched = match noun {
            Noun::Mark(mark) => rest.starts_with(mark).then_some(mark.len()),
            Noun::Word(word) if noun_start > 0 => {
                (rest.starts_with(word) && ends_word(rest, word.len())).then_some(word.len())
            }
            Noun::Abbreviation(word) if noun_start > 0 && rest.starts_with(word) => {
                match rest.as_bytes().get(word.len()) {
                    Some(b'.') => Some(word.len() + 1),
                    Some(b':' | b'#') => Some(word.len()),
                    _ => None,
                }
            }
            _ => None,
        };
        matched.map(|len| after_lead + noun_start + len)
    })
}

fn ends_word(text: &str, len: usize) -> bool {
    text.as_bytes()
        .get(len)
        .is_none_or(|b| !b.is_ascii_alphanumeric())
}

fn followed_by_expiry_cue(text: &str, from: usize) -> bool {
    let rest = &text[from..];
    let lookahead = rest
        .char_indices()
        .nth(EXPIRY_LOOKAHEAD)
        .map_or(rest, |(i, _)| &rest[..i]);
    EXPIRY_CUES.iter().any(|cue| lookahead.contains(cue))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(text: &str) -> Vec<&str> {
        let found = ReferenceLabels::find(text);
        found.spans.iter().map(|span| &text[span.clone()]).collect()
    }

    #[test]
    fn recognises_spacing_and_abbreviation_variants() {
        assert_eq!(labels("zelle confirmation id:"), ["confirmation id"]);
        assert_eq!(
            labels("confirmation\u{a0}number"),
            ["confirmation\u{a0}number"]
        );
        assert_eq!(labels("confirmation\n id"), ["confirmation\n id"]);
        assert_eq!(labels("confirmation no.: 12"), ["confirmation no."]);
        assert_eq!(labels("confirmation no: 12"), ["confirmation no"]);
        assert_eq!(labels("confirmation# 12"), ["confirmation#"]);
    }

    #[test]
    fn ignores_codes_and_prose() {
        assert!(labels("your confirmation code is 482193").is_empty());
        assert!(labels("confirmation no longer needed").is_empty());
        assert!(labels("confirmation identity").is_empty());
        assert!(labels("confirmationid").is_empty());
    }

    #[test]
    fn label_followed_by_expiry_is_not_a_reference() {
        assert!(labels("your confirmation number is 482193. it expires soon").is_empty());
    }

    #[test]
    fn blanking_keeps_byte_offsets() {
        let text = "a confirmation\u{a0}id: x";
        let blanked = blank_reference_labels(text);
        assert_eq!(blanked.len(), text.len());
        assert!(!blanked.contains("confirmation"));
        assert!(blanked.ends_with(": x"));
    }

    #[test]
    fn token_after_label_is_labelled() {
        let text = "zelle confirmation id:\n\nabcdefgh12jk\n\nmemo:\n\nrent";
        let found = ReferenceLabels::find(text);
        assert!(found.labels_token_at(text.find("abcdefgh12jk").unwrap()));
        assert!(!found.labels_token_at(text.find("rent").unwrap()));
    }
}
