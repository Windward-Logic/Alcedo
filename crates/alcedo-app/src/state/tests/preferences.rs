//! The Preferences window's Accounts tab and the account page: GNOME's rows,
//! each change to the mock engine and back, the "Save changes?" question,
//! "Sign in again" from the page, the photo, and no password on screen.

use alcedo_core::{AccountId, AuthMethod, OAuthTokens, UiCommand};

use super::session::Session;
use super::*;
use crate::avatar_rules::AvatarRefusal;
use crate::contract::{
    AccountFormField, AccountPasswords, AccountSettingsChange, AccountSettingsDto, FormSecret,
    LeaveAnswer, MenuTarget, PreferencesDto, SmtpSecurityChoice,
};
use crate::state::SignInFailure;

/// A password no patch, snapshot, log line or error may ever hold.
const PASSWORD: &str = "settings-pw-41c7-never-shown";
const ACCESS: &str = "settings-access-9e02";
const REFRESH: &str = "settings-refresh-77b1";

pub(super) fn session() -> Session {
    Session::inbox()
}

fn account_named(session: &Session, email: &str) -> AccountId {
    session
        .state
        .accounts
        .iter()
        .find(|account| account.email == email)
        .expect("a demo account")
        .id
}

pub(super) fn carol(session: &Session) -> AccountId {
    account_named(session, "carol@yahoo.com")
}

fn alice(session: &Session) -> AccountId {
    account_named(session, "alice@gmail.com")
}

pub(super) fn prefs(session: &Session) -> Option<PreferencesDto> {
    session
        .state
        .snapshot(0, &base())
        .preferences
        .map(|dto| *dto)
}

fn page(session: &Session) -> AccountSettingsDto {
    prefs(session)
        .and_then(|prefs| prefs.page)
        .expect("an account page")
}

fn toast(session: &Session) -> Option<String> {
    prefs(session).and_then(|prefs| prefs.toast).map(|t| t.text)
}

/// The Preferences window with the page of `account`, as the folder pane's
/// "Account Settings…" opens it.
pub(super) fn open_page(session: &mut Session, account: AccountId) -> AccountSettingsDto {
    session.apply(Intent::OpenFolderMenu {
        target: MenuTarget::Account { account },
    });
    session.apply(Intent::RunAction {
        id: crate::folder_menu::FOLDER_ACCOUNT_SETTINGS.into(),
    });
    page(session)
}

pub(super) fn edit(session: &mut Session, change: AccountSettingsChange) -> Outcome {
    let id = page(session).id;
    session.apply(Intent::EditAccountSettings { page: id, change })
}

fn save(session: &mut Session, passwords: AccountPasswords) -> Outcome {
    let id = page(session).id;
    session.apply(Intent::SaveAccountSettings {
        page: id,
        passwords,
    })
}

fn updates(out: &Outcome) -> Vec<&alcedo_core::AccountSettingsUpdate> {
    out.commands
        .iter()
        .filter_map(|command| match command {
            UiCommand::UpdateAccount { update, .. } => Some(update),
            _ => None,
        })
        .collect()
}

/// The account as the engine last sent it.
fn saved_account(session: &Session, id: AccountId) -> alcedo_core::Account {
    session
        .state
        .accounts
        .iter()
        .find(|account| account.id == id)
        .cloned()
        .expect("the engine's account")
}

fn with_password(text: &str) -> AccountPasswords {
    AccountPasswords {
        password: Some(FormSecret::new(text)),
        smtp_password: None,
    }
}

// The window

