use alcedo_core::{AccountId, AuthMethod, OAuthProvider};

use super::*;

fn password_account() -> Account {
    Account {
        id: AccountId(uuid::Uuid::from_u128(7)),
        email: "carol@yahoo.com".into(),
        username: String::new(),
        split_credentials: false,
        smtp_username: String::new(),
        display_name: "Carol Yahoo".into(),
        sender_name: "Carol".into(),
        imap_host: "imap.mail.yahoo.com".into(),
        imap_port: 993,
        smtp_host: "smtp.mail.yahoo.com".into(),
        smtp_port: 465,
        smtp_starttls: false,
        auth: AuthMethod::Password,
        accent_color: "#9141ac".into(),
        avatar_text: String::new(),
        avatar_image: Vec::new(),
    }
}

fn google_account() -> Account {
    Account {
        email: "alice@gmail.com".into(),
        display_name: "Alice Gmail".into(),
        imap_host: "imap.gmail.com".into(),
        smtp_host: "smtp.gmail.com".into(),
        auth: AuthMethod::OAuth2 {
            provider: OAuthProvider::Google,
        },
        ..password_account()
    }
}

fn edited(account: &Account, changes: Vec<AccountSettingsChange>) -> AccountSettingsForm {
    let mut form = AccountSettingsForm::from_account(account);
    for change in changes {
        form.apply(account, change);
    }
    form
}

#[test]
fn a_page_just_opened_holds_no_change() {
    for account in [password_account(), google_account()] {
        let form = AccountSettingsForm::from_account(&account);
        assert!(!form.is_changed(&account), "{}", account.email);
    }
}

#[test]
fn the_rows_start_from_the_saved_account() {
    let account = password_account();
    let form = AccountSettingsForm::from_account(&account);
    assert_eq!(form.display_name(), "Carol Yahoo");
    assert_eq!(
        form.username(),
        "carol@yahoo.com",
        "the login falls back to the address"
    );
    assert_eq!(form.smtp_username(), "carol@yahoo.com");
    assert_eq!(form.accent(), "#9141ac");
    assert_eq!(form.smtp_security(), SmtpSecurityChoice::ImplicitTls);
}

#[test]
fn each_row_edited_makes_the_page_changed() {
    let account = password_account();
    let changes = [
        AccountSettingsChange::DisplayName {
            value: "Carol".into(),
        },
        AccountSettingsChange::Email {
            value: "carol@example.com".into(),
        },
        AccountSettingsChange::SenderName { value: "C.".into() },
        AccountSettingsChange::Chip { value: "cy".into() },
        AccountSettingsChange::Accent {
            color: "#26a269".into(),
        },
        AccountSettingsChange::ImapHost {
            value: "imap.example.com".into(),
        },
        AccountSettingsChange::ImapPort { port: 143 },
        AccountSettingsChange::SmtpHost {
            value: "smtp.example.com".into(),
        },
        AccountSettingsChange::SmtpPort { port: 2525 },
        AccountSettingsChange::SmtpSecurity {
            security: SmtpSecurityChoice::Starttls,
        },
        AccountSettingsChange::SplitCredentials { on: true },
        AccountSettingsChange::Username {
            value: "carol".into(),
        },
        AccountSettingsChange::PasswordChanged { changed: true },
    ];
    for change in changes {
        let form = edited(&account, vec![change.clone()]);
        assert!(form.is_changed(&account), "{change:?}");
    }
}

#[test]
fn a_row_typed_back_to_its_saved_value_is_no_change() {
    let account = password_account();
    let form = edited(
        &account,
        vec![
            AccountSettingsChange::DisplayName {
                value: "Carol".into(),
            },
            AccountSettingsChange::DisplayName {
                value: "Carol Yahoo".into(),
            },
            AccountSettingsChange::Email {
                value: " carol@yahoo.com ".into(),
            },
            AccountSettingsChange::PasswordChanged { changed: true },
            AccountSettingsChange::PasswordChanged { changed: false },
        ],
    );
    assert!(!form.is_changed(&account));
}

#[test]
fn the_smtp_password_counts_only_with_a_different_smtp_sign_in() {
    let account = password_account();
    let alone = edited(
        &account,
        vec![AccountSettingsChange::SmtpPasswordChanged { changed: true }],
    );
    assert!(!alone.is_changed(&account));
}

