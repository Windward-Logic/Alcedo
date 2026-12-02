//! The original detector: score every code-shaped token by its shape and
//! the verification keywords around it, and keep the best one.

use super::reference::ReferenceLabels;
use super::text::{
    POSITIVE_KEYWORDS, has_whole_word, inside_url, is_own_line, keyword_in_window, keyword_window,
};
use super::{MailText, VerificationCode, VerificationCodeDetector};

const NEGATIVE_KEYWORDS: &[&str] = &[
    "phone", "tel.", "fax", "order", "invoice", "tracking", "zip", "postal", "ticket", "http",
    "www.", "ext.", "sku",
];

/// Scores 4–8 digit runs and 6–12 character mixed tokens by length, by being
/// on their own line, and by positive and negative keywords within about 48
/// characters. The highest score that clears the threshold wins. Receipt
/// labels such as "Confirmation ID" are not keywords, and a token printed
/// under one counts only keywords in the body, not in the subject.
pub struct ScoredKeywordDetector;

impl VerificationCodeDetector for ScoredKeywordDetector {
    fn name(&self) -> &'static str {
        "scored-keyword"
    }

    fn is_match(&self, _mail: &MailText) -> bool {
        true
    }

    fn extract(&self, mail: &MailText) -> Option<VerificationCode> {
        let haystack = mail.haystack.as_str();
        let subject_lower = mail.subject_lower.as_str();
        let references = ReferenceLabels::find(&mail.haystack_lower);
        // Blanked once over the whole text: a window can cut a label in half.
        let keyword_text = references.blanked();
        let mut best: Option<(usize, i32, String)> = None;

        for (start, end, code) in collect_candidates(haystack) {
            if reject_candidate(haystack, start, end, &code)
                || is_inline_name_with_number(haystack, start, end, &code)
            {
                continue;
            }
            let scope = keyword_scope_start(mail, &references, start);
            let window_lower = keyword_window(&keyword_text[scope..], start - scope, end - scope);
            let lexical = lexical_score(window_lower, subject_lower);
            let shape = shape_score(&code, haystack, start, end);
            let total = shape + lexical;
            if lexical >= 3 && total >= 6 {
                match &best {
                    Some((_, best_score, _)) if *best_score > total => continue,
                    Some((best_start, best_score, _))
                        if *best_score == total && *best_start < start =>
                    {
                        continue;
                    }
                    _ => best = Some((start, total, code)),
                }
            }
        }

        best.map(|(_, _, code)| VerificationCode { code })
    }
}

/// Byte offset in the haystack where keywords for the token at `start` may be
/// found. The body labels a token under "Confirmation ID:" as a reference, so
/// a subject like "Your booking confirmation" must not vouch for it; only
/// verification words in the body can.
fn keyword_scope_start(mail: &MailText, references: &ReferenceLabels, start: usize) -> usize {
    if start >= mail.body_start && references.labels_token_at(start) {
        mail.body_start
    } else {
        0
    }
}

fn collect_candidates(haystack: &str) -> Vec<(usize, usize, String)> {
    let mut candidates = Vec::new();
    let bytes = haystack.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    while i < len {
        let ch = bytes[i];
        if ch.is_ascii_digit() {
            let start = i;
            while i < len && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let run_len = i - start;
            if (4..=8).contains(&run_len) {
                candidates.push((start, i, haystack[start..i].to_string()));
            }
        } else if ch.is_ascii_alphanumeric() {
            let body_start = i;
            while i < len && bytes[i].is_ascii_alphanumeric() {
                i += 1;
            }
            let run_len = i - body_start;
            if (6..=12).contains(&run_len) {
                let body = &haystack[body_start..i];
                let has_digit = body.chars().any(|c| c.is_ascii_digit());
                let has_letter = body.chars().any(|c| c.is_ascii_alphabetic());
                if has_digit && has_letter {
                    let start = if body_start > 0 && bytes[body_start - 1] == b'+' {
                        body_start - 1
                    } else {
                        body_start
                    };
                    candidates.push((start, i, haystack[start..i].to_string()));
                }
            }
        } else {
            i += 1;
        }
    }
    candidates
}

