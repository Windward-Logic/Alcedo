//! The rule editor (5.13): Add, Edit and "Create Rule…", every validation
//! message, Save checked again in Rust, an edit keeping its place, the
//! rule-folder picker, and the places it meets the rest (an account removed,
//! a folder gone, a reorder from the engine, Everything).

use alcedo_core::{
    FolderId, MessageRule, RuleAction, RuleCondition, RuleField, RuleId, RuleOp, SyncEvent,
    UiCommand,
};

use super::super::session::{Session, select_rows};
use super::*;
use crate::contract::{
    RuleActionChoice, RuleEditorChange, RuleEditorDto, RuleFieldChoice, RuleMatchChoice,
    RuleOpChoice, SelectMode,
};

fn editor_of(session: &Session) -> Option<RuleEditorDto> {
    session
        .state
        .snapshot(0, &base())
        .rules
        .editor
        .map(|editor| *editor)
}

fn editor(session: &Session) -> RuleEditorDto {
    editor_of(session).expect("the editor is open")
}

fn change(session: &mut Session, change: RuleEditorChange) {
    let id = editor(session).id;
    session.apply(rules(RulesAction::EditRule { editor: id, change }));
}

fn save(session: &mut Session) -> Outcome {
    let id = editor(session).id;
    session.apply(rules(RulesAction::SaveRule { editor: id }))
}

/// Alice's folder whose server path is `path`.
fn folder_at(session: &Session, path: &str) -> FolderId {
    let alice = session.state.accounts[0].id;
    session
        .state
        .account_folders(alice)
        .iter()
        .find(|folder| folder.imap_name == path)
        .expect("a demo folder")
        .id
}

/// Choose `folder` for action row `row` through the picker.
fn choose_folder(session: &mut Session, row: u32, folder: FolderId) {
    let id = editor(session).id;
    session.apply(rules(RulesAction::ChooseRuleFolder {
        editor: id,
        action: row,
    }));
    let picker = session.state.picker_dto().expect("the folder picker");
    session.apply(Intent::AnswerPicker {
        id: picker.id,
        folder: Some(folder),
    });
}

/// Add Rule in the open dialog.
fn add(session: &mut Session) -> RuleEditorDto {
    let dialog = open_in(session);
    session.apply(rules(RulesAction::Add { dialog: dialog.id }));
    editor(session)
}

/// Whether "Create Rule…" can run now (its menu entries and palette row).
fn create_rule_enabled(session: &Session) -> bool {
    let action = crate::actions::find("win.mail-create-rule").expect("the action");
    (action.enabled_when)(&crate::state::selecting::action_context(&session.state))
}

fn upserts(out: &Outcome) -> Vec<MessageRule> {
    out.commands
        .iter()
        .filter_map(|command| match command {
            UiCommand::UpsertMessageRule(rule) => Some(rule.clone()),
            _ => None,
        })
        .collect()
}

/// A valid rule's fields typed into the open editor: a name, `From contains
/// x`, and the action row made Star.
fn fill_valid(session: &mut Session) {
    change(
        session,
        RuleEditorChange::Name {
            value: "Newsletters".into(),
        },
    );
    change(
        session,
        RuleEditorChange::ConditionValue {
            index: 0,
            value: "newsletter@example.com".into(),
        },
    );
    change(
        session,
        RuleEditorChange::ActionKind {
            index: 0,
            kind: RuleActionChoice::Star,
        },
    );
}

/// The one demo message in Alice's inbox from `sender`.
fn message_from(session: &Session, sender: &str) -> alcedo_core::MessageId {
    session
        .ids()
        .into_iter()
        .find(|id| {
            session
                .state
                .list
                .find(*id)
                .and_then(|envelope| envelope.from.first())
                .is_some_and(|from| from.email == sender)
        })
        .expect("a demo message from that sender")
}