#[test]
fn the_accounts_tab_lists_every_account() {
    let mut session = session();
    session.apply(Intent::RunAction {
        id: "app.preferences".into(),
    });
    let id = prefs(&session).expect("the window opened").id;
    session.apply(Intent::Preferences {
        id,
        action: crate::contract::PreferencesAction::ShowTab {
            tab: crate::contract::PreferencesTab::Accounts,
        },
    });
    let prefs = prefs(&session).expect("the window is open");
    assert!(prefs.groups.is_empty(), "Accounts draws its own list");
    let titles: Vec<_> = prefs
        .accounts
        .iter()
        .map(|row| row.title.as_str())
        .collect();
    assert_eq!(titles, ["Alice Gmail", "Bob Outlook", "Carol Yahoo"]);
    assert_eq!(prefs.accounts[2].subtitle, "carol@yahoo.com");
    assert_eq!(
        prefs.labels.accounts_detail, None,
        "the hint is for no accounts"
    );
    assert!(prefs.page.is_none());
}

#[test]
fn preferences_again_keeps_the_open_window() {
    let mut session = session();
    session.apply(Intent::OpenPreferences);
    let first = prefs(&session).unwrap().id;
    session.apply(Intent::OpenPreferences);
    assert_eq!(prefs(&session).unwrap().id, first);
}

#[test]
fn an_account_that_must_sign_in_says_so_in_the_list() {
    let mut session = session();
    let carol = carol(&session);
    session.state.apply_event(
        SyncEvent::AuthRequired {
            account: carol,
            message: "Login failed".into(),
        },
        &base(),
    );
    session.apply(Intent::OpenPreferences);
    let row = prefs(&session).unwrap().accounts.remove(2);
    assert!(row.needs_sign_in);
    assert_eq!(row.subtitle, "Sign-in required");
}

#[test]
fn account_settings_in_the_folder_pane_opens_that_accounts_page() {
    let mut session = session();
    let carol = carol(&session);
    let page = open_page(&mut session, carol);
    assert_eq!(page.account, carol);
    assert_eq!(page.title, "Carol Yahoo");
    assert_eq!(page.hero_name, "Carol Yahoo");
    assert_eq!(page.hero_email, "carol@yahoo.com");
    assert_eq!(page.sign_in_method, "Username and password (already saved)");
    assert_eq!(page.labels.password_mask, "********");
    assert!(!page.can_save, "nothing changed yet");
}

#[test]
fn a_browser_sign_in_page_offers_sign_in_again_and_keeps_its_servers() {
    let mut session = session();
    let alice = alice(&session);
    let page = open_page(&mut session, alice);
    assert!(page.is_browser_sign_in);
    assert!(!page.hosts_editable);
    assert_eq!(page.sign_in_method, "Google (browser sign-in)");
    assert_eq!(page.labels.authentication_detail, None);
}

#[test]
fn a_stale_page_number_is_refused() {
    let mut session = session();
    let carol = carol(&session);
    let page = open_page(&mut session, carol);
    let refused = session.state.apply_intent(
        Intent::EditAccountSettings {
            page: page.id + 1,
            change: AccountSettingsChange::DisplayName { value: "x".into() },
        },
        &base(),
    );
    assert_eq!(refused.unwrap_err(), IntentError::NoAccountPage);
}

// Each row to the engine and back

#[test]
fn a_new_name_reaches_the_engine_and_comes_back_saved() {
    let mut session = session();
    let carol = carol(&session);
    open_page(&mut session, carol);
    edit(
        &mut session,
        AccountSettingsChange::DisplayName {
            value: "Carol Home".into(),
        },
    );
    assert!(page(&session).can_save);
    assert_eq!(
        page(&session).hero_name,
        "Carol Home",
        "the hero follows the row"
    );

    save(&mut session, AccountPasswords::default());
    session.answer();

    assert_eq!(saved_account(&session, carol).display_name, "Carol Home");
    let page = page(&session);
    assert_eq!(page.title, "Carol Home");
    assert!(!page.can_save, "the page is the saved account again");
    assert_eq!(page.resets, 1);
    assert_eq!(toast(&session).as_deref(), Some("Account saved"));
    let folder_pane = session.state.snapshot(0, &base()).accounts;
    assert!(
        folder_pane
            .iter()
            .any(|a| a.id == carol && a.label == "Carol Home")
    );
}

