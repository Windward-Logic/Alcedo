//! GNOME's rule editor (`alcedo-ui` `rule_editor.rs`), opened by "Add Rule"
//! and "Edit" over the Rules dialog, or on its own by "Create Rule…" on the
//! one selected message.
//!
//! - The editor holds what it shows: the name, Match, the condition rows and
//!   the action rows. An action row keeps its folder while its type changes,
//!   and a condition keeps its operator and value under "Has attachment", as
//!   GNOME's rows do. A rule with no condition or no action opens with one
//!   blank row of each.
//! - Save is on while `validate_rule` passes, and Save runs it again: a
//!   refusal shows its words in the editor's toast. The engine never runs it.
//! - Save sends `UpsertMessageRule` and closes at once; nothing waits (the
//!   engine may never answer). An edit keeps the rule's place and its switch
//!   as the dialog shows them then. "Also apply to messages in this folder"
//!   (a rule from a message only) then sends `RunMessageRules` for that rule
//!   on the message's own folder.
//! - A folder button opens the folder picker in `RuleFolder` mode over the
//!   rule's account only, with no recent folders; the answer goes to the row
//!   that asked.
//!
//! Logs name editors, counts and folder ids, never a rule's name or values.

use alcedo_core::{
    AccountId, FolderId, MessageRule, RuleAction, RuleCondition, RuleField, RuleId, RuleMatchMode,
    RuleOp, UiCommand, folder_display_name, validate_rule,
};
use alcedo_i18n::tr;
use chrono::{DateTime, Utc};

use super::super::{AppState, IntentError, Outcome, overlays};
use crate::contract::{
    DialogToastDto, PickerMode, RuleActionChoice, RuleActionOptionDto, RuleActionRowDto,
    RuleConditionRowDto, RuleEditorChange, RuleEditorDto, RuleEditorLabelsDto, RuleFieldChoice,
    RuleFieldOptionDto, RuleMatchChoice, RuleMatchOptionDto, RuleOpChoice, RuleOpOptionDto,
};
use crate::rule_editor_rules::{
    action_labels, field_labels, new_rule_for_account, op_labels, rule_from_message,
};

/// The longest rule name or condition value taken from the page, in
/// characters: far longer than any address or subject words.
pub(super) const MAX_TEXT_CHARS: usize = 1000;

#[derive(Debug)]
pub(in crate::state) struct Editor {
    id: u32,
    /// The rule as it was opened: its id, account, place, switch, where it
    /// runs and when it was made.
    opened: MessageRule,
    is_new: bool,
    name: String,
    match_mode: RuleMatchMode,
    conditions: Vec<ConditionRow>,
    actions: Vec<ActionRow>,
    stop_after: bool,
    /// For a rule from a message: the message's folder, and the switch.
    also_apply: Option<AlsoApply>,
    /// The action row (by key) the rule-folder picker is open for.
    picking: Option<u32>,
    last_key: u32,
    toast: Option<DialogToastDto>,
}

#[derive(Debug)]
struct ConditionRow {
    key: u32,
    condition: RuleCondition,
}

#[derive(Debug)]
struct ActionRow {
    key: u32,
    kind: RuleActionChoice,
    /// Kept while the type changes, as GNOME's row keeps it; `FolderId(0)`
    /// until one is chosen.
    folder: FolderId,
}

#[derive(Debug, Clone, Copy)]
struct AlsoApply {
    folder: FolderId,
    on: bool,
}

impl Editor {
    fn new(id: u32, rule: MessageRule, is_new: bool, also_apply: Option<FolderId>) -> Self {
        let mut editor = Self {
            id,
            is_new,
            name: rule.name.clone(),
            match_mode: rule.match_mode,
            conditions: Vec::new(),
            actions: Vec::new(),
            stop_after: rule.stop_processing,
            also_apply: also_apply.map(|folder| AlsoApply { folder, on: false }),
            picking: None,
            last_key: 0,
            toast: None,
            opened: rule,
        };
        for condition in editor.opened.conditions.clone() {
            editor.push_condition(condition);
        }
        if editor.conditions.is_empty() {
            editor.push_condition(blank_condition());
        }
        for action in editor.opened.actions.clone() {
            editor.push_action(&action);
        }
        if editor.actions.is_empty() {
            editor.push_action(&RuleAction::MoveToFolder(FolderId(0)));
        }
        editor
    }

    fn next_key(&mut self) -> u32 {
        self.last_key = self.last_key.wrapping_add(1);
        self.last_key
    }

    fn push_condition(&mut self, condition: RuleCondition) {
        let key = self.next_key();
        self.conditions.push(ConditionRow { key, condition });
    }

