use alcedo_core::AuthMethod;

use super::*;
use crate::contract::FormSecret;

fn typed(rules: &mut AddAccountRules, email: &str) -> bool {
    rules.apply(AccountFormChange::Email {
        value: email.into(),
    })
}

fn pick(rules: &mut AddAccountRules, provider: MailProviderChoice) {
    rules.apply(AccountFormChange::Provider { provider });
}

fn form() -> AccountForm {
    AccountForm {
        email: "sam@mail.example".into(),
        name: String::new(),
        provider: MailProviderChoice::Other,
        username: String::new(),
        password: FormSecret::new("pw"),
        split_credentials: false,
        smtp_username: String::new(),
        smtp_password: FormSecret::default(),
        imap_host: "imap.mail.example".into(),
        imap_port: 993,
        smtp_host: "smtp.mail.example".into(),
        smtp_port: 465,
        smtp_security: SmtpSecurityChoice::ImplicitTls,
    }
}

#[test]
fn a_fresh_dialog_is_other_email_with_the_usual_ports_and_add_off() {
    let rules = AddAccountRules::default();
    assert_eq!(rules.provider(), MailProviderChoice::Other);
    assert_eq!((rules.imap_port(), rules.smtp_port()), (993, 465));
    assert_eq!(rules.smtp_security(), SmtpSecurityChoice::ImplicitTls);
    assert!(!rules.servers_expanded());
    assert!(!rules.can_add());
}

#[test]
fn a_gmail_address_fills_googles_servers_and_picks_google() {
    let mut rules = AddAccountRules::default();
    assert!(
        typed(&mut rules, "sam@gmail.com"),
        "the server rows changed"
    );
    assert_eq!(rules.provider(), MailProviderChoice::Google);
    assert_eq!(rules.imap_host(), "imap.gmail.com");
    assert_eq!(rules.smtp_host(), "smtp.gmail.com");
    assert!(rules.is_browser_sign_in());
    assert!(!rules.servers_expanded());
}

#[test]
fn an_outlook_address_picks_microsoft_and_a_yahoo_address_yahoo() {
    let mut rules = AddAccountRules::default();
    typed(&mut rules, "sam@outlook.com");
    assert_eq!(rules.provider(), MailProviderChoice::Microsoft);
    let mut rules = AddAccountRules::default();
    typed(&mut rules, "sam@yahoo.com");
    assert_eq!(rules.provider(), MailProviderChoice::Yahoo);
    assert_eq!(rules.imap_host(), "imap.mail.yahoo.com");
    assert!(!rules.is_browser_sign_in());
}

#[test]
fn the_provider_the_person_picked_wins_over_the_address() {
    // GNOME's `address_keeps_provider_the_user_picked`.
    assert_eq!(
        provider_for_address(Some(MailProviderChoice::Other), MailProviderChoice::Google),
        MailProviderChoice::Other
    );
    // GNOME's `address_picks_provider_until_the_user_chooses`.
    assert_eq!(
        provider_for_address(None, MailProviderChoice::Google),
        MailProviderChoice::Google
    );

    let mut rules = AddAccountRules::default();
    pick(&mut rules, MailProviderChoice::Other);
    typed(&mut rules, "sam@gmail.com");
    assert_eq!(rules.provider(), MailProviderChoice::Other);
    assert_eq!(
        rules.imap_host(),
        "imap.gmail.com",
        "the servers still fill in"
    );
}

#[test]
fn an_address_that_loses_its_preset_takes_the_servers_and_provider_back() {
    let mut rules = AddAccountRules::default();
    typed(&mut rules, "sam@gmail.com");
    assert!(typed(&mut rules, "sam@gmail.co"));
    assert_eq!(rules.provider(), MailProviderChoice::Other);
    assert_eq!((rules.imap_host(), rules.smtp_host()), ("", ""));
    assert_eq!((rules.imap_port(), rules.smtp_port()), (993, 465));
    assert!(
        rules.servers_expanded(),
        "an address with no preset opens them"
    );
}