fn reject_candidate(haystack: &str, start: usize, end: usize, code: &str) -> bool {
    let body = code.strip_prefix('+').unwrap_or(code);

    if body.chars().all(|c| c.is_ascii_digit()) {
        if code.starts_with('+') {
            return true;
        }
        if !(4..=8).contains(&body.len()) {
            return true;
        }
        if let Ok(year) = code.parse::<u32>()
            && (1900..=2099).contains(&year)
        {
            return true;
        }
        if code.len() == 8
            && let Ok(year) = code[..4].parse::<u32>()
            && (1900..=2099).contains(&year)
        {
            return true;
        }
        if start > 0 {
            let before = haystack.as_bytes()[start - 1];
            if before == b'$' || before == b'#' || before == b'%' {
                return true;
            }
        }
    } else if body.chars().any(|c| c.is_ascii_digit())
        && body.chars().any(|c| c.is_ascii_alphabetic())
    {
        if !(6..=12).contains(&body.len()) {
            return true;
        }
    } else {
        return true;
    }

    if code.chars().all(|c| c.is_ascii_alphabetic()) {
        return true;
    }

    let window = keyword_window(haystack, start, end);
    if window.contains("://") || inside_url(haystack, start) {
        return true;
    }

    if start > 0 && haystack.as_bytes()[start - 1] == b'@' {
        return true;
    }
    if end < haystack.len() && haystack.as_bytes()[end] == b'@' {
        return true;
    }

    false
}

/// "OAuth2", "SHA256", "Java17": a letter run followed only by a digit run,
/// not on a line of its own. Names with a version or size number score like
/// codes and sit inline in prose; an unlabelled code of this shape is
/// accepted only on its own line.
fn is_inline_name_with_number(haystack: &str, start: usize, end: usize, code: &str) -> bool {
    let Some(split) = code.find(|c: char| c.is_ascii_digit()) else {
        return false;
    };
    let (letters, digits) = code.split_at(split);
    !letters.is_empty()
        && letters.bytes().all(|b| b.is_ascii_alphabetic())
        && digits.bytes().all(|b| b.is_ascii_digit())
        && !is_own_line(haystack, start, end)
}

fn lexical_score(window_lower: &str, subject_lower: &str) -> i32 {
    let mut positive = 0i32;
    let mut seen_positive: Vec<&str> = Vec::new();

    for keyword in POSITIVE_KEYWORDS {
        if keyword_in_window(window_lower, keyword) && !seen_positive.contains(keyword) {
            seen_positive.push(keyword);
            positive += 3;
            if keyword_in_window(subject_lower, keyword) {
                positive += 2;
            }
        }
    }

    if has_whole_word(window_lower, "code") && !seen_positive.contains(&"code") {
        seen_positive.push("code");
        positive += 3;
        if has_whole_word(subject_lower, "code") {
            positive += 2;
        }
    }

    if has_whole_word(window_lower, "pin") && !seen_positive.contains(&"pin") {
        seen_positive.push("pin");
        positive += 3;
        if has_whole_word(subject_lower, "pin") {
            positive += 2;
        }
    }

    let mut negative = 0i32;
    let mut seen_negative: Vec<&str> = Vec::new();
    for keyword in NEGATIVE_KEYWORDS {
        if window_lower.contains(keyword) && !seen_negative.contains(keyword) {
            seen_negative.push(keyword);
            negative += 4;
        }
    }

    (positive - negative).max(0)
}

fn shape_score(code: &str, haystack: &str, start: usize, end: usize) -> i32 {
    let body_len = code
        .strip_prefix('+')
        .map(|body| body.len())
        .unwrap_or(code.len());
    let mut score = match body_len {
        6 => 4,
        8..=10 => 2,
        4 | 5 | 7 | 11 | 12 => 1,
        _ => 0,
    };
    if is_own_line(haystack, start, end) {
        score += 3;
    }
    score
}
