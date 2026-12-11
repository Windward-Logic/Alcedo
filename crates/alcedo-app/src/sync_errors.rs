//! What a failed sync or a lost sign-in says in a toast. Whether a failure is
//! worth a toast at all is `alcedo_core::should_toast_sync_failure`.

use alcedo_core::{is_keyring_auth_message, redact_url_userinfo};
use alcedo_i18n::trf;

/// The toast for an error the engine reported: the account it concerns, then
/// the server's words with any password in an address removed. An error that
/// names no account stands alone.
pub fn sync_error_toast(email: Option<&str>, message: &str) -> String {
    let redacted = redact_url_userinfo(message);
    match email {
        Some(email) => format!("{email}: {redacted}"),
        None => redacted,
    }
}

/// The toast for an account that has to sign in again. A locked keyring is
/// named, because unlocking it is the whole fix.
pub fn auth_required_toast(email: &str, message: &str) -> String {
    if is_keyring_auth_message(message) {
        trf!(
            "{email} is offline until the keyring is unlocked",
            email = email
        )
    } else {
        trf!("{email} is offline — reconnect required", email = email)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_toast_names_the_account_and_hides_a_password() {
        assert_eq!(
            sync_error_toast(
                Some("ada@example.com"),
                "failed at imap://ada:hunter2@mail.example"
            ),
            "ada@example.com: failed at imap://mail.example"
        );
    }

    #[test]
    fn an_error_without_an_account_stands_alone() {
        assert_eq!(
            sync_error_toast(None, "Message not found"),
            "Message not found"
        );
    }

    #[test]
    fn a_locked_keyring_is_named_in_the_sign_in_toast() {
        assert_eq!(
            auth_required_toast("ada@example.com", "the Keyring is locked"),
            "ada@example.com is offline until the keyring is unlocked"
        );
        assert_eq!(
            auth_required_toast("ada@example.com", "invalid credentials"),
            "ada@example.com is offline — reconnect required"
        );
    }
}
