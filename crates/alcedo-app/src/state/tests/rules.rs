//! The rules' seam (5.4a): the Rules dialog opens on GNOME's account and
//! closes, the engine's `RulesUpdated` is kept per account and forgotten with
//! the account, the two new picker modes are refused until built, and every
//! other action is refused as such. 5.12 to 5.14 grow this file.

use alcedo_core::{AccountId, MessageRule, RuleId, ServerRulesStatus};

use super::session::Session;
use super::*;
use crate::contract::{PickerMode, RuleRowDto, RulesAction, RulesDialogDto, RulesEmptyAction};

fn rules(action: RulesAction) -> Intent {
    Intent::Rules { action }
}

fn dialog(state: &AppState) -> Option<RulesDialogDto> {
    state.snapshot(0, &base()).rules.dialog
}

fn open(state: &mut AppState, account: Option<AccountId>) -> RulesDialogDto {
    state
        .apply_intent(rules(RulesAction::Open { account }), &base())
        .unwrap();
    dialog(state).expect("the dialog is open")
}

fn rules_updated(account: AccountId, rules: Vec<MessageRule>) -> SyncEvent {
    SyncEvent::RulesUpdated {
        account,
        rules,
        server_rules: ServerRulesStatus::Unavailable,
        preview: None,
    }
}

fn a_rule(account: AccountId) -> MessageRule {
    MessageRule {
        id: RuleId(uuid::Uuid::from_u128(7)),
        account_id: account,
        name: "Receipts".into(),
        enabled: true,
        position: 0,
        match_mode: alcedo_core::RuleMatchMode::All,
        stop_processing: true,
        conditions: Vec::new(),
        actions: vec![alcedo_core::RuleAction::MarkRead],
        execution: alcedo_core::RuleExecution::Client,
        created_at: base(),
        updated_at: base(),
    }
}

#[test]
fn message_rules_opens_on_the_account_of_the_folder_on_screen() {
    let (fixture, mut state, _) = inbox_state();
    let shown = open(&mut state, None);
    assert_eq!(shown.account, Some(fixture.accounts[0].id));
    assert_eq!(shown.title, "Message Rules");
}

#[test]
fn message_rules_for_an_account_opens_on_that_account() {
    let (fixture, mut state, _) = inbox_state();
    let second = fixture.accounts[1].id;
    assert_eq!(open(&mut state, Some(second)).account, Some(second));
}

#[test]
fn message_rules_for_an_unknown_account_is_refused() {
    let (_, mut state, _) = inbox_state();
    let unknown = AccountId(uuid::Uuid::from_u128(99));
    let refused = state.apply_intent(
        rules(RulesAction::Open {
            account: Some(unknown),
        }),
        &base(),
    );
    assert!(matches!(refused, Err(IntentError::UnknownAccount)));
    assert!(dialog(&state).is_none());
}

#[test]
fn with_everything_on_screen_rules_open_on_the_first_account() {
    let fixture = MockFixture::standard(base());
    let mut state = state_with(&fixture, ViewKey::Everything);
    assert_eq!(open(&mut state, None).account, Some(fixture.accounts[0].id));
}

#[test]
fn close_shuts_only_the_dialog_it_names() {
    let (_, mut state, _) = inbox_state();
    let shown = open(&mut state, None);
    let stale = state.apply_intent(
        rules(RulesAction::Close {
            dialog: shown.id + 1,
        }),
        &base(),
    );
    assert!(matches!(stale, Err(IntentError::NoRulesDialog)));
    assert!(dialog(&state).is_some());

    let closed = state
        .apply_intent(rules(RulesAction::Close { dialog: shown.id }), &base())
        .unwrap();
    assert!(closed.patches.iter().any(|patch| matches!(
        patch,
        PatchKind::Rules { rules } if rules.dialog.is_none()
    )));
    assert!(dialog(&state).is_none());
}

#[test]
fn an_open_dialog_stays_as_it_is_when_opened_again() {
    let (fixture, mut state, _) = inbox_state();
    let first = open(&mut state, None);
    let again = open(&mut state, Some(fixture.accounts[1].id));
    assert_eq!(again, first);
}