#[test]
fn the_chip_letters_and_colour_reach_the_engine() {
    let mut session = session();
    let carol = carol(&session);
    open_page(&mut session, carol);
    let before = page(&session).revision;
    edit(
        &mut session,
        AccountSettingsChange::Chip {
            value: "c.h".into(),
        },
    );
    assert_eq!(page(&session).chip, "CH");
    assert_eq!(
        page(&session).revision,
        before + 1,
        "the typed text gives way"
    );
    edit(
        &mut session,
        AccountSettingsChange::Accent {
            color: "#26a269".into(),
        },
    );
    assert_eq!(page(&session).hero_chip.accent, "#26a269");

    save(&mut session, AccountPasswords::default());
    session.answer();

    let saved = saved_account(&session, carol);
    assert_eq!(
        (saved.avatar_text.as_str(), saved.accent_color.as_str()),
        ("CH", "#26a269")
    );
}

#[test]
fn servers_and_security_reach_the_engine() {
    let mut session = session();
    let carol = carol(&session);
    open_page(&mut session, carol);
    edit(
        &mut session,
        AccountSettingsChange::ImapHost {
            value: "imap.example.com".into(),
        },
    );
    edit(&mut session, AccountSettingsChange::ImapPort { port: 1993 });
    edit(
        &mut session,
        AccountSettingsChange::SmtpHost {
            value: "smtp.example.com".into(),
        },
    );
    edit(
        &mut session,
        AccountSettingsChange::SmtpSecurity {
            security: SmtpSecurityChoice::Starttls,
        },
    );
    assert_eq!(page(&session).smtp_port, 587, "the port follows STARTTLS");

    save(&mut session, AccountPasswords::default());
    session.answer();

    let saved = saved_account(&session, carol);
    assert_eq!(saved.imap_host, "imap.example.com");
    assert_eq!(saved.imap_port, 1993);
    assert_eq!(saved.smtp_host, "smtp.example.com");
    assert_eq!((saved.smtp_port, saved.smtp_starttls), (587, true));
}

#[test]
fn a_different_smtp_sign_in_reaches_the_engine() {
    let mut session = session();
    let carol = carol(&session);
    open_page(&mut session, carol);
    edit(
        &mut session,
        AccountSettingsChange::SplitCredentials { on: true },
    );
    assert_eq!(
        page(&session).smtp_username,
        "carol@yahoo.com",
        "copied from the login"
    );
    assert_eq!(page(&session).labels.username, "IMAP username");
    edit(
        &mut session,
        AccountSettingsChange::SmtpUsername {
            value: "carol-out".into(),
        },
    );
    edit(
        &mut session,
        AccountSettingsChange::SmtpPasswordChanged { changed: true },
    );

    save(
        &mut session,
        AccountPasswords {
            password: None,
            smtp_password: Some(FormSecret::new(PASSWORD)),
        },
    );
    session.answer();

    let saved = saved_account(&session, carol);
    assert!(saved.split_credentials);
    assert_eq!(saved.smtp_username, "carol-out");
}

#[test]
fn a_new_password_reaches_the_engine_and_the_field_goes_back_to_the_placeholder() {
    let mut session = session();
    let carol = carol(&session);
    open_page(&mut session, carol);
    edit(
        &mut session,
        AccountSettingsChange::PasswordChanged { changed: true },
    );
    let out = save(&mut session, with_password("wrong-password"));
    assert_eq!(updates(&out)[0].password.as_deref(), Some("wrong-password"));
    session.answer();

    // The mock refuses that password: the account must sign in again.
    assert!(session.state.auth_required.contains_key(&carol));
    let page_now = page(&session);
    assert!(
        !page_now.password_changed,
        "the field shows the placeholder again"
    );
    assert_eq!(page_now.resets, 1);

    edit(
        &mut session,
        AccountSettingsChange::PasswordChanged { changed: true },
    );
    save(&mut session, with_password(PASSWORD));
    session.answer();
    assert!(!session.state.auth_required.contains_key(&carol));
}