    fn push_action(&mut self, action: &RuleAction) {
        let key = self.next_key();
        let folder = match action {
            RuleAction::MoveToFolder(id) | RuleAction::CopyToFolder(id) => *id,
            _ => FolderId(0),
        };
        self.actions.push(ActionRow {
            key,
            kind: RuleActionChoice::of(action),
            folder,
        });
    }

    /// The rule as the editor holds it, on `base` (the rule as listed now,
    /// else as opened) for its place, switch and where it runs.
    fn draft(&self, base: &MessageRule, now: DateTime<Utc>) -> MessageRule {
        MessageRule {
            id: self.opened.id,
            account_id: self.opened.account_id,
            name: self.name.clone(),
            enabled: base.enabled,
            position: base.position,
            match_mode: self.match_mode,
            stop_processing: self.stop_after,
            conditions: self
                .conditions
                .iter()
                .map(|row| row.condition.clone())
                .collect(),
            actions: self
                .actions
                .iter()
                .map(|row| row.kind.with_folder(row.folder))
                .collect(),
            execution: base.execution,
            created_at: self.opened.created_at,
            updated_at: now,
        }
    }

    /// `validate_rule` on what the editor holds.
    fn problem(&self) -> Option<&'static str> {
        validate_rule(&self.draft(&self.opened, self.opened.updated_at)).err()
    }
}

fn blank_condition() -> RuleCondition {
    RuleCondition {
        field: RuleField::From,
        op: RuleOp::Contains,
        value: String::new(),
    }
}

/// Open an editor, in place of any open one.
fn open(state: &mut AppState, rule: MessageRule, is_new: bool, also_apply: Option<FolderId>) {
    let rules = &mut state.rules;
    rules.last_editor = rules.last_editor.wrapping_add(1);
    let id = rules.last_editor;
    tracing::info!(
        editor = id,
        is_new,
        from_message = also_apply.is_some(),
        "rule editor opened"
    );
    rules.editor = Some(Editor::new(id, rule, is_new, also_apply));
}

/// "Add Rule": a blank rule of the dialog's account.
pub(super) fn open_new(state: &mut AppState, account: AccountId, now: DateTime<Utc>) {
    let id = RuleId(uuid::Uuid::new_v4());
    open(state, new_rule_for_account(account, id, now), true, None);
}

/// "Edit": the rule as the dialog lists it.
pub(super) fn open_existing(state: &mut AppState, rule: MessageRule) {
    open(state, rule, false, None);
}

/// "Create Rule…": on the one selected message, with "also apply" offered
/// for its folder.
pub(super) fn open_from_message(
    state: &mut AppState,
    now: DateTime<Utc>,
) -> Result<(), IntentError> {
    let selected = state.selected_rows();
    let [envelope] = selected.as_slice() else {
        return Err(IntentError::UnknownMessage);
    };
    let folder = envelope.folder_id;
    let rule = rule_from_message(envelope, RuleId(uuid::Uuid::new_v4()), now);
    open(state, rule, true, Some(folder));
    Ok(())
}

/// The open editor numbered `editor`; a stale number is refused.
fn editor_mut(state: &mut AppState, editor: u32) -> Result<&mut Editor, IntentError> {
    state
        .rules
        .editor
        .as_mut()
        .filter(|open| open.id == editor)
        .ok_or(IntentError::NoRulesDialog)
}

fn checked_text(value: String) -> Result<String, IntentError> {
    if value.chars().count() > MAX_TEXT_CHARS {
        return Err(IntentError::QueryTooLong);
    }
    Ok(value)
}

/// One change typed or chosen in the editor. A row index the editor does not
/// have is a stale screen.
pub(super) fn edit(
    state: &mut AppState,
    editor: u32,
    change: RuleEditorChange,
) -> Result<(), IntentError> {
    let open = editor_mut(state, editor)?;
    match change {
        RuleEditorChange::Name { value } => open.name = checked_text(value)?,
        RuleEditorChange::MatchMode { mode } => open.match_mode = mode.into(),
        RuleEditorChange::AddCondition => open.push_condition(blank_condition()),
        RuleEditorChange::RemoveCondition { index } => {
            condition_at(open, index)?;
            open.conditions.remove(index as usize);
        }
        RuleEditorChange::ConditionField { index, field } => {
            condition_at(open, index)?.field = field.into();
        }
        RuleEditorChange::ConditionOp { index, op } => condition_at(open, index)?.op = op.into(),
        RuleEditorChange::ConditionValue { index, value } => {
            let value = checked_text(value)?;
            condition_at(open, index)?.value = value;
        }
        RuleEditorChange::AddAction => open.push_action(&RuleAction::MoveToFolder(FolderId(0))),
        RuleEditorChange::RemoveAction { index } => {
            action_at(open, index)?;
            open.actions.remove(index as usize);
        }
        RuleEditorChange::ActionKind { index, kind } => action_at(open, index)?.kind = kind,
        RuleEditorChange::StopAfter { on } => open.stop_after = on,
        RuleEditorChange::AlsoApply { on } => match open.also_apply.as_mut() {
            Some(also) => also.on = on,
            None => return Err(IntentError::UnknownAction),
        },
    }
    Ok(())
}

