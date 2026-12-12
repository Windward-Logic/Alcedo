//! Browser sign-in: one at a time, GNOME's checks before the browser, the
//! tokens into the engine command only.

use alcedo_core::{AccountId, AuthMethod, OAuthProvider, OAuthTokens, SyncEvent, UiCommand};

use super::*;
use crate::contract::{SignInDto, SignInProvider, SignInStateDto};
use crate::state::SignInFailure;

const ACCESS: &str = "access-token-text-3c9e";
const REFRESH: &str = "refresh-token-text-8d21";

fn tokens() -> OAuthTokens {
    OAuthTokens {
        access_token: ACCESS.into(),
        refresh_token: Some(REFRESH.into()),
        expires_in: Some(3600),
        sign_in_name: None,
    }
}

fn state() -> (MockFixture, AppState) {
    let fixture = MockFixture::standard(base());
    let state = state_with(&fixture, ViewKey::Everything);
    (fixture, state)
}

fn sign_in(state: &mut AppState, provider: SignInProvider, email: &str) -> Outcome {
    state
        .apply_intent(
            Intent::SignIn {
                provider,
                email: email.into(),
                name: String::new(),
            },
            &base(),
        )
        .expect("a sign-in may start")
}

fn microsoft(state: &mut AppState, email: &str) -> Outcome {
    sign_in(state, SignInProvider::Microsoft, email)
}

fn intent(state: &mut AppState, intent: Intent) -> Result<Outcome, IntentError> {
    state.apply_intent(intent, &base())
}

/// The number of the sign-in `out` started.
fn started(out: &Outcome) -> u32 {
    out.effects
        .iter()
        .find_map(|effect| match effect {
            Effect::StartSignIn { sign_in, .. } => Some(*sign_in),
            _ => None,
        })
        .expect("a sign-in started")
}

fn shown(out: &Outcome) -> Option<Option<SignInDto>> {
    out.patches.iter().rev().find_map(|patch| match patch {
        PatchKind::SignInProgress { sign_in } => Some(sign_in.clone()),
        _ => None,
    })
}

fn shown_state(out: &Outcome) -> SignInStateDto {
    shown(out).flatten().expect("a sign-in on screen").state
}

fn failed(message: &str) -> SignInStateDto {
    SignInStateDto::Failed {
        message: message.into(),
    }
}

fn added_draft(out: &Outcome) -> &alcedo_core::AccountDraft {
    out.commands
        .iter()
        .find_map(|command| match command {
            UiCommand::AddAccount(draft) => Some(draft),
            _ => None,
        })
        .expect("an account added")
}

#[test]
fn a_new_account_waits_for_the_browser_of_its_provider() {
    let (_, mut state) = state();
    let out = microsoft(&mut state, "sam@company.example");

    assert!(matches!(
        out.effects.as_slice(),
        [Effect::StartSignIn { provider: OAuthProvider::Microsoft, email, .. }]
            if email == "sam@company.example"
    ));
    let waiting = SignInDto {
        account: None,
        state: SignInStateDto::WaitingForBrowser,
    };
    assert_eq!(shown(&out), Some(Some(waiting.clone())));
    assert_eq!(state.snapshot(0, &base()).sign_in, Some(waiting));
    assert!(out.commands.is_empty());
}

#[test]
fn the_tokens_become_the_new_accounts_and_the_engine_adds_it() {
    let (_, mut state) = state();
    let out = intent(
        &mut state,
        Intent::SignIn {
            provider: SignInProvider::Google,
            email: "sam@gmail.com".into(),
            name: "  Sam  ".into(),
        },
    )
    .unwrap();
    let out = state.sign_in_finished(started(&out), Ok(tokens()));

    let draft = added_draft(&out);
    assert_eq!(draft.email, "sam@gmail.com");
    assert_eq!(draft.display_name, "Sam");
    assert_eq!(draft.username, "sam@gmail.com");
    assert_eq!(draft.imap_host, "imap.gmail.com");
    assert!(matches!(
        draft.auth,
        AuthMethod::OAuth2 {
            provider: OAuthProvider::Google
        }
    ));
    let draft_tokens = draft.oauth_tokens.as_ref().expect("tokens");
    assert_eq!(draft_tokens.refresh_token.as_deref(), Some(REFRESH));
    assert_eq!(shown_state(&out), SignInStateDto::SignedIn);
}

