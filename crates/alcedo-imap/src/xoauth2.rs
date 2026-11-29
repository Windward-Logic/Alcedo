//! XOAUTH2 SASL authenticator for `async-imap`.

use async_imap::Authenticator;

/// Build the raw XOAUTH2 SASL string (before base64 encoding).
fn xoauth2_sasl_string(email: &str, access_token: &str) -> String {
    format!("user={email}\x01auth=Bearer {access_token}\x01\x01")
}

/// SASL authenticator for IMAP `AUTHENTICATE XOAUTH2`.
#[derive(Clone)]
pub(crate) struct Xoauth2Authenticator {
    email: String,
    access_token: String,
    called: bool,
}

impl std::fmt::Debug for Xoauth2Authenticator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Xoauth2Authenticator")
            .field("email", &self.email)
            .field("access_token", &"***")
            .field("called", &self.called)
            .finish()
    }
}

impl Xoauth2Authenticator {
    pub(crate) fn new(email: impl Into<String>, access_token: impl Into<String>) -> Self {
        Self {
            email: email.into(),
            access_token: access_token.into(),
            called: false,
        }
    }
}

impl Authenticator for Xoauth2Authenticator {
    type Response = Vec<u8>;

    /// async-imap base64-encodes the response; a second challenge is the
    /// server's error JSON, answered with an empty line so it can fail cleanly.
    fn process(&mut self, _challenge: &[u8]) -> Self::Response {
        if std::mem::replace(&mut self.called, true) {
            return Vec::new();
        }
        xoauth2_sasl_string(&self.email, &self.access_token).into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xoauth2_string_matches_spec() {
        assert_eq!(
            xoauth2_sasl_string("user@example.com", "ya29.test-token"),
            "user=user@example.com\x01auth=Bearer ya29.test-token\x01\x01"
        );
    }

    #[test]
    fn authenticator_returns_sasl_bytes() {
        let mut auth = Xoauth2Authenticator::new("alice@example.org", "tok123");
        let response = auth.process(b"");
        assert_eq!(
            String::from_utf8_lossy(&response),
            "user=alice@example.org\x01auth=Bearer tok123\x01\x01"
        );
    }

    #[test]
    fn authenticator_returns_empty_on_continuation() {
        let mut auth = Xoauth2Authenticator::new("alice@example.org", "tok123");
        assert!(!auth.process(b"").is_empty());
        assert!(auth.process(b"error").is_empty());
    }

    #[test]
    fn authenticator_debug_redacts_access_token() {
        let auth = Xoauth2Authenticator::new("alice@example.org", "ya29.secret-token");
        let debug = format!("{auth:?}");
        assert!(debug.contains("***"));
        assert!(!debug.contains("ya29.secret-token"));
        assert!(debug.contains("alice@example.org"));
    }
}
