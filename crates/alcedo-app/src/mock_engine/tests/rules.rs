//! The mock's answers to the message-rule commands, checked against what an
//! `alcedo-sync` account worker and its store send and refuse (see
//! `rules.rs`), in the standard demo and in `server-rules`.

use alcedo_core::{
    MessageRule, RuleAction, RuleCondition, RuleExecution, RuleField, RuleId, RuleMatchMode,
    RuleOp, ServerRulesPreview, ServerRulesStatus,
};
use uuid::Uuid;

use super::*;
use crate::mock::{MockServerScript, SIGN_IN_REQUIRED_STATUS, mock_startup_events};

fn later() -> chrono::DateTime<Utc> {
    base() + chrono::Duration::hours(1)
}

fn on(fixture: MockFixture) -> EngineState {
    let mut state = EngineState::new(fixture);
    state.clock = later;
    state
}

fn standard() -> EngineState {
    on(MockFixture::standard(base()))
}

fn server_rules() -> EngineState {
    on(MockFixture::server_rules(base()))
}

fn account(state: &EngineState, index: usize) -> AccountId {
    state.fixture.accounts[index].id
}

/// The parts of one `RulesUpdated`.
struct Update {
    account: AccountId,
    rules: Vec<MessageRule>,
    status: ServerRulesStatus,
    preview: Option<ServerRulesPreview>,
}

fn update(event: &SyncEvent) -> Update {
    match event {
        SyncEvent::RulesUpdated {
            account,
            rules,
            server_rules,
            preview,
        } => Update {
            account: *account,
            rules: rules.clone(),
            status: server_rules.clone(),
            preview: preview.clone(),
        },
        other => panic!("expected RulesUpdated, got {other:?}"),
    }
}

/// The one `RulesUpdated` a rule change answers with.
fn only_update(events: &[SyncEvent]) -> Update {
    assert_eq!(events.len(), 1, "{events:?}");
    update(&events[0])
}

fn names(rules: &[MessageRule]) -> Vec<&str> {
    rules.iter().map(|rule| rule.name.as_str()).collect()
}

fn rule_named(state: &EngineState, name: &str) -> MessageRule {
    state
        .fixture
        .rules
        .iter()
        .find(|rule| rule.name == name)
        .cloned()
        .expect("a demo rule")
}

fn new_rule(account: AccountId, name: &str, position: i32) -> MessageRule {
    MessageRule {
        id: RuleId(Uuid::from_u128(77)),
        account_id: account,
        name: name.into(),
        enabled: true,
        position,
        match_mode: RuleMatchMode::All,
        stop_processing: false,
        conditions: vec![RuleCondition {
            field: RuleField::From,
            op: RuleOp::Contains,
            value: "jordan".into(),
        }],
        actions: vec![RuleAction::MarkRead],
        execution: RuleExecution::Server,
        created_at: base(),
        updated_at: base(),
    }
}

fn error_of(events: &[SyncEvent]) -> (Option<AccountId>, String) {
    match events {
        [SyncEvent::Error { account, message }] => (*account, message.clone()),
        other => panic!("expected one error, got {other:?}"),
    }
}

// --- At start ---

#[test]
fn each_account_sends_its_rules_last_at_start_alice_three_and_bob_none() {
    let mut state = standard();

    let events = state.startup_events();

    let updates: Vec<Update> = events
        .iter()
        .filter(|event| matches!(event, SyncEvent::RulesUpdated { .. }))
        .map(update)
        .collect();
    assert_eq!(updates.len(), 3);
    assert_eq!(updates[0].account, account(&state, 0));
    assert_eq!(
        names(&updates[0].rules),
        ["Invoices", "Security alerts", "Keep attachments"]
    );
    assert!(updates[1].rules.is_empty() && updates[2].rules.is_empty());
    for update in &updates {
        assert_eq!(update.status, ServerRulesStatus::Unavailable);
        assert_eq!(update.preview, None);
    }
}

#[test]
fn an_account_waiting_for_sign_in_sends_no_rules_at_start() {
    let mut state = on(MockFixture::auth_required(base()));

    let events = state.startup_events();

    let ruled: Vec<AccountId> = events
        .iter()
        .filter(|event| matches!(event, SyncEvent::RulesUpdated { .. }))
        .map(|event| update(event).account)
        .collect();
    assert_eq!(ruled, [account(&state, 0)]);
}

