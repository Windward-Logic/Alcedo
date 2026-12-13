//! The mock's answers to the account commands, checked against what
//! `alcedo-sync` sends (see `accounts.rs` for the cited code and what is not
//! modelled).

use alcedo_core::{
    Account, AccountDraft, AccountIdentity, AccountSettingsUpdate, AccountSignature, AuthMethod,
    ComposeFormat, ComposeInline, IdentityId, OAuthProvider, OAuthTokens, SmtpEnvelopePolicy,
};
use uuid::Uuid;

use super::*;
use crate::mock::{REFUSED_LOGIN_MESSAGE, SIGN_IN_REQUIRED_STATUS};
use crate::mock_engine::REFUSED_LOGIN_PASSWORD;

fn auth_required_engine() -> EngineState {
    EngineState::new(MockFixture::auth_required(base()))
}

fn account(state: &EngineState, email: &str) -> Account {
    state
        .fixture
        .accounts
        .iter()
        .find(|account| account.email == email)
        .cloned()
        .expect("demo account")
}

fn alice(state: &EngineState) -> Account {
    account(state, "alice@gmail.com")
}

fn bob(state: &EngineState) -> Account {
    account(state, "bob@outlook.com")
}

fn carol(state: &EngineState) -> Account {
    account(state, "carol@yahoo.com")
}

fn password_draft(email: &str, password: &str) -> AccountDraft {
    AccountDraft {
        email: email.to_string(),
        username: String::new(),
        display_name: "Dana Work".to_string(),
        imap_host: "imap.example.com".to_string(),
        imap_port: 993,
        smtp_host: "smtp.example.com".to_string(),
        smtp_port: 465,
        smtp_starttls: false,
        auth: AuthMethod::Password,
        password: Some(password.to_string()),
        oauth_tokens: None,
        split_credentials: false,
        smtp_username: String::new(),
        smtp_password: None,
    }
}

fn tokens(refresh: Option<&str>, sign_in_name: Option<&str>) -> OAuthTokens {
    OAuthTokens {
        access_token: "fixture-access".to_string(),
        refresh_token: refresh.map(str::to_string),
        expires_in: Some(3600),
        sign_in_name: sign_in_name.map(str::to_string),
    }
}

fn microsoft_draft(email: &str, tokens: Option<OAuthTokens>) -> AccountDraft {
    AccountDraft {
        email: email.to_string(),
        username: String::new(),
        display_name: "Erin Outlook".to_string(),
        imap_host: OAuthProvider::Microsoft.imap_host().to_string(),
        imap_port: 993,
        smtp_host: OAuthProvider::Microsoft.smtp_host().to_string(),
        smtp_port: 587,
        smtp_starttls: true,
        auth: AuthMethod::OAuth2 {
            provider: OAuthProvider::Microsoft,
        },
        password: None,
        oauth_tokens: tokens,
        split_credentials: false,
        smtp_username: String::new(),
        smtp_password: None,
    }
}

/// The account's settings as the settings page sends them unchanged.
fn settings_of(account: &Account) -> AccountSettingsUpdate {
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
        oauth_tokens: None,
        split_credentials: account.split_credentials,
        smtp_username: account.smtp_username.clone(),
        smtp_password: None,
    }
}

/// Accounts have no `PartialEq`; compare what they serialize to.
fn as_json(account: Option<&Account>) -> serde_json::Value {
    serde_json::to_value(account).unwrap()
}

fn update(state: &mut EngineState, id: AccountId, update: AccountSettingsUpdate) -> Vec<SyncEvent> {
    state.handle(UiCommand::UpdateAccount { id, update })
}

/// One word per event, with the status text.
fn shape(events: &[SyncEvent]) -> Vec<String> {
    events
        .iter()
        .map(|event| match event {
            SyncEvent::AccountAdded(_) => "added".into(),
            SyncEvent::AccountUpdated(_) => "updated".into(),
            SyncEvent::AccountRemoved(_) => "removed".into(),
            SyncEvent::SignaturesUpdated { .. } => "signature".into(),
            SyncEvent::IdentitiesUpdated { .. } => "identities".into(),
            SyncEvent::CatchAllDomainsUpdated { .. } => "catch-all".into(),
            SyncEvent::FoldersUpdated { .. } => "folders".into(),
            SyncEvent::EnvelopesAppended { .. } => "list".into(),
            SyncEvent::UnreadCounts { .. } => "counts".into(),
            SyncEvent::AuthRequired { .. } => "auth-required".into(),
            SyncEvent::Error { .. } => "error".into(),
            SyncEvent::SmtpEnvelopePolicy { .. } => "policy".into(),
            SyncEvent::RulesUpdated { .. } => "rules".into(),
            SyncEvent::Status { text, .. } => format!("status {text}"),
            other => format!("{other:?}"),
        })
        .collect()
}