#[test]
fn a_password_left_at_the_placeholder_is_not_sent() {
    let mut session = session();
    let carol = carol(&session);
    open_page(&mut session, carol);
    edit(
        &mut session,
        AccountSettingsChange::DisplayName {
            value: "Carol B".into(),
        },
    );
    let out = save(&mut session, with_password("********"));
    assert_eq!(updates(&out)[0].password, None);
}

#[test]
fn save_with_nothing_changed_sends_nothing() {
    let mut session = session();
    let carol = carol(&session);
    open_page(&mut session, carol);
    let out = save(&mut session, AccountPasswords::default());
    assert!(updates(&out).is_empty());
}

#[test]
fn a_bad_address_is_refused_on_its_row_before_the_engine() {
    let mut session = session();
    let carol = carol(&session);
    open_page(&mut session, carol);
    edit(
        &mut session,
        AccountSettingsChange::Email {
            value: "carol".into(),
        },
    );
    let out = save(&mut session, AccountPasswords::default());
    assert!(updates(&out).is_empty());
    assert_eq!(page(&session).error_field, Some(AccountFormField::Email));
    assert_eq!(toast(&session).as_deref(), Some("Email must contain @"));
}

#[test]
fn an_engine_refusal_ends_the_wait_and_says_why_in_the_window() {
    let mut session = session();
    let carol = carol(&session);
    open_page(&mut session, carol);
    edit(
        &mut session,
        AccountSettingsChange::Email {
            value: "alice@gmail.com".into(),
        },
    );
    save(&mut session, AccountPasswords::default());
    session.answer();
    let toast = toast(&session).expect("a toast in the window");
    assert!(
        toast.contains("Another account already uses this email"),
        "{toast}"
    );
    assert!(page(&session).can_save, "the change is still there to fix");
}

#[test]
fn the_engine_saving_an_account_is_written_to_the_log() {
    let mut session = session();
    let carol = carol(&session);
    open_page(&mut session, carol);
    edit(
        &mut session,
        AccountSettingsChange::SenderName {
            value: "Carol B.".into(),
        },
    );
    save(&mut session, AccountPasswords::default());
    session.answer();
    session.apply(Intent::OpenActivityLog);
    let log = session
        .state
        .snapshot(0, &base())
        .activity
        .expect("the log is open");
    assert!(
        log.entries
            .iter()
            .any(|entry| entry.title.contains("Account saved"))
    );
}

// Leaving

#[test]
fn back_with_no_change_returns_to_the_list() {
    let mut session = session();
    let carol = carol(&session);
    let page = open_page(&mut session, carol);
    session.apply(Intent::LeaveAccountPage { page: page.id });
    let prefs = prefs(&session).unwrap();
    assert!(prefs.page.is_none() && prefs.question.is_none());
}

#[test]
fn back_with_a_change_asks_with_gnomes_words() {
    let mut session = session();
    let carol = carol(&session);
    let page = open_page(&mut session, carol);
    edit(
        &mut session,
        AccountSettingsChange::DisplayName {
            value: "Carol B".into(),
        },
    );
    session.apply(Intent::LeaveAccountPage { page: page.id });
    let question = prefs(&session).unwrap().question.expect("a question");
    assert_eq!(question.title, "Save Changes to Carol B?");
    assert_eq!(question.other_label.as_deref(), Some("Discard"));
    assert_eq!(question.accept_label, "Save");
}