#[test]
fn the_engine_and_the_gnome_demo_start_with_the_same_rules() {
    for (fixture, variant) in [
        (
            MockFixture::standard(base()),
            crate::mock::MockVariant::Standard,
        ),
        (
            MockFixture::auth_required(base()),
            crate::mock::MockVariant::AuthRequired,
        ),
        (
            MockFixture::server_rules(base()),
            crate::mock::MockVariant::ServerRules,
        ),
    ] {
        let accounts = fixture.accounts.clone();
        type Parts = (
            AccountId,
            Vec<MessageRule>,
            ServerRulesStatus,
            Option<ServerRulesPreview>,
        );
        let rules_of = |events: Vec<SyncEvent>| -> Vec<Parts> {
            events
                .iter()
                .filter(|event| matches!(event, SyncEvent::RulesUpdated { .. }))
                .map(update)
                .map(|u| (u.account, u.rules, u.status, u.preview))
                .collect()
        };
        let engine = rules_of(on(fixture).startup_events());
        let gnome = rules_of(mock_startup_events(&accounts, variant));
        assert_eq!(engine, gnome, "{variant:?}");
    }
}

// --- UpsertMessageRule ---

#[test]
fn a_new_rule_at_position_minus_one_goes_last_and_runs_here() {
    let mut state = standard();
    let alice = account(&state, 0);

    let events = state.handle(UiCommand::UpsertMessageRule(new_rule(alice, "Jordan", -1)));

    let update = only_update(&events);
    assert_eq!(update.account, alice);
    let added = update.rules.last().unwrap();
    assert_eq!((added.name.as_str(), added.position), ("Jordan", 3));
    assert_eq!(added.updated_at, later());
    assert_eq!(
        added.execution,
        RuleExecution::Client,
        "no server takes rules in the standard demo"
    );
    assert_eq!(update.status, ServerRulesStatus::Unavailable);
}

#[test]
fn the_first_rule_of_an_account_goes_to_position_zero() {
    let mut state = standard();
    let bob = account(&state, 1);

    let events = state.handle(UiCommand::UpsertMessageRule(new_rule(bob, "Jordan", -1)));

    let update = only_update(&events);
    assert_eq!(update.account, bob);
    assert_eq!(update.rules.len(), 1);
    assert_eq!(update.rules[0].position, 0);
}

#[test]
fn an_edit_keeps_the_rules_account_and_when_it_was_made() {
    let mut state = standard();
    let mut edited = rule_named(&state, "Security alerts");
    let made = edited.created_at;
    edited.name = "Alerts".into();
    edited.enabled = false;
    edited.created_at = later();

    let events = state.handle(UiCommand::UpsertMessageRule(edited.clone()));

    let update = only_update(&events);
    assert_eq!(
        names(&update.rules),
        ["Invoices", "Alerts", "Keep attachments"]
    );
    let stored = &update.rules[1];
    assert_eq!((stored.id, stored.enabled), (edited.id, false));
    assert_eq!(stored.created_at, made);
}

#[test]
fn a_rule_for_an_account_the_engine_does_not_have_gets_no_answer() {
    let mut state = standard();
    let ghost = AccountId(Uuid::from_u128(99));

    let events = state.handle(UiCommand::UpsertMessageRule(new_rule(ghost, "Lost", -1)));

    assert!(events.is_empty());
    assert!(
        state
            .fixture
            .rules
            .iter()
            .all(|rule| rule.account_id != ghost)
    );
}

#[test]
fn rule_commands_for_an_account_waiting_for_sign_in_are_held_and_change_nothing() {
    let mut state = on(MockFixture::auth_required(base()));
    let bob = account(&state, 1);
    let before = state.fixture.rules.clone();

    for command in [
        UiCommand::UpsertMessageRule(new_rule(bob, "Held", -1)),
        UiCommand::ReorderMessageRules {
            account: bob,
            ids: Vec::new(),
        },
        UiCommand::RunMessageRules {
            account: bob,
            folder: FolderId(2),
            rule_ids: None,
        },
        UiCommand::AdoptServerRules(bob),
    ] {
        let events = state.handle(command);
        assert!(matches!(
            events.last(),
            Some(SyncEvent::Status { account, text })
                if *account == bob && text == SIGN_IN_REQUIRED_STATUS
        ));
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, SyncEvent::RulesUpdated { .. }))
        );
    }
    assert_eq!(state.fixture.rules, before);
}

