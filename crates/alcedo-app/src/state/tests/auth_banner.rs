//! The sign-in banner on the auth-required demo (Bob Outlook signs in with
//! Microsoft, Carol Yahoo with a password; Alice is fine): what it says, the
//! account its button acts on, what the button does for each, and when it
//! goes.

use alcedo_core::{AccountId, OAuthTokens, UiCommand};

use super::session::Session;
use super::*;
use crate::contract::{AccountPasswords, AccountSettingsChange, AuthBannerDto, FormSecret};
use crate::state::SignInFailure;

const BOTH: &str = "Bob Outlook and Carol Yahoo are offline. Sign in again to reconnect.";

fn session() -> Session {
    signed_out(Session::new(
        MockFixture::auth_required(base()),
        ViewKey::Everything,
    ))
}

/// `session` once the demo engine has said which accounts must sign in.
fn signed_out(mut session: Session) -> Session {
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

fn banner(session: &Session) -> Option<AuthBannerDto> {
    session.state.snapshot(0, &base()).auth_banner
}

fn button(session: &Session) -> (String, bool) {
    let button = banner(session).expect("a banner").button.expect("a button");
    (button.label, button.is_waiting)
}

fn press(session: &mut Session) -> Outcome {
    session.apply(Intent::ReconnectAccount)
}

fn started(out: &Outcome) -> Option<u32> {
    out.effects.iter().find_map(|effect| match effect {
        Effect::StartSignIn { sign_in, .. } => Some(*sign_in),
        _ => None,
    })
}

fn tokens() -> OAuthTokens {
    OAuthTokens {
        access_token: "access-7f1c".into(),
        refresh_token: Some("refresh-2b9d".into()),
        expires_in: Some(3600),
        sign_in_name: None,
    }
}

/// The inbox of the demo's account at `index` (Alice, Bob, Carol).
fn inbox(index: usize) -> ViewKey {
    let fixture = MockFixture::auth_required(base());
    ViewKey::Folder {
        id: inbox_of(&fixture, index).id,
    }
}

/// The sign-in ends with `result`; the engine answers what it sends.
fn finish(
    session: &mut Session,
    sign_in: u32,
    result: Result<OAuthTokens, SignInFailure>,
) -> Outcome {
    let out = session.state.sign_in_finished(sign_in, result);
    session.unsent.extend(out.commands.iter().cloned());
    out
}

#[test]
fn one_banner_names_both_accounts_and_its_button_the_first() {
    let session = session();
    let shown = banner(&session).expect("a banner");
    assert_eq!(shown.title, BOTH);
    assert_eq!(button(&session), ("Sign in to Bob Outlook".into(), false));
}

#[test]
fn the_button_acts_on_the_chosen_account_when_it_must_sign_in() {
    let mut session = session();
    session.apply(Intent::SelectView { view: inbox(2) });
    assert_eq!(button(&session).0, "Fix Carol Yahoo");

    // GNOME keeps the chosen account on Everything.
    session.apply(Intent::SelectView {
        view: ViewKey::Everything,
    });
    assert_eq!(button(&session).0, "Fix Carol Yahoo");

    // Alice is fine: the button goes back to the first.
    session.apply(Intent::SelectView { view: inbox(0) });
    assert_eq!(button(&session).0, "Sign in to Bob Outlook");
}

#[test]
fn the_chosen_account_survives_a_restart() {
    let mut session = session();
    session.apply(Intent::SelectView { view: inbox(2) });
    session.apply(Intent::SelectView {
        view: ViewKey::Everything,
    });
    assert_eq!(button(&session).0, "Fix Carol Yahoo");
    let saved = session.state.settings().clone();
    assert_eq!(saved.last_account, Some(account(&session, "Carol Yahoo")));

    // Carol is not the first account: without `last-account` the restarted
    // banner would act on Bob.
    let restarted = signed_out(Session::restarted(
        MockFixture::auth_required(base()),
        saved,
    ));

    assert_eq!(restarted.state.view, ViewKey::Everything);
    assert_eq!(button(&restarted).0, "Fix Carol Yahoo");
}

#[test]
fn a_save_with_no_new_password_brings_the_banner_back() {
    let mut session = session();
    let carol = account(&session, "Carol Yahoo");
    session.apply(Intent::SelectView { view: inbox(2) });
    press(&mut session);
    let page = session
        .state
        .snapshot(0, &base())
        .preferences
        .unwrap()
        .page
        .unwrap();
    session.apply(Intent::EditAccountSettings {
        page: page.id,
        change: AccountSettingsChange::DisplayName {
            value: "Carol Home".into(),
        },
    });
    session.apply(Intent::SaveAccountSettings {
        page: page.id,
        passwords: AccountPasswords {
            password: None,
            smtp_password: None,
        },
    });
    session.answer();

    assert_eq!(
        session
            .state
            .accounts
            .iter()
            .find(|a| a.id == carol)
            .unwrap()
            .label(),
        "Carol Home"
    );
    assert_eq!(
        banner(&session).unwrap().title,
        "Bob Outlook and Carol Home are offline. Sign in again to reconnect."
    );
}

#[test]
fn a_browser_account_signs_in_again_and_its_tokens_go_to_the_engine() {
    let mut session = session();
    let bob = account(&session, "Bob Outlook");

    let out = press(&mut session);

    let sign_in = started(&out).expect("the browser sign-in starts");
    assert!(
        out.effects
            .iter()
            .any(|e| matches!(e, Effect::StartSignIn { email, .. } if email.starts_with("bob")))
    );
    assert!(
        session
            .toast_texts()
            .contains(&"Opening browser for sign-in…".to_string())
    );
    assert_eq!(button(&session), ("Waiting for browser…".into(), true));
    assert!(
        out.patches
            .iter()
            .any(|p| matches!(p, PatchKind::AuthBanner { .. }))
    );

    let ended = finish(&mut session, sign_in, Ok(tokens()));
    assert!(ended.commands.iter().any(
        |c| matches!(c, UiCommand::UpdateAccount { id, update } if *id == bob && update.oauth_tokens.is_some())
    ));
    session.answer();

    let shown = banner(&session).expect("Carol still must sign in");
    assert_eq!(
        shown.title,
        "Carol Yahoo is offline. Sign in again to reconnect."
    );
    assert_eq!(button(&session), ("Update password".into(), false));
}

#[test]
fn pressing_while_the_browser_sign_in_runs_does_nothing() {
    let mut session = session();
    press(&mut session);

    let again = press(&mut session);

    assert_eq!(started(&again), None);
    assert!(again.patches.is_empty(), "{:?}", again.patches);
}

#[test]
fn a_failed_browser_sign_in_says_why_and_the_banner_stays() {
    let mut session = session();
    let sign_in = started(&press(&mut session)).unwrap();

    let out = finish(
        &mut session,
        sign_in,
        Err(SignInFailure::Refused("auth: access denied".into())),
    );

    assert!(out.commands.is_empty());
    assert!(
        session
            .toast_texts()
            .contains(&"auth: access denied".to_string()),
        "{:?}",
        session.toast_texts()
    );
    assert_eq!(banner(&session).unwrap().title, BOTH);
    assert_eq!(button(&session), ("Sign in to Bob Outlook".into(), false));
}

#[test]
fn a_password_account_opens_its_page_at_the_password_and_saving_a_new_one_clears_it() {
    let mut session = session();
    let carol = account(&session, "Carol Yahoo");
    session.apply(Intent::SelectView { view: inbox(2) });

    press(&mut session);

    let prefs = session
        .state
        .snapshot(0, &base())
        .preferences
        .expect("Preferences open");
    let page = prefs.page.expect("an account page");
    assert_eq!(page.account, carol);
    assert_eq!(page.sign_in_focus, 1, "the password asks for the keyboard");

    // Pressed again, the page stays and its password asks again.
    press(&mut session);
    let page = session
        .state
        .snapshot(0, &base())
        .preferences
        .unwrap()
        .page
        .unwrap();
    assert_eq!(page.sign_in_focus, 2);

    session.apply(Intent::EditAccountSettings {
        page: page.id,
        change: AccountSettingsChange::PasswordChanged { changed: true },
    });
    session.apply(Intent::SaveAccountSettings {
        page: page.id,
        passwords: AccountPasswords {
            password: Some(FormSecret::new("good-password")),
            smtp_password: None,
        },
    });
    session.answer();

    let shown = banner(&session).expect("Bob still must sign in");
    assert_eq!(
        shown.title,
        "Bob Outlook is offline. Sign in again to reconnect."
    );
    assert_eq!(button(&session).0, "Sign in");
}

#[test]
fn the_banner_goes_when_the_engine_saves_the_account_and_comes_back_when_it_is_refused_again() {
    let mut session = session();
    let carol = account(&session, "Carol Yahoo");
    let saved = session
        .state
        .accounts
        .iter()
        .find(|a| a.id == carol)
        .unwrap()
        .clone();

    let out = session
        .state
        .apply_event(alcedo_core::SyncEvent::AccountUpdated(saved), &base());

    assert!(out.patches.iter().any(|p| matches!(p, PatchKind::AuthRequired { notices } if notices.iter().all(|n| n.account != carol))));
    assert_eq!(
        banner(&session).unwrap().title,
        "Bob Outlook is offline. Sign in again to reconnect."
    );

    session.state.apply_event(
        alcedo_core::SyncEvent::AuthRequired {
            account: carol,
            message: "The server refused the password".into(),
        },
        &base(),
    );
    assert_eq!(banner(&session).unwrap().title, BOTH);
}

#[test]
fn a_locked_keyring_offers_no_button_and_pressing_does_nothing() {
    let mut session = session();
    for label in ["Bob Outlook", "Carol Yahoo"] {
        let id = account(&session, label);
        session.state.apply_event(
            alcedo_core::SyncEvent::AuthRequired {
                account: id,
                message: "Could not read the password: the keyring is locked".into(),
            },
            &base(),
        );
    }
    let shown = banner(&session).unwrap();
    assert!(shown.title.contains("keyring is locked"), "{}", shown.title);
    assert_eq!(shown.button, None);

    let out = press(&mut session);
    assert_eq!(started(&out), None);
    assert!(session.state.snapshot(0, &base()).preferences.is_none());
}

#[test]
fn no_banner_and_no_patch_when_every_account_is_fine() {
    let mut session = Session::new(MockFixture::standard(base()), ViewKey::Everything);
    assert_eq!(banner(&session), None);
    let out = press(&mut session);
    assert!(out.patches.is_empty());
    assert!(out.effects.is_empty());
}

/// The Preferences window with the page of `account`, as the folder pane's
/// "Account Settings…" opens it.
fn open_page_of(session: &mut Session, account: AccountId) {
    session.apply(Intent::OpenFolderMenu {
        target: crate::contract::MenuTarget::Account { account },
    });
    session.apply(Intent::RunAction {
        id: crate::folder_menu::FOLDER_ACCOUNT_SETTINGS.into(),
    });
}

fn open_page(session: &Session) -> Option<crate::contract::AccountSettingsDto> {
    session.state.snapshot(0, &base()).preferences?.page
}

#[test]
fn fix_opens_its_accounts_page_over_another_page() {
    let mut session = session();
    let (alice, carol) = (
        account(&session, "Alice Gmail"),
        account(&session, "Carol Yahoo"),
    );
    session.apply(Intent::SelectView { view: inbox(2) });
    open_page_of(&mut session, alice);
    assert_eq!(open_page(&session).unwrap().account, alice);

    press(&mut session);

    let page = open_page(&session).expect("an account page");
    assert_eq!(page.account, carol, "Fix Carol shows Carol's page");
    assert_eq!(
        page.sign_in_focus, 1,
        "and her password asks for the keyboard"
    );
}

#[test]
fn fix_over_a_changed_page_asks_first_then_opens_its_account() {
    let mut session = session();
    let (alice, carol) = (
        account(&session, "Alice Gmail"),
        account(&session, "Carol Yahoo"),
    );
    session.apply(Intent::SelectView { view: inbox(2) });
    open_page_of(&mut session, alice);
    let alices = open_page(&session).unwrap().id;
    session.apply(Intent::EditAccountSettings {
        page: alices,
        change: AccountSettingsChange::DisplayName {
            value: "Alice Work".into(),
        },
    });

    press(&mut session);
    let prefs = session.state.snapshot(0, &base()).preferences.unwrap();
    assert!(prefs.question.is_some(), "Save changes to Alice? first");
    assert_eq!(prefs.page.unwrap().account, alice);

    // Save: once the engine saved Alice, Carol's page opens at the password.
    session.apply(Intent::AnswerLeaveAccountPage {
        page: alices,
        answer: crate::contract::LeaveAnswer::Save,
        passwords: AccountPasswords::default(),
    });
    assert_eq!(open_page(&session).unwrap().account, alice, "until saved");
    session.answer();
    let page = open_page(&session).expect("an account page");
    assert_eq!(page.account, carol);
    assert_eq!(page.sign_in_focus, 1);
    let saved = session
        .state
        .accounts
        .iter()
        .find(|a| a.id == alice)
        .unwrap();
    assert_eq!(saved.display_name, "Alice Work");
}

#[test]
fn fix_over_a_changed_page_can_discard_or_stay() {
    let mut session = session();
    let (alice, carol) = (
        account(&session, "Alice Gmail"),
        account(&session, "Carol Yahoo"),
    );
    session.apply(Intent::SelectView { view: inbox(2) });
    open_page_of(&mut session, alice);
    let alices = open_page(&session).unwrap().id;
    session.apply(Intent::EditAccountSettings {
        page: alices,
        change: AccountSettingsChange::DisplayName {
            value: "Alice Work".into(),
        },
    });
    let answer = |session: &mut Session, answer| {
        press(session);
        session.apply(Intent::AnswerLeaveAccountPage {
            page: alices,
            answer,
            passwords: AccountPasswords::default(),
        })
    };

    answer(&mut session, crate::contract::LeaveAnswer::Cancel);
    assert_eq!(open_page(&session).unwrap().account, alice);

    let out = answer(&mut session, crate::contract::LeaveAnswer::Discard);
    assert!(
        out.commands
            .iter()
            .all(|c| !matches!(c, UiCommand::UpdateAccount { .. }))
    );
    let page = open_page(&session).expect("an account page");
    assert_eq!(page.account, carol);
    assert_eq!(page.sign_in_focus, 1);
}