#[test]
fn rules_from_the_engine_are_kept_per_account() {
    let (fixture, mut state, _) = inbox_state();
    let (alice, bob) = (fixture.accounts[0].id, fixture.accounts[1].id);
    state.apply_event(rules_updated(alice, vec![a_rule(alice)]), &base());
    state.apply_event(rules_updated(bob, Vec::new()), &base());

    let kept = &state.rules.accounts;
    assert_eq!(kept[&alice].rules, vec![a_rule(alice)]);
    assert_eq!(kept[&alice].server, ServerRulesStatus::Unavailable);
    assert!(kept[&bob].rules.is_empty());

    // A later list replaces the earlier one.
    state.apply_event(rules_updated(alice, Vec::new()), &base());
    assert!(state.rules.accounts[&alice].rules.is_empty());
}

#[test]
fn a_removed_accounts_rules_are_forgotten_and_the_dialog_moves_on() {
    let (fixture, mut state, _) = inbox_state();
    let (alice, bob) = (fixture.accounts[0].id, fixture.accounts[1].id);
    state.apply_event(rules_updated(alice, vec![a_rule(alice)]), &base());
    assert_eq!(open(&mut state, Some(alice)).account, Some(alice));

    let out = state.apply_event(SyncEvent::AccountRemoved(alice), &base());
    assert!(!state.rules.accounts.contains_key(&alice));
    assert_eq!(dialog(&state).and_then(|shown| shown.account), Some(bob));
    assert!(out.patches.iter().any(|patch| matches!(
        patch,
        PatchKind::Rules { rules } if rules.dialog.as_ref().and_then(|d| d.account) == Some(bob)
    )));
}

#[test]
fn the_editor_actions_are_refused_until_5_13_builds_the_editor() {
    let (_, mut state, _) = inbox_state();
    let shown = open(&mut state, None);
    let rule = RuleId(uuid::Uuid::from_u128(7));
    for action in [
        RulesAction::Add { dialog: shown.id },
        RulesAction::Edit {
            dialog: shown.id,
            rule,
        },
        RulesAction::UseServer { dialog: shown.id },
        RulesAction::CreateFromMessage,
    ] {
        let refused = state.apply_intent(rules(action.clone()), &base());
        assert!(
            matches!(refused, Err(IntentError::NotYet { .. })),
            "{action:?}: {refused:?}"
        );
    }
    assert_eq!(dialog(&state), Some(shown));
}

#[test]
fn the_run_picker_needs_an_open_dialog_and_the_rule_folder_picker_waits_for_5_13() {
    let (fixture, mut state, _) = inbox_state();
    let refused = state.apply_intent(
        Intent::OpenFolderPicker {
            mode: PickerMode::RunRules,
        },
        &base(),
    );
    assert!(matches!(refused, Err(IntentError::NoRulesDialog)));
    let folder = PickerMode::RuleFolder {
        account: fixture.accounts[0].id,
    };
    let refused = state.apply_intent(Intent::OpenFolderPicker { mode: folder }, &base());
    assert!(matches!(refused, Err(IntentError::NotYet { .. })));
    assert!(state.picker_dto().is_none());
}

#[test]
fn open_folder_picker_in_run_mode_opens_runs_picker_on_the_dialog() {
    let mut session = alice_session();
    open_in(&mut session);
    session.apply(Intent::OpenFolderPicker {
        mode: PickerMode::RunRules,
    });
    let picker = session.state.picker_dto().expect("the picker");
    assert_eq!(picker.title, "Run Rules");
}

#[test]
fn the_plain_picker_modes_keep_their_wire_strings() {
    let wire = |mode: PickerMode| serde_json::to_value(mode).unwrap();
    assert_eq!(wire(PickerMode::Move), serde_json::json!("move"));
    assert_eq!(wire(PickerMode::Copy), serde_json::json!("copy"));
    assert_eq!(wire(PickerMode::RunRules), serde_json::json!("run_rules"));
    let account = AccountId(uuid::Uuid::from_u128(1));
    let folder = PickerMode::RuleFolder { account };
    assert_eq!(
        wire(folder),
        serde_json::json!({ "rule_folder": { "account": account.0.to_string() } })
    );
    assert_eq!(
        serde_json::from_value::<PickerMode>(wire(folder)).unwrap(),
        folder
    );
}

// --- 5.12: the list, its switches, reorder, delete and Run ---