#[test]
fn servers_typed_by_hand_stay_when_the_preset_goes() {
    let mut rules = AddAccountRules::default();
    typed(&mut rules, "sam@yahoo.com");
    rules.apply(AccountFormChange::ImapHost {
        value: "imap.own.example".into(),
    });
    typed(&mut rules, "sam@own.example");
    assert_eq!(rules.imap_host(), "imap.own.example");
    assert_eq!(
        rules.smtp_host(),
        "",
        "the untouched SMTP host is taken back"
    );
}

#[test]
fn a_provider_the_person_picked_stays_when_the_preset_goes() {
    let mut rules = AddAccountRules::default();
    typed(&mut rules, "sam@outlook.com");
    pick(&mut rules, MailProviderChoice::Microsoft);
    typed(&mut rules, "sam@company.example");
    assert_eq!(rules.provider(), MailProviderChoice::Microsoft);
}

#[test]
fn typing_with_no_preset_rewrites_nothing_and_opens_the_servers_at_the_at_sign() {
    let mut rules = AddAccountRules::default();
    assert!(!typed(&mut rules, "sam"));
    assert!(!rules.servers_expanded());
    assert!(!typed(&mut rules, "sam@"));
    assert!(rules.servers_expanded());
}

#[test]
fn starttls_moves_the_usual_port_and_leaves_a_port_of_ones_own() {
    let mut rules = AddAccountRules::default();
    assert!(rules.apply(AccountFormChange::SmtpSecurity {
        security: SmtpSecurityChoice::Starttls,
    }));
    assert_eq!(rules.smtp_port(), 587);
    assert!(rules.apply(AccountFormChange::SmtpSecurity {
        security: SmtpSecurityChoice::ImplicitTls,
    }));
    assert_eq!(rules.smtp_port(), 465);

    rules.apply(AccountFormChange::SmtpPort { port: 2525 });
    assert!(!rules.apply(AccountFormChange::SmtpSecurity {
        security: SmtpSecurityChoice::Starttls,
    }));
    assert_eq!(rules.smtp_port(), 2525);
}

#[test]
fn a_typed_usual_port_picks_its_security() {
    let mut rules = AddAccountRules::default();
    rules.apply(AccountFormChange::SmtpPort { port: 587 });
    assert_eq!(rules.smtp_security(), SmtpSecurityChoice::Starttls);
    rules.apply(AccountFormChange::SmtpPort { port: 2525 });
    assert_eq!(rules.smtp_security(), SmtpSecurityChoice::Starttls);
    rules.apply(AccountFormChange::SmtpPort { port: 465 });
    assert_eq!(rules.smtp_security(), SmtpSecurityChoice::ImplicitTls);
}

#[test]
fn yahoo_asks_for_app_passwords_and_a_split_sign_in_names_imap_and_smtp() {
    let mut rules = AddAccountRules::default();
    assert_eq!(rules.password_label(), "Password");
    assert_eq!(rules.username_label(), "Username");
    pick(&mut rules, MailProviderChoice::Yahoo);
    assert_eq!(rules.password_label(), "App password");
    rules.apply(AccountFormChange::SplitCredentials { on: true });
    assert_eq!(rules.password_label(), "IMAP app password");
    assert_eq!(rules.smtp_password_label(), "SMTP app password");
    assert_eq!(rules.username_label(), "IMAP username");
    pick(&mut rules, MailProviderChoice::Other);
    assert_eq!(rules.password_label(), "IMAP password");
    assert_eq!(rules.smtp_password_label(), "SMTP password");
}

#[test]
fn a_password_account_needs_its_password_both_hosts_and_a_split_smtp_password() {
    let mut rules = AddAccountRules::default();
    typed(&mut rules, "sam@yahoo.com");
    assert!(!rules.can_add(), "no password yet");
    rules.apply(AccountFormChange::PasswordFilled { filled: true });
    assert!(rules.can_add());
    rules.apply(AccountFormChange::SplitCredentials { on: true });
    assert!(!rules.can_add(), "the SMTP password is missing");
    rules.apply(AccountFormChange::SmtpPasswordFilled { filled: true });
    assert!(rules.can_add());
    rules.apply(AccountFormChange::SmtpHost {
        value: String::new(),
    });
    assert!(!rules.can_add(), "the SMTP host is missing");
}