#[test]
fn an_address_of_the_other_provider_is_refused_before_the_browser() {
    let (_, mut state) = state();
    let out = microsoft(&mut state, "sam@gmail.com");
    assert!(out.effects.is_empty(), "{:?}", out.effects);
    assert_eq!(shown_state(&out), failed("This address uses Google OAuth"));

    let out = sign_in(&mut state, SignInProvider::Google, "sam@yahoo.com");
    assert!(out.effects.is_empty());
    assert_eq!(
        shown_state(&out),
        failed("Use an app password for this address, not OAuth")
    );
}

#[test]
fn an_address_that_is_not_one_is_refused_before_the_browser() {
    let (_, mut state) = state();
    for (email, message) in [
        ("", "Email is required"),
        ("sam", "Email must contain @"),
        ("@company.example", "Email is invalid"),
    ] {
        let out = microsoft(&mut state, email);
        assert!(out.effects.is_empty(), "{email:?}");
        assert_eq!(shown_state(&out), failed(message), "{email:?}");
    }
}

#[test]
fn a_second_sign_in_while_one_runs_is_refused_and_the_first_runs_on() {
    let (fixture, mut state) = state();
    let first = started(&microsoft(&mut state, "sam@company.example"));

    let second = intent(
        &mut state,
        Intent::SignIn {
            provider: SignInProvider::Google,
            email: "kim@gmail.com".into(),
            name: String::new(),
        },
    );
    assert_eq!(second.unwrap_err(), IntentError::SignInRunning);
    let again = intent(
        &mut state,
        Intent::SignInAgain {
            account: fixture.accounts[0].id,
        },
    );
    assert_eq!(again.unwrap_err(), IntentError::SignInRunning);

    let out = state.sign_in_finished(first, Ok(tokens()));
    assert_eq!(added_draft(&out).email, "sam@company.example");
}

#[test]
fn a_refused_sign_in_says_why_and_adds_nothing() {
    let (_, mut state) = state();
    let id = started(&microsoft(&mut state, "sam@company.example"));
    let out = state.sign_in_finished(
        id,
        Err(SignInFailure::Refused(
            "auth: oauth error: access_denied".into(),
        )),
    );
    assert!(out.commands.is_empty());
    assert_eq!(
        shown_state(&out),
        failed("auth: oauth error: access_denied")
    );
}

#[test]
fn an_interrupted_sign_in_says_so_in_gnomes_words() {
    let (_, mut state) = state();
    let id = started(&microsoft(&mut state, "sam@company.example"));
    let out = state.sign_in_finished(id, Err(SignInFailure::Interrupted));
    assert!(out.commands.is_empty());
    assert_eq!(shown_state(&out), failed("OAuth sign-in was interrupted"));
}

#[test]
fn tokens_without_a_refresh_token_add_no_account() {
    let (_, mut state) = state();
    let id = started(&microsoft(&mut state, "sam@company.example"));
    let out = state.sign_in_finished(
        id,
        Ok(OAuthTokens {
            refresh_token: None,
            ..tokens()
        }),
    );
    assert!(out.commands.is_empty());
    assert_eq!(shown_state(&out), failed("OAuth refresh token is required"));
}