// --- DeleteMessageRule ---

#[test]
fn a_deleted_rule_leaves_a_gap_in_the_positions() {
    let mut state = standard();
    let invoices = rule_named(&state, "Invoices");

    let events = state.handle(UiCommand::DeleteMessageRule { id: invoices.id });

    let update = only_update(&events);
    assert_eq!(
        names(&update.rules),
        ["Security alerts", "Keep attachments"]
    );
    let positions: Vec<i32> = update.rules.iter().map(|rule| rule.position).collect();
    assert_eq!(positions, [1, 2]);
}

#[test]
fn deleting_an_unknown_rule_only_logs() {
    let mut state = standard();
    let before = state.fixture.rules.clone();

    let events = state.handle(UiCommand::DeleteMessageRule {
        id: RuleId(Uuid::from_u128(5)),
    });

    assert!(events.is_empty());
    assert_eq!(state.fixture.rules, before);
}

// --- ReorderMessageRules ---

#[test]
fn a_reorder_numbers_the_listed_rules_and_leaves_the_others() {
    let mut state = standard();
    let alice = account(&state, 0);
    let invoices = rule_named(&state, "Invoices").id;
    let alerts = rule_named(&state, "Security alerts").id;
    let bobs = new_rule(account(&state, 1), "Bob's", 0);
    state.handle(UiCommand::UpsertMessageRule(bobs.clone()));

    let events = state.handle(UiCommand::ReorderMessageRules {
        account: alice,
        ids: vec![alerts, invoices, bobs.id],
    });

    let update = only_update(&events);
    let order: Vec<(&str, i32)> = update
        .rules
        .iter()
        .map(|rule| (rule.name.as_str(), rule.position))
        .collect();
    assert_eq!(
        order,
        [
            ("Security alerts", 0),
            ("Invoices", 1),
            ("Keep attachments", 2)
        ]
    );
    let bob_rule = state
        .fixture
        .rules
        .iter()
        .find(|r| r.id == bobs.id)
        .unwrap();
    assert_eq!(bob_rule.position, 0, "another account's rule is not moved");
}

#[test]
fn rules_with_the_same_position_list_by_when_they_were_made() {
    let mut state = standard();
    let alice = account(&state, 0);
    let mut older = new_rule(alice, "Older", 1);
    older.created_at = base() - chrono::Duration::days(400);
    state.handle(UiCommand::UpsertMessageRule(older));

    let events = state.handle(UiCommand::ReorderMessageRules {
        account: alice,
        ids: Vec::new(),
    });

    assert_eq!(
        names(&only_update(&events).rules),
        ["Invoices", "Older", "Security alerts", "Keep attachments"]
    );
}

// --- RunMessageRules ---

fn alice_inbox(state: &EngineState) -> FolderId {
    state
        .special_folder(account(state, 0), &SpecialUse::Inbox)
        .unwrap()
}

fn envelope_with(state: &EngineState, subject: &str) -> Envelope {
    state
        .fixture
        .envelopes
        .iter()
        .find(|envelope| envelope.account_id == account(state, 0) && envelope.subject == subject)
        .cloned()
        .unwrap()
}

/// One word per event.
fn run_shape(events: &[SyncEvent]) -> Vec<String> {
    events
        .iter()
        .map(|event| match event {
            SyncEvent::EnvelopeUpdated(_) => "updated".into(),
            SyncEvent::FoldersUpdated { .. } => "folders".into(),
            SyncEvent::UnreadCounts { .. } => "counts".into(),
            SyncEvent::EnvelopesAppended { folder, envelopes } => {
                format!("list {} of {}", envelopes.len(), folder.0)
            }
            SyncEvent::Status { text, .. } => format!("status {text}"),
            SyncEvent::Error { message, .. } => format!("error {message}"),
            other => format!("{other:?}"),
        })
        .collect()
}

