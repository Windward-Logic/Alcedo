//! Which engine `Error` texts answer the account page's commands (Phase 4
//! review finding 3). The engine's `Error { account, message }` names no
//! command, and a background sync of the same account sends errors of its
//! own, so the page tells its own answers by their text: below are the texts
//! `alcedo-sync` can send for each command, cited by file and line. No
//! engine change: a new event would change GNOME and Pro.

use alcedo_core::looks_like_network_failure;
use alcedo_i18n::tr;

/// What the store says when an account already has a From address
/// (`alcedo-store/src/identities.rs:85-90`, through `map_core_err`): a
/// From-address refusal, never the account update's.
const IDENTITY_EMAIL_TAKEN: &str = "store: identity email already exists";

/// How the desktop app's own secret stores (macOS, Windows) begin the plain
/// errors they send, which the keyring lines (1361-1397) pass on as they are:
/// `desktop/src-tauri/app/src/secret_stores/unavailable.rs`,
/// `secret_stores/keychain.rs` (`CALL_STOPPED`) and `secret_vault/mod.rs`
/// (`VaultError`). The desktop's `every_secret_store_refusal_ends_a_save`
/// proves each one is here.
const SECRET_STORE_TEXTS: &[&str] = &[
    "saved sign-ins cannot be used: ",
    "a Keychain call stopped",
    "secrets vault ",
    "the secrets vault ",
    "the vault key could not be used",
    "the system's random source failed",
    "too many unreadable secrets vaults",
];

/// Whether `message` is one an account Save can end with: `UpdateAccount`
/// (`alcedo-sync/src/runtime.rs:1281-1427`, sent by `emit_error` at
/// 207-211), or the From-address group's policy and domains that Save sends
/// first (`runtime.rs:534-555`).
///
/// - The two plain texts (1295, 1311), in the user's language.
/// - `store: …` (1289, 1300, 1305, 1415; 543, 550). A background sync's
///   store failure in the moment a Save waits is taken as the Save's too: the
///   two cannot be told apart, and the same store is failing.
/// - `auth: …` (the settings' own checks, 1303; the keyring, 1361-1397; no
///   stored password, 1389; tokens without a refresh token, 1405), unless it
///   looks like the network: a background sync sends an auth failure as
///   `AuthRequired`, not `Error`, and only a network-looking one as `Error`
///   (`worker/queue.rs:229`, `worker/session.rs:223, 404-410, 484, 649`).
/// - The desktop's own secret stores' plain texts ([`SECRET_STORE_TEXTS`]),
///   taken as the Save's for the same reason as `store: …`.
pub fn is_account_update_refusal(message: &str) -> bool {
    if message == tr!("Another account already uses this email")
        || message == tr!("This address is already a From address on this account")
    {
        return true;
    }
    if let Some(rest) = message.strip_prefix("auth: ") {
        return !looks_like_network_failure(rest);
    }
    if SECRET_STORE_TEXTS
        .iter()
        .any(|start| message.starts_with(start))
    {
        return true;
    }
    message.starts_with("store: ") && message != IDENTITY_EMAIL_TAKEN
}

/// Whether `message` is a From-address command's refusal
/// (`worker/mod.rs:878-891`): core's own checks, sent as they are
/// (`alcedo-core/src/identity.rs:15-28`), or the store's address already
/// taken. No other command sends these texts for an account.
pub fn is_identity_refusal(message: &str) -> bool {
    matches!(
        message,
        "Email is required"
            | "Email must contain @"
            | "Email is invalid"
            | "This address is already the account address"
            | IDENTITY_EMAIL_TAKEN
    )
}

#[cfg(test)]
mod tests {
    use alcedo_core::{
        AccountId, AccountIdentity, AccountSettingsUpdate, AuthMethod, Error, IdentityId,
        OAuthProvider,
    };

    use super::*;