#[test]
fn cancel_stays_and_discard_leaves_without_saving() {
    let mut session = session();
    let carol = carol(&session);
    let page = open_page(&mut session, carol);
    edit(
        &mut session,
        AccountSettingsChange::DisplayName {
            value: "Carol B".into(),
        },
    );
    let answer = |session: &mut Session, answer| {
        session.apply(Intent::LeaveAccountPage { page: page.id });
        session.apply(Intent::AnswerLeaveAccountPage {
            page: page.id,
            answer,
            passwords: AccountPasswords::default(),
        })
    };
    answer(&mut session, LeaveAnswer::Cancel);
    assert!(prefs(&session).unwrap().page.is_some());
    assert!(prefs(&session).unwrap().question.is_none());

    let out = answer(&mut session, LeaveAnswer::Discard);
    assert!(updates(&out).is_empty());
    assert!(prefs(&session).unwrap().page.is_none());
    assert_eq!(saved_account(&session, carol).display_name, "Carol Yahoo");
}

#[test]
fn save_in_the_question_leaves_once_the_engine_saved() {
    let mut session = session();
    let carol = carol(&session);
    let page = open_page(&mut session, carol);
    edit(
        &mut session,
        AccountSettingsChange::DisplayName {
            value: "Carol B".into(),
        },
    );
    let window = prefs(&session).unwrap().id;
    session.apply(Intent::ClosePreferences { id: window });
    session.apply(Intent::AnswerLeaveAccountPage {
        page: page.id,
        answer: LeaveAnswer::Save,
        passwords: AccountPasswords::default(),
    });
    assert!(
        prefs(&session).is_some(),
        "still open until the engine answers"
    );
    session.answer();
    assert!(prefs(&session).is_none(), "closed after the save");
    assert_eq!(saved_account(&session, carol).display_name, "Carol B");
}

#[test]
fn a_sync_error_during_a_save_keeps_the_leave() {
    let mut session = session();
    let carol = carol(&session);
    let page = open_page(&mut session, carol);
    edit(
        &mut session,
        AccountSettingsChange::DisplayName {
            value: "Carol B".into(),
        },
    );
    let window = prefs(&session).unwrap().id;
    session.apply(Intent::ClosePreferences { id: window });
    session.apply(Intent::AnswerLeaveAccountPage {
        page: page.id,
        answer: LeaveAnswer::Save,
        passwords: AccountPasswords::default(),
    });

    // A background sync of the account fails before the engine answers.
    session.state.apply_event(
        SyncEvent::Error {
            account: Some(carol),
            message: "imap: NO [UNAVAILABLE] Folder sync failed".into(),
        },
        &base(),
    );
    assert!(
        session
            .toast_texts()
            .iter()
            .any(|text| text.contains("Folder sync failed")),
        "it shows as usual"
    );
    assert_ne!(
        toast(&session).as_deref(),
        Some("carol@yahoo.com: imap: NO [UNAVAILABLE] Folder sync failed"),
        "not as the Save's refusal"
    );

    session.answer();
    assert!(
        prefs(&session).is_none(),
        "the Save still closes the window"
    );
    assert_eq!(saved_account(&session, carol).display_name, "Carol B");
}

#[test]
fn a_removed_account_takes_its_page_with_it() {
    let mut session = session();
    let carol = carol(&session);
    open_page(&mut session, carol);
    session
        .state
        .apply_event(SyncEvent::AccountRemoved(carol), &base());
    let prefs = prefs(&session).unwrap();
    assert!(prefs.page.is_none());
    assert_eq!(prefs.accounts.len(), 2);
}

// Sign in again

fn tokens() -> OAuthTokens {
    OAuthTokens {
        access_token: ACCESS.into(),
        refresh_token: Some(REFRESH.into()),
        expires_in: Some(3600),
        sign_in_name: None,
    }
}

fn started(out: &Outcome) -> u32 {
    out.effects
        .iter()
        .find_map(|effect| match effect {
            Effect::StartSignIn { sign_in, .. } => Some(*sign_in),
            _ => None,
        })
        .expect("a sign-in started")
}

