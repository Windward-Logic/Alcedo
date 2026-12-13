//! Browser sign-ins in different places do not block each other (Phase 4
//! review finding 2): the sign-in banner, the add-account dialog and the
//! account page each have their own, as GNOME keeps one flag per place
//! (`mail/accounts.rs:101`, `add_account.rs:470`, `account_settings.rs:1286`).
//! A refusal that can still happen says why. On the auth-required demo: Bob
//! Outlook signs in with Microsoft, Carol Yahoo with a password.

use alcedo_core::{AccountId, OAuthTokens, UiCommand};

use super::session::Session;
use super::*;
use crate::contract::{
    AccountForm, AccountSettingsDto, AddAccountDto, FormSecret, MailProviderChoice, MenuTarget,
    PreferencesDto, SignInPlace, SmtpSecurityChoice,
};

fn session() -> Session {
    let mut session = Session::new(MockFixture::auth_required(base()), ViewKey::Everything);
    for event in session.engine.startup_events() {
        let out = session.state.apply_event(event, &base());
        session.unsent.extend(out.commands);
    }
    session.answer();
    session
}

fn account(session: &Session, label: &str) -> AccountId {
    session
        .state
        .accounts
        .iter()
        .find(|account| account.label() == label)
        .expect("a demo account")
        .id
}

fn tokens() -> OAuthTokens {
    OAuthTokens {
        access_token: "places-access-5d1e".into(),
        refresh_token: Some("places-refresh-0a7c".into()),
        expires_in: Some(3600),
        sign_in_name: None,
    }
}

fn started(out: &Outcome) -> Option<u32> {
    out.effects.iter().find_map(|effect| match effect {
        Effect::StartSignIn { sign_in, .. } => Some(*sign_in),
        _ => None,
    })
}

fn stopped(out: &Outcome) -> Vec<u32> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::CancelSignIn { sign_in } => Some(*sign_in),
            _ => None,
        })
        .collect()
}

/// The banner's button, for Bob: his sign-in again starts.
fn press_banner(session: &mut Session) -> u32 {
    let out = session.apply(Intent::ReconnectAccount);
    started(&out).expect("the banner's sign-in started")
}

fn banner_waits(session: &Session) -> bool {
    session
        .state
        .snapshot(0, &base())
        .auth_banner
        .and_then(|banner| banner.button)
        .is_some_and(|button| button.is_waiting)
}

fn dialog(session: &Session) -> AddAccountDto {
    session
        .state
        .snapshot(0, &base())
        .add_account
        .map(|dialog| *dialog)
        .expect("the add-account dialog")
}

fn microsoft_form(email: &str) -> AccountForm {
    AccountForm {
        email: email.into(),
        name: String::new(),
        provider: MailProviderChoice::Microsoft,
        username: String::new(),
        password: FormSecret::default(),
        split_credentials: false,
        smtp_username: String::new(),
        smtp_password: FormSecret::default(),
        imap_host: String::new(),
        imap_port: 993,
        smtp_host: String::new(),
        smtp_port: 465,
        smtp_security: SmtpSecurityChoice::ImplicitTls,
    }
}

/// "Add Account…", then Add with Microsoft for `email`.
fn add_with_microsoft(session: &mut Session, email: &str) -> Outcome {
    session.apply(Intent::OpenAddAccount);
    let id = dialog(session).id;
    session.apply(Intent::AddAccount {
        id,
        form: microsoft_form(email),
    })
}

fn prefs(session: &Session) -> PreferencesDto {
    *session
        .state
        .snapshot(0, &base())
        .preferences
        .expect("the Preferences window")
}

fn page(session: &Session) -> AccountSettingsDto {
    prefs(session).page.expect("an account page")
}

fn window_toast(session: &Session) -> Option<String> {
    prefs(session).toast.map(|toast| toast.text)
}

/// The page of `account`, as the folder pane's "Account Settings…" opens it.
fn open_page(session: &mut Session, account: AccountId) {
    session.apply(Intent::OpenFolderMenu {
        target: MenuTarget::Account { account },
    });
    session.apply(Intent::RunAction {
        id: crate::folder_menu::FOLDER_ACCOUNT_SETTINGS.into(),
    });
}

fn updated_accounts(out: &Outcome) -> Vec<AccountId> {
    out.commands
        .iter()
        .filter_map(|command| match command {
            UiCommand::UpdateAccount { id, .. } => Some(*id),
            _ => None,
        })
        .collect()
}