fn errors(events: &[SyncEvent]) -> Vec<(Option<AccountId>, String)> {
    events
        .iter()
        .filter_map(|event| match event {
            SyncEvent::Error { account, message } => Some((*account, message.clone())),
            _ => None,
        })
        .collect()
}

fn reports_idle(events: &[SyncEvent], account: AccountId) -> bool {
    events.iter().any(|event| {
        matches!(event, SyncEvent::Status { account: a, text } if *a == account && text == "IDLE")
    })
}

fn needs_sign_in(state: &EngineState, account: AccountId) -> bool {
    state
        .fixture
        .account_state
        .needs_sign_in
        .contains_key(&account)
}

/// The events of a worker that connects and finds its folders and the
/// account's rules (four accounts' unread counts once one was added).
fn connected(counts: usize) -> Vec<String> {
    let mut shape: Vec<String> = [
        "status Syncing…",
        "status Connecting…",
        "status Listing folders…",
        "folders",
        "rules",
        "status Syncing Inbox…",
        "list",
    ]
    .map(String::from)
    .to_vec();
    shape.extend(std::iter::repeat_n("counts".to_string(), counts));
    shape.push("status IDLE".into());
    shape
}

fn refused() -> Vec<String> {
    [
        "status Syncing…",
        "status Connecting…",
        "auth-required",
        &format!("status {SIGN_IN_REQUIRED_STATUS}"),
    ]
    .map(String::from)
    .to_vec()
}

// --- AddAccount ---

#[test]
fn a_new_account_is_announced_with_empty_compose_state_then_its_worker_lists_its_folders() {
    let mut state = engine();
    let folder_ids = |state: &EngineState| -> HashSet<FolderId> {
        state
            .fixture
            .folders
            .iter()
            .flat_map(|(_, folders)| folders.iter().map(|folder| folder.id))
            .collect()
    };
    let before = folder_ids(&state).len();

    let events = state.handle(UiCommand::AddAccount(password_draft(
        "dana@example.com",
        "secret",
    )));

    let mut expected: Vec<String> = ["added", "signature", "identities", "catch-all"]
        .map(String::from)
        .to_vec();
    expected.extend(connected(4));
    assert_eq!(shape(&events), expected);
    let SyncEvent::AccountAdded(added) = &events[0] else {
        unreachable!()
    };
    assert!(matches!(
        &events[1..4],
        [
            SyncEvent::SignaturesUpdated { signature: None, .. },
            SyncEvent::IdentitiesUpdated { identities, .. },
            SyncEvent::CatchAllDomainsUpdated { domains, .. },
        ] if identities.is_empty() && domains.is_empty()
    ));
    let SyncEvent::FoldersUpdated { account, folders } = &events[7] else {
        panic!("the folder list")
    };
    assert_eq!(*account, added.id);
    let specials: Vec<SpecialUse> = folders.iter().map(|f| f.special.clone()).collect();
    assert_eq!(
        specials,
        [
            SpecialUse::Inbox,
            SpecialUse::Drafts,
            SpecialUse::Sent,
            SpecialUse::Junk,
            SpecialUse::Trash
        ]
    );
    assert_eq!(
        folder_ids(&state).len(),
        before + 5,
        "new folder ids do not reuse old ones"
    );
}

#[test]
fn a_new_account_gets_the_engines_defaults() {
    let mut state = engine();

    let events = state.handle(UiCommand::AddAccount(password_draft(
        "dana@example.com",
        "secret",
    )));

    let SyncEvent::AccountAdded(added) = &events[0] else {
        panic!("added first")
    };
    assert_eq!(added.username, "dana@example.com", "login is the address");
    assert_eq!(added.display_name, "Dana Work");
    assert!(added.sender_name.is_empty() && added.avatar_text.is_empty());
    assert!(["#3584e4", "#7d4cdb", "#6141a5"].contains(&added.accent_color.as_str()));
    assert!(!added.split_credentials && added.smtp_username.is_empty());
    assert_eq!(state.fixture.accounts.last().map(|a| a.id), Some(added.id));
}

#[test]
fn a_new_browser_sign_in_account_sends_mail_as_the_name_the_provider_reported() {
    let mut state = engine();

    let events = state.handle(UiCommand::AddAccount(microsoft_draft(
        "erin.alias@outlook.com",
        Some(tokens(Some("fixture-refresh"), Some("erin@outlook.com"))),
    )));

    let SyncEvent::AccountAdded(added) = &events[0] else {
        panic!("added first")
    };
    assert_eq!(added.smtp_username, "erin@outlook.com");
    assert_eq!(added.username, "erin.alias@outlook.com");
}