#[test]
fn add_rule_opens_a_blank_new_rule_with_one_row_of_each_and_save_off() {
    let mut session = alice_session();
    let shown = add(&mut session);

    assert_eq!(shown.title, "New Rule");
    assert_eq!(shown.account, "alice@gmail.com");
    assert_eq!(shown.name, "");
    assert_eq!(shown.match_mode, RuleMatchChoice::All);
    assert_eq!(shown.conditions.len(), 1);
    let condition = &shown.conditions[0];
    assert_eq!(
        (condition.field, condition.op, condition.value.as_str()),
        (RuleFieldChoice::From, RuleOpChoice::Contains, "")
    );
    assert!(condition.shows_value);
    assert_eq!(shown.actions.len(), 1);
    assert_eq!(shown.actions[0].kind, RuleActionChoice::MoveToFolder);
    assert_eq!(shown.actions[0].folder.as_deref(), Some("Choose folder…"));
    assert!(!shown.stop_after);
    assert_eq!(
        shown.also_apply, None,
        "only a rule from a message offers it"
    );
    assert!(!shown.can_save);
    assert_eq!(shown.problem.as_deref(), Some("Enter a name."));
    // The dialog stays open under it.
    assert!(dialog(&session.state).is_some());
    // The choices in GNOME's order and words.
    let fields: Vec<&str> = shown
        .field_options
        .iter()
        .map(|option| option.label.as_str())
        .collect();
    assert_eq!(
        fields,
        ["From", "To", "Cc", "Recipient", "Subject", "Has attachment"]
    );
    assert_eq!(shown.action_options.len(), 7);
    assert_eq!(shown.action_options[6].label, "Move to Trash");
}

#[test]
fn each_validation_message_shows_while_save_is_off_and_when_save_is_pressed() {
    let mut session = alice_session();
    add(&mut session);
    let refusal = |session: &mut Session, words: &str| {
        let shown = editor(session);
        assert!(!shown.can_save, "{words}");
        assert_eq!(shown.problem.as_deref(), Some(words));
        let before = shown.toast.as_ref().map_or(0, |toast| toast.number);
        let out = save(session);
        assert!(upserts(&out).is_empty(), "{words}: nothing is sent");
        let toast = editor(session).toast.expect("the refusal is shown");
        assert_eq!(toast.text, words);
        assert_eq!(toast.number, before + 1, "the same words show again");
    };

    refusal(&mut session, "Enter a name.");
    // A name of spaces is no name.
    change(&mut session, RuleEditorChange::Name { value: "  ".into() });
    refusal(&mut session, "Enter a name.");
    change(
        &mut session,
        RuleEditorChange::Name {
            value: "Newsletters".into(),
        },
    );
    // A condition with no value.
    refusal(&mut session, "Add a condition.");
    // No condition at all.
    change(&mut session, RuleEditorChange::RemoveCondition { index: 0 });
    assert!(editor(&session).conditions.is_empty());
    refusal(&mut session, "Add a condition.");
    // "Has attachment" needs no value.
    change(&mut session, RuleEditorChange::AddCondition);
    change(
        &mut session,
        RuleEditorChange::ConditionField {
            index: 0,
            field: RuleFieldChoice::HasAttachment,
        },
    );
    assert!(!editor(&session).conditions[0].shows_value);
    // The action row's Move has no folder yet.
    refusal(&mut session, "Choose a folder.");
    // No action at all.
    change(&mut session, RuleEditorChange::RemoveAction { index: 0 });
    refusal(&mut session, "Add an action.");
    change(&mut session, RuleEditorChange::AddAction);
    change(
        &mut session,
        RuleEditorChange::ActionKind {
            index: 0,
            kind: RuleActionChoice::MarkRead,
        },
    );
    let shown = editor(&session);
    assert!(shown.can_save);
    assert_eq!(shown.problem, None);
}