#[test]
fn the_chip_keeps_two_letters_or_digits_and_says_it_rewrote_them() {
    let account = password_account();
    let mut form = AccountSettingsForm::from_account(&account);
    assert!(form.apply(
        &account,
        AccountSettingsChange::Chip {
            value: "c-y!z".into()
        }
    ));
    assert_eq!(form.chip(), "CY");
    assert!(!form.apply(&account, AccountSettingsChange::Chip { value: "AB".into() }));
}

#[test]
fn a_colour_is_taken_only_when_it_is_one() {
    let account = password_account();
    let mut form = AccountSettingsForm::from_account(&account);
    form.apply(
        &account,
        AccountSettingsChange::Accent {
            color: "#ABC".into(),
        },
    );
    assert_eq!(form.accent(), "#aabbcc");
    form.apply(
        &account,
        AccountSettingsChange::Accent {
            color: "url(x)".into(),
        },
    );
    assert_eq!(form.accent(), "#aabbcc");
}

#[test]
fn the_smtp_port_and_its_security_follow_each_other() {
    let account = password_account();
    let mut form = AccountSettingsForm::from_account(&account);
    let rewrote = form.apply(
        &account,
        AccountSettingsChange::SmtpSecurity {
            security: SmtpSecurityChoice::Starttls,
        },
    );
    assert!(rewrote, "the port text gives way");
    assert_eq!(form.smtp_port(), 587);
    form.apply(&account, AccountSettingsChange::SmtpPort { port: 465 });
    assert_eq!(form.smtp_security(), SmtpSecurityChoice::ImplicitTls);
    form.apply(&account, AccountSettingsChange::SmtpPort { port: 2525 });
    assert_eq!(
        form.smtp_security(),
        SmtpSecurityChoice::ImplicitTls,
        "another port keeps it"
    );
}

#[test]
fn turning_on_a_different_smtp_sign_in_starts_from_the_imap_user_name() {
    let account = password_account();
    let mut form = edited(
        &account,
        vec![AccountSettingsChange::Username {
            value: "carol.y".into(),
        }],
    );
    assert!(form.apply(
        &account,
        AccountSettingsChange::SplitCredentials { on: true }
    ));
    assert_eq!(form.smtp_username(), "carol.y");
    assert_eq!(form.username_label(), "IMAP username");
    assert_eq!(form.password_label(), "IMAP password");
}

#[test]
fn a_typed_smtp_user_name_is_not_overwritten_by_the_split() {
    let account = password_account();
    let mut form = edited(
        &account,
        vec![AccountSettingsChange::SmtpUsername {
            value: "smtp-carol".into(),
        }],
    );
    assert!(!form.apply(
        &account,
        AccountSettingsChange::SplitCredentials { on: true }
    ));
    assert_eq!(form.smtp_username(), "smtp-carol");
}

#[test]
fn a_browser_sign_in_account_keeps_its_servers_and_has_no_split() {
    let account = google_account();
    let form = edited(
        &account,
        vec![
            AccountSettingsChange::ImapHost {
                value: "evil.example".into(),
            },
            AccountSettingsChange::SmtpHost {
                value: "evil.example".into(),
            },
            AccountSettingsChange::SplitCredentials { on: true },
            AccountSettingsChange::PasswordChanged { changed: true },
        ],
    );
    assert_eq!(form.imap_host(), "imap.gmail.com");
    assert_eq!(form.smtp_host(), "smtp.gmail.com");
    assert!(!form.split_credentials());
    assert!(!form.is_changed(&account));
    assert_eq!(form.authentication_detail(), None);
}