#[test]
fn two_new_accounts_get_different_ids_and_the_same_run_repeats_them() {
    let ids = || {
        let mut state = engine();
        let mut ids = Vec::new();
        for email in ["dana@example.com", "dana2@example.com"] {
            let events = state.handle(UiCommand::AddAccount(password_draft(email, "secret")));
            let SyncEvent::AccountAdded(added) = &events[0] else {
                panic!("added first")
            };
            ids.push(added.id);
        }
        ids
    };

    let first = ids();
    assert_ne!(first[0], first[1]);
    assert_eq!(first, ids());
}

#[test]
fn a_refused_password_still_saves_the_account_but_its_worker_asks_to_sign_in() {
    let mut state = engine();

    let events = state.handle(UiCommand::AddAccount(password_draft(
        "dana@example.com",
        REFUSED_LOGIN_PASSWORD,
    )));

    let mut expected: Vec<String> = ["added", "signature", "identities", "catch-all"]
        .map(String::from)
        .to_vec();
    expected.extend(refused());
    assert_eq!(shape(&events), expected);
    let SyncEvent::AccountAdded(added) = &events[0] else {
        unreachable!()
    };
    assert!(events.iter().any(|event| matches!(
        event,
        SyncEvent::AuthRequired { account, message }
            if *account == added.id && message == REFUSED_LOGIN_MESSAGE
    )));
    assert!(alcedo_core::is_auth_failure(&alcedo_core::Error::Imap(
        REFUSED_LOGIN_MESSAGE.trim_start_matches("imap: ").into()
    )));
    assert!(state.account(added.id).is_some(), "the account is kept");
    assert!(!reports_idle(&events, added.id));
}

#[test]
fn a_refused_new_account_signs_in_with_another_password() {
    let mut state = engine();
    let events = state.handle(UiCommand::AddAccount(password_draft(
        "dana@example.com",
        REFUSED_LOGIN_PASSWORD,
    )));
    let SyncEvent::AccountAdded(added) = events[0].clone() else {
        panic!("added first")
    };

    let mut fixed = settings_of(&added);
    fixed.password = Some("the right one".into());
    let events = update(&mut state, added.id, fixed);

    let mut expected = vec!["updated".to_string()];
    expected.extend(connected(4));
    assert_eq!(shape(&events), expected);
    assert!(!needs_sign_in(&state, added.id));
}

#[test]
fn a_draft_that_fails_its_checks_is_refused_and_no_account_is_made() {
    let mut state = engine();
    let before = state.fixture.accounts.len();
    let mut no_password = password_draft("dana@example.com", "");
    no_password.password = None;

    let refused = [
        (no_password, "auth: Password is required"),
        (
            password_draft("not-an-address", "secret"),
            "auth: Email must contain @",
        ),
        (
            microsoft_draft("erin@outlook.com", None),
            "auth: OAuth sign-in is required",
        ),
        (
            microsoft_draft("erin@outlook.com", Some(tokens(None, None))),
            "auth: OAuth refresh token is required",
        ),
    ];
    for (draft, message) in refused {
        let events = state.handle(UiCommand::AddAccount(draft));
        assert_eq!(errors(&events), [(None, message.to_string())]);
        assert_eq!(events.len(), 1);
    }
    assert_eq!(state.fixture.accounts.len(), before);
}

// --- UpdateAccount ---

#[test]
fn an_update_saves_the_settings_then_the_worker_connects_again() {
    let mut state = engine();
    let carol = carol(&state);
    let mut change = settings_of(&carol);
    change.display_name = "  Carol at home ".into();
    change.avatar_text = "ch".into();
    change.accent_color = "#00ff00".into();

    let events = update(&mut state, carol.id, change);

    let mut expected = vec!["updated".to_string()];
    expected.extend(connected(3));
    assert_eq!(shape(&events), expected);
    let SyncEvent::AccountUpdated(saved) = &events[0] else {
        unreachable!()
    };
    assert_eq!(saved.display_name, "Carol at home");
    assert_eq!(saved.avatar_text, alcedo_core::sanitize_avatar_text("ch"));
    assert_eq!(saved.accent_color, "#00ff00");
    assert_eq!(as_json(state.account(carol.id)), as_json(Some(saved)));
}

#[test]
fn an_empty_account_name_is_taken_from_the_address() {
    let mut state = engine();
    let carol = carol(&state);
    let mut change = settings_of(&carol);
    change.display_name = "   ".into();

    let events = update(&mut state, carol.id, change);

    let SyncEvent::AccountUpdated(saved) = &events[0] else {
        panic!("saved")
    };
    assert_eq!(
        saved.display_name,
        alcedo_core::display_name_from_email("carol@yahoo.com")
    );
}