#[test]
fn sign_in_again_on_the_page_saves_the_rows_with_the_new_tokens() {
    let mut session = session();
    let alice = alice(&session);
    open_page(&mut session, alice);
    edit(
        &mut session,
        AccountSettingsChange::DisplayName {
            value: "Alice Work".into(),
        },
    );
    let out = session.apply(Intent::SignInAgain { account: alice });
    let sign_in = started(&out);
    assert!(page(&session).signing_in);
    assert!(!page(&session).can_save, "Save waits for the sign-in");
    assert_eq!(
        toast(&session).as_deref(),
        Some("Opening browser for sign-in…")
    );

    let out = session.state.sign_in_finished(sign_in, Ok(tokens()));
    let update = updates(&out)[0].clone();
    assert_eq!(
        update.display_name, "Alice Work",
        "the page's rows go with the tokens"
    );
    assert_eq!(
        update
            .oauth_tokens
            .as_ref()
            .map(|t| t.access_token.as_str()),
        Some(ACCESS)
    );
    session.unsent.extend(out.commands);
    session.answer();
    assert_eq!(saved_account(&session, alice).display_name, "Alice Work");
    assert!(!page(&session).signing_in);
    assert!(
        session.state.sign_ins_dto().is_empty(),
        "the main window shows no sign-in"
    );
}

#[test]
fn a_failed_sign_in_again_says_why_on_the_page_and_keeps_the_rows() {
    let mut session = session();
    let alice = alice(&session);
    open_page(&mut session, alice);
    edit(
        &mut session,
        AccountSettingsChange::DisplayName {
            value: "Alice Work".into(),
        },
    );
    let sign_in = started(&session.apply(Intent::SignInAgain { account: alice }));
    let out = session
        .state
        .sign_in_finished(sign_in, Err(SignInFailure::Interrupted));
    assert!(updates(&out).is_empty());
    assert_eq!(
        toast(&session).as_deref(),
        Some("OAuth sign-in was interrupted")
    );
    assert_eq!(page(&session).display_name, "Alice Work");
    assert!(page(&session).can_save);
}

#[test]
fn leaving_the_page_stops_its_sign_in() {
    let mut session = session();
    let alice = alice(&session);
    let page = open_page(&mut session, alice);
    let sign_in = started(&session.apply(Intent::SignInAgain { account: alice }));
    let out = session.apply(Intent::LeaveAccountPage { page: page.id });
    assert!(
        out.effects
            .iter()
            .any(|effect| matches!(effect, Effect::CancelSignIn { sign_in: s } if *s == sign_in))
    );
}

// The photo

#[test]
fn a_picked_photo_is_read_off_the_task_then_shown_and_saved() {
    let mut session = session();
    let carol = carol(&session);
    let page = open_page(&mut session, carol);
    let out = session.apply(Intent::PickAvatar { page: page.id });
    assert!(matches!(out.effects[..], [Effect::PickAvatar { page: p }] if p == page.id));

    let out = session
        .state
        .set_avatar_from_path(page.id, "/home/someone/photo.png".into());
    let pick = match &out.effects[..] {
        [
            Effect::PrepareAvatar {
                page: p,
                pick,
                path,
            },
        ] => {
            assert_eq!(
                (*p, path.to_str()),
                (page.id, Some("/home/someone/photo.png"))
            );
            *pick
        }
        other => panic!("expected one PrepareAvatar, got {other:?}"),
    };
    session
        .state
        .avatar_prepared(page.id, pick, Ok(vec![9, 8, 7]));

    let shown = self::page(&session);
    assert!(shown.has_photo);
    assert_eq!(shown.labels.photo_detail, "Cropped to a circle");
    let url = shown.hero_chip.photo_url.expect("the photo's address");
    assert!(
        url.starts_with(&format!(
            "alcedo-mail://localhost/avatar/{}/pending?v=",
            carol.0
        )),
        "{url}"
    );
    assert_eq!(
        session.state.avatar_image(carol, true),
        Some(&[9, 8, 7][..])
    );
    assert_eq!(
        session.state.avatar_image(carol, false),
        None,
        "not saved yet"
    );

    save(&mut session, AccountPasswords::default());
    session.answer();
    assert_eq!(saved_account(&session, carol).avatar_image, [9, 8, 7]);
    assert_eq!(
        session.state.avatar_image(carol, false),
        Some(&[9, 8, 7][..])
    );
    let chip = session.state.snapshot(0, &base()).accounts;
    let carol_row = chip.iter().find(|a| a.id == carol).unwrap();
    assert!(
        carol_row
            .photo_url
            .as_deref()
            .is_some_and(|u| u.contains("/avatar/"))
    );
}