/// Alice's inbox open, with the demo engine answering and its start-up
/// events (the demo rules among them) heard.
fn alice_session() -> Session {
    let mut session = Session::inbox();
    for event in session.engine.startup_events() {
        let out = session.state.apply_event(event, &base());
        session.unsent.extend(out.commands);
    }
    session.answer();
    session
}

/// The folder on screen: Alice's inbox in [`Session::inbox`].
fn alice_inbox(session: &Session) -> FolderId {
    match session.state.view {
        ViewKey::Folder { id } => id,
        ViewKey::Everything | ViewKey::Search => panic!("a folder on screen"),
    }
}

/// Open the dialog in `session`.
fn open_in(session: &mut Session) -> RulesDialogDto {
    session.apply(rules(RulesAction::Open { account: None }));
    session.answer();
    dialog(&session.state).expect("the dialog is open")
}

fn shown(session: &Session) -> RulesDialogDto {
    dialog(&session.state).expect("the dialog is open")
}

fn names(dialog: &RulesDialogDto) -> Vec<String> {
    dialog.rows.iter().map(|row| row.name.clone()).collect()
}

fn row_named(dialog: &RulesDialogDto, name: &str) -> RuleRowDto {
    dialog
        .rows
        .iter()
        .find(|row| row.name == name)
        .cloned()
        .expect("a row of that name")
}

/// The rules the engine holds for the account, by name, in order.
fn engine_names(session: &Session, account: AccountId) -> Vec<String> {
    let mut held: Vec<&MessageRule> = session
        .engine
        .rules_held()
        .iter()
        .filter(|rule| rule.account_id == account)
        .collect();
    held.sort_by_key(|rule| rule.position);
    held.iter().map(|rule| rule.name.clone()).collect()
}

fn subjects(session: &Session) -> Vec<String> {
    session
        .state
        .list
        .ids()
        .filter_map(|id| session.state.list.find(id))
        .map(|envelope| envelope.subject.clone())
        .collect()
}

#[test]
fn the_dialog_lists_alices_rules_with_summary_switch_and_where_they_run() {
    let mut session = alice_session();
    let shown = open_in(&mut session);

    assert_eq!(
        names(&shown),
        ["Invoices", "Security alerts", "Keep attachments"]
    );
    let invoices = row_named(&shown, "Invoices");
    assert_eq!(invoices.summary, "Subject contains invoice → Projects/Work");
    assert!(invoices.enabled);
    assert_eq!(invoices.switch_label, "Enable Invoices");
    assert!(!row_named(&shown, "Keep attachments").enabled);
    let moves: Vec<(bool, bool)> = shown
        .rows
        .iter()
        .map(|row| (row.can_move_up, row.can_move_down))
        .collect();
    assert_eq!(moves, [(false, true), (true, true), (true, false)]);
    assert_eq!(
        shown.banner,
        "These rules run on this computer when Alcedo checks the Inbox."
    );
    assert!(shown.empty.is_none());
    assert!(shown.toolbar.can_run);
    assert!(shown.toolbar.show_add);
    assert!(
        !shown.toolbar.can_add && !shown.toolbar.can_edit,
        "the editor is 5.13's"
    );
    let accounts = shown.accounts.expect("three accounts: a picker");
    assert_eq!(accounts.title, "Account");
    assert_eq!(accounts.options.len(), 3);
    assert_eq!(accounts.options[0].label, "Alice Gmail");
}

#[test]
fn an_account_without_rules_shows_the_empty_page_and_cannot_run() {
    let mut session = alice_session();
    let first = open_in(&mut session);
    let bob = session.state.accounts[1].id;

    session.apply(rules(RulesAction::ChooseAccount {
        dialog: first.id,
        account: bob,
    }));

    let shown = shown(&session);
    assert_eq!(shown.account, Some(bob));
    assert!(shown.rows.is_empty());
    let empty = shown.empty.expect("the empty page");
    assert_eq!(empty.title, "No message rules");
    assert_eq!(empty.button, "Add Rule");
    assert_eq!(empty.action, RulesEmptyAction::AddRule);
    assert!(!empty.enabled, "Add Rule opens the editor, which is 5.13's");
    assert!(!shown.toolbar.can_run);
}