#[test]
fn cancel_stops_the_flow_and_its_late_end_changes_nothing() {
    let (_, mut state) = state();
    let id = started(&microsoft(&mut state, "sam@company.example"));

    let out = intent(&mut state, Intent::CancelSignIn).unwrap();
    assert!(matches!(
        out.effects.as_slice(),
        [Effect::CancelSignIn { sign_in }] if *sign_in == id
    ));
    assert_eq!(shown(&out), Some(None));
    assert_eq!(state.snapshot(0, &base()).sign_in, None);

    let late = state.sign_in_finished(id, Ok(tokens()));
    assert!(late.commands.is_empty());
    assert!(late.patches.is_empty());
}

#[test]
fn cancel_puts_away_how_the_last_sign_in_ended_and_stops_nothing() {
    let (_, mut state) = state();
    let id = started(&microsoft(&mut state, "sam@company.example"));
    state.sign_in_finished(id, Err(SignInFailure::Interrupted));

    let out = intent(&mut state, Intent::CancelSignIn).unwrap();
    assert!(out.effects.is_empty());
    assert_eq!(shown(&out), Some(None));
    let again = intent(&mut state, Intent::CancelSignIn).unwrap();
    assert!(again.patches.is_empty());
}

#[test]
fn a_new_sign_in_after_one_ended_starts_with_the_next_number() {
    let (_, mut state) = state();
    let first = started(&microsoft(&mut state, "sam@company.example"));
    state.sign_in_finished(first, Err(SignInFailure::Interrupted));

    let out = microsoft(&mut state, "sam@company.example");
    let second = started(&out);
    assert_ne!(first, second);
    assert_eq!(shown_state(&out), SignInStateDto::WaitingForBrowser);
    assert!(
        state
            .sign_in_finished(first, Ok(tokens()))
            .commands
            .is_empty(),
        "the first one's end is not the running one's"
    );
}

fn oauth_account(fixture: &MockFixture, provider: OAuthProvider) -> AccountId {
    fixture
        .accounts
        .iter()
        .find(|account| matches!(account.auth, AuthMethod::OAuth2 { provider: p } if p == provider))
        .expect("a demo account of the provider")
        .id
}

#[test]
fn signing_in_again_gives_the_account_new_tokens_and_nothing_else() {
    let (fixture, mut state) = state();
    let account = oauth_account(&fixture, OAuthProvider::Microsoft);
    let known = fixture
        .accounts
        .iter()
        .find(|known| known.id == account)
        .unwrap();

    let out = intent(&mut state, Intent::SignInAgain { account }).unwrap();
    assert!(matches!(
        out.effects.as_slice(),
        [Effect::StartSignIn { provider: OAuthProvider::Microsoft, email, .. }]
            if *email == known.email
    ));
    assert_eq!(
        shown(&out).flatten().unwrap().account,
        Some(account),
        "the screen knows whose sign-in it is"
    );
    let out = state.sign_in_finished(started(&out), Ok(tokens()));
    let [UiCommand::UpdateAccount { id, update }] = out.commands.as_slice() else {
        panic!("one update: {:?}", out.commands);
    };
    assert_eq!(*id, account);
    assert_eq!(update.email, known.email);
    assert_eq!(update.imap_host, known.imap_host);
    assert_eq!(update.oauth_tokens.as_ref().unwrap().access_token, ACCESS);
    assert_eq!(shown_state(&out), SignInStateDto::SignedIn);
}

#[test]
fn only_a_known_browser_sign_in_account_signs_in_again() {
    let (fixture, mut state) = state();
    let password = fixture
        .accounts
        .iter()
        .find(|account| matches!(account.auth, AuthMethod::Password))
        .expect("a password demo account")
        .id;
    assert_eq!(
        intent(&mut state, Intent::SignInAgain { account: password }).unwrap_err(),
        IntentError::NotBrowserSignIn
    );
    let unknown = AccountId(uuid::Uuid::nil());
    assert_eq!(
        intent(&mut state, Intent::SignInAgain { account: unknown }).unwrap_err(),
        IntentError::UnknownAccount
    );
}