#[test]
fn running_the_rules_on_alices_inbox_stars_the_alert_then_moves_the_invoice() {
    let mut state = standard();
    let alice = account(&state, 0);
    let inbox = alice_inbox(&state);
    let invoice = envelope_with(&state, "Invoice #1042 attached");
    let alert = envelope_with(&state, "Security alert: new sign-in");

    let events = state.handle(UiCommand::RunMessageRules {
        account: alice,
        folder: inbox,
        rule_ids: None,
    });

    assert_eq!(
        run_shape(&events),
        [
            // The star (no unread count moved), the counts.
            "updated",
            "counts",
            "counts",
            "counts",
            // The invoice was unread, so a folder list follows the move for
            // each side (`persist_folder_unread`, source then destination).
            "folders",
            "folders",
            "counts",
            "counts",
            "counts",
            // A clean move sends no removal: the Inbox's list (folder 1)
            // follows once, one message shorter.
            "list 12 of 1",
            "status Ran rules: 2 messages updated.",
            // The worker reports itself ready again at once.
            "status IDLE",
        ]
    );
    let listed = events.iter().find_map(|event| match event {
        SyncEvent::EnvelopesAppended { folder, envelopes } if *folder == inbox => Some(envelopes),
        _ => None,
    });
    assert!(
        listed.is_some_and(|list| !list.iter().any(|envelope| envelope.id == invoice.id)),
        "the Inbox list goes without the invoice"
    );
    let moved = envelope_with(&state, "Invoice #1042 attached");
    assert_eq!(moved.id, invoice.id);
    assert_eq!(moved.folder_id, FolderId(401), "in Projects/Work");
    assert!(envelope_with(&state, "Security alert: new sign-in").flagged);
    assert!(!alert.flagged);
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, SyncEvent::RulesUpdated { .. })),
        "a run sends no RulesUpdated"
    );
}

#[test]
fn a_run_of_chosen_rules_runs_only_those() {
    let mut state = standard();
    let alerts = rule_named(&state, "Security alerts").id;

    let events = state.handle(UiCommand::RunMessageRules {
        account: account(&state, 0),
        folder: alice_inbox(&state),
        rule_ids: Some(vec![alerts]),
    });

    let shape = run_shape(&events);
    assert_eq!(
        shape[shape.len() - 2..],
        ["status Ran rules: 1 message updated.", "status IDLE"]
    );
    assert_eq!(
        envelope_with(&state, "Invoice #1042 attached").folder_id,
        alice_inbox(&state)
    );
}

#[test]
fn a_run_where_nothing_matches_still_says_so() {
    let mut state = standard();
    let bob = account(&state, 1);
    let inbox = state.special_folder(bob, &SpecialUse::Inbox).unwrap();

    let events = state.handle(UiCommand::RunMessageRules {
        account: bob,
        folder: inbox,
        rule_ids: None,
    });

    assert_eq!(
        run_shape(&events),
        ["status Ran rules: 0 messages updated.", "status IDLE"]
    );
}

#[test]
fn a_refused_copy_ends_the_run_with_one_error_and_no_rules_status() {
    let mut state = standard();
    let alice = account(&state, 0);
    let mut keep = rule_named(&state, "Keep attachments");
    keep.enabled = true;
    state.handle(UiCommand::UpsertMessageRule(keep.clone()));
    let attached: Vec<MessageId> = state
        .sorted(|envelope| envelope.folder_id == alice_inbox(&state) && envelope.has_attachments)
        .iter()
        .map(|envelope| envelope.id)
        .collect();
    state.fail_moves_of(attached[0]);

    let events = state.handle(UiCommand::RunMessageRules {
        account: alice,
        folder: alice_inbox(&state),
        rule_ids: Some(vec![keep.id]),
    });

    assert_eq!(
        run_shape(&events),
        ["error imap: UID COPY failed", "status IDLE"]
    );
    assert!(matches!(&events[0], SyncEvent::Error { account: Some(a), .. } if *a == alice));
}

#[test]
fn a_refused_move_ends_the_run_with_the_folder_restored_and_one_error() {
    let mut state = standard();
    let alice = account(&state, 0);
    let invoice = envelope_with(&state, "Invoice #1042 attached");
    state.fail_moves_of(invoice.id);

    let events = state.handle(UiCommand::RunMessageRules {
        account: alice,
        folder: alice_inbox(&state),
        rule_ids: None,
    });

    let shape = run_shape(&events);
    assert_eq!(
        shape[shape.len() - 2..],
        [
            "error imap: UID MOVE left 1 message(s) in the source folder",
            "status IDLE"
        ]
    );
    assert_eq!(shape.iter().filter(|w| w.starts_with("error")).count(), 1);
    assert!(!shape.iter().any(|w| w.starts_with("status Ran rules")));
    assert_eq!(
        envelope_with(&state, "Invoice #1042 attached").folder_id,
        alice_inbox(&state)
    );
}