#[test]
fn with_no_account_left_the_dialog_offers_to_add_one() {
    let mut session = alice_session();
    open_in(&mut session);
    let all: Vec<AccountId> = session.state.accounts.iter().map(|a| a.id).collect();
    for account in all {
        session
            .state
            .apply_event(SyncEvent::AccountRemoved(account), &base());
    }

    let shown = shown(&session);
    assert_eq!(shown.account, None);
    assert!(shown.accounts.is_none());
    assert_eq!(shown.banner, "");
    let empty = shown.empty.expect("the empty page");
    assert_eq!(empty.description, "Add an account to create rules.");
    assert_eq!(empty.action, RulesEmptyAction::AddAccount);
    assert!(empty.enabled);
    assert!(!shown.toolbar.show_add, "GNOME hides Add with no account");
}

#[test]
fn choosing_another_account_is_refused_for_an_unknown_one() {
    let mut session = alice_session();
    let first = open_in(&mut session);
    let refused = session.state.apply_intent(
        rules(RulesAction::ChooseAccount {
            dialog: first.id,
            account: AccountId(uuid::Uuid::from_u128(99)),
        }),
        &base(),
    );
    assert!(matches!(refused, Err(IntentError::UnknownAccount)));
    assert_eq!(shown(&session).account, first.account);
}

#[test]
fn a_switch_saves_at_once_and_shows_at_once() {
    let mut session = alice_session();
    let first = open_in(&mut session);
    let alerts = row_named(&first, "Security alerts");

    let out = session.apply(rules(RulesAction::SetEnabled {
        dialog: first.id,
        rule: alerts.id,
        enabled: false,
    }));

    let saved = out.commands.iter().find_map(|command| match command {
        UiCommand::UpsertMessageRule(rule) => Some(rule.clone()),
        _ => None,
    });
    let saved = saved.expect("the rule is saved");
    assert_eq!(saved.id, alerts.id);
    assert!(!saved.enabled);
    assert_eq!(
        saved.name, "Security alerts",
        "the rest of the rule is kept"
    );
    assert!(
        !row_named(&shown(&session), "Security alerts").enabled,
        "before the answer"
    );

    session.answer();
    assert!(
        !row_named(&shown(&session), "Security alerts").enabled,
        "after the answer"
    );
    let held = session
        .engine
        .rules_held()
        .iter()
        .find(|rule| rule.id == alerts.id)
        .unwrap();
    assert!(!held.enabled);

    session.apply(rules(RulesAction::SetEnabled {
        dialog: first.id,
        rule: alerts.id,
        enabled: true,
    }));
    session.answer();
    assert!(row_named(&shown(&session), "Security alerts").enabled);
}

#[test]
fn a_switch_on_a_rule_that_is_not_valid_is_refused_with_a_message() {
    let (fixture, mut state, _) = inbox_state();
    let alice = fixture.accounts[0].id;
    let mut broken = a_rule(alice);
    broken.enabled = false;
    broken.conditions.clear();
    state.apply_event(rules_updated(alice, vec![broken.clone()]), &base());
    let first = open(&mut state, Some(alice));

    let out = state
        .apply_intent(
            rules(RulesAction::SetEnabled {
                dialog: first.id,
                rule: broken.id,
                enabled: true,
            }),
            &base(),
        )
        .unwrap();

    assert!(out.commands.is_empty(), "nothing is saved");
    let shown = dialog(&state).unwrap();
    assert!(!shown.rows[0].enabled);
    assert_eq!(
        shown.toast.map(|toast| toast.text),
        Some("Add a condition.".into())
    );
}

#[test]
fn rule_actions_on_a_stale_dialog_or_rule_are_refused() {
    let mut session = alice_session();
    let first = open_in(&mut session);
    let rule = first.rows[0].id;
    let stale = session.state.apply_intent(
        rules(RulesAction::MoveDown {
            dialog: first.id + 1,
            rule,
        }),
        &base(),
    );
    assert!(matches!(stale, Err(IntentError::NoRulesDialog)));
    let unknown = RuleId(uuid::Uuid::from_u128(4242));
    for action in [
        RulesAction::SetEnabled {
            dialog: first.id,
            rule: unknown,
            enabled: false,
        },
        RulesAction::Delete {
            dialog: first.id,
            rule: unknown,
        },
        RulesAction::MoveUp {
            dialog: first.id,
            rule: unknown,
        },
        RulesAction::Drop {
            dialog: first.id,
            rule,
            before: unknown,
        },
    ] {
        let refused = session.state.apply_intent(rules(action), &base());
        assert!(
            matches!(refused, Err(IntentError::UnknownRule)),
            "{refused:?}"
        );
    }
    assert_eq!(names(&shown(&session)), names(&first));
}