#[test]
fn split_sign_in_names_follow_the_settings_of_a_password_account() {
    let mut state = engine();
    let carol = carol(&state);
    let mut split = settings_of(&carol);
    split.split_credentials = true;
    split.smtp_username = String::new();

    let events = update(&mut state, carol.id, split);
    let SyncEvent::AccountUpdated(saved) = &events[0] else {
        panic!("saved")
    };
    assert!(saved.split_credentials);
    assert_eq!(saved.smtp_username, "carol@yahoo.com");

    let events = update(&mut state, carol.id, settings_of(&carol));
    let SyncEvent::AccountUpdated(saved) = &events[0] else {
        panic!("saved")
    };
    assert!(!saved.split_credentials && saved.smtp_username.is_empty());
}

#[test]
fn an_update_refuses_an_address_another_account_has() {
    let mut state = engine();
    let carol = carol(&state);
    let mut change = settings_of(&carol);
    change.email = " ALICE@gmail.com ".into();

    let events = update(&mut state, carol.id, change);

    assert_eq!(
        errors(&events),
        [(
            Some(carol.id),
            "Another account already uses this email".to_string()
        )]
    );
    assert_eq!(events.len(), 1);
    assert_eq!(as_json(state.account(carol.id)), as_json(Some(&carol)));
}

#[test]
fn an_update_of_an_unknown_account_is_refused() {
    let mut state = engine();
    let stranger = AccountId(Uuid::from_u128(9));
    let mut change = settings_of(&carol(&state));
    change.email = "nobody@example.com".into();

    let events = update(&mut state, stranger, change);

    assert_eq!(
        errors(&events),
        [(Some(stranger), "store: account not found".to_string())]
    );
}

#[test]
fn an_update_that_fails_its_checks_is_refused() {
    let mut state = engine();
    let carol = carol(&state);
    let mut no_host = settings_of(&carol);
    no_host.imap_host.clear();
    let bob = bob(&state);
    let mut other_provider = settings_of(&bob);
    other_provider.imap_host = "imap.example.com".into();

    let events = update(&mut state, carol.id, no_host);
    assert_eq!(
        errors(&events),
        [(Some(carol.id), "auth: IMAP host is required".to_string())]
    );
    let events = update(&mut state, bob.id, other_provider);
    let [(account, message)] = errors(&events).try_into().unwrap();
    assert_eq!(account, Some(bob.id));
    assert!(message.starts_with("auth: "), "{message}");
    assert_eq!(as_json(state.account(bob.id)), as_json(Some(&bob)));
}

#[test]
fn an_update_refuses_an_address_that_is_already_one_of_its_from_addresses() {
    let mut state = engine();
    let alice = alice(&state);
    let mut change = settings_of(&alice);
    change.email = "Alice.Work@gmail.com".into();

    let events = update(&mut state, alice.id, change);

    assert_eq!(
        errors(&events),
        [(
            Some(alice.id),
            "This address is already a From address on this account".to_string()
        )]
    );
}

#[test]
fn new_tokens_without_a_refresh_token_are_refused() {
    let mut state = engine();
    let bob = bob(&state);
    let mut change = settings_of(&bob);
    change.oauth_tokens = Some(tokens(Some(""), None));

    let events = update(&mut state, bob.id, change);

    assert_eq!(
        errors(&events),
        [(
            Some(bob.id),
            "auth: OAuth refresh token required".to_string()
        )]
    );
}

#[test]
fn new_tokens_bring_the_sign_in_name_the_provider_reported() {
    let mut state = engine();
    let bob = bob(&state);
    let mut change = settings_of(&bob);
    change.oauth_tokens = Some(tokens(Some("fixture-refresh"), Some("robert@outlook.com")));

    let events = update(&mut state, bob.id, change);

    let SyncEvent::AccountUpdated(saved) = &events[0] else {
        panic!("saved")
    };
    assert_eq!(saved.smtp_username, "robert@outlook.com");
    assert!(!saved.split_credentials);
}

// --- Accounts that must sign in again (ALCEDO_MOCK=auth-required) ---

