//! Text helpers shared by the verification code detectors.

use super::reference::blank_reference_labels;

/// Words that suggest a nearby token is a verification code.
pub(super) const POSITIVE_KEYWORDS: &[&str] = &[
    "verification",
    "verify",
    "passcode",
    "one-time",
    "onetime",
    "one time",
    "otp",
    "2fa",
    "mfa",
    "security code",
    "sign-in",
    "sign in",
    "signin",
    "authentication",
    "auth code",
    "login code",
    "confirmation",
    "confirm",
    "código",
    "codigo",
    "code de",
    "bestätigung",
    "verifizierung",
    "codice",
    "код",
    "验证码",
    "確認",
];

/// True when any positive keyword, or the whole word "code" or "pin", is in
/// `text_lower`. A receipt label such as "confirmation number" does not count.
pub(super) fn has_positive_keyword(text_lower: &str) -> bool {
    let text_lower = blank_reference_labels(text_lower);
    let text_lower = text_lower.as_ref();
    POSITIVE_KEYWORDS
        .iter()
        .any(|keyword| keyword_in_window(text_lower, keyword))
        || has_whole_word(text_lower, "code")
        || has_whole_word(text_lower, "pin")
}

pub(super) fn truncate_scalars(s: &str, max: usize) -> &str {
    match s.char_indices().nth(max) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// About 48 characters either side of `start..end`.
pub(super) fn keyword_window(haystack: &str, start: usize, end: usize) -> &str {
    let window_start = haystack[..start]
        .char_indices()
        .rev()
        .nth(47)
        .map(|(i, _)| i)
        .unwrap_or(0);
    let window_end = haystack[end..]
        .char_indices()
        .nth(48)
        .map(|(i, _)| end + i)
        .unwrap_or(haystack.len());
    &haystack[window_start..window_end]
}

/// Short tokens match inside longer words (`otpToken`). Require a word break
/// so a query parameter is not a verification keyword.
pub(super) fn keyword_in_window(window_lower: &str, keyword: &str) -> bool {
    if matches!(keyword, "otp" | "2fa" | "mfa") {
        has_whole_word(window_lower, keyword)
    } else {
        window_lower.contains(keyword)
    }
}

/// True when `start` sits in a URL. LinkedIn job alerts put `otpToken` and
/// tracking ids far past `://`, outside the 48-character keyword window.
pub(super) fn inside_url(haystack: &str, start: usize) -> bool {
    let before = &haystack[..start];
    // `rfind` returns the first byte of the whitespace char. NBSP (U+00A0)
    // and other non-ASCII spaces are more than one byte; stepping one byte
    // lands inside the character and panics on the slice below.
    let span_start = before
        .rfind(char::is_whitespace)
        .map(|index| index + before[index..].chars().next().map_or(0, char::len_utf8))
        .unwrap_or(0);
    haystack[span_start..start].contains("://")
}

pub(super) fn has_whole_word(text: &str, word: &str) -> bool {
    let bytes = text.as_bytes();
    let word_bytes = word.as_bytes();
    let word_len = word_bytes.len();
    if word_len == 0 || bytes.len() < word_len {
        return false;
    }
    let mut i = 0;
    while i + word_len <= bytes.len() {
        if bytes[i..i + word_len] == *word_bytes {
            let before_ok = i == 0 || !bytes[i - 1].is_ascii_alphabetic();
            let after_ok =
                i + word_len >= bytes.len() || !bytes[i + word_len].is_ascii_alphabetic();
            if before_ok && after_ok {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// True when `start..end` is the only non-blank text on its line.
pub(super) fn is_own_line(haystack: &str, start: usize, end: usize) -> bool {
    let line_start = haystack[..start].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line_end = haystack[end..]
        .find('\n')
        .map(|i| end + i)
        .unwrap_or(haystack.len());
    let line = &haystack[line_start..line_end];
    line.trim() == &haystack[start..end]
}