#[test]
fn move_up_shows_the_new_order_at_once_and_the_engine_keeps_it() {
    let mut session = alice_session();
    let first = open_in(&mut session);
    let alice = first.account.unwrap();
    let alerts = row_named(&first, "Security alerts").id;

    let out = session.apply(rules(RulesAction::MoveUp {
        dialog: first.id,
        rule: alerts,
    }));

    let sent = out.commands.iter().find_map(|command| match command {
        UiCommand::ReorderMessageRules { account, ids } => Some((*account, ids.clone())),
        _ => None,
    });
    let (account, ids) = sent.expect("the order is sent");
    assert_eq!(account, alice);
    assert_eq!(ids[0], alerts);
    let now = ["Security alerts", "Invoices", "Keep attachments"];
    assert_eq!(names(&shown(&session)), now, "before the answer");
    session.answer();
    assert_eq!(names(&shown(&session)), now, "after the answer");
    assert_eq!(engine_names(&session, alice), now);
}

#[test]
fn move_down_moves_one_place_and_the_ends_do_not_move() {
    let mut session = alice_session();
    let first = open_in(&mut session);
    let (top, bottom) = (first.rows[0].id, first.rows[2].id);

    let up = session.apply(rules(RulesAction::MoveUp {
        dialog: first.id,
        rule: top,
    }));
    let down = session.apply(rules(RulesAction::MoveDown {
        dialog: first.id,
        rule: bottom,
    }));
    assert!(up.commands.is_empty() && down.commands.is_empty());

    session.apply(rules(RulesAction::MoveDown {
        dialog: first.id,
        rule: top,
    }));
    session.answer();
    assert_eq!(
        names(&shown(&session)),
        ["Security alerts", "Invoices", "Keep attachments"]
    );
}

#[test]
fn a_dropped_rule_goes_in_front_of_the_row_it_was_dropped_on() {
    let mut session = alice_session();
    let first = open_in(&mut session);
    let alice = first.account.unwrap();
    let (invoices, keep) = (first.rows[0].id, first.rows[2].id);

    let onto_itself = session.apply(rules(RulesAction::Drop {
        dialog: first.id,
        rule: keep,
        before: keep,
    }));
    assert!(onto_itself.commands.is_empty());

    session.apply(rules(RulesAction::Drop {
        dialog: first.id,
        rule: keep,
        before: invoices,
    }));
    let now = ["Keep attachments", "Invoices", "Security alerts"];
    assert_eq!(names(&shown(&session)), now);
    session.answer();
    assert_eq!(engine_names(&session, alice), now);
    let moves: Vec<(bool, bool)> = shown(&session)
        .rows
        .iter()
        .map(|row| (row.can_move_up, row.can_move_down))
        .collect();
    assert_eq!(moves, [(false, true), (true, true), (true, false)]);
}

#[test]
fn delete_asks_first_and_cancel_keeps_the_rule() {
    let mut session = alice_session();
    let first = open_in(&mut session);
    let keep = row_named(&first, "Keep attachments").id;

    let asked = session.apply(rules(RulesAction::Delete {
        dialog: first.id,
        rule: keep,
    }));
    assert!(asked.commands.is_empty());
    let question = shown(&session).question.expect("asked first");
    assert_eq!(question.title, "Delete rule?");
    assert_eq!(
        question.body,
        "“Keep attachments” will no longer apply to incoming mail."
    );
    assert_eq!(
        (
            question.cancel_label.as_str(),
            question.accept_label.as_str()
        ),
        ("Cancel", "Delete")
    );
    assert!(question.is_destructive);

    let cancelled = session.apply(rules(RulesAction::AnswerQuestion {
        dialog: first.id,
        question: question.id,
        accept: false,
    }));
    session.answer();
    assert!(cancelled.commands.is_empty());
    assert!(shown(&session).question.is_none());
    assert_eq!(names(&shown(&session)).len(), 3);
}