#[test]
fn the_auth_required_start_reports_each_refused_account_after_the_unread_counts() {
    let mut state = auth_required_engine();
    let (bob, carol) = (bob(&state), carol(&state));

    let events = state.startup_events();

    let last_count = events
        .iter()
        .rposition(|event| matches!(event, SyncEvent::UnreadCounts { .. }))
        .unwrap();
    let refusals: Vec<(AccountId, String)> = events[last_count + 1..]
        .iter()
        .take(4)
        .filter_map(|event| match event {
            SyncEvent::AuthRequired { account, message } => Some((*account, message.clone())),
            SyncEvent::Status { account, text } => Some((*account, text.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        refusals,
        [
            (
                bob.id,
                "auth: microsoft token refresh failed: invalid_grant".to_string()
            ),
            (bob.id, SIGN_IN_REQUIRED_STATUS.to_string()),
            (carol.id, REFUSED_LOGIN_MESSAGE.to_string()),
            (carol.id, SIGN_IN_REQUIRED_STATUS.to_string()),
        ]
    );
    assert!(!events.iter().any(
        |event| matches!(event, SyncEvent::AuthRequired { account, .. } if *account == alice(&state).id)
    ));
}

#[test]
fn the_standard_start_has_no_account_that_must_sign_in() {
    let events = engine().startup_events();

    assert!(
        !events
            .iter()
            .any(|event| matches!(event, SyncEvent::AuthRequired { .. }))
    );
}

#[test]
fn a_new_password_ends_a_refused_sign_in() {
    let mut state = auth_required_engine();
    let carol = carol(&state);
    let mut change = settings_of(&carol);
    change.password = Some("new password".into());

    let events = update(&mut state, carol.id, change);

    let mut expected = vec!["updated".to_string()];
    expected.extend(connected(3));
    assert_eq!(shape(&events), expected);
    assert!(!needs_sign_in(&state, carol.id));
    assert!(
        needs_sign_in(&state, bob(&state).id),
        "the other still waits"
    );
}

#[test]
fn new_browser_tokens_end_a_refused_sign_in() {
    let mut state = auth_required_engine();
    let bob = bob(&state);
    let mut change = settings_of(&bob);
    change.oauth_tokens = Some(tokens(Some("fixture-refresh"), None));

    let events = update(&mut state, bob.id, change);

    assert!(reports_idle(&events, bob.id));
    assert!(!needs_sign_in(&state, bob.id));
}

#[test]
fn an_update_without_a_new_password_or_tokens_is_refused_again() {
    let mut state = auth_required_engine();

    for account in [bob(&state), carol(&state)] {
        let mut rename = settings_of(&account);
        rename.display_name = "Renamed".into();

        let events = update(&mut state, account.id, rename);

        let mut expected = vec!["updated".to_string()];
        expected.extend(refused());
        assert_eq!(shape(&events), expected, "{}", account.email);
        assert!(needs_sign_in(&state, account.id));
    }
}

#[test]
fn the_refused_password_is_refused_again_when_typed_as_the_new_one() {
    let mut state = auth_required_engine();
    let carol = carol(&state);
    let mut change = settings_of(&carol);
    change.password = Some(REFUSED_LOGIN_PASSWORD.into());

    let events = update(&mut state, carol.id, change);

    assert!(
        events
            .iter()
            .any(|e| matches!(e, SyncEvent::AuthRequired { .. }))
    );
    assert!(needs_sign_in(&state, carol.id));
}

#[test]
fn an_account_waiting_for_sign_in_never_reports_idle_and_runs_no_command() {
    let mut state = auth_required_engine();
    let carol = carol(&state);
    let inbox = state
        .special_folder(carol.id, &SpecialUse::Inbox)
        .expect("inbox");
    let folders_before = state.fixture.folders.clone();
    let commands = [
        UiCommand::RefreshAccount(carol.id),
        UiCommand::SyncFolder(inbox),
        UiCommand::MarkFolderRead(inbox),
        UiCommand::EmptyFolder(inbox),
        UiCommand::CreateFolder {
            account: carol.id,
            parent: None,
            name: "Receipts".into(),
        },
        UiCommand::UpsertSignature(AccountSignature {
            account_id: carol.id,
            format: ComposeFormat::Plain,
            body: "Carol".into(),
            inlines: Vec::new(),
        }),
        UiCommand::UpsertIdentity(AccountIdentity {
            id: IdentityId(Uuid::from_u128(77)),
            account_id: carol.id,
            display_name: "Carol".into(),
            email: "carol@home.example".into(),
        }),
    ];

    for command in commands {
        let name = crate::variant_name::variant_name(&command);
        let events = state.handle(command);

        assert_eq!(
            shape(&events),
            [
                "status Syncing…",
                "status Connecting…",
                &format!("status {SIGN_IN_REQUIRED_STATUS}")
            ],
            "{name}"
        );
    }
    assert_eq!(state.fixture.folders.len(), folders_before.len());
    assert!(
        state
            .fixture
            .compose
            .identities
            .iter()
            .all(|identity| identity.account_id != carol.id)
    );
    assert!(
        state
            .fixture
            .compose
            .signatures
            .iter()
            .all(|signature| signature.account_id != carol.id)
    );
    // The signed-in account still works.
    let alice = alice(&state);
    assert!(reports_idle(
        &state.handle(UiCommand::RefreshAccount(alice.id)),
        alice.id
    ));
}

// --- RemoveAccount ---

#[test]
fn remove_account_drops_its_folders_mail_and_from_addresses() {
    let mut state = engine();
    let alice = alice(&state);
    let alice_mail: Vec<MessageId> = state
        .fixture
        .envelopes
        .iter()
        .filter(|envelope| envelope.account_id == alice.id)
        .map(|envelope| envelope.id)
        .collect();
    assert!(!alice_mail.is_empty());

    let events = state.handle(UiCommand::RemoveAccount(alice.id));

    assert!(matches!(events.as_slice(), [SyncEvent::AccountRemoved(id)] if *id == alice.id));
    let fixture = &state.fixture;
    assert!(fixture.accounts.iter().all(|a| a.id != alice.id));
    assert!(fixture.folders.iter().all(|(owner, _)| *owner != alice.id));
    assert!(fixture.envelopes.iter().all(|e| e.account_id != alice.id));
    assert!(alice_mail.iter().all(|id| !fixture.bodies.contains_key(id)));
    assert!(fixture.compose.identities.is_empty());
    assert!(fixture.compose.signatures.is_empty());
    // A start after the removal no longer knows it.
    let startup = state.startup_events();
    assert_eq!(
        startup
            .iter()
            .filter(|e| matches!(e, SyncEvent::AccountAdded(_)))
            .count(),
        2
    );
}

#[test]
fn removing_an_unknown_account_still_answers_removed() {
    let mut state = engine();
    let stranger = AccountId(Uuid::from_u128(9));

    let events = state.handle(UiCommand::RemoveAccount(stranger));

    assert!(matches!(events.as_slice(), [SyncEvent::AccountRemoved(id)] if *id == stranger));
    assert_eq!(state.fixture.accounts.len(), 3);
}

#[test]
fn removing_an_account_that_must_sign_in_ends_its_refusal() {
    let mut state = auth_required_engine();
    let carol = carol(&state);

    state.handle(UiCommand::RemoveAccount(carol.id));

    assert!(!needs_sign_in(&state, carol.id));
    assert!(
        !state
            .startup_events()
            .iter()
            .any(|e| matches!(e, SyncEvent::AuthRequired { account, .. } if *account == carol.id))
    );
}

// --- SMTP envelope policy ---

#[test]
fn the_envelope_policy_comes_back_as_set_and_stays() {
    let mut state = engine();
    let bob = bob(&state);

    let set = state.handle(UiCommand::SetSmtpEnvelopePolicy {
        account: bob.id,
        same_domain_identity: true,
    });
    let refreshed = state.handle(UiCommand::RefreshSmtpEnvelopePolicy { account: bob.id });

    for events in [set, refreshed] {
        assert!(matches!(
            events.as_slice(),
            [SyncEvent::SmtpEnvelopePolicy { account, policy: SmtpEnvelopePolicy::SameDomainIdentity }]
                if *account == bob.id
        ));
    }
}

#[test]
fn accounts_start_with_the_stores_default_envelope_policy() {
    let mut state = engine();
    let new_account = state.handle(UiCommand::AddAccount(password_draft(
        "dana@example.com",
        "secret",
    )));
    let SyncEvent::AccountAdded(dana) = &new_account[0] else {
        panic!("added")
    };
    let expected = [
        (alice(&state).id, SmtpEnvelopePolicy::Mailbox),
        (carol(&state).id, SmtpEnvelopePolicy::SameDomainIdentity),
        (dana.id, SmtpEnvelopePolicy::SameDomainIdentity),
    ];

    for (account, want) in expected {
        let events = state.handle(UiCommand::RefreshSmtpEnvelopePolicy { account });

        assert!(
            matches!(events.as_slice(), [SyncEvent::SmtpEnvelopePolicy { policy, .. }] if *policy == want),
            "{events:?}"
        );
    }
}

#[test]
fn setting_the_envelope_policy_of_an_unknown_account_answers_but_cannot_be_read_back() {
    let mut state = engine();
    let stranger = AccountId(Uuid::from_u128(9));

    let set = state.handle(UiCommand::SetSmtpEnvelopePolicy {
        account: stranger,
        same_domain_identity: false,
    });
    let refreshed = state.handle(UiCommand::RefreshSmtpEnvelopePolicy { account: stranger });

    assert_eq!(shape(&set), ["policy"]);
    assert_eq!(
        errors(&refreshed),
        [(
            Some(stranger),
            "store: sqlite: Query returned no rows".to_string()
        )]
    );
}

// --- Catch-all domains ---

#[test]
fn catch_all_domains_come_back_normalized_and_are_sent_at_the_next_start() {
    let mut state = engine();
    let carol = carol(&state);

    let events = state.handle(UiCommand::SetCatchAllDomains {
        account: carol.id,
        domains: vec![
            " @Example.COM".into(),
            "example.com, shop.example.org".into(),
            "not a domain".into(),
        ],
    });

    let expected = vec!["example.com".to_string(), "shop.example.org".to_string()];
    assert!(matches!(
        events.as_slice(),
        [SyncEvent::CatchAllDomainsUpdated { account, domains }]
            if *account == carol.id && *domains == expected
    ));
    assert!(state.startup_events().iter().any(|event| matches!(
        event,
        SyncEvent::CatchAllDomainsUpdated { account, domains }
            if *account == carol.id && *domains == expected
    )));
}

#[test]
fn catch_all_domains_of_an_unknown_account_cannot_be_read_back() {
    let mut state = engine();
    let stranger = AccountId(Uuid::from_u128(9));

    let events = state.handle(UiCommand::SetCatchAllDomains {
        account: stranger,
        domains: vec!["example.com".into()],
    });

    assert_eq!(
        errors(&events),
        [(
            Some(stranger),
            "store: sqlite: Query returned no rows".to_string()
        )]
    );
}

// --- Signatures ---

fn signature(account: AccountId, body: &str) -> AccountSignature {
    AccountSignature {
        account_id: account,
        format: ComposeFormat::Html,
        body: body.to_string(),
        inlines: Vec::new(),
    }
}

#[test]
fn a_new_signature_replaces_the_old_one_and_comes_back() {
    let mut state = engine();
    let alice = alice(&state);
    let new = signature(alice.id, "<p>Alice, Ops</p>");

    let events = state.handle(UiCommand::UpsertSignature(new.clone()));

    assert!(matches!(
        events.as_slice(),
        [SyncEvent::SignaturesUpdated { account, signature: Some(saved) }]
            if *account == alice.id && *saved == new
    ));
    assert_eq!(state.fixture.compose.signatures, std::slice::from_ref(&new));
    assert!(state.startup_events().iter().any(|event| matches!(
        event,
        SyncEvent::SignaturesUpdated { signature: Some(saved), .. } if *saved == new
    )));
}

#[test]
fn a_signature_that_fails_its_checks_is_refused_and_the_old_one_stays() {
    let mut state = engine();
    let alice = alice(&state);
    let before = state.fixture.compose.signatures.clone();
    let mut too_many = signature(alice.id, "Alice");
    too_many.inlines = (0..11)
        .map(|n| ComposeInline {
            content_id: format!("img{n}@alcedo"),
            filename: format!("img{n}.png"),
            mime: "image/png".into(),
            bytes: Vec::new(),
        })
        .collect();

    let events = state.handle(UiCommand::UpsertSignature(too_many));

    assert_eq!(
        errors(&events),
        [(
            Some(alice.id),
            "Too many inline images (max 10)".to_string()
        )]
    );
    assert_eq!(state.fixture.compose.signatures, before);
}

#[test]
fn a_signature_for_an_unknown_account_gets_no_answer() {
    let mut state = engine();
    let carol = carol(&state);

    let unknown = state.handle(UiCommand::UpsertSignature(signature(
        AccountId(Uuid::from_u128(9)),
        "Nobody",
    )));
    let known = state.handle(UiCommand::UpsertSignature(signature(carol.id, "Carol")));

    assert!(unknown.is_empty());
    assert_eq!(shape(&known), ["signature"], "the same for a known account");
    assert_eq!(state.fixture.compose.signatures.len(), 2);
}

// --- From addresses (identities) ---

fn identity(id: u128, account: AccountId, email: &str) -> AccountIdentity {
    AccountIdentity {
        id: IdentityId(Uuid::from_u128(id)),
        account_id: account,
        display_name: "Alias".to_string(),
        email: email.to_string(),
    }
}

fn listed(events: &[SyncEvent]) -> Vec<String> {
    match events {
        [SyncEvent::IdentitiesUpdated { identities, .. }] => {
            identities.iter().map(|i| i.email.clone()).collect()
        }
        other => panic!("one identity list, got {:?}", shape(other)),
    }
}

#[test]
fn a_new_from_address_goes_last_in_the_accounts_list() {
    let mut state = engine();
    let alice = alice(&state);

    let events = state.handle(UiCommand::UpsertIdentity(identity(
        1,
        alice.id,
        "alice@family.example",
    )));

    assert_eq!(
        listed(&events),
        [
            "alice.work@gmail.com",
            "bookclub@gmail.com",
            "alice@family.example"
        ]
    );
}

#[test]
fn a_changed_from_address_keeps_its_place() {
    let mut state = engine();
    let alice = alice(&state);
    let mut work = state.fixture.compose.identities[0].clone();
    work.email = "alice@company.example".into();
    work.display_name = "Alice (Company)".into();

    let events = state.handle(UiCommand::UpsertIdentity(work.clone()));

    assert_eq!(
        listed(&events),
        ["alice@company.example", "bookclub@gmail.com"]
    );
    assert_eq!(state.fixture.compose.identities[0], work);
    assert_eq!(state.fixture.compose.identities[0].account_id, alice.id);
}

#[test]
fn a_from_address_the_account_already_has_is_refused_by_the_store() {
    let mut state = engine();
    let alice = alice(&state);
    let before = state.fixture.compose.identities.clone();

    let events = state.handle(UiCommand::UpsertIdentity(identity(
        1,
        alice.id,
        "BookClub@gmail.com",
    )));

    assert_eq!(
        errors(&events),
        [(
            Some(alice.id),
            "store: identity email already exists".to_string()
        )]
    );
    assert_eq!(state.fixture.compose.identities, before);
}

#[test]
fn the_same_from_address_may_belong_to_two_accounts() {
    let mut state = engine();
    let carol = carol(&state);

    let events = state.handle(UiCommand::UpsertIdentity(identity(
        1,
        carol.id,
        "bookclub@gmail.com",
    )));

    assert_eq!(listed(&events), ["bookclub@gmail.com"]);
}

#[test]
fn a_from_address_that_fails_its_checks_is_refused() {
    let mut state = engine();
    let alice = alice(&state);

    for (email, message) in [
        (
            "alice@gmail.com",
            "This address is already the account address",
        ),
        ("no-at-sign", "Email must contain @"),
        ("", "Email is required"),
    ] {
        let events = state.handle(UiCommand::UpsertIdentity(identity(1, alice.id, email)));

        assert_eq!(errors(&events), [(Some(alice.id), message.to_string())]);
    }
    assert_eq!(state.fixture.compose.identities.len(), 2);
}

#[test]
fn a_from_address_for_an_unknown_account_gets_no_answer() {
    let mut state = engine();
    let carol = carol(&state);

    let unknown = state.handle(UiCommand::UpsertIdentity(identity(
        1,
        AccountId(Uuid::from_u128(9)),
        "someone@example.com",
    )));
    let known = state.handle(UiCommand::UpsertIdentity(identity(
        2,
        carol.id,
        "someone@example.com",
    )));

    assert!(unknown.is_empty());
    assert_eq!(listed(&known), ["someone@example.com"]);
    assert_eq!(state.fixture.compose.identities.len(), 3);
}

#[test]
fn deleting_a_from_address_sends_the_accounts_list_without_it() {
    let mut state = engine();
    let work = state.fixture.compose.identities[0].id;

    let events = state.handle(UiCommand::DeleteIdentity { id: work });

    assert_eq!(listed(&events), ["bookclub@gmail.com"]);
}

#[test]
fn deleting_a_from_address_no_account_has_gets_no_answer() {
    let mut state = engine();

    let work = state.fixture.compose.identities[0].id;

    let unknown = state.handle(UiCommand::DeleteIdentity {
        id: IdentityId(Uuid::from_u128(404)),
    });
    let known = state.handle(UiCommand::DeleteIdentity { id: work });

    assert!(unknown.is_empty());
    assert_eq!(listed(&known), ["bookclub@gmail.com"]);
}

#[test]
fn a_new_from_address_is_one_a_message_can_be_sent_from() {
    let mut state = engine();
    let alice = alice(&state);
    let family = identity(1, alice.id, "alice@family.example");
    state.handle(UiCommand::UpsertIdentity(family.clone()));
    let mut draft: alcedo_core::ComposeDraft = serde_json::from_value(serde_json::json!({
        "account_id": alice.id,
        "to": ["Sam <sam@elsewhere.test>"], "cc": [], "bcc": [],
        "subject": "From home", "body_text": "Hi",
        "request_mdn": false, "tracking_pixel_url": null,
    }))
    .unwrap();
    draft.identity_id = Some(family.id);

    let events = state.handle(UiCommand::Send(draft));

    let sent_from = events.iter().find_map(|event| match event {
        SyncEvent::EnvelopesAppended { envelopes, .. } => envelopes
            .iter()
            .find(|envelope| envelope.subject == "From home")
            .and_then(|envelope| envelope.from.first())
            .map(|from| from.email.clone()),
        _ => None,
    });
    assert_eq!(sent_from.as_deref(), Some("alice@family.example"));
}