#[test]
fn save_sends_the_rows_and_only_a_changed_password() {
    let account = password_account();
    let form = edited(
        &account,
        vec![
            AccountSettingsChange::DisplayName {
                value: "Carol Y".into(),
            },
            AccountSettingsChange::Chip { value: "cy".into() },
            AccountSettingsChange::Accent {
                color: "#26a269".into(),
            },
            AccountSettingsChange::SmtpSecurity {
                security: SmtpSecurityChoice::Starttls,
            },
            AccountSettingsChange::PasswordChanged { changed: true },
        ],
    );
    let typed = TypedPasswords {
        password: Some("new-secret"),
        smtp_password: Some("not-asked-for"),
    };
    let update = form.update(&account, typed);
    assert_eq!(update.display_name, "Carol Y");
    assert_eq!(update.avatar_text, "CY");
    assert_eq!(update.accent_color, "#26a269");
    assert_eq!((update.smtp_port, update.smtp_starttls), (587, true));
    assert_eq!(update.password.as_deref(), Some("new-secret"));
    assert_eq!(update.smtp_password, None, "no split, no SMTP password");
    assert!(update.validate_for_auth(&account.auth).is_ok());
}

#[test]
fn a_password_left_at_the_placeholder_is_not_sent() {
    let account = password_account();
    let form = edited(
        &account,
        vec![AccountSettingsChange::PasswordChanged { changed: false }],
    );
    let update = form.update(
        &account,
        TypedPasswords {
            password: Some("new-secret"),
            smtp_password: None,
        },
    );
    assert_eq!(update.password, None);
    let masked = edited(
        &account,
        vec![AccountSettingsChange::PasswordChanged { changed: true }],
    )
    .update(
        &account,
        TypedPasswords {
            password: Some(SAVED_PASSWORD_MASK),
            smtp_password: None,
        },
    );
    assert_eq!(
        masked.password, None,
        "the placeholder itself is never a password"
    );
}

#[test]
fn a_login_that_was_the_old_address_follows_the_new_one() {
    let account = password_account();
    let form = edited(
        &account,
        vec![AccountSettingsChange::Email {
            value: "carol@example.com".into(),
        }],
    );
    let update = form.update(&account, TypedPasswords::default());
    assert_eq!(update.email, "carol@example.com");
    assert_eq!(update.username, "", "an untouched login stays implicit");
}

#[test]
fn a_browser_sign_in_account_sends_no_password_or_split() {
    let account = google_account();
    let update = AccountSettingsForm::from_account(&account).update(
        &account,
        TypedPasswords {
            password: Some("x"),
            smtp_password: Some("y"),
        },
    );
    assert_eq!(update.password, None);
    assert_eq!(update.smtp_password, None);
    assert!(!update.split_credentials);
    assert!(update.validate_for_auth(&account.auth).is_ok());
}

#[test]
fn the_hero_follows_the_name_then_the_address() {
    let account = password_account();
    let mut form = AccountSettingsForm::from_account(&account);
    assert_eq!(
        (form.hero_name(), form.hero_chip()),
        ("Carol Yahoo".into(), "CY".into())
    );
    form.apply(
        &account,
        AccountSettingsChange::DisplayName { value: "  ".into() },
    );
    assert_eq!(form.hero_name(), "carol@yahoo.com");
    form.apply(
        &account,
        AccountSettingsChange::Email {
            value: String::new(),
        },
    );
    assert_eq!(form.hero_name(), "Account");
    form.apply(&account, AccountSettingsChange::Chip { value: "zz".into() });
    assert_eq!(form.hero_chip(), "ZZ");
}

#[test]
fn a_new_photo_and_a_cleared_one_are_changes() {
    let account = Account {
        avatar_image: vec![1, 2, 3],
        ..password_account()
    };
    let mut form = AccountSettingsForm::from_account(&account);
    form.set_photo(vec![4, 5]);
    assert!(form.is_changed(&account));
    assert_eq!(
        form.update(&account, TypedPasswords::default())
            .avatar_image,
        [4, 5]
    );
    form.apply(&account, AccountSettingsChange::ClearPhoto);
    assert!(form.photo().is_empty());
    assert!(form.is_changed(&account));
}

#[test]
fn a_refusal_marks_the_row_gnome_marks() {
    assert_eq!(
        settings_field_for_message("Email is invalid"),
        Some(AccountFormField::Email)
    );
    assert_eq!(
        settings_field_for_message("IMAP host must match the OAuth provider"),
        Some(AccountFormField::ImapHost)
    );
    assert_eq!(
        settings_field_for_message("SMTP port must be between 1 and 65535"),
        Some(AccountFormField::SmtpPort)
    );
    assert_eq!(settings_field_for_message("Password is required"), None);
}