#[test]
fn delete_accepted_sends_the_delete_and_the_row_goes_with_the_engines_list() {
    let mut session = alice_session();
    let first = open_in(&mut session);
    let alice = first.account.unwrap();
    let keep = row_named(&first, "Keep attachments").id;
    session.apply(rules(RulesAction::Delete {
        dialog: first.id,
        rule: keep,
    }));
    let question = shown(&session).question.unwrap();

    let out = session.apply(rules(RulesAction::AnswerQuestion {
        dialog: first.id,
        question: question.id,
        accept: true,
    }));

    assert!(sent(&out, UiCommand::DeleteMessageRule { id: keep }));
    assert_eq!(
        names(&shown(&session)).len(),
        3,
        "the row waits for the engine"
    );
    session.answer();
    assert_eq!(names(&shown(&session)), ["Invoices", "Security alerts"]);
    assert_eq!(
        engine_names(&session, alice),
        ["Invoices", "Security alerts"]
    );

    // A second answer to the same question does nothing.
    let again = session.apply(rules(RulesAction::AnswerQuestion {
        dialog: first.id,
        question: question.id,
        accept: true,
    }));
    assert!(again.commands.is_empty());
}

#[test]
fn a_rule_gone_from_the_engines_list_takes_its_question_with_it() {
    let (fixture, mut state, _) = inbox_state();
    let alice = fixture.accounts[0].id;
    state.apply_event(rules_updated(alice, vec![a_rule(alice)]), &base());
    let first = open(&mut state, Some(alice));
    state
        .apply_intent(
            rules(RulesAction::Delete {
                dialog: first.id,
                rule: a_rule(alice).id,
            }),
            &base(),
        )
        .unwrap();
    let question = dialog(&state).unwrap().question.unwrap();

    state.apply_event(rules_updated(alice, Vec::new()), &base());
    assert!(dialog(&state).unwrap().question.is_none());
    let late = state
        .apply_intent(
            rules(RulesAction::AnswerQuestion {
                dialog: first.id,
                question: question.id,
                accept: true,
            }),
            &base(),
        )
        .unwrap();
    assert!(
        late.commands.is_empty(),
        "nothing deleted after the question went"
    );
}

#[test]
fn run_opens_the_run_rules_picker_on_the_dialogs_account_without_recent_folders() {
    let mut session = alice_session();
    let first = open_in(&mut session);
    let alice = first.account.unwrap();
    let inbox = alice_inbox(&session);
    session.state.settings.recent_move_folders = vec![inbox];

    session.apply(rules(RulesAction::Run { dialog: first.id }));

    let picker = session
        .state
        .snapshot(0, &base())
        .picker
        .expect("the picker");
    assert_eq!(picker.title, "Run Rules");
    assert_eq!(picker.accept_label, "Run");
    let folders = session.state.account_folders(alice);
    let listed = picker.rows.iter().filter(|row| row.id.is_some()).count();
    assert_eq!(listed, folders.len(), "every folder once, no recent ones");
    // A run has no source folder, so every folder that holds mail can be picked.
    for row in picker.rows.iter().filter(|row| row.id.is_some()) {
        let folder = folders
            .iter()
            .find(|folder| Some(folder.id) == row.id)
            .unwrap();
        assert_eq!(row.enabled, folder.selectable, "{}", row.label);
    }
}

#[test]
fn a_run_sends_the_rules_switched_on_and_waits_for_nothing() {
    let mut session = alice_session();
    let first = open_in(&mut session);
    let alice = first.account.unwrap();
    let inbox = alice_inbox(&session);
    let on: Vec<RuleId> = first
        .rows
        .iter()
        .filter(|row| row.enabled)
        .map(|row| row.id)
        .collect();
    session.apply(rules(RulesAction::Run { dialog: first.id }));
    let picker = session.state.snapshot(0, &base()).picker.unwrap();

    let out = session.apply(Intent::AnswerPicker {
        id: picker.id,
        folder: Some(inbox),
    });

    assert!(sent(
        &out,
        UiCommand::RunMessageRules {
            account: alice,
            folder: inbox,
            rule_ids: Some(on),
        }
    ));
    assert!(session.state.snapshot(0, &base()).picker.is_none());
    // Nothing on screen waits: the dialog is as it was, and usable.
    assert_eq!(shown(&session).rows, first.rows);
}