/// The pick a photo choice started.
fn pick_of(out: &Outcome) -> u32 {
    out.effects
        .iter()
        .find_map(|effect| match effect {
            Effect::PrepareAvatar { pick, .. } => Some(*pick),
            _ => None,
        })
        .expect("the picture is read")
}

/// Every photo address on screen, as the page gets it (review finding 6).
fn photo_addresses(session: &Session) -> Vec<String> {
    let json = serde_json::to_string(&session.state.snapshot(0, &base())).unwrap();
    json.split('"')
        .filter(|text| text.contains("/avatar/"))
        .map(str::to_string)
        .collect()
}

#[test]
fn every_photo_address_carries_the_run_key() {
    let mut session = session();
    let carol = carol(&session);
    let page = open_page(&mut session, carol);
    let out = session
        .state
        .set_avatar_from_path(page.id, "/home/someone/photo.png".into());
    session
        .state
        .avatar_prepared(page.id, pick_of(&out), Ok(vec![9, 8, 7]));
    save(&mut session, AccountPasswords::default());
    session.answer();
    // A new pick on the open page: the pending photo, the saved one in the
    // folder pane and in the Preferences list all show at once.
    let out = session
        .state
        .set_avatar_from_path(page.id, "/home/someone/other.png".into());
    session
        .state
        .avatar_prepared(page.id, pick_of(&out), Ok(vec![1, 2, 3]));

    let addresses = photo_addresses(&session);
    assert!(
        addresses.iter().any(|url| url.contains("/pending?"))
            && addresses.iter().any(|url| !url.contains("/pending?")),
        "both photos on screen: {addresses:?}"
    );
    let key = format!("&k={AVATAR_KEY}");
    for url in &addresses {
        assert!(url.ends_with(&key), "{url}");
    }
}

#[test]
fn only_the_latest_pick_is_taken() {
    let mut session = session();
    let carol = carol(&session);
    let page = open_page(&mut session, carol);
    session.state.set_avatar_from_path(page.id, "/a.png".into());
    session.state.set_avatar_from_path(page.id, "/b.png".into());
    session.state.avatar_prepared(page.id, 1, Ok(vec![1]));
    assert!(
        !self::page(&session).has_photo,
        "the first pick's read is late"
    );
    session.state.avatar_prepared(page.id, 2, Ok(vec![2]));
    assert_eq!(session.state.avatar_image(carol, true), Some(&[2][..]));
}

#[test]
fn a_photo_that_cannot_be_used_says_why_in_the_window() {
    let mut session = session();
    let carol = carol(&session);
    let page = open_page(&mut session, carol);
    session
        .state
        .set_avatar_from_path(page.id, "/big.png".into());
    session
        .state
        .avatar_prepared(page.id, 1, Err(AvatarRefusal::TooLarge));
    assert_eq!(
        toast(&session).as_deref(),
        Some("Image is too large (max 10 MB)")
    );
    assert!(!self::page(&session).has_photo);
}

