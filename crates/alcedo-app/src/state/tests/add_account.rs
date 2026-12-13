//! The add-account dialog: GNOME's checks and messages, a password account
//! to the engine, a browser sign-in first for Google and Microsoft, and the
//! typed passwords never leaving Rust.

use alcedo_core::{AuthMethod, OAuthProvider, OAuthTokens, SyncEvent, UiCommand};

use super::*;
use crate::contract::{
    AccountForm, AccountFormChange, AccountFormField, AddAccountDto, FormSecret,
    MailProviderChoice, SmtpSecurityChoice, ToastDto,
};
use crate::state::SignInFailure;

/// A password no patch, reply, log line or error may ever hold.
const PASSWORD: &str = "pw-7f3a-never-shown";
const SMTP_PASSWORD: &str = "smtp-pw-2b8e-never-shown";

fn state() -> AppState {
    state_with(&MockFixture::standard(base()), ViewKey::Everything)
}

fn intent(state: &mut AppState, intent: Intent) -> Result<Outcome, IntentError> {
    state.apply_intent(intent, &base())
}

fn dialog_of(out: &Outcome) -> Option<Option<AddAccountDto>> {
    out.patches.iter().rev().find_map(|patch| match patch {
        PatchKind::AddAccount { dialog } => Some(dialog.as_deref().cloned()),
        _ => None,
    })
}

fn open(state: &mut AppState) -> AddAccountDto {
    let out = run(state, "app.add-account");
    dialog_of(&out).flatten().expect("the dialog opened")
}

fn edit(state: &mut AppState, id: u32, change: AccountFormChange) -> Outcome {
    intent(state, Intent::EditAddAccount { id, change }).expect("an edit of the open dialog")
}

fn add(state: &mut AppState, id: u32, form: AccountForm) -> Outcome {
    intent(state, Intent::AddAccount { id, form }).expect("Add in the open dialog")
}

