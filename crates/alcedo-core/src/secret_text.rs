//! A secret carried inside an engine command: an OpenPGP passphrase or an
//! armoured secret key on its way to the secret store.
//!
//! [`crate::UiCommand`] derives `Debug`, `Serialize` and `Deserialize`. The
//! wire form stays a plain string (`serde(transparent)`), so the engine reads
//! the same commands as before; `Debug` prints `<redacted>`, so neither a log
//! line, a panic message nor a test's `{:?}` can carry the text.

use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SecretText(String);

impl SecretText {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The text, for the crypto call or the secret store and nothing else.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl From<String> for SecretText {
    fn from(text: String) -> Self {
        Self(text)
    }
}

impl fmt::Debug for SecretText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

#[cfg(test)]
mod tests {
    use super::SecretText;

    #[test]
    fn the_wire_form_is_the_plain_text_but_debug_hides_it() {
        let secret = SecretText::new("test-only words");
        let json = serde_json::to_string(&secret).unwrap();
        assert_eq!(json, "\"test-only words\"");
        assert_eq!(serde_json::from_str::<SecretText>(&json).unwrap(), secret);
        assert_eq!(format!("{secret:?}"), "<redacted>");
        assert_eq!(format!("{:?}", Some(secret)), "Some(<redacted>)");
    }
}