#[test]
fn remove_photo_clears_it() {
    let mut fixture = MockFixture::standard(base());
    fixture.accounts[2].avatar_image = vec![5, 5];
    let inbox = inbox_of(&fixture, 0).id;
    let mut session = Session::new(fixture, ViewKey::Folder { id: inbox });
    let carol = carol(&session);
    assert!(open_page(&mut session, carol).has_photo);
    edit(&mut session, AccountSettingsChange::ClearPhoto);
    assert!(!page(&session).has_photo);
    save(&mut session, AccountPasswords::default());
    session.answer();
    assert!(saved_account(&session, carol).avatar_image.is_empty());
}

// No secret on screen

#[test]
fn no_password_or_token_is_in_any_patch_snapshot_or_error() {
    let mut session = session();
    let carol = carol(&session);
    let alice = alice(&session);
    let mut seen = String::new();
    let note = |seen: &mut String, out: &Outcome| {
        seen.push_str(&serde_json::to_string(&out.patches).unwrap());
        seen.push_str(&format!("{:?}", out.patches));
    };
    open_page(&mut session, carol);
    note(
        &mut seen,
        &edit(
            &mut session,
            AccountSettingsChange::PasswordChanged { changed: true },
        ),
    );
    let saving = save(&mut session, with_password(PASSWORD));
    note(&mut seen, &saving);
    for out in session.answer() {
        note(&mut seen, &out);
    }
    let passwords = with_password(PASSWORD);
    seen.push_str(&serde_json::to_string(&passwords).unwrap());
    seen.push_str(&format!("{passwords:?}"));
    let refused = session.state.apply_intent(
        Intent::SaveAccountSettings {
            page: 999,
            passwords: with_password(PASSWORD),
        },
        &base(),
    );
    seen.push_str(&format!("{refused:?}"));

    // Carol's page is saved, so the folder pane's menu can open Alice's.
    let window = prefs(&session).unwrap().id;
    session.apply(Intent::ClosePreferences { id: window });
    open_page(&mut session, alice);
    let sign_in = started(&session.apply(Intent::SignInAgain { account: alice }));
    note(
        &mut seen,
        &session.state.sign_in_finished(sign_in, Ok(tokens())),
    );
    seen.push_str(&serde_json::to_string(&session.state.snapshot(0, &base())).unwrap());

    for secret in [PASSWORD, ACCESS, REFRESH] {
        assert!(!seen.contains(secret), "{secret} reached the screen");
    }
    assert!(matches!(
        saved_account(&session, carol).auth,
        AuthMethod::Password
    ));
}

#[test]
fn the_account_page_dto_has_no_field_for_a_secret() {
    let mut session = session();
    let carol = carol(&session);
    let page = open_page(&mut session, carol);
    let fields = serde_json::to_value(&page).unwrap();
    let names: Vec<&String> = fields.as_object().unwrap().keys().collect();
    for name in names {
        let lower = name.to_lowercase();
        let allowed = ["password_changed", "smtp_password_changed"];
        assert!(
            allowed.contains(&lower.as_str())
                || !(lower.contains("password")
                    || lower.contains("token")
                    || lower.contains("secret")),
            "field {name} could hold a secret"
        );
    }
}

// 5.4a seam: the window's own actions. 5.5, 5.7 and 5.15 replace these with
// the real behaviour.

#[test]
fn a_preferences_action_for_a_window_not_open_is_refused() {
    let mut session = session();
    let action = crate::contract::PreferencesAction::Search {
        query: "font".into(),
    };
    let closed = session.state.apply_intent(
        Intent::Preferences {
            id: 1,
            action: action.clone(),
        },
        &base(),
    );
    assert!(matches!(closed, Err(IntentError::NoPreferencesWindow)));

    session.apply(Intent::OpenPreferences);
    let id = prefs(&session).expect("open").id;
    let stale = session
        .state
        .apply_intent(Intent::Preferences { id: id + 1, action }, &base());
    assert!(matches!(stale, Err(IntentError::NoPreferencesWindow)));
}