#[test]
fn a_new_rule_with_two_conditions_and_a_move_is_saved_last_and_listed() {
    let mut session = alice_session();
    let alice = session.state.accounts[0].id;
    let inbox = alice_inbox(&session);
    session.state.settings.recent_move_folders = vec![inbox];
    add(&mut session);
    change(
        &mut session,
        RuleEditorChange::Name {
            value: "Newsletters".into(),
        },
    );
    change(
        &mut session,
        RuleEditorChange::MatchMode {
            mode: RuleMatchChoice::Any,
        },
    );
    change(
        &mut session,
        RuleEditorChange::ConditionValue {
            index: 0,
            value: "newsletter@example.com".into(),
        },
    );
    change(&mut session, RuleEditorChange::AddCondition);
    change(
        &mut session,
        RuleEditorChange::ConditionField {
            index: 1,
            field: RuleFieldChoice::Subject,
        },
    );
    change(
        &mut session,
        RuleEditorChange::ConditionOp {
            index: 1,
            op: RuleOpChoice::StartsWith,
        },
    );
    change(
        &mut session,
        RuleEditorChange::ConditionValue {
            index: 1,
            value: "Weekly".into(),
        },
    );
    assert_eq!(
        editor(&session).problem.as_deref(),
        Some("Choose a folder.")
    );

    // The folder picker: Move's words, Alice's folders only, no recent ones.
    let id = editor(&session).id;
    session.apply(rules(RulesAction::ChooseRuleFolder {
        editor: id,
        action: 0,
    }));
    let picker = session.state.picker_dto().expect("the folder picker");
    assert_eq!(
        (picker.title.as_str(), picker.accept_label.as_str()),
        ("Move to Folder", "Move")
    );
    let alices: Vec<FolderId> = session
        .state
        .account_folders(alice)
        .iter()
        .map(|folder| folder.id)
        .collect();
    let listed: Vec<FolderId> = picker.rows.iter().filter_map(|row| row.id).collect();
    assert_eq!(
        listed.len(),
        alices.len(),
        "every folder once, no recent ones"
    );
    assert!(listed.iter().all(|id| alices.contains(id)));
    let work = folder_at(&session, "Projects/Work");
    session.apply(Intent::AnswerPicker {
        id: picker.id,
        folder: Some(work),
    });
    let shown = editor(&session);
    assert_eq!(shown.actions[0].folder.as_deref(), Some("Work"));
    assert!(shown.can_save);

    let out = save(&mut session);
    let saved = upserts(&out);
    assert_eq!(saved.len(), 1);
    let rule = &saved[0];
    assert_eq!(rule.account_id, alice);
    assert_eq!(rule.position, -1, "a new rule goes last");
    assert!(rule.enabled);
    assert_eq!(rule.match_mode, alcedo_core::RuleMatchMode::Any);
    assert_eq!(
        rule.conditions,
        vec![
            RuleCondition {
                field: RuleField::From,
                op: RuleOp::Contains,
                value: "newsletter@example.com".into(),
            },
            RuleCondition {
                field: RuleField::Subject,
                op: RuleOp::StartsWith,
                value: "Weekly".into(),
            },
        ]
    );
    assert_eq!(rule.actions, vec![RuleAction::MoveToFolder(work)]);
    assert!(
        !out.commands
            .iter()
            .any(|command| matches!(command, UiCommand::RunMessageRules { .. })),
        "no run: not a rule from a message"
    );
    assert!(editor_of(&session).is_none(), "Save closes at once");

    session.answer();
    assert_eq!(
        names(&shown_dialog(&session)),
        [
            "Invoices",
            "Security alerts",
            "Keep attachments",
            "Newsletters"
        ]
    );
}

fn shown_dialog(session: &Session) -> RulesDialogDto {
    dialog(&session.state).expect("the dialog is open")
}

