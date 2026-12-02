//! Codes printed right after a label: "Your verification code is 123-456",
//! "Access Code: +MYK7Ahy3u", or a subject like "Slack confirmation code: 7GX-4YG".

use super::reference::blank_reference_labels;
use super::text::{POSITIVE_KEYWORDS, has_positive_keyword, keyword_in_window, keyword_window};
use super::token::{CodeToken, parse_code_at};
use super::{MailText, VerificationCode, VerificationCodeDetector};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Strength {
    /// Names a verification code on its own. Nearby words like "phone" or a
    /// link do not count against it.
    Strong,
    /// Generic ("your code"). Needs digits only, or a verification keyword in
    /// the subject or nearby.
    Weak,
    /// Bare "Code:" or "PIN:". Weak, and must start a line.
    LineStart,
}

use Strength::{LineStart, Strong, Weak};

/// Lowercase labels. ASCII labels must sit on word boundaries.
const LABELS: &[(&str, Strength)] = &[
    ("verification code", Strong),
    ("verify code", Strong),
    ("security code", Strong),
    ("access code", Strong),
    ("login code", Strong),
    ("log-in code", Strong),
    ("log in code", Strong),
    ("sign-in code", Strong),
    ("sign in code", Strong),
    ("signin code", Strong),
    ("authentication code", Strong),
    ("auth code", Strong),
    ("confirmation code", Strong),
    ("one-time code", Strong),
    ("one time code", Strong),
    ("onetime code", Strong),
    ("one-time passcode", Strong),
    ("one-time password", Strong),
    ("one time password", Strong),
    ("temporary code", Strong),
    ("single-use code", Strong),
    ("2fa code", Strong),
    ("mfa code", Strong),
    ("otp code", Strong),
    ("otp", Strong),
    ("passcode", Strong),
    ("pass code", Strong),
    ("pin code", Strong),
    ("verification pin", Strong),
    ("security pin", Strong),
    ("código de verificación", Strong),
    ("código de verificacion", Strong),
    ("código de seguridad", Strong),
    ("código de confirmación", Strong),
    ("code de vérification", Strong),
    ("code de confirmation", Strong),
    ("code de sécurité", Strong),
    ("bestätigungscode", Strong),
    ("verifizierungscode", Strong),
    ("sicherheitscode", Strong),
    ("anmeldecode", Strong),
    ("codice di verifica", Strong),
    ("codice di sicurezza", Strong),
    ("验证码", Strong),
    ("認証コード", Strong),
    ("確認コード", Strong),
    ("код подтверждения", Strong),
    ("your code", Weak),
    ("the code", Weak),
    ("this code", Weak),
    ("following code", Weak),
    ("tu código", Weak),
    ("il codice", Weak),
    ("code", LineStart),
    ("pin", LineStart),
];

/// Words allowed between a label and its code ("code **is** 123456").
const FILLER_WORDS: &[&str] = &["is", "es", "ist", "est", "è", "below", "here", "was"];

/// Characters skipped between a label and its code.
const FILLER_CHARS: &[char] = &[
    ':', '：', '=', '-', '–', '—', '>', '*', '"', '\'', '“', '”', '‘', '’', '«', '»', '(', ')',
    '[', ']', '是', '为', '為', 'は',
];

/// Most characters scanned after a label.
const MAX_GAP_CHARS: usize = 40;
/// Most line breaks between a label and its code ("Access Code:<br>X").
const MAX_GAP_LINES: usize = 3;

pub struct LabelledCodeDetector;