fn condition_at(open: &mut Editor, index: u32) -> Result<&mut RuleCondition, IntentError> {
    open.conditions
        .get_mut(index as usize)
        .map(|row| &mut row.condition)
        .ok_or(IntentError::UnknownRule)
}

fn action_at(open: &mut Editor, index: u32) -> Result<&mut ActionRow, IntentError> {
    open.actions
        .get_mut(index as usize)
        .ok_or(IntentError::UnknownRule)
}

/// The folder button of action row `index`: the picker over the rule's
/// account, for that row.
pub(super) fn choose_folder(
    state: &mut AppState,
    editor: u32,
    index: u32,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let open = editor_mut(state, editor)?;
    let row = action_at(open, index)?;
    if !row.kind.takes_folder() {
        return Err(IntentError::UnknownAction);
    }
    let key = row.key;
    open.picking = Some(key);
    let account = open.opened.account_id;
    tracing::info!(editor, "rule editor: choosing a folder");
    overlays::open_account_picker(state, PickerMode::RuleFolder { account }, account, out);
    Ok(())
}

/// A folder chosen in the `RuleFolder` picker: it goes to the row that asked,
/// when it is one of the rule's account's folders that can hold mail.
pub(super) fn folder_chosen(
    state: &mut AppState,
    account: AccountId,
    folder: FolderId,
) -> Result<(), IntentError> {
    let chosen = state
        .folder(folder)
        .filter(|known| known.account_id == account)
        .ok_or(IntentError::UnknownFolder)?;
    if !chosen.selectable {
        return Err(IntentError::FolderNotAllowed);
    }
    let Some(open) = state
        .rules
        .editor
        .as_mut()
        .filter(|open| open.opened.account_id == account)
    else {
        return Ok(());
    };
    let Some(key) = open.picking.take() else {
        return Ok(());
    };
    if let Some(row) = open.actions.iter_mut().find(|row| row.key == key) {
        row.folder = folder;
        tracing::info!(
            editor = open.id,
            folder = folder.0,
            "rule editor: folder chosen"
        );
    }
    Ok(())
}

/// Save: `validate_rule` again (a refusal shows in the editor), then the
/// upsert and, when asked, the run on the message's folder. Nothing waits.
pub(super) fn save(
    state: &mut AppState,
    editor: u32,
    now: DateTime<Utc>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let open = editor_mut(state, editor)?;
    let (account, rule_id) = (open.opened.account_id, open.opened.id);
    // An edit keeps the place and switch the dialog shows now (a reorder or
    // a switch may have come since it opened).
    let listed = state
        .rules
        .accounts
        .get(&account)
        .and_then(|kept| kept.rules.iter().find(|rule| rule.id == rule_id))
        .cloned();
    let Some(open) = state.rules.editor.as_mut() else {
        return Ok(());
    };
    let draft = open.draft(listed.as_ref().unwrap_or(&open.opened), now);
    if let Err(refusal) = validate_rule(&draft) {
        tracing::info!(editor, "rule editor: save refused, the rule is not valid");
        let number = open.toast.as_ref().map_or(1, |shown| shown.number + 1);
        open.toast = Some(DialogToastDto {
            number,
            text: refusal.to_string(),
        });
        return Ok(());
    }
    let run_on = open
        .also_apply
        .filter(|also| also.on)
        .map(|also| also.folder);
    tracing::info!(
        editor,
        is_new = open.is_new,
        conditions = draft.conditions.len(),
        actions = draft.actions.len(),
        also_apply = run_on.is_some(),
        "rule editor: saved"
    );
    state.rules.editor = None;
    // The dialog's copy is what its switch sends next. Until the engine's
    // list comes back, an edited rule is kept as saved, so a switch flipped
    // meanwhile does not send the rule as it was before the edit. A new rule
    // waits for the engine's list, which says where it goes.
    if let Some(kept) = state
        .rules
        .accounts
        .get_mut(&account)
        .and_then(|kept| kept.rules.iter_mut().find(|rule| rule.id == rule_id))
    {
        *kept = draft.clone();
    }
    out.commands.push(UiCommand::UpsertMessageRule(draft));
    if let Some(folder) = run_on {
        out.commands.push(UiCommand::RunMessageRules {
            account,
            folder,
            rule_ids: Some(vec![rule_id]),
        });
    }
    Ok(())
}