#[test]
fn edit_opens_the_rule_as_listed_and_keeps_its_place() {
    let mut session = alice_session();
    let alice = session.state.accounts[0].id;
    let first = open_in(&mut session);
    let alerts = row_named(&first, "Security alerts").id;
    session.apply(rules(RulesAction::Edit {
        dialog: first.id,
        rule: alerts,
    }));
    let shown = editor(&session);
    assert_eq!(shown.title, "Edit Rule");
    assert_eq!(shown.name, "Security alerts");
    assert_eq!(shown.conditions[0].field, RuleFieldChoice::Subject);
    assert_eq!(shown.conditions[0].value, "security alert");
    assert_eq!(shown.actions[0].kind, RuleActionChoice::Star);
    assert_eq!(shown.actions[0].folder, None);
    assert!(shown.can_save);

    change(
        &mut session,
        RuleEditorChange::Name {
            value: "Alerts".into(),
        },
    );
    let saved = upserts(&save(&mut session));
    assert_eq!(saved[0].id, alerts);
    assert_eq!(saved[0].position, 1, "the edit keeps its place");
    session.answer();
    assert_eq!(
        engine_names(&session, alice),
        ["Invoices", "Alerts", "Keep attachments"]
    );
    assert_eq!(
        names(&shown_dialog(&session)),
        ["Invoices", "Alerts", "Keep attachments"]
    );
}

/// Review finding: the switch copies the dialog's rule, so a switch flipped
/// before the engine answered an edit's Save sent the rule as it was before
/// the edit, and the engine stored that last.
#[test]
fn a_switch_flipped_before_the_engine_answers_an_edit_keeps_the_edit() {
    let mut session = alice_session();
    let alice = session.state.accounts[0].id;
    let first = open_in(&mut session);
    let alerts = row_named(&first, "Security alerts").id;
    session.apply(rules(RulesAction::Edit {
        dialog: first.id,
        rule: alerts,
    }));
    change(
        &mut session,
        RuleEditorChange::Name {
            value: "Alerts".into(),
        },
    );
    save(&mut session);

    let switched = upserts(&session.apply(rules(RulesAction::SetEnabled {
        dialog: first.id,
        rule: alerts,
        enabled: false,
    })));
    assert_eq!(
        switched[0].name, "Alerts",
        "the switch sends the saved edit"
    );
    session.answer();

    let held = session
        .engine
        .rules_held()
        .iter()
        .find(|rule| rule.id == alerts)
        .cloned()
        .expect("the rule is stored");
    assert_eq!(held.name, "Alerts");
    assert!(!held.enabled);
    assert_eq!(
        engine_names(&session, alice),
        ["Invoices", "Alerts", "Keep attachments"]
    );
}

#[test]
fn an_edit_saved_after_the_order_changed_keeps_the_place_it_has_now() {
    let mut session = alice_session();
    let alice = session.state.accounts[0].id;
    let first = open_in(&mut session);
    let keep = row_named(&first, "Keep attachments").id;
    session.apply(rules(RulesAction::Edit {
        dialog: first.id,
        rule: keep,
    }));
    // The engine's list changes under the editor: "Keep attachments" is first.
    let ids: Vec<RuleId> = [keep, first.rows[0].id, first.rows[1].id].into();
    session.unsent.push(UiCommand::ReorderMessageRules {
        account: alice,
        ids,
    });
    session.answer();
    change(
        &mut session,
        RuleEditorChange::Name {
            value: "Attachments".into(),
        },
    );

    let saved = upserts(&save(&mut session));
    assert_eq!(saved[0].position, 0, "not the place it had when opened");
    assert!(!saved[0].enabled, "its switch as listed");
    session.answer();
    assert_eq!(
        engine_names(&session, alice),
        ["Attachments", "Invoices", "Security alerts"]
    );
}