#[test]
fn an_account_removed_before_its_sign_in_ends_gets_no_update() {
    let (fixture, mut state) = state();
    let account = oauth_account(&fixture, OAuthProvider::Google);
    let id = started(&intent(&mut state, Intent::SignInAgain { account }).unwrap());
    state.apply_event(SyncEvent::AccountRemoved(account), &base());

    let out = state.sign_in_finished(id, Ok(tokens()));
    assert!(out.commands.is_empty());
    assert!(state.sign_in_dto().is_none());
}

/// The sign-in `out` stopped, if it stopped one.
fn stopped(out: &Outcome) -> Option<u32> {
    out.effects.iter().find_map(|effect| match effect {
        Effect::CancelSignIn { sign_in } => Some(*sign_in),
        _ => None,
    })
}

#[test]
fn removing_an_account_stops_its_sign_in_and_its_listener() {
    // Started from the sign-in banner: no account page owns it.
    let (fixture, mut state) = state();
    let account = oauth_account(&fixture, OAuthProvider::Google);
    let id = started(&intent(&mut state, Intent::SignInAgain { account }).unwrap());

    let out = state.apply_event(SyncEvent::AccountRemoved(account), &base());

    assert_eq!(stopped(&out), Some(id), "the flow and its listener stop");
    assert_eq!(shown(&out), Some(None), "nothing waits on screen");
    // Another sign-in may start at once.
    let other = oauth_account(&fixture, OAuthProvider::Microsoft);
    assert!(intent(&mut state, Intent::SignInAgain { account: other }).is_ok());
}

#[test]
fn removing_another_account_leaves_the_sign_in_running() {
    let (fixture, mut state) = state();
    let account = oauth_account(&fixture, OAuthProvider::Google);
    let id = started(&intent(&mut state, Intent::SignInAgain { account }).unwrap());
    let other = oauth_account(&fixture, OAuthProvider::Microsoft);

    let out = state.apply_event(SyncEvent::AccountRemoved(other), &base());

    assert_eq!(stopped(&out), None);
    let end = state.sign_in_finished(id, Ok(tokens()));
    assert!(matches!(
        end.commands.as_slice(),
        [UiCommand::UpdateAccount { id, .. }] if *id == account
    ));
}

#[test]
fn removing_an_account_takes_away_how_its_sign_in_ended() {
    let (fixture, mut state) = state();
    let account = oauth_account(&fixture, OAuthProvider::Google);
    let id = started(&intent(&mut state, Intent::SignInAgain { account }).unwrap());
    state.sign_in_finished(
        id,
        Err(SignInFailure::Refused(
            "auth: oauth error: access_denied".into(),
        )),
    );
    assert!(state.sign_in_dto().is_some());

    let out = state.apply_event(SyncEvent::AccountRemoved(account), &base());

    assert_eq!(stopped(&out), None, "nothing runs");
    assert_eq!(shown(&out), Some(None));
}

#[test]
fn no_patch_effect_or_snapshot_holds_the_tokens() {
    let (fixture, mut state) = state();
    let mut out = microsoft(&mut state, "sam@company.example");
    let id = started(&out);
    out.append(state.sign_in_finished(id, Ok(tokens())));
    let account = oauth_account(&fixture, OAuthProvider::Google);
    let again = intent(&mut state, Intent::SignInAgain { account }).unwrap();
    let id = started(&again);
    out.append(again);
    out.append(state.sign_in_finished(id, Ok(tokens())));

    let screen = serde_json::to_string(&out.patches).unwrap()
        + &serde_json::to_string(&state.snapshot(0, &base())).unwrap();
    let effects = format!("{:?}", out.effects);
    let commands = format!("{:?}", out.commands);
    for token in [ACCESS, REFRESH] {
        assert!(!screen.contains(token), "{screen}");
        assert!(!effects.contains(token), "{effects}");
        assert!(!commands.contains(token), "{commands}");
    }
    // The tokens did reach the engine.
    assert_eq!(out.commands.len(), 2);
}