fn password_form(email: &str) -> AccountForm {
    AccountForm {
        email: email.into(),
        name: String::new(),
        provider: MailProviderChoice::Other,
        username: String::new(),
        password: FormSecret::new(PASSWORD),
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

fn browser_form(provider: MailProviderChoice, email: &str) -> AccountForm {
    AccountForm {
        provider,
        password: FormSecret::default(),
        imap_host: String::new(),
        smtp_host: String::new(),
        ..password_form(email)
    }
}

fn tokens() -> OAuthTokens {
    OAuthTokens {
        access_token: "access".into(),
        refresh_token: Some("refresh".into()),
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

fn added(out: &Outcome) -> Option<&alcedo_core::AccountDraft> {
    out.commands.iter().find_map(|command| match command {
        UiCommand::AddAccount(draft) => Some(draft),
        _ => None,
    })
}

fn toast_text(dialog: &AddAccountDto) -> &str {
    &dialog.toast.as_ref().expect("a toast in the dialog").text
}

#[test]
fn the_main_menus_add_account_opens_a_fresh_dialog() {
    let mut state = state();
    let menu = run(&mut state, "app.main-menu");
    let shown = menu.patches.iter().any(|patch| {
        matches!(patch, PatchKind::Menu { menu: Some(menu) }
            if menu.items().any(|item| item.action == "app.add-account" && item.enabled))
    });
    assert!(shown, "Add Account… is offered and enabled");

    let dialog = open(&mut state);
    assert_eq!(dialog.labels.title, "Add Account");
    assert_eq!(dialog.provider, MailProviderChoice::Other);
    assert!(!dialog.can_add);
    assert_eq!(
        state.snapshot(0, &base()).add_account.as_deref(),
        Some(&dialog)
    );

    intent(&mut state, Intent::CloseAddAccount { id: dialog.id }).unwrap();
    assert_eq!(state.snapshot(0, &base()).add_account, None);
    let again = open(&mut state);
    assert!(again.id > dialog.id, "each opening is a new dialog");
}

#[test]
fn the_address_fills_the_servers_with_a_new_revision() {
    let mut state = state();
    let id = open(&mut state).id;
    let out = edit(
        &mut state,
        id,
        AccountFormChange::Email {
            value: "sam@yahoo.com".into(),
        },
    );
    let dialog = dialog_of(&out).flatten().expect("the dialog changed");
    assert_eq!(dialog.revision, 1);
    assert_eq!(dialog.provider, MailProviderChoice::Yahoo);
    assert_eq!(dialog.imap_host, "imap.mail.yahoo.com");
    assert_eq!(dialog.labels.password, "App password");

    let out = edit(
        &mut state,
        id,
        AccountFormChange::PasswordFilled { filled: false },
    );
    assert_eq!(dialog_of(&out), None, "nothing on screen changed");
}

#[test]
fn a_password_account_goes_to_the_engine_and_the_dialog_closes() {
    let mut state = state();
    let id = open(&mut state).id;
    let out = add(&mut state, id, password_form("sam@mail.example"));

    let draft = added(&out).expect("the engine is given the account");
    assert_eq!(draft.email, "sam@mail.example");
    assert_eq!(draft.password.as_deref(), Some(PASSWORD));
    assert!(matches!(draft.auth, AuthMethod::Password));
    assert_eq!(dialog_of(&out), Some(None), "the dialog closed");
}

#[test]
fn a_refusal_shows_in_the_dialog_and_marks_its_row() {
    let mut state = state();
    let id = open(&mut state).id;
    let mut form = password_form("sam@mail.example");
    form.password = FormSecret::default();
    let out = add(&mut state, id, form);

    assert!(out.commands.is_empty());
    let dialog = dialog_of(&out).flatten().expect("still open");
    assert_eq!(toast_text(&dialog), "Password is required");
    assert_eq!(dialog.error_field, Some(AccountFormField::Password));
}

#[test]
fn a_refused_server_row_opens_the_server_settings() {
    let mut state = state();
    let id = open(&mut state).id;
    let mut form = password_form("sam@mail.example");
    form.smtp_port = 0;
    let dialog = dialog_of(&add(&mut state, id, form)).flatten().unwrap();
    assert_eq!(toast_text(&dialog), "SMTP port must be between 1 and 65535");
    assert_eq!(dialog.error_field, Some(AccountFormField::SmtpPort));
    assert!(dialog.servers_expanded);
}

#[test]
fn the_same_refusal_twice_shows_twice() {
    let mut state = state();
    let id = open(&mut state).id;
    let form = password_form("sam");
    let first = dialog_of(&add(&mut state, id, form.clone()))
        .flatten()
        .unwrap();
    let second = dialog_of(&add(&mut state, id, form))
        .flatten()
        .expect("a second patch for the same words");
    assert_eq!(toast_text(&first), toast_text(&second));
    assert_ne!(first.toast, second.toast, "a new toast, not the old one");
}

#[test]
fn a_mark_goes_at_the_next_add() {
    let mut state = state();
    let id = open(&mut state).id;
    add(&mut state, id, password_form("sam"));
    let mut form = password_form("sam@mail.example");
    form.imap_host.clear();
    let dialog = dialog_of(&add(&mut state, id, form)).flatten().unwrap();
    assert_eq!(dialog.error_field, Some(AccountFormField::ImapHost));
}

#[test]
fn a_microsoft_account_signs_in_in_the_browser_then_is_added_and_the_dialog_closes() {
    let mut state = state();
    let id = open(&mut state).id;
    let out = add(
        &mut state,
        id,
        browser_form(MailProviderChoice::Microsoft, "sam@outlook.com"),
    );
    assert!(matches!(
        out.effects.as_slice(),
        [Effect::StartSignIn { provider: OAuthProvider::Microsoft, email, .. }]
            if email == "sam@outlook.com"
    ));
    let waiting = dialog_of(&out).flatten().expect("still open");
    assert!(waiting.waiting_for_browser);
    assert!(!waiting.can_add);
    assert_eq!(toast_text(&waiting), "Opening browser for sign-in…");
    // A press that still comes starts nothing and says why.
    let again = add(
        &mut state,
        id,
        browser_form(MailProviderChoice::Microsoft, "sam@outlook.com"),
    );
    assert!(again.effects.is_empty());
    let refused = dialog_of(&again).flatten().expect("still open");
    assert_eq!(toast_text(&refused), "A browser sign-in is already running");

    let out = state.sign_in_finished(started(&out), Ok(tokens()));
    let draft = added(&out).expect("the engine is given the account");
    assert_eq!(draft.email, "sam@outlook.com");
    assert!(draft.oauth_tokens.is_some());
    assert_eq!(dialog_of(&out), Some(None), "the dialog closed");
    let snapshot = state.snapshot(0, &base());
    assert!(
        snapshot.sign_ins.is_empty(),
        "the ended sign-in is put away"
    );
    assert_eq!(snapshot.add_account, None);
}

#[test]
fn a_refused_browser_sign_in_shows_in_the_dialog_and_add_works_again() {
    let mut state = state();
    let id = open(&mut state).id;
    // As the page sends it while typing: the address picks Google.
    edit(
        &mut state,
        id,
        AccountFormChange::Email {
            value: "sam@gmail.com".into(),
        },
    );
    let form = browser_form(MailProviderChoice::Google, "sam@gmail.com");
    let out = add(&mut state, id, form.clone());
    let refusal = "auth: oauth error: access_denied".to_string();
    let out = state.sign_in_finished(started(&out), Err(SignInFailure::Refused(refusal.clone())));

    assert!(added(&out).is_none());
    let dialog = dialog_of(&out).flatten().expect("still open");
    assert_eq!(toast_text(&dialog), refusal);
    assert!(!dialog.waiting_for_browser);
    assert!(dialog.can_add);
    assert!(state.snapshot(0, &base()).sign_ins.is_empty());

    let again = add(&mut state, id, form);
    assert!(dialog_of(&again).flatten().unwrap().waiting_for_browser);
}

#[test]
fn closing_the_dialog_stops_its_sign_in_and_a_late_end_adds_nothing() {
    let mut state = state();
    let id = open(&mut state).id;
    let out = add(
        &mut state,
        id,
        browser_form(MailProviderChoice::Microsoft, "sam@outlook.com"),
    );
    let sign_in = started(&out);
    let out = intent(&mut state, Intent::CloseAddAccount { id }).unwrap();
    assert!(
        out.effects
            .iter()
            .any(|effect| matches!(effect, Effect::CancelSignIn { sign_in: s } if *s == sign_in))
    );
    assert_eq!(dialog_of(&out), Some(None));
    let late = state.sign_in_finished(sign_in, Ok(tokens()));
    assert!(late.commands.is_empty());
    assert!(late.patches.is_empty());
}

#[test]
fn another_providers_address_is_refused_before_the_browser_and_marks_the_provider() {
    let mut state = state();
    let id = open(&mut state).id;
    let out = add(
        &mut state,
        id,
        browser_form(MailProviderChoice::Microsoft, "sam@gmail.com"),
    );
    assert!(out.effects.is_empty(), "no browser");
    let dialog = dialog_of(&out).flatten().unwrap();
    assert_eq!(toast_text(&dialog), "This address uses Google OAuth");
    assert_eq!(dialog.error_field, Some(AccountFormField::Provider));
}

#[test]
fn the_engine_announcing_the_added_account_says_so_once() {
    let fixture = MockFixture::standard(base());
    let mut state = state_with(&fixture, ViewKey::Everything);
    let id = open(&mut state).id;
    add(&mut state, id, password_form("Sam@Mail.example"));

    let mut account = fixture.accounts[0].clone();
    account.id = alcedo_core::AccountId(uuid::Uuid::from_u128(77));
    account.email = "sam@mail.example".into();
    let out = state.apply_event(SyncEvent::AccountAdded(account.clone()), &base());
    let said = |out: &Outcome| {
        out.patches.iter().any(|patch| {
            matches!(patch, PatchKind::Toasts { toasts }
                if toasts.iter().any(|toast| toast.text == "sam@mail.example added"))
        })
    };
    assert!(said(&out));
    let again = state.apply_event(SyncEvent::AccountUpdated(account), &base());
    assert!(!said(&again));
}

/// Add an account as the engine would announce it, with an Inbox of its own.
/// Returns the account and its Inbox, and the toast that said it was added.
fn add_sam(
    state: &mut AppState,
    fixture: &MockFixture,
    with_folders: bool,
) -> (AccountId, FolderId, ToastDto) {
    let id = open(state).id;
    add(state, id, password_form("Sam@Mail.example"));
    let mut account = fixture.accounts[0].clone();
    account.id = AccountId(uuid::Uuid::from_u128(77));
    account.email = "sam@mail.example".into();
    let inbox = FolderId(9_001);
    state.apply_event(SyncEvent::AccountAdded(account.clone()), &base());
    if with_folders {
        let mut folder = state.account_folders(fixture.accounts[0].id)[0].clone();
        folder.id = inbox;
        folder.account_id = account.id;
        folder.special = SpecialUse::Inbox;
        folder.selectable = true;
        let folders = vec![folder];
        state.apply_event(
            SyncEvent::FoldersUpdated {
                account: account.id,
                folders,
            },
            &base(),
        );
    }
    let toast = state
        .toasts()
        .into_iter()
        .find(|toast| toast.text == "sam@mail.example added")
        .expect("the added toast");
    (account.id, inbox, toast)
}

#[test]
fn the_added_toast_offers_open_inbox_and_it_shows_that_accounts_inbox() {
    let fixture = MockFixture::standard(base());
    let mut state = state_with(&fixture, ViewKey::Everything);
    let (_, inbox, toast) = add_sam(&mut state, &fixture, true);
    assert_eq!(toast.action_label.as_deref(), Some("Open inbox"));
    assert!(!toast.undo, "it is not an Undo");

    let out = intent(&mut state, Intent::ToastAction { id: toast.id }).unwrap();

    assert_eq!(state.view, ViewKey::Folder { id: inbox });
    assert!(
        state.toasts().iter().all(|shown| shown.id != toast.id),
        "the toast closes with its button"
    );
    assert!(
        out.patches
            .iter()
            .any(|patch| matches!(patch, PatchKind::Toasts { toasts } if toasts.iter().all(|t| t.id != toast.id)))
    );
}

#[test]
fn a_second_press_of_open_inbox_does_nothing() {
    let fixture = MockFixture::standard(base());
    let mut state = state_with(&fixture, ViewKey::Everything);
    let (_, inbox, toast) = add_sam(&mut state, &fixture, true);
    intent(&mut state, Intent::ToastAction { id: toast.id }).unwrap();
    intent(
        &mut state,
        Intent::SelectView {
            view: ViewKey::Everything,
        },
    )
    .unwrap();

    let again = intent(&mut state, Intent::ToastAction { id: toast.id }).unwrap();

    assert!(again.patches.is_empty() && again.commands.is_empty());
    assert_eq!(
        state.view,
        ViewKey::Everything,
        "{inbox:?} was not shown again"
    );
}

#[test]
fn open_inbox_before_the_accounts_folders_arrive_closes_the_toast_and_shows_nothing() {
    let fixture = MockFixture::standard(base());
    let mut state = state_with(&fixture, ViewKey::Everything);
    let (_, _, toast) = add_sam(&mut state, &fixture, false);

    intent(&mut state, Intent::ToastAction { id: toast.id }).unwrap();

    assert_eq!(state.view, ViewKey::Everything);
    assert!(state.toasts().iter().all(|shown| shown.id != toast.id));
}

#[test]
fn a_toast_with_no_button_or_a_gone_one_ignores_the_action() {
    let fixture = MockFixture::standard(base());
    let mut state = state_with(&fixture, ViewKey::Everything);
    let id = open(&mut state).id;
    add(&mut state, id, password_form("sam@mail.example"));
    state.apply_event(
        SyncEvent::Error {
            account: None,
            message: "Something failed".into(),
        },
        &base(),
    );
    let plain = state.toasts().pop().expect("an error toast");
    assert_eq!(plain.action_label, None);

    let out = intent(&mut state, Intent::ToastAction { id: plain.id }).unwrap();
    assert!(out.patches.is_empty());
    assert!(state.toasts().iter().any(|shown| shown.id == plain.id));
    let out = intent(&mut state, Intent::ToastAction { id: 4_000_000 }).unwrap();
    assert!(out.patches.is_empty());
}

#[test]
fn an_account_announced_at_start_is_not_said_to_be_added() {
    let fixture = MockFixture::standard(base());
    let state = state_with(&fixture, ViewKey::Everything);
    assert!(
        state
            .toasts()
            .iter()
            .all(|toast| !toast.text.ends_with(" added")),
        "{:?}",
        state.toasts()
    );
}

#[test]
fn a_dialog_that_is_not_open_is_refused() {
    let mut state = state();
    let change = AccountFormChange::Email { value: "x".into() };
    assert_eq!(
        intent(&mut state, Intent::EditAddAccount { id: 9, change }).err(),
        Some(IntentError::NoAddAccountDialog)
    );
    assert_eq!(
        intent(
            &mut state,
            Intent::AddAccount {
                id: 9,
                form: password_form("sam@mail.example"),
            }
        )
        .err(),
        Some(IntentError::NoAddAccountDialog)
    );
    let closed = intent(&mut state, Intent::CloseAddAccount { id: 9 }).unwrap();
    assert!(closed.patches.is_empty(), "a stale close changes nothing");
}

/// The contract's promise: what is typed in a password field reaches the
/// engine command and nothing else. Not the intent's `Debug` text or JSON,
/// not a patch, not the snapshot, not an error.
#[test]
fn a_typed_password_shows_up_nowhere_but_the_engine_command() {
    let mut form = password_form("sam");
    form.split_credentials = true;
    form.smtp_password = FormSecret::new(SMTP_PASSWORD);
    let request = Intent::AddAccount { id: 1, form };
    let holds_one = |text: &str| text.contains(PASSWORD) || text.contains(SMTP_PASSWORD);

    assert!(!holds_one(&format!("{request:?}")), "{request:?}");
    assert!(!holds_one(&format!("{request:#?}")));
    let json = serde_json::to_string(&request).unwrap();
    assert!(!holds_one(&json), "{json}");

    let mut state = state();
    let id = open(&mut state).id;
    let mut tries = vec![];
    for email in ["sam", "sam@gmail.com", "sam@mail.example"] {
        let mut form = password_form(email);
        form.split_credentials = true;
        form.smtp_password = FormSecret::new(SMTP_PASSWORD);
        if email == "sam@gmail.com" {
            form.provider = MailProviderChoice::Microsoft;
        }
        tries.push(intent(&mut state, Intent::AddAccount { id, form }));
    }
    let refused = intent(
        &mut state,
        Intent::AddAccount {
            id,
            form: password_form("sam@mail.example"),
        },
    );
    assert_eq!(
        refused.as_ref().err(),
        Some(&IntentError::NoAddAccountDialog)
    );
    let refusal = refused.unwrap_err().to_string();
    assert!(!holds_one(&refusal));

    let mut sent_to_engine = false;
    for out in tries {
        let out = out.expect("each try is answered");
        for patch in &out.patches {
            let json = serde_json::to_string(patch).unwrap();
            assert!(!holds_one(&json), "{json}");
        }
        assert!(!holds_one(&format!("{:?}", out.patches)));
        assert!(
            !holds_one(&format!("{:?}", out.commands)),
            "commands redact"
        );
        sent_to_engine |= added(&out).is_some_and(|draft| {
            draft.password.as_deref() == Some(PASSWORD)
                && draft.smtp_password.as_deref() == Some(SMTP_PASSWORD)
        });
    }
    assert!(sent_to_engine, "the engine command does carry both");
    let snapshot = serde_json::to_string(&state.snapshot(0, &base())).unwrap();
    assert!(!holds_one(&snapshot));
}