#[test]
fn a_row_keeps_its_folder_and_value_while_its_type_changes() {
    let mut session = alice_session();
    add(&mut session);
    let work = folder_at(&session, "Projects/Work");
    choose_folder(&mut session, 0, work);
    for kind in [RuleActionChoice::Star, RuleActionChoice::CopyToFolder] {
        change(
            &mut session,
            RuleEditorChange::ActionKind { index: 0, kind },
        );
    }
    let shown = editor(&session);
    assert_eq!(shown.actions[0].kind, RuleActionChoice::CopyToFolder);
    assert_eq!(shown.actions[0].folder.as_deref(), Some("Work"));

    change(
        &mut session,
        RuleEditorChange::ConditionValue {
            index: 0,
            value: "bob@example.com".into(),
        },
    );
    for field in [RuleFieldChoice::HasAttachment, RuleFieldChoice::To] {
        change(
            &mut session,
            RuleEditorChange::ConditionField { index: 0, field },
        );
    }
    let shown = editor(&session);
    assert_eq!(shown.conditions[0].value, "bob@example.com");
    assert!(shown.conditions[0].shows_value);
}

#[test]
fn rows_keep_their_keys_when_a_row_above_them_goes() {
    let mut session = alice_session();
    add(&mut session);
    change(&mut session, RuleEditorChange::AddCondition);
    let before = editor(&session).conditions;
    change(&mut session, RuleEditorChange::RemoveCondition { index: 0 });
    let after = editor(&session).conditions;
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].key, before[1].key);
}

#[test]
fn stop_after_and_cancel() {
    let mut session = alice_session();
    add(&mut session);
    fill_valid(&mut session);
    change(&mut session, RuleEditorChange::StopAfter { on: true });
    assert!(editor(&session).stop_after);
    let saved = upserts(&save(&mut session));
    assert!(saved[0].stop_processing);

    // Cancel sends nothing and keeps the dialog.
    add_again_and_cancel(&mut session);
}

fn add_again_and_cancel(session: &mut Session) {
    let dialog = shown_dialog(session);
    session.apply(rules(RulesAction::Add { dialog: dialog.id }));
    fill_valid(session);
    let id = editor(session).id;
    let out = session.apply(rules(RulesAction::CloseRule { editor: id }));
    assert!(out.commands.is_empty());
    assert!(editor_of(session).is_none());
    assert!(dialog_open(session));
}

fn dialog_open(session: &Session) -> bool {
    dialog(&session.state).is_some()
}

#[test]
fn create_rule_from_the_message_moves_it_when_also_apply_is_on() {
    let mut session = alice_session();
    let alice = session.state.accounts[0].id;
    let inbox = alice_inbox(&session);
    let deals = message_from(&session, "deals@newsletter.invalid");
    session.apply(Intent::Select {
        ids: vec![deals],
        mode: SelectMode::Replace,
    });
    session.answer();
    assert!(create_rule_enabled(&session));

    session.apply(Intent::RunAction {
        id: "win.mail-create-rule".into(),
    });
    let shown = editor(&session);
    assert!(dialog(&session.state).is_none(), "the editor alone");
    assert_eq!(shown.title, "New Rule");
    assert_eq!(shown.name, "Mail from Northwind Deals");
    assert_eq!(shown.conditions[0].field, RuleFieldChoice::From);
    assert_eq!(shown.conditions[0].op, RuleOpChoice::Is);
    assert_eq!(shown.conditions[0].value, "deals@newsletter.invalid");
    assert_eq!(shown.actions[0].folder.as_deref(), Some("Choose folder…"));
    assert!(shown.stop_after);
    assert_eq!(shown.also_apply, Some(false));
    assert_eq!(shown.problem.as_deref(), Some("Choose a folder."));

    let home = folder_at(&session, "Projects/Home");
    choose_folder(&mut session, 0, home);
    change(&mut session, RuleEditorChange::AlsoApply { on: true });
    let out = save(&mut session);
    let rule = upserts(&out).remove(0);
    assert!(sent_exactly(
        &out,
        vec![
            UiCommand::UpsertMessageRule(rule.clone()),
            UiCommand::RunMessageRules {
                account: alice,
                folder: inbox,
                rule_ids: Some(vec![rule.id]),
            },
        ]
    ));
    session.answer();
    assert!(!session.ids().contains(&deals), "the message moved");
    assert!(engine_names(&session, alice).contains(&"Mail from Northwind Deals".to_string()));
}

