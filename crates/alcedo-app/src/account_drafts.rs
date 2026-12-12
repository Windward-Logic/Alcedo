//! What a browser sign-in account is made of before the engine sees it: the
//! draft for a new account, the name and login it carries, and the update
//! that gives an existing account new tokens. Moved from the GNOME add-account
//! dialog and offline banner, so both apps build them the same way.

use alcedo_core::{
    Account, AccountDraft, AccountSettingsUpdate, AuthMethod, OAuthProvider, OAuthTokens,
    display_name_from_email, login_name_from,
};

/// A new account that signs in with `provider` in the browser, before the
/// sign-in: the address's own preset when it has one, else the provider's
/// servers. Refused (with core's fixed English text) when the address belongs
/// to the other provider or to a password provider such as Yahoo.
pub fn oauth_account_draft(
    provider: OAuthProvider,
    email: &str,
) -> Result<AccountDraft, &'static str> {
    if let Some(mut preset) = Account::preset_for_email(email) {
        match &preset.auth {
            AuthMethod::OAuth2 { provider: expected } if *expected == provider => {
                preset.oauth_tokens = None;
                return Ok(preset);
            }
            AuthMethod::OAuth2 {
                provider: OAuthProvider::Google,
            } => return Err("This address uses Google OAuth"),
            AuthMethod::OAuth2 {
                provider: OAuthProvider::Microsoft,
            } => return Err("This address uses Microsoft OAuth"),
            AuthMethod::Password => {
                return Err("Use an app password for this address, not OAuth");
            }
        }
    }

    let profile = provider.profile();
    Ok(AccountDraft {
        email: email.to_string(),
        username: email.to_string(),
        display_name: display_name_from_email(email),
        imap_host: profile.imap_host().to_string(),
        imap_port: 993,
        smtp_host: profile.smtp_host().to_string(),
        smtp_port: profile.smtp_port(),
        smtp_starttls: profile.smtp_starttls(),
        auth: AuthMethod::OAuth2 { provider },
        password: None,
        oauth_tokens: None,
        split_credentials: false,
        smtp_username: String::new(),
        smtp_password: None,
    })
}

/// The account name and login name a new account gets from what was typed:
/// the name, else the address preset's name, else one made from the address;
/// the login name, else the address.
pub fn account_identity(name: &str, username: &str, email: &str) -> (String, String) {
    let name = name.trim();
    let display_name = if name.is_empty() {
        Account::preset_for_email(email)
            .map(|preset| preset.display_name)
            .unwrap_or_else(|| display_name_from_email(email))
    } else {
        name.to_string()
    };
    (display_name, login_name_from(username, email))
}

