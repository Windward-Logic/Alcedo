//! The original detector: score every code-shaped token by its shape and
//! the verification keywords around it, and keep the best one.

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
/// characters. The highest score that clears the threshold wins.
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
        let mut best: Option<(usize, i32, String)> = None;

        for (start, end, code) in collect_candidates(haystack) {
            if reject_candidate(haystack, start, end, &code) {
                continue;
            }
            let window = keyword_window(haystack, start, end);
            let window_lower = window.to_ascii_lowercase();
            let lexical = lexical_score(&window_lower, subject_lower);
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