#[test]
fn a_run_answered_after_every_rule_went_off_sends_nothing() {
    let mut session = alice_session();
    let first = open_in(&mut session);
    let inbox = alice_inbox(&session);
    session.apply(rules(RulesAction::Run { dialog: first.id }));
    let picker = session.state.snapshot(0, &base()).picker.unwrap();
    for row in first.rows.iter().filter(|row| row.enabled) {
        session.apply(rules(RulesAction::SetEnabled {
            dialog: first.id,
            rule: row.id,
            enabled: false,
        }));
    }

    let out = session.apply(Intent::AnswerPicker {
        id: picker.id,
        folder: Some(inbox),
    });

    assert!(
        !out.commands
            .iter()
            .any(|command| matches!(command, UiCommand::RunMessageRules { .. })),
        "no run of no rules"
    );
}

#[test]
fn run_with_every_rule_switched_off_opens_nothing() {
    let mut session = alice_session();
    let first = open_in(&mut session);
    for row in first.rows.iter().filter(|row| row.enabled) {
        session.apply(rules(RulesAction::SetEnabled {
            dialog: first.id,
            rule: row.id,
            enabled: false,
        }));
    }
    session.answer();
    assert!(!shown(&session).toolbar.can_run);

    session.apply(rules(RulesAction::Run { dialog: first.id }));
    assert!(session.state.snapshot(0, &base()).picker.is_none());
}

#[test]
fn a_run_from_everything_takes_the_moved_message_out_of_the_merged_list() {
    // Everything is the view the app starts on.
    let fixture = MockFixture::standard(base());
    let inbox = inbox_of(&fixture, 0).id;
    let mut session = Session::new(fixture, ViewKey::Everything);
    for event in session.engine.startup_events() {
        let out = session.state.apply_event(event, &base());
        session.unsent.extend(out.commands);
    }
    session.answer();
    let invoice = session
        .ids()
        .into_iter()
        .find(|id| {
            session
                .state
                .list
                .find(*id)
                .is_some_and(|envelope| envelope.subject == "Invoice #1042 attached")
        })
        .expect("the demo invoice in Everything");
    session.apply(Intent::Select {
        ids: vec![invoice],
        mode: SelectMode::Replace,
    });
    session.answer();
    assert_eq!(session.state.open_id(), Some(invoice));
    let before = session.ids().len();
    let first = open_in(&mut session);
    session.apply(rules(RulesAction::Run { dialog: first.id }));
    let picker = session.state.snapshot(0, &base()).picker.unwrap();

    session.apply(Intent::AnswerPicker {
        id: picker.id,
        folder: Some(inbox),
    });
    session.answer();

    assert!(
        !session.ids().contains(&invoice),
        "the moved message left the merged list"
    );
    assert_eq!(session.ids().len(), before - 1);
    assert_ne!(
        session.state.open_id(),
        Some(invoice),
        "the reader does not keep it"
    );
    assert_eq!(session.state.view, ViewKey::Everything);
}

#[test]
fn a_run_over_the_folder_on_screen_takes_the_moved_message_out_and_the_reader_follows() {
    let mut session = alice_session();
    let invoice = session
        .ids()
        .into_iter()
        .find(|id| {
            session
                .state
                .list
                .find(*id)
                .is_some_and(|envelope| envelope.subject == "Invoice #1042 attached")
        })
        .expect("the demo invoice in Alice's inbox");
    session.apply(Intent::Select {
        ids: vec![invoice],
        mode: SelectMode::Replace,
    });
    session.answer();
    assert_eq!(session.state.open_id(), Some(invoice));
    let before = session.ids().len();
    let first = open_in(&mut session);
    session.apply(rules(RulesAction::Run { dialog: first.id }));
    let picker = session.state.snapshot(0, &base()).picker.unwrap();
    let inbox = alice_inbox(&session);

    session.apply(Intent::AnswerPicker {
        id: picker.id,
        folder: Some(inbox),
    });
    session.answer();

    assert!(
        !session.ids().contains(&invoice),
        "the moved message left the list"
    );
    assert_eq!(session.ids().len(), before - 1);
    assert!(!session.selected().contains(&invoice));
    assert_ne!(
        session.state.open_id(),
        Some(invoice),
        "the reader does not keep it"
    );
    assert_eq!(
        session.selected(),
        [session.row(0)],
        "as GNOME: the first row"
    );
    assert!(!subjects(&session).contains(&"Invoice #1042 attached".to_string()));
    let alert = session
        .ids()
        .into_iter()
        .filter_map(|id| session.state.list.find(id))
        .find(|envelope| envelope.subject == "Security alert: new sign-in")
        .expect("the alert stays");
    assert!(alert.flagged, "the alert is starred");
}

