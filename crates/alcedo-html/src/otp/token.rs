//! Reading one code-shaped token at a known position.
//!
//! Unlike the scored detector's scan, this joins grouped codes: `123-456`,
//! `123 456`, `1234 5678` and Slack's `7GX-4YG`.

use super::text::inside_url;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CodeToken {
    /// Byte offset of the first character kept in `code`.
    pub start: usize,
    /// Byte offset just past the token.
    pub end: usize,
    pub code: String,
}

/// Most groups joined into one code (`12 34 56 78`).
const MAX_GROUPS: usize = 4;

/// Read a code that starts at byte `pos` of `haystack`.
///
/// Accepted shapes:
/// - 4–8 digits, alone or in equal groups split by `-` or a space. The code
///   is the digits only, so `123-456` copies as `123456`.
/// - 6–12 letters and digits, with an optional leading `+` (UnitedHealth).
/// - Equal groups of letters and digits split by `-`, 6–12 characters in all.
///   The code keeps the hyphens as printed (`7GX-4YG`). Groups of capitals
///   only (`ABC-DEF`) are accepted too.
pub(super) fn parse_code_at(haystack: &str, pos: usize) -> Option<CodeToken> {
    let bytes = haystack.as_bytes();
    if pos >= bytes.len() || starts_mid_token(bytes, pos) {
        return None;
    }

    let plus = bytes[pos] == b'+';
    let first_start = pos + usize::from(plus);
    let first_end = alnum_run_end(bytes, first_start);
    let first_len = first_end - first_start;
    if first_len == 0 {
        return None;
    }

    let mut groups = vec![(first_start, first_end)];
    let mut separator = None;
    if !plus && (2..=4).contains(&first_len) {
        while groups.len() < MAX_GROUPS {
            let last_end = groups[groups.len() - 1].1;
            let Some(&sep) = bytes.get(last_end) else {
                break;
            };
            if !(sep == b'-' || sep == b' ') || separator.is_some_and(|s| s != sep) {
                break;
            }
            let next_start = last_end + 1;
            let next_end = alnum_run_end(bytes, next_start);
            if next_end - next_start != first_len {
                break;
            }
            if sep == b' '
                && !(all_digits(&haystack[first_start..last_end].replace(' ', ""))
                    && all_digits(&haystack[next_start..next_end]))
            {
                break;
            }
            separator = Some(sep);
            groups.push((next_start, next_end));
        }
    }

    let end = groups[groups.len() - 1].1;
    if ends_mid_token(bytes, end) {
        return None;
    }

    let joined: String = groups.iter().map(|&(s, e)| &haystack[s..e]).collect();
    let grouped = groups.len() > 1;
    let has_digit = joined.bytes().any(|b| b.is_ascii_digit());
    let has_letter = joined.bytes().any(|b| b.is_ascii_alphabetic());

    let (start, code) = if !has_letter {
        if !(4..=8).contains(&joined.len()) || (!grouped && looks_like_year(&joined)) {
            return None;
        }
        (first_start, joined)
    } else if grouped {
        let all_caps = joined.bytes().all(|b| b.is_ascii_uppercase());
        if separator != Some(b'-') || !(has_digit || all_caps) || !(6..=12).contains(&joined.len())
        {
            return None;
        }
        (first_start, haystack[first_start..end].to_string())
    } else {
        if !has_digit || !(6..=12).contains(&joined.len()) {
            return None;
        }
        (pos, haystack[pos..end].to_string())
    };

    if inside_url(haystack, start) {
        return None;
    }
    Some(CodeToken { start, end, code })
}

fn alnum_run_end(bytes: &[u8], from: usize) -> usize {
    let mut i = from;
    while i < bytes.len() && bytes[i].is_ascii_alphanumeric() {
        i += 1;
    }
    i
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// `2024`, or eight digits that start with a year (`20240115`).
fn looks_like_year(digits: &str) -> bool {
    let year = |s: &str| s.parse::<u32>().is_ok_and(|y| (1900..=2099).contains(&y));
    (digits.len() == 4 && year(digits)) || (digits.len() == 8 && year(&digits[..4]))
}

/// The byte before `pos` joins it to an earlier token: a letter or digit,
/// `$#%@`, or `-/._` straight after a letter or digit.
fn starts_mid_token(bytes: &[u8], pos: usize) -> bool {
    let Some(&before) = pos.checked_sub(1).and_then(|i| bytes.get(i)) else {
        return false;
    };
    if before.is_ascii_alphanumeric() || matches!(before, b'$' | b'#' | b'%' | b'@') {
        return true;
    }
    matches!(before, b'-' | b'/' | b'.' | b'_')
        && pos >= 2
        && bytes[pos - 2].is_ascii_alphanumeric()
}

/// The token continues past `end`: `@` (an address), or `-/._` followed by a
/// letter or digit (a longer id, a path, a decimal or a domain).
fn ends_mid_token(bytes: &[u8], end: usize) -> bool {
    let Some(&after) = bytes.get(end) else {
        return false;
    };
    if after == b'@' {
        return true;
    }
    matches!(after, b'-' | b'/' | b'.' | b'_')
        && bytes.get(end + 1).is_some_and(u8::is_ascii_alphanumeric)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(s: &str) -> Option<String> {
        parse_code_at(s, 0).map(|t| t.code)
    }

    #[test]
    fn grouped_shapes() {
        assert_eq!(code("123-456").as_deref(), Some("123456"));
        assert_eq!(code("123 456").as_deref(), Some("123456"));
        assert_eq!(code("1234 5678").as_deref(), Some("12345678"));
        assert_eq!(code("12 34 56").as_deref(), Some("123456"));
        assert_eq!(code("7GX-4YG").as_deref(), Some("7GX-4YG"));
        assert_eq!(code("ABC-DEF").as_deref(), Some("ABC-DEF"));
        assert_eq!(code("482193 to sign in").as_deref(), Some("482193"));
        assert_eq!(code("482 10 minutes"), None);
    }

    #[test]
    fn rejected_shapes() {
        assert_eq!(code("abc-def"), None);
        assert_eq!(code("ABC DEF"), None);
        assert_eq!(code("2024"), None);
        assert_eq!(code("20240115"), None);
        assert_eq!(code("482193@example.com"), None);
        assert_eq!(code("482193.example.com"), None);
        assert_eq!(code("123-456-7890"), None);
        assert_eq!(code("A1B2C3D4E5F6G"), None);
        assert_eq!(code("ready"), None);
    }

    #[test]
    fn plus_prefix() {
        assert_eq!(code("+MYK7Ahy3u").as_deref(), Some("+MYK7Ahy3u"));
        assert_eq!(code("+482193").as_deref(), Some("482193"));
    }
}