// --- AdoptServerRules ---

#[test]
fn adopt_on_an_account_whose_server_cannot_run_rules_is_refused() {
    let mut state = standard();
    let alice = account(&state, 0);

    let events = state.handle(UiCommand::AdoptServerRules(alice));

    assert_eq!(
        error_of(&events),
        (
            Some(alice),
            "this account cannot run rules on the server".to_string()
        )
    );
}

#[test]
fn in_server_rules_alice_starts_with_another_programs_filters_and_bob_with_none() {
    let mut state = server_rules();

    let updates: Vec<Update> = state
        .startup_events()
        .iter()
        .filter(|event| matches!(event, SyncEvent::RulesUpdated { .. }))
        .map(update)
        .collect();

    assert_eq!(
        updates[0].status,
        ServerRulesStatus::ForeignActive {
            name: "roundcube".into()
        }
    );
    let preview = updates[0].preview.as_ref().expect("the preview");
    assert_eq!((preview.rules.len(), preview.unsupported_count), (3, 2));
    assert!(
        updates[0]
            .rules
            .iter()
            .all(|rule| rule.execution == RuleExecution::Client)
    );
    assert_eq!(updates[1].status, ServerRulesStatus::Unavailable);
    assert_eq!(updates[1].preview, None);
}

#[test]
fn adopt_puts_alices_rules_on_her_server_where_they_can_run() {
    let mut state = server_rules();
    let alice = account(&state, 0);

    let events = state.handle(UiCommand::AdoptServerRules(alice));

    let update = only_update(&events);
    assert_eq!(update.status, ServerRulesStatus::Ready);
    assert_eq!(update.preview, None);
    let runs: Vec<(&str, RuleExecution)> = update
        .rules
        .iter()
        .map(|rule| (rule.name.as_str(), rule.execution))
        .collect();
    assert_eq!(
        runs,
        [
            ("Invoices", RuleExecution::Server),
            ("Security alerts", RuleExecution::Server),
            ("Keep attachments", RuleExecution::Client),
        ]
    );
    assert_eq!(
        state.fixture.server_scripts.get(&alice),
        Some(&MockServerScript::Alcedo)
    );
}

#[test]
fn after_adopt_a_change_sets_where_each_rule_runs_again() {
    let mut state = server_rules();
    let alice = account(&state, 0);
    state.handle(UiCommand::AdoptServerRules(alice));
    let mut rule = new_rule(alice, "Attachments read", -1);
    rule.conditions[0].field = RuleField::HasAttachment;
    rule.execution = RuleExecution::Server;

    let events = state.handle(UiCommand::UpsertMessageRule(rule));

    let update = only_update(&events);
    assert_eq!(update.status, ServerRulesStatus::Ready);
    let added = update.rules.last().unwrap();
    assert_eq!(
        added.execution,
        RuleExecution::Client,
        "no server tests attachments"
    );
    assert_eq!(update.rules[0].execution, RuleExecution::Server);
}

#[test]
fn while_a_foreign_script_is_active_a_change_keeps_every_rule_here_and_the_preview() {
    let mut state = server_rules();
    let alice = account(&state, 0);

    let events = state.handle(UiCommand::UpsertMessageRule(new_rule(alice, "Jordan", -1)));

    let update = only_update(&events);
    assert!(matches!(
        update.status,
        ServerRulesStatus::ForeignActive { .. }
    ));
    assert!(update.preview.is_some());
    assert!(
        update
            .rules
            .iter()
            .all(|rule| rule.execution == RuleExecution::Client)
    );
}

#[test]
fn adopt_on_bob_in_server_rules_is_refused() {
    let mut state = server_rules();
    let bob = account(&state, 1);

    let events = state.handle(UiCommand::AdoptServerRules(bob));

    assert_eq!(
        error_of(&events).1,
        "this account cannot run rules on the server"
    );
}

#[test]
fn removing_an_account_removes_its_rules() {
    let mut state = server_rules();
    let alice = account(&state, 0);

    state.handle(UiCommand::RemoveAccount(alice));

    assert!(
        state
            .fixture
            .rules
            .iter()
            .all(|rule| rule.account_id != alice)
    );
    assert!(state.fixture.server_scripts.is_empty());
    assert!(state.handle(UiCommand::AdoptServerRules(alice)).is_empty());
}
