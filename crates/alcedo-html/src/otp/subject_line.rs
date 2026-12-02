//! The subject names a code and the body shows it alone on a line, far from
//! any keyword: "Sign in to Example" with the code below a long greeting.

use super::reference::ReferenceLabels;
use super::text::has_positive_keyword;
use super::token::parse_code_at;
use super::{MailText, VerificationCode, VerificationCodeDetector};

pub struct SubjectOwnLineDetector;

impl VerificationCodeDetector for SubjectOwnLineDetector {
    fn name(&self) -> &'static str {
        "subject-own-line"
    }

    fn is_match(&self, mail: &MailText) -> bool {
        has_positive_keyword(&mail.subject_lower)
    }

    /// The code when exactly one body line is a code and nothing else. A line
    /// under a receipt label ("Confirmation ID:") is a reference, not a code.
    fn extract(&self, mail: &MailText) -> Option<VerificationCode> {
        let haystack = mail.haystack.as_str();
        let references = ReferenceLabels::find(&mail.haystack_lower);
        let mut found: Option<String> = None;
        let mut line_start = mail.body_start;

        for line in mail.body().split('\n') {
            let trimmed = line.trim();
            let lead = line.len() - line.trim_start().len();
            let start = line_start + lead;
            line_start += line.len() + 1;
            if trimmed.is_empty() {
                continue;
            }
            let Some(token) = parse_code_at(haystack, start) else {
                continue;
            };
            if token.end != start + trimmed.len() || references.labels_token_at(start) {
                continue;
            }
            match &found {
                Some(code) if *code != token.code => return None,
                _ => found = Some(token.code),
            }
        }

        found.map(|code| VerificationCode { code })
    }
}