impl VerificationCodeDetector for LabelledCodeDetector {
    fn name(&self) -> &'static str {
        "labelled"
    }

    fn is_match(&self, mail: &MailText) -> bool {
        LABELS
            .iter()
            .any(|(label, _)| mail.haystack_lower.contains(label))
    }

    fn extract(&self, mail: &MailText) -> Option<VerificationCode> {
        let mut best_strong: Option<CodeToken> = None;
        let mut best_weak: Option<CodeToken> = None;
        let keyword_text = blank_reference_labels(&mail.haystack_lower);

        for &(label, strength) in LABELS {
            for (at, _) in mail.haystack_lower.match_indices(label) {
                let Some(token) = code_after_label(mail, &keyword_text, label, at, strength) else {
                    continue;
                };
                let slot = if strength == Strong {
                    &mut best_strong
                } else {
                    &mut best_weak
                };
                if slot.as_ref().is_none_or(|best| token.start < best.start) {
                    *slot = Some(token);
                }
            }
        }

        best_strong
            .or(best_weak)
            .map(|token| VerificationCode { code: token.code })
    }
}

/// `keyword_text` is `mail.haystack_lower` with reference labels blanked,
/// used only to decide whether a weak label is trusted.
fn code_after_label(
    mail: &MailText,
    keyword_text: &str,
    label: &str,
    at: usize,
    strength: Strength,
) -> Option<CodeToken> {
    let haystack = mail.haystack.as_str();
    let lower = mail.haystack_lower.as_bytes();
    let end = at + label.len();

    if label.is_ascii() {
        let before_ok = at == 0 || !lower[at - 1].is_ascii_alphabetic();
        let after_ok = end >= lower.len() || !lower[end].is_ascii_alphabetic();
        if !before_ok || !after_ok {
            return None;
        }
    }
    if strength == LineStart
        && !haystack[..at]
            .rsplit('\n')
            .next()
            .unwrap_or("")
            .trim()
            .is_empty()
    {
        return None;
    }

    let token = parse_code_at(haystack, skip_filler(haystack, end)?)?;

    if strength != Strong && !weak_label_trusted(mail, keyword_text, &token) {
        return None;
    }
    Some(token)
}

/// Step over spaces, punctuation and filler words. Returns where the code
/// should start, or `None` when other text comes first.
fn skip_filler(haystack: &str, from: usize) -> Option<usize> {
    let mut lines = 0;
    let mut chars = haystack[from..].char_indices().peekable();
    let mut scanned = 0;
    while let Some(&(offset, ch)) = chars.peek() {
        if scanned > MAX_GAP_CHARS {
            return None;
        }
        let pos = from + offset;
        if ch == '\n' {
            lines += 1;
            if lines > MAX_GAP_LINES {
                return None;
            }
        }
        if ch.is_whitespace() || FILLER_CHARS.contains(&ch) {
            chars.next();
            scanned += 1;
            continue;
        }
        if ch.is_ascii_alphanumeric() || ch == '+' {
            let word_end = haystack[pos..]
                .find(|c: char| !c.is_alphabetic())
                .map_or(haystack.len(), |i| pos + i);
            let word = haystack[pos..word_end].to_lowercase();
            if !word.is_empty() && FILLER_WORDS.contains(&word.as_str()) {
                while chars.peek().is_some_and(|&(o, _)| from + o < word_end) {
                    chars.next();
                    scanned += 1;
                }
                continue;
            }
            return Some(pos);
        }
        if ch.is_alphabetic() {
            // "è" and other non-ASCII filler words.
            let word_end = haystack[pos..]
                .find(|c: char| !c.is_alphabetic())
                .map_or(haystack.len(), |i| pos + i);
            if FILLER_WORDS.contains(&haystack[pos..word_end].to_lowercase().as_str()) {
                while chars.peek().is_some_and(|&(o, _)| from + o < word_end) {
                    chars.next();
                    scanned += 1;
                }
                continue;
            }
        }
        return None;
    }
    None
}

/// A generic label is trusted when the code is digits only, or when the
/// subject or the text around the code is about verification. `keyword_text`
/// is the lowercased haystack with reference labels blanked.
fn weak_label_trusted(mail: &MailText, keyword_text: &str, token: &CodeToken) -> bool {
    if token.code.bytes().all(|b| b.is_ascii_digit()) || has_positive_keyword(&mail.subject_lower) {
        return true;
    }
    let window = keyword_window(keyword_text, token.start, token.end);
    POSITIVE_KEYWORDS
        .iter()
        .any(|keyword| keyword_in_window(window, keyword))
}
