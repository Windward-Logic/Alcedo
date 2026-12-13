//! The rules' seam (5.4a): the Rules dialog opens on GNOME's account and
//! closes, the engine's `RulesUpdated` is kept per account and forgotten with
//! the account, the two new picker modes are refused until built, and every
//! other action is refused as such. 5.12 to 5.14 grow this file.

use alcedo_core::{AccountId, MessageRule, RuleId, ServerRulesStatus};

use super::*;
use crate::contract::{PickerMode, RulesAction, RulesDialogDto};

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
fn rules_actions_not_built_yet_are_refused_as_such() {
    let (_, mut state, _) = inbox_state();
    let shown = open(&mut state, None);
    let rule = RuleId(uuid::Uuid::from_u128(7));
    for action in [
        RulesAction::Add { dialog: shown.id },
        RulesAction::SetEnabled {
            dialog: shown.id,
            rule,
            enabled: false,
        },
        RulesAction::Run { dialog: shown.id },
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
fn the_rules_picker_modes_are_refused_until_built() {
    let (fixture, mut state, _) = inbox_state();
    for mode in [
        PickerMode::RunRules,
        PickerMode::RuleFolder {
            account: fixture.accounts[0].id,
        },
    ] {
        let refused = state.apply_intent(Intent::OpenFolderPicker { mode }, &base());
        assert!(
            matches!(refused, Err(IntentError::NotYet { .. })),
            "{mode:?}"
        );
    }
    assert!(state.picker_dto().is_none());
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