fn added_emails(out: &Outcome) -> Vec<String> {
    out.commands
        .iter()
        .filter_map(|command| match command {
            UiCommand::AddAccount(draft) => Some(draft.email.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn adding_an_account_while_the_banner_signs_in_starts_its_own() {
    let mut session = session();
    let bob = account(&session, "Bob Outlook");
    let banner = press_banner(&mut session);

    let out = add_with_microsoft(&mut session, "sam@outlook.com");
    let added = started(&out).expect("the dialog's own sign-in started");
    assert_ne!(added, banner);
    assert!(dialog(&session).waiting_for_browser);
    assert!(banner_waits(&session), "the banner's sign-in runs on");

    // Each ends in its own place.
    let out = session.state.sign_in_finished(added, Ok(tokens()));
    assert_eq!(added_emails(&out), ["sam@outlook.com"]);
    assert!(session.state.snapshot(0, &base()).add_account.is_none());
    assert!(banner_waits(&session));
    let out = session.state.sign_in_finished(banner, Ok(tokens()));
    assert_eq!(updated_accounts(&out), [bob]);
    assert!(!banner_waits(&session));
}

#[test]
fn a_page_sign_in_while_the_banner_waits_starts() {
    let mut session = session();
    let bob = account(&session, "Bob Outlook");
    let banner = press_banner(&mut session);
    open_page(&mut session, bob);

    let out = session.apply(Intent::SignInAgain { account: bob });
    let on_page = started(&out).expect("the page's own sign-in started");
    assert_ne!(on_page, banner);
    assert!(page(&session).signing_in);
    assert!(banner_waits(&session));

    let out = session.state.sign_in_finished(on_page, Ok(tokens()));
    assert_eq!(updated_accounts(&out), [bob]);
    assert!(!page(&session).signing_in);
    assert!(banner_waits(&session), "the banner's sign-in runs on");
}

#[test]
fn cancel_ends_only_its_own_place() {
    let mut session = session();
    let bob = account(&session, "Bob Outlook");
    let banner = press_banner(&mut session);
    let added = started(&add_with_microsoft(&mut session, "sam@outlook.com"))
        .expect("the dialog's sign-in started");
    open_page(&mut session, bob);
    let on_page = started(&session.apply(Intent::SignInAgain { account: bob }))
        .expect("the page's sign-in started");

    // Leaving the page stops the page's sign-in only.
    let id = page(&session).id;
    let out = session.apply(Intent::LeaveAccountPage { page: id });
    assert_eq!(stopped(&out), [on_page]);
    assert!(dialog(&session).waiting_for_browser);
    assert!(banner_waits(&session));

    // Closing the dialog stops the dialog's only.
    let id = dialog(&session).id;
    let out = session.apply(Intent::CloseAddAccount { id });
    assert_eq!(stopped(&out), [added]);
    assert!(banner_waits(&session));

    // A stopped one's late end changes nothing; the banner's still ends.
    let late = session.state.sign_in_finished(on_page, Ok(tokens()));
    assert!(late.commands.is_empty());
    let out = session.state.sign_in_finished(banner, Ok(tokens()));
    assert_eq!(updated_accounts(&out), [bob]);
}

#[test]
fn a_refused_sign_in_says_why() {
    let running = "A browser sign-in is already running".to_string();
    let mut session = session();
    let bob = account(&session, "Bob Outlook");

    // The page's button twice: the second is refused in the window's words.
    open_page(&mut session, bob);
    started(&session.apply(Intent::SignInAgain { account: bob })).expect("started");
    let out = session.apply(Intent::SignInAgain { account: bob });
    assert_eq!(started(&out), None);
    assert_eq!(window_toast(&session).as_deref(), Some(running.as_str()));

    // Add twice in the dialog: the second says so in the dialog.
    let id = prefs(&session).id;
    session.apply(Intent::ClosePreferences { id });
    started(&add_with_microsoft(&mut session, "sam@outlook.com")).expect("started");
    let id = dialog(&session).id;
    let out = session.apply(Intent::AddAccount {
        id,
        form: microsoft_form("kim@outlook.com"),
    });
    assert_eq!(started(&out), None);
    let toast = dialog(&session).toast.expect("a toast in the dialog");
    assert_eq!(toast.text, running);
}

#[test]
fn cancel_sign_in_names_its_place_and_stops_only_that() {
    let mut session = session();
    let banner = press_banner(&mut session);
    let added = started(&add_with_microsoft(&mut session, "sam@outlook.com"))
        .expect("the dialog's sign-in started");

    let out = session.apply(Intent::CancelSignIn {
        place: SignInPlace::Banner,
    });
    assert_eq!(stopped(&out), [banner]);
    assert!(!banner_waits(&session));
    assert!(dialog(&session).waiting_for_browser);
    let shown = session.state.snapshot(0, &base()).sign_ins;
    assert_eq!(
        shown.iter().map(|shown| shown.place).collect::<Vec<_>>(),
        [SignInPlace::AddAccount]
    );

    // The banner may start again at once; the dialog's still ends.
    assert_ne!(press_banner(&mut session), banner);
    let out = session.state.sign_in_finished(added, Ok(tokens()));
    assert_eq!(added_emails(&out), ["sam@outlook.com"]);
}

#[test]
fn the_banner_waits_only_for_its_own_sign_in() {
    // GNOME's banner follows its own `oauth_reauth_in_flight` only.
    let mut session = session();
    let bob = account(&session, "Bob Outlook");
    open_page(&mut session, bob);
    started(&session.apply(Intent::SignInAgain { account: bob })).expect("started");
    assert!(!banner_waits(&session));

    let banner = press_banner(&mut session);
    assert!(banner_waits(&session));
    // A second press while it waits does nothing, as in GNOME.
    let out = session.apply(Intent::ReconnectAccount);
    assert_eq!(started(&out), None);
    assert!(
        out.patches
            .iter()
            .all(|patch| !matches!(patch, PatchKind::Toasts { .. }))
    );
    session.state.sign_in_finished(banner, Ok(tokens()));
    assert!(!banner_waits(&session));
}