#[test]
fn a_browser_sign_in_needs_only_the_address() {
    let mut rules = AddAccountRules::default();
    pick(&mut rules, MailProviderChoice::Microsoft);
    assert!(!rules.can_add());
    typed(&mut rules, "s");
    assert!(rules.can_add());
}

#[test]
fn each_core_message_marks_the_row_gnome_marks() {
    let cases = [
        ("Email is required", Some(AccountFormField::Email)),
        ("Email must contain @", Some(AccountFormField::Email)),
        ("Email is invalid", Some(AccountFormField::Email)),
        ("Password is required", Some(AccountFormField::Password)),
        (
            "SMTP password is required",
            Some(AccountFormField::SmtpPassword),
        ),
        (
            "This address uses Google OAuth",
            Some(AccountFormField::Provider),
        ),
        (
            "This address uses Microsoft OAuth",
            Some(AccountFormField::Provider),
        ),
        (
            "Use an app password for this address, not OAuth",
            Some(AccountFormField::Provider),
        ),
        ("IMAP host is required", Some(AccountFormField::ImapHost)),
        ("SMTP host is required", Some(AccountFormField::SmtpHost)),
        (
            "IMAP port must be between 1 and 65535",
            Some(AccountFormField::ImapPort),
        ),
        (
            "SMTP port must be between 1 and 65535",
            Some(AccountFormField::SmtpPort),
        ),
        ("OAuth sign-in is required", None),
    ];
    for (message, field) in cases {
        assert_eq!(field_for_message(message), field, "{message}");
    }
    assert!(is_server_field(AccountFormField::SmtpPort));
    assert!(!is_server_field(AccountFormField::Password));
}

#[test]
fn a_password_account_is_drafted_as_gnome_drafts_it() {
    let mut typed = form();
    typed.smtp_security = SmtpSecurityChoice::Starttls;
    typed.smtp_port = 587;
    typed.smtp_username = "ignored-when-not-split".into();
    let draft = password_draft(&typed).expect("a good form");
    assert_eq!(draft.display_name, "Sam");
    assert_eq!(draft.username, "sam@mail.example");
    assert!(draft.smtp_starttls);
    assert_eq!(draft.smtp_port, 587);
    assert!(matches!(draft.auth, AuthMethod::Password));
    assert_eq!(draft.password.as_deref(), Some("pw"));
    assert!(!draft.split_credentials);
    assert_eq!(draft.smtp_username, "");
    assert_eq!(draft.smtp_password, None);

    let mut split = form();
    split.name = " Work ".into();
    split.split_credentials = true;
    split.smtp_username = "sender".into();
    split.smtp_password = FormSecret::new("smtp-pw");
    let draft = password_draft(&split).expect("a good split form");
    assert_eq!(draft.display_name, "Work");
    assert_eq!(draft.smtp_username, "sender");
    assert_eq!(draft.smtp_password.as_deref(), Some("smtp-pw"));
}

#[test]
fn a_bad_form_is_refused_with_cores_words() {
    let mut no_password = form();
    no_password.password = FormSecret::default();
    assert_eq!(
        password_draft(&no_password).err(),
        Some("Password is required")
    );

    let mut split = form();
    split.split_credentials = true;
    assert_eq!(
        password_draft(&split).err(),
        Some("SMTP password is required")
    );

    let mut no_host = form();
    no_host.smtp_host.clear();
    assert_eq!(
        password_draft(&no_host).err(),
        Some("SMTP host is required")
    );

    let mut huge_port = form();
    huge_port.imap_port = 70_000;
    assert_eq!(
        password_draft(&huge_port).err(),
        Some("IMAP port must be between 1 and 65535")
    );

    let mut no_at = form();
    no_at.email = "sam".into();
    assert_eq!(password_draft(&no_at).err(), Some("Email must contain @"));
}

#[test]
fn the_choices_are_labelled_in_gnomes_order() {
    let providers: Vec<_> = provider_options().into_iter().map(|(p, _)| p).collect();
    assert_eq!(providers, MailProviderChoice::ALL);
    assert_eq!(provider_options()[1].1, "Microsoft 365 / Outlook");
    assert_eq!(security_options()[1].0, SmtpSecurityChoice::Starttls);
}