#[test]
fn in_conversation_mode_a_run_also_takes_the_moved_message_out() {
    let mut session = alice_session();
    session.apply(Intent::SetConversationMode { enabled: true });
    session.answer();
    let invoice_listed = |session: &Session| {
        subjects(session)
            .iter()
            .any(|s| s == "Invoice #1042 attached")
    };
    assert!(invoice_listed(&session));
    let first = open_in(&mut session);
    session.apply(rules(RulesAction::Run { dialog: first.id }));
    let picker = session.state.snapshot(0, &base()).picker.unwrap();
    let inbox = alice_inbox(&session);

    session.apply(Intent::AnswerPicker {
        id: picker.id,
        folder: Some(inbox),
    });
    session.answer();

    assert!(!invoice_listed(&session));
}

#[test]
fn a_run_over_another_folder_leaves_the_list_on_screen_alone() {
    let mut session = alice_session();
    let before = session.ids();
    let first = open_in(&mut session);
    let work = FolderId(401);
    session.apply(rules(RulesAction::Run { dialog: first.id }));
    let picker = session.state.snapshot(0, &base()).picker.unwrap();

    session.apply(Intent::AnswerPicker {
        id: picker.id,
        folder: Some(work),
    });
    session.answer();

    assert_eq!(session.ids(), before);
}

#[test]
fn a_run_while_a_delete_waits_keeps_the_deleted_row_hidden_and_undo_still_works() {
    let mut session = alice_session();
    let alert = session
        .ids()
        .into_iter()
        .find(|id| {
            session
                .state
                .list
                .find(*id)
                .is_some_and(|envelope| envelope.subject == "Security alert: new sign-in")
        })
        .unwrap();
    session.apply(Intent::Select {
        ids: vec![alert],
        mode: SelectMode::Replace,
    });
    session.answer();
    session.apply(Intent::Delete);
    let delete = std::mem::take(&mut session.unsent);
    assert!(!session.ids().contains(&alert));

    // The run reaches the engine before the delete does.
    let first = open_in(&mut session);
    session.apply(rules(RulesAction::Run { dialog: first.id }));
    let picker = session.state.snapshot(0, &base()).picker.unwrap();
    let inbox = alice_inbox(&session);
    session.apply(Intent::AnswerPicker {
        id: picker.id,
        folder: Some(inbox),
    });
    session.answer();
    assert!(
        !session.ids().contains(&alert),
        "the list sent again does not bring it back"
    );

    session.unsent.extend(delete);
    session.answer();
    assert!(!session.ids().contains(&alert));
    session.apply(Intent::Undo);
    session.answer();
    assert!(session.ids().contains(&alert), "Undo brings it back");
}

#[test]
fn an_account_removed_under_the_dialog_takes_its_question_and_its_run_picker() {
    let mut session = alice_session();
    let first = open_in(&mut session);
    let alice = first.account.unwrap();
    let inbox = alice_inbox(&session);
    session.apply(rules(RulesAction::Delete {
        dialog: first.id,
        rule: first.rows[0].id,
    }));
    session.apply(rules(RulesAction::Run { dialog: first.id }));
    let picker = session.state.snapshot(0, &base()).picker.unwrap();

    session
        .state
        .apply_event(SyncEvent::AccountRemoved(alice), &base());

    let now = shown(&session);
    assert_ne!(now.account, Some(alice));
    assert!(now.question.is_none());
    let late = session.state.apply_intent(
        Intent::AnswerPicker {
            id: picker.id,
            folder: Some(inbox),
        },
        &base(),
    );
    assert!(matches!(late, Err(IntentError::UnknownFolder)));
}