#[test]
fn create_rule_without_also_apply_sends_no_run() {
    let mut session = alice_session();
    let deals = message_from(&session, "deals@newsletter.invalid");
    session.apply(Intent::Select {
        ids: vec![deals],
        mode: SelectMode::Replace,
    });
    session.apply(rules(RulesAction::CreateFromMessage));
    let home = folder_at(&session, "Projects/Home");
    choose_folder(&mut session, 0, home);
    let out = save(&mut session);
    assert_eq!(out.commands.len(), 1);
    assert_eq!(upserts(&out).len(), 1);
    session.answer();
    assert!(session.ids().contains(&deals), "nothing ran");
}

#[test]
fn create_rule_needs_exactly_one_selected_message() {
    let mut session = alice_session();
    select_rows(&mut session, &[0, 1]);
    let refused = session
        .state
        .apply_intent(rules(RulesAction::CreateFromMessage), &base());
    assert!(matches!(refused, Err(IntentError::UnknownMessage)));
    assert!(editor_of(&session).is_none());
    assert!(!create_rule_enabled(&session));
}

#[test]
fn a_rule_from_a_message_in_everything_runs_on_the_messages_own_folder() {
    let fixture = MockFixture::standard(base());
    let mut session = Session::new(fixture, ViewKey::Everything);
    for event in session.engine.startup_events() {
        let out = session.state.apply_event(event, &base());
        session.unsent.extend(out.commands);
    }
    session.answer();
    let deals = message_from(&session, "deals@newsletter.invalid");
    let own_folder = session.state.list.find(deals).unwrap().folder_id;
    session.apply(Intent::Select {
        ids: vec![deals],
        mode: SelectMode::Replace,
    });
    session.apply(rules(RulesAction::CreateFromMessage));
    let home = folder_at(&session, "Projects/Home");
    choose_folder(&mut session, 0, home);
    change(&mut session, RuleEditorChange::AlsoApply { on: true });
    let out = save(&mut session);
    assert!(out.commands.iter().any(|command| matches!(
        command,
        UiCommand::RunMessageRules { folder, .. } if *folder == own_folder
    )));
    session.answer();
    assert!(!session.ids().contains(&deals), "it left the merged list");
}

#[test]
fn a_folder_of_another_account_or_one_that_holds_no_mail_is_refused() {
    let mut session = alice_session();
    add(&mut session);
    let id = editor(&session).id;
    session.apply(rules(RulesAction::ChooseRuleFolder {
        editor: id,
        action: 0,
    }));
    let picker = session.state.picker_dto().expect("the folder picker");
    let bobs_inbox = session.state.account_folders(session.state.accounts[1].id)[0].id;
    let refused = session.state.apply_intent(
        Intent::AnswerPicker {
            id: picker.id,
            folder: Some(bobs_inbox),
        },
        &base(),
    );
    assert!(matches!(refused, Err(IntentError::UnknownFolder)));

    session.apply(rules(RulesAction::ChooseRuleFolder {
        editor: id,
        action: 0,
    }));
    let picker = session.state.picker_dto().expect("the folder picker");
    let gmail = folder_at(&session, "[Gmail]");
    let refused = session.state.apply_intent(
        Intent::AnswerPicker {
            id: picker.id,
            folder: Some(gmail),
        },
        &base(),
    );
    assert!(matches!(refused, Err(IntentError::FolderNotAllowed)));
    assert_eq!(
        editor(&session).actions[0].folder.as_deref(),
        Some("Choose folder…")
    );
}

#[test]
fn only_move_and_copy_rows_open_the_folder_picker() {
    let mut session = alice_session();
    add(&mut session);
    change(
        &mut session,
        RuleEditorChange::ActionKind {
            index: 0,
            kind: RuleActionChoice::Star,
        },
    );
    let id = editor(&session).id;
    let refused = session.state.apply_intent(
        rules(RulesAction::ChooseRuleFolder {
            editor: id,
            action: 0,
        }),
        &base(),
    );
    assert!(matches!(refused, Err(IntentError::UnknownAction)));
    assert!(session.state.picker_dto().is_none());
}

