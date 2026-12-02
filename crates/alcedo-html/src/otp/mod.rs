//! Local verification / OTP code extraction from mail subject and body text.
//!
//! Detection is a chain of [`VerificationCodeDetector`]s held by a
//! [`VerificationCodeDetectors`] registry. Each detector recognises one family
//! of mail formats. The registry asks each one in order and the first detector
//! that both matches and extracts a code wins. To support a new format, write a
//! detector and register it in [`VerificationCodeDetectors::with_defaults`].

mod labelled;
mod reference;
mod scored;
mod subject_line;
mod text;
mod token;

use std::sync::OnceLock;

use crate::sanitize::html_to_plaintext;

pub use labelled::LabelledCodeDetector;
pub use scored::ScoredKeywordDetector;
pub use subject_line::SubjectOwnLineDetector;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerificationCode {
    pub code: String,
}

/// Longest body prefix searched, in Unicode scalars.
const MAX_BODY_SCALARS: usize = 8000;

/// A message prepared once and shared by every detector.
#[derive(Clone, Debug)]
pub struct MailText {
    /// The subject line as received.
    pub subject: String,
    /// `subject` with ASCII letters lowercased.
    pub subject_lower: String,
    /// The subject, a newline, then the body text (plain text, or HTML turned
    /// into text), truncated to a fixed length.
    pub haystack: String,
    /// `haystack` with ASCII letters lowercased. Byte offsets match `haystack`.
    pub haystack_lower: String,
    /// Byte offset in `haystack` where the body starts.
    pub body_start: usize,
}

impl MailText {
    /// Returns `None` when both the subject and the body are empty.
    pub fn new(subject: &str, text: &str, html: Option<&str>) -> Option<Self> {
        let body = body_plaintext(text, html);
        if subject.is_empty() && body.is_empty() {
            return None;
        }
        let truncated = text::truncate_scalars(&body, MAX_BODY_SCALARS);
        let (haystack, body_start) = if subject.is_empty() {
            (truncated.to_string(), 0)
        } else if truncated.is_empty() {
            (subject.to_string(), subject.len())
        } else {
            (format!("{subject}\n{truncated}"), subject.len() + 1)
        };
        Some(Self {
            subject: subject.to_string(),
            subject_lower: subject.to_ascii_lowercase(),
            haystack_lower: haystack.to_ascii_lowercase(),
            haystack,
            body_start,
        })
    }

    /// The body part of `haystack`.
    pub fn body(&self) -> &str {
        &self.haystack[self.body_start..]
    }
}

/// One family of verification-code mail formats.
pub trait VerificationCodeDetector: Send + Sync {
    /// A short name for logs.
    fn name(&self) -> &'static str;

    /// A cheap check: could this mail be in the format this detector knows?
    fn is_match(&self, mail: &MailText) -> bool;

    /// Pull the code out. Called only after [`Self::is_match`] returns true.
    /// Returning `None` lets the next detector try.
    fn extract(&self, mail: &MailText) -> Option<VerificationCode>;
}

/// An ordered set of detectors. The first one that matches and returns a code wins.
pub struct VerificationCodeDetectors {
    detectors: Vec<Box<dyn VerificationCodeDetector>>,
}

impl VerificationCodeDetectors {
    /// A registry with no detectors.
    pub fn empty() -> Self {
        Self {
            detectors: Vec::new(),
        }
    }

    /// The built-in detectors, most specific first:
    ///
    /// 1. [`LabelledCodeDetector`]: a code right after a label such as
    ///    "verification code:" or in a subject like "Slack confirmation code: 7GX-4YG".
    /// 2. [`ScoredKeywordDetector`]: the original keyword-and-shape scoring.
    /// 3. [`SubjectOwnLineDetector`]: the subject names a code and the body has
    ///    exactly one code-shaped line.
    pub fn with_defaults() -> Self {
        Self::empty()
            .with(LabelledCodeDetector)
            .with(ScoredKeywordDetector)
            .with(SubjectOwnLineDetector)
    }

    /// Add a detector after the ones already registered.
    pub fn with(mut self, detector: impl VerificationCodeDetector + 'static) -> Self {
        self.register(detector);
        self
    }

    /// Add a detector after the ones already registered.
    pub fn register(&mut self, detector: impl VerificationCodeDetector + 'static) {
        self.detectors.push(Box::new(detector));
    }

    /// Detector names in the order they run.
    pub fn names(&self) -> Vec<&'static str> {
        self.detectors.iter().map(|d| d.name()).collect()
    }

    pub fn detect(
        &self,
        subject: &str,
        text: &str,
        html: Option<&str>,
    ) -> Option<VerificationCode> {
        MailText::new(subject, text, html).and_then(|mail| self.detect_in(&mail))
    }

    pub fn detect_in(&self, mail: &MailText) -> Option<VerificationCode> {
        self.detectors.iter().find_map(|detector| {
            if !detector.is_match(mail) {
                return None;
            }
            let found = detector.extract(mail);
            if found.is_some() {
                tracing::debug!(detector = detector.name(), "verification code found");
            }
            found
        })
    }
}

impl Default for VerificationCodeDetectors {
    fn default() -> Self {
        Self::with_defaults()
    }
}

/// The shared built-in registry.
pub fn default_detectors() -> &'static VerificationCodeDetectors {
    static DEFAULT: OnceLock<VerificationCodeDetectors> = OnceLock::new();
    DEFAULT.get_or_init(VerificationCodeDetectors::with_defaults)
}

/// Find a verification code with the built-in detectors.
pub fn extract_verification_code(
    subject: &str,
    text: &str,
    html: Option<&str>,
) -> Option<VerificationCode> {
    default_detectors().detect(subject, text, html)
}

pub fn format_code_display(code: &str) -> String {
    if code.chars().all(|c| c.is_ascii_digit()) {
        match code.len() {
            6 => format!("{} {}", &code[..3], &code[3..]),
            8 => format!("{} {}", &code[..4], &code[4..]),
            _ => code.to_string(),
        }
    } else {
        code.to_string()
    }
}

fn body_plaintext(text: &str, html: Option<&str>) -> String {
    if !text.trim().is_empty() {
        return text.to_string();
    }
    if let Some(html) = html.filter(|h| !h.is_empty()) {
        return html_to_plaintext(html);
    }
    String::new()
}

#[cfg(test)]
mod tests;