/// Cancel, Escape or the close button.
pub(super) fn close(state: &mut AppState, editor: u32) -> Result<(), IntentError> {
    editor_mut(state, editor)?;
    tracing::info!(editor, "rule editor closed");
    state.rules.editor = None;
    Ok(())
}

/// The account is gone: an editor of one of its rules closes.
pub(super) fn account_removed(state: &mut AppState, account: AccountId) {
    let edits_it = state
        .rules
        .editor
        .as_ref()
        .is_some_and(|open| open.opened.account_id == account);
    if edits_it {
        tracing::info!("rule editor closed with its account");
        state.rules.editor = None;
    }
}

/// The editor as the page draws it.
pub(super) fn dto(state: &AppState) -> Option<RuleEditorDto> {
    let open = state.rules.editor.as_ref()?;
    let account = open.opened.account_id;
    let problem = open.problem();
    Some(RuleEditorDto {
        id: open.id,
        title: if open.is_new {
            tr!("New Rule")
        } else {
            tr!("Edit Rule")
        },
        cancel: tr!("Cancel"),
        save: tr!("Save"),
        can_save: problem.is_none(),
        problem: problem.map(str::to_string),
        account_title: tr!("Account"),
        account: state
            .accounts
            .iter()
            .find(|known| known.id == account)
            .map(|known| known.email.clone())
            .unwrap_or_default(),
        name_title: tr!("Rule name"),
        name: open.name.clone(),
        match_title: tr!("Match"),
        match_mode: open.match_mode.into(),
        match_options: match_options(),
        conditions: open
            .conditions
            .iter()
            .map(|row| RuleConditionRowDto {
                key: row.key,
                field: row.condition.field.into(),
                op: row.condition.op.into(),
                value: row.condition.value.clone(),
                shows_value: row.condition.field != RuleField::HasAttachment,
            })
            .collect(),
        field_options: field_options(),
        op_options: op_options(),
        actions: action_rows(state, open, account),
        action_options: action_options(),
        labels: labels(),
        stop_after: open.stop_after,
        also_apply: open.also_apply.map(|also| also.on),
        max_chars: MAX_TEXT_CHARS as u32,
        toast: open.toast.clone(),
    })
}

/// The action rows; Move and Copy name their folder (GNOME's folder button).
fn action_rows(state: &AppState, open: &Editor, account: AccountId) -> Vec<RuleActionRowDto> {
    let folders = state.account_folders(account);
    open.actions
        .iter()
        .map(|row| RuleActionRowDto {
            key: row.key,
            kind: row.kind,
            folder: row.kind.takes_folder().then(|| {
                if row.folder.0 == 0 {
                    return tr!("Choose folder…");
                }
                folders
                    .iter()
                    .find(|folder| folder.id == row.folder)
                    .map_or_else(|| tr!("Missing folder"), folder_display_name)
            }),
        })
        .collect()
}

fn match_options() -> Vec<RuleMatchOptionDto> {
    vec![
        RuleMatchOptionDto {
            value: RuleMatchChoice::All,
            label: tr!("All conditions"),
        },
        RuleMatchOptionDto {
            value: RuleMatchChoice::Any,
            label: tr!("Any condition"),
        },
    ]
}

/// The drop-downs' choices in GNOME's order, each with its words.
fn field_options() -> Vec<RuleFieldOptionDto> {
    RuleFieldChoice::ALL
        .into_iter()
        .zip(field_labels())
        .map(|(value, label)| RuleFieldOptionDto {
            value,
            label: label.to_string(),
        })
        .collect()
}

fn op_options() -> Vec<RuleOpOptionDto> {
    RuleOpChoice::ALL
        .into_iter()
        .zip(op_labels())
        .map(|(value, label)| RuleOpOptionDto {
            value,
            label: label.to_string(),
        })
        .collect()
}

fn action_options() -> Vec<RuleActionOptionDto> {
    RuleActionChoice::ALL
        .into_iter()
        .zip(action_labels())
        .map(|(value, label)| RuleActionOptionDto {
            value,
            label: label.to_string(),
        })
        .collect()
}

fn labels() -> RuleEditorLabelsDto {
    RuleEditorLabelsDto {
        conditions: tr!("Conditions"),
        add_condition: tr!("Add Condition"),
        actions: tr!("Actions"),
        add_action: tr!("Add Action"),
        field: tr!("Field"),
        operator: tr!("Operator"),
        value: tr!("Value"),
        action: tr!("Action"),
        folder: tr!("Folder"),
        remove: tr!("Remove"),
        stop_title: tr!("Stop after this rule"),
        stop_detail: tr!("Do not apply later rules to the same message"),
        also_apply: tr!("Also apply to messages in this folder"),
    }
}