/// The update that signs `account` in again with `tokens` and changes
/// nothing else (the offline banner's browser sign-in).
pub fn sign_in_again_update(account: &Account, tokens: OAuthTokens) -> AccountSettingsUpdate {
    AccountSettingsUpdate {
        email: account.email.clone(),
        display_name: account.display_name.clone(),
        sender_name: account.sender_name.clone(),
        avatar_text: account.avatar_text.clone(),
        accent_color: account.accent_color.clone(),
        avatar_image: account.avatar_image.clone(),
        username: account.username.clone(),
        imap_host: account.imap_host.clone(),
        imap_port: account.imap_port,
        smtp_host: account.smtp_host.clone(),
        smtp_port: account.smtp_port,
        smtp_starttls: account.smtp_starttls,
        password: None,
        oauth_tokens: Some(tokens),
        split_credentials: false,
        smtp_username: String::new(),
        smtp_password: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_email_uses_gmail_hosts() {
        let draft =
            oauth_account_draft(OAuthProvider::Google, "user@gmail.com").expect("google draft");
        assert_eq!(draft.imap_host, "imap.gmail.com");
        assert_eq!(draft.username, "user@gmail.com");
        assert!(matches!(
            draft.auth,
            AuthMethod::OAuth2 {
                provider: OAuthProvider::Google
            }
        ));
    }

    #[test]
    fn microsoft_oauth_with_gmail_address_is_rejected() {
        let err =
            oauth_account_draft(OAuthProvider::Microsoft, "user@gmail.com").expect_err("mismatch");
        assert_eq!(err, "This address uses Google OAuth");
    }

    #[test]
    fn google_oauth_with_outlook_address_is_rejected() {
        let err =
            oauth_account_draft(OAuthProvider::Google, "user@outlook.com").expect_err("mismatch");
        assert_eq!(err, "This address uses Microsoft OAuth");
    }

    #[test]
    fn yahoo_address_rejects_oauth() {
        let err = oauth_account_draft(OAuthProvider::Google, "user@yahoo.com").expect_err("yahoo");
        assert_eq!(err, "Use an app password for this address, not OAuth");
    }

    #[test]
    fn custom_domain_follows_selected_provider() {
        let draft =
            oauth_account_draft(OAuthProvider::Google, "user@company.example").expect("workspace");
        assert_eq!(draft.imap_host, "imap.gmail.com");
        let draft =
            oauth_account_draft(OAuthProvider::Microsoft, "user@company.example").expect("m365");
        assert_eq!(draft.imap_host, "outlook.office365.com");
    }

    #[test]
    fn a_typed_name_wins_and_the_login_is_the_address() {
        let (name, login) = account_identity("  Sam Work ", "", " sam@company.example ");
        assert_eq!(name, "Sam Work");
        assert_eq!(login, "sam@company.example");
    }

    #[test]
    fn without_a_name_the_address_names_the_account() {
        let (name, _) = account_identity("  ", "", "sam.jones@company.example");
        assert_eq!(name, display_name_from_email("sam.jones@company.example"));
        let (preset_name, _) = account_identity("", "", "user@gmail.com");
        let preset = Account::preset_for_email("user@gmail.com").expect("gmail preset");
        assert_eq!(preset_name, preset.display_name);
    }

    #[test]
    fn a_typed_login_name_wins() {
        let (_, login) = account_identity("", " sam ", "sam@company.example");
        assert_eq!(login, "sam");
    }

    #[test]
    fn signing_in_again_changes_only_the_tokens() {
        let account = Account {
            id: alcedo_core::AccountId(uuid::Uuid::nil()),
            email: "sam@outlook.com".into(),
            username: "sam@outlook.com".into(),
            split_credentials: false,
            smtp_username: "sam@outlook.com".into(),
            display_name: "Sam Outlook".into(),
            sender_name: "Sam".into(),
            imap_host: "outlook.office365.com".into(),
            imap_port: 993,
            smtp_host: "smtp.office365.com".into(),
            smtp_port: 587,
            smtp_starttls: true,
            auth: AuthMethod::OAuth2 {
                provider: OAuthProvider::Microsoft,
            },
            accent_color: "#7d4cdb".into(),
            avatar_text: "SO".into(),
            avatar_image: vec![1, 2, 3],
        };
        let tokens = OAuthTokens {
            access_token: "a".into(),
            refresh_token: Some("r".into()),
            expires_in: Some(3600),
            sign_in_name: None,
        };
        let update = sign_in_again_update(&account, tokens);
        assert_eq!(update.email, account.email);
        assert_eq!(update.display_name, account.display_name);
        assert_eq!(update.sender_name, "Sam");
        assert_eq!(update.accent_color, "#7d4cdb");
        assert_eq!(update.avatar_text, "SO");
        assert_eq!(update.avatar_image, [1, 2, 3]);
        assert_eq!(update.username, account.username);
        assert_eq!(update.imap_host, account.imap_host);
        assert_eq!(update.smtp_host, account.smtp_host);
        assert_eq!(update.smtp_port, account.smtp_port);
        assert!(update.smtp_starttls);
        assert!(!update.split_credentials);
        assert!(update.password.is_none());
        assert_eq!(
            update.oauth_tokens.and_then(|t| t.refresh_token).as_deref(),
            Some("r")
        );
    }
}