    fn update() -> AccountSettingsUpdate {
        AccountSettingsUpdate {
            email: "sam@outlook.com".into(),
            display_name: String::new(),
            sender_name: String::new(),
            avatar_text: String::new(),
            accent_color: String::new(),
            avatar_image: Vec::new(),
            username: String::new(),
            imap_host: "outlook.office365.com".into(),
            imap_port: 993,
            smtp_host: "smtp.office365.com".into(),
            smtp_port: 587,
            smtp_starttls: true,
            password: None,
            oauth_tokens: None,
            split_credentials: false,
            smtp_username: String::new(),
            smtp_password: None,
        }
    }

    /// Every text core's checks give an update, as the engine sends it.
    fn update_check_texts() -> Vec<String> {
        let broken: [fn(&mut AccountSettingsUpdate); 8] = [
            |u| u.email.clear(),
            |u| u.email = "sam".into(),
            |u| u.email = "@outlook.com".into(),
            |u| u.imap_host.clear(),
            |u| u.smtp_host.clear(),
            |u| u.imap_port = 0,
            |u| u.smtp_port = 0,
            |u| u.imap_host = "imap.example.com".into(),
        ];
        let microsoft = AuthMethod::OAuth2 {
            provider: OAuthProvider::Microsoft,
        };
        assert!(update().validate_for_auth(&microsoft).is_ok());
        let mut texts: Vec<String> = broken
            .iter()
            .map(|break_it| {
                let mut update = update();
                break_it(&mut update);
                let refused = update.validate_for_auth(&microsoft).expect_err("refused");
                Error::Auth(refused.to_string()).to_string()
            })
            .collect();
        let mut wrong_smtp = update();
        wrong_smtp.smtp_host = "smtp.example.com".into();
        let refused = wrong_smtp
            .validate_for_auth(&microsoft)
            .expect_err("refused");
        texts.push(Error::Auth(refused.to_string()).to_string());
        texts
    }

    #[test]
    fn every_refusal_the_account_update_can_send_ends_a_save() {
        let mut texts = update_check_texts();
        texts.extend([
            Error::Other(tr!("Another account already uses this email")).to_string(),
            Error::Other(tr!(
                "This address is already a From address on this account"
            ))
            .to_string(),
            Error::Store("account not found".into()).to_string(),
            Error::Store("sqlite: database is locked".into()).to_string(),
            Error::Auth("no password stored for account".into()).to_string(),
            Error::Auth("OAuth refresh token required".into()).to_string(),
            Error::Auth("system keyring is locked; unlock it and try again".into()).to_string(),
            Error::Auth("keyring store failed: no such object".into()).to_string(),
        ]);
        for text in &texts {
            assert!(is_account_update_refusal(text), "{text}");
            assert!(!is_identity_refusal(text), "{text}");
        }
    }

    #[test]
    fn a_background_sync_error_ends_no_save() {
        for text in [
            Error::Imap("NO [UNAVAILABLE] Folder sync failed".into()).to_string(),
            Error::Network("connection reset by peer".into()).to_string(),
            Error::Smtp("554 rejected".into()).to_string(),
            // A sign-in failure that looks like the network comes as `Error`.
            Error::Auth("token refresh: error sending request".into()).to_string(),
            tr!("Folder not found"),
            "Signature body is too long".to_string(),
        ] {
            assert!(!is_account_update_refusal(&text), "{text}");
            assert!(!is_identity_refusal(&text), "{text}");
        }
    }

    #[test]
    fn every_refusal_of_a_from_address_is_one_and_ends_no_save() {
        let identity = |email: &str| AccountIdentity {
            id: IdentityId(uuid::Uuid::nil()),
            account_id: AccountId(uuid::Uuid::nil()),
            display_name: String::new(),
            email: email.into(),
        };
        let mut texts: Vec<String> = ["", "sam", "@outlook.com", "SAM@outlook.com"]
            .into_iter()
            .map(|email| {
                identity(email)
                    .validate("sam@outlook.com")
                    .expect_err("refused")
                    .to_string()
            })
            .collect();
        texts.push(Error::Store("identity email already exists".into()).to_string());
        for text in &texts {
            assert!(is_identity_refusal(text), "{text}");
            assert!(!is_account_update_refusal(text), "{text}");
        }
    }
}