#[test]
fn a_stale_editor_a_missing_row_and_overlong_text_are_refused() {
    let mut session = alice_session();
    let shown = add(&mut session);
    let refuse = |session: &mut Session, action: RulesAction| {
        session
            .state
            .apply_intent(rules(action), &base())
            .unwrap_err()
    };
    assert_eq!(
        refuse(
            &mut session,
            RulesAction::SaveRule {
                editor: shown.id + 1
            }
        ),
        IntentError::NoRulesDialog
    );
    assert_eq!(
        refuse(
            &mut session,
            RulesAction::EditRule {
                editor: shown.id,
                change: RuleEditorChange::RemoveCondition { index: 5 },
            }
        ),
        IntentError::UnknownRule
    );
    assert_eq!(
        refuse(
            &mut session,
            RulesAction::EditRule {
                editor: shown.id,
                change: RuleEditorChange::Name {
                    value: "x".repeat(1001),
                },
            }
        ),
        IntentError::QueryTooLong
    );
    assert_eq!(
        refuse(
            &mut session,
            RulesAction::EditRule {
                editor: shown.id,
                change: RuleEditorChange::AlsoApply { on: true },
            }
        ),
        IntentError::UnknownAction,
        "only a rule from a message offers it"
    );
    assert_eq!(editor(&session).conditions.len(), 1);
    assert_eq!(editor(&session).name, "");
}

#[test]
fn a_folder_that_goes_away_shows_as_missing() {
    let mut session = alice_session();
    let alice = session.state.accounts[0].id;
    add(&mut session);
    let work = folder_at(&session, "Projects/Work");
    choose_folder(&mut session, 0, work);
    let folders: Vec<_> = session
        .state
        .account_folders(alice)
        .iter()
        .filter(|folder| folder.id != work)
        .cloned()
        .collect();
    session.state.apply_event(
        SyncEvent::FoldersUpdated {
            account: alice,
            folders,
        },
        &base(),
    );
    assert_eq!(
        editor(&session).actions[0].folder.as_deref(),
        Some("Missing folder")
    );
}

#[test]
fn the_editor_closes_with_its_account() {
    let mut session = alice_session();
    let alice = session.state.accounts[0].id;
    add(&mut session);
    session
        .state
        .apply_event(SyncEvent::AccountRemoved(alice), &base());
    assert!(editor_of(&session).is_none());
}

#[test]
fn another_accounts_removal_leaves_the_editor_alone() {
    let mut session = alice_session();
    let bob = session.state.accounts[1].id;
    add(&mut session);
    session
        .state
        .apply_event(SyncEvent::AccountRemoved(bob), &base());
    assert!(editor_of(&session).is_some());
}

#[test]
fn a_rule_deleted_under_its_editor_is_saved_again_at_its_old_place_as_in_gnome() {
    let mut session = alice_session();
    let alice = session.state.accounts[0].id;
    let first = open_in(&mut session);
    let alerts = row_named(&first, "Security alerts").id;
    session.apply(rules(RulesAction::Edit {
        dialog: first.id,
        rule: alerts,
    }));
    // The engine's list loses the rule while the editor is open.
    session
        .unsent
        .push(UiCommand::DeleteMessageRule { id: alerts });
    session.answer();
    assert_eq!(
        engine_names(&session, alice),
        ["Invoices", "Keep attachments"]
    );
    assert!(editor_of(&session).is_some(), "the editor stays open");

    let saved = upserts(&save(&mut session));
    assert_eq!(saved[0].id, alerts);
    assert_eq!(saved[0].position, 1, "the place it was opened at");
    session.answer();
    assert_eq!(
        engine_names(&session, alice),
        ["Invoices", "Security alerts", "Keep attachments"]
    );
}
