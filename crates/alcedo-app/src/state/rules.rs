//! Message rules on screen: GNOME's Rules dialog and the rule editor.
//!
//! - "Message Rules" opens the dialog on the account asked for, else on the
//!   account of the folder on screen, else the current account, else the
//!   first (GNOME's `rules_account`). An open dialog stays as it is.
//! - The engine sends each account's rules and server-rules status in
//!   `RulesUpdated`, at connect and after each change; they are kept per
//!   account ([`rules_updated`]) and forgotten with the account.
//! - A switch and a reorder show at once, as in GNOME (its switch flips, its
//!   rows move); the next `RulesUpdated` is the truth. A delete asks first and
//!   then waits for that list, as GNOME's does.
//! - Some rule commands get no answer from the engine (notes §2): a delete of
//!   an id it does not know, any command for an account it has no worker
//!   for, and a Run, which ends with a `Status` line only. So nothing here
//!   waits: no control is held, and a Run's result is the engine's status
//!   line and the folder's list it sends again.
//! - `validate_rule` (`alcedo-core`) runs before every upsert; the engine
//!   never runs it. A refusal shows in the dialog's toast.
//! - While another mail program's filters run on the server, the dialog
//!   shows them read-only and offers "Use server instead…", which asks
//!   "Replace server filters?" first and then sends `AdoptServerRules`. Its
//!   answer is the account's next `RulesUpdated`, or the engine's refusal,
//!   which shows in the dialog's toast; nothing waits for either. The other
//!   program's script name is never shown or logged.
//! - The folder picker's `RunRules` and `RuleFolder` modes are opened and
//!   answered here; the rule editor (Add, Edit, "Create Rule…") is in
//!   [`editor`].
//!
//! The dialog is redrawn after every event and intent ([`refresh`]); a patch
//! goes out only when what it shows changed. Logs name dialogs, counts and
//! ids, never a rule's name, values or folders.

mod editor;

use std::collections::HashMap;

use alcedo_core::{
    AccountId, Folder, FolderId, MessageRule, RuleId, SERVER_RULES_UNSUPPORTED, ServerRulesPreview,
    ServerRulesStatus, UiCommand, server_rule_summary, validate_rule,
};
use alcedo_i18n::{tr, trf};
use chrono::{DateTime, TimeZone};

use super::{AppState, IntentError, Outcome, overlays};
use crate::contract::{
    ConfirmDto, DialogToastDto, PatchKind, PickerMode, RuleRowDto, RulesAccountDto,
    RulesAccountsDto, RulesAction, RulesDialogDto, RulesDto, RulesEmptyAction, RulesEmptyDto,
    RulesToolbarDto, ServerOtherFiltersDto, ServerRuleRowDto, ServerRulesDto, ViewKey,
};
use crate::rule_rules::{
    adopt_refusal, banner_message, enabled_rule_ids, ids_moved_down, ids_moved_up, list_subtitle,
    offers_server_adoption, other_server_filters_detail, reorder_ids_insert_before, reorder_rules,
    server_cannot_run_rules, shown_server_preview, shows_rules_empty_page,
};

#[derive(Debug, Default)]
pub(super) struct Rules {
    /// Number of the last dialog opened.
    last: u32,
    dialog: Option<Dialog>,
    /// Number of the last rule editor opened.
    last_editor: u32,
    editor: Option<editor::Editor>,
    /// What the engine last sent for each account, with this window's
    /// switches and reorders on top until the engine's next list.
    pub(super) accounts: HashMap<AccountId, AccountRules>,
    /// What was last sent.
    shown: RulesDto,
}

#[derive(Debug)]
struct Dialog {
    id: u32,
    account: Option<AccountId>,
    /// "Delete rule?" or "Replace server filters?", while it is asked.
    question: Option<Question>,
    /// Number of the last question asked in this dialog.
    last_question: u32,
    toast: Option<DialogToastDto>,
}

/// The dialog's question, numbered so that a late answer to an earlier one
/// does nothing.
#[derive(Debug, Clone, Copy)]
enum Question {
    /// "Delete rule?" about `rule`.
    Delete { id: u32, rule: RuleId },
    /// "Replace server filters?" for `account`.
    ReplaceServer { id: u32, account: AccountId },
}

impl Question {
    fn id(self) -> u32 {
        match self {
            Self::Delete { id, .. } | Self::ReplaceServer { id, .. } => id,
        }
    }
}

/// One account's rules, as its `RulesUpdated` said.
#[derive(Debug)]
pub(super) struct AccountRules {
    pub(super) rules: Vec<MessageRule>,
    pub(super) server: ServerRulesStatus,
    pub(super) preview: Option<ServerRulesPreview>,
}

pub(super) fn act<Tz: TimeZone>(
    state: &mut AppState,
    action: RulesAction,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let now = now.to_utc();
    match action {
        RulesAction::Open { account } => open(state, account),
        RulesAction::Close { dialog } => close(state, dialog),
        RulesAction::ChooseAccount { dialog, account } => choose_account(state, dialog, account),
        RulesAction::SetEnabled {
            dialog,
            rule,
            enabled,
        } => set_enabled(state, dialog, rule, enabled, out),
        RulesAction::Delete { dialog, rule } => ask_to_delete(state, dialog, rule),
        RulesAction::AnswerQuestion {
            dialog,
            question,
            accept,
        } => answer_question(state, dialog, question, accept, out),
        RulesAction::MoveUp { dialog, rule } => {
            let account = shown_account(state, dialog)?;
            let ids = listed_ids(state, account, &[rule])?;
            send_order(state, dialog, account, ids_moved_up(&ids, rule), out);
            Ok(())
        }
        RulesAction::MoveDown { dialog, rule } => {
            let account = shown_account(state, dialog)?;
            let ids = listed_ids(state, account, &[rule])?;
            send_order(state, dialog, account, ids_moved_down(&ids, rule), out);
            Ok(())
        }
        RulesAction::Drop {
            dialog,
            rule,
            before,
        } => {
            let account = shown_account(state, dialog)?;
            let mut ids = listed_ids(state, account, &[rule, before])?;
            let moved = reorder_ids_insert_before(&mut ids, rule, before).then_some(ids);
            send_order(state, dialog, account, moved, out);
            Ok(())
        }
        RulesAction::Run { dialog } => {
            dialog_mut(state, dialog)?;
            open_run_picker(state, out);
            Ok(())
        }
        RulesAction::Add { dialog } => {
            let account = shown_account(state, dialog)?;
            editor::open_new(state, account, now);
            Ok(())
        }
        RulesAction::Edit { dialog, rule } => edit_rule(state, dialog, rule),
        RulesAction::CreateFromMessage => editor::open_from_message(state, now),
        RulesAction::EditRule { editor, change } => editor::edit(state, editor, change),
        RulesAction::ChooseRuleFolder { editor, action } => {
            editor::choose_folder(state, editor, action, out)
        }
        RulesAction::SaveRule { editor } => editor::save(state, editor, now, out),
        RulesAction::CloseRule { editor } => editor::close(state, editor),
        RulesAction::UseServer { dialog } => ask_to_use_server(state, dialog),
    }
}

/// "Edit": the editor on the rule as the dialog lists it.
fn edit_rule(state: &mut AppState, dialog: u32, rule: RuleId) -> Result<(), IntentError> {
    let account = shown_account(state, dialog)?;
    let listed = account_rules(state, account)
        .iter()
        .find(|known| known.id == rule)
        .cloned()
        .ok_or(IntentError::UnknownRule)?;
    editor::open_existing(state, listed);
    Ok(())
}

fn open(state: &mut AppState, account: Option<AccountId>) -> Result<(), IntentError> {
    if let Some(account) = account
        && !state.accounts.iter().any(|known| known.id == account)
    {
        return Err(IntentError::UnknownAccount);
    }
    if state.rules.dialog.is_some() {
        return Ok(());
    }
    let account = account.or_else(|| dialog_account(state));
    let rules = &mut state.rules;
    rules.last = rules.last.wrapping_add(1);
    tracing::info!(dialog = rules.last, "rules opened");
    rules.dialog = Some(Dialog {
        id: rules.last,
        account,
        question: None,
        last_question: 0,
        toast: None,
    });
    Ok(())
}

fn close(state: &mut AppState, dialog: u32) -> Result<(), IntentError> {
    dialog_mut(state, dialog)?;
    tracing::info!(dialog, "rules closed");
    state.rules.dialog = None;
    Ok(())
}

/// The open dialog numbered `dialog`; a stale number is refused.
fn dialog_mut(state: &mut AppState, dialog: u32) -> Result<&mut Dialog, IntentError> {
    state
        .rules
        .dialog
        .as_mut()
        .filter(|open| open.id == dialog)
        .ok_or(IntentError::NoRulesDialog)
}

/// The account the open dialog `dialog` shows.
fn shown_account(state: &mut AppState, dialog: u32) -> Result<AccountId, IntentError> {
    dialog_mut(state, dialog)?
        .account
        .ok_or(IntentError::UnknownAccount)
}

/// The account's rule ids in order, when each of `named` is one of them.
fn listed_ids(
    state: &AppState,
    account: AccountId,
    named: &[RuleId],
) -> Result<Vec<RuleId>, IntentError> {
    let ids: Vec<RuleId> = account_rules(state, account)
        .iter()
        .map(|rule| rule.id)
        .collect();
    if named.iter().all(|rule| ids.contains(rule)) {
        Ok(ids)
    } else {
        Err(IntentError::UnknownRule)
    }
}

fn account_rules(state: &AppState, account: AccountId) -> &[MessageRule] {
    state
        .rules
        .accounts
        .get(&account)
        .map_or(&[], |kept| kept.rules.as_slice())
}

fn choose_account(
    state: &mut AppState,
    dialog: u32,
    account: AccountId,
) -> Result<(), IntentError> {
    if !state.accounts.iter().any(|known| known.id == account) {
        return Err(IntentError::UnknownAccount);
    }
    let open = dialog_mut(state, dialog)?;
    open.account = Some(account);
    open.question = None;
    tracing::info!(dialog, "rules: another account");
    Ok(())
}

/// A row's switch: the rule saved at once with its new state, shown at once.
fn set_enabled(
    state: &mut AppState,
    dialog: u32,
    rule: RuleId,
    enabled: bool,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let account = shown_account(state, dialog)?;
    let Some(kept) = state
        .rules
        .accounts
        .get_mut(&account)
        .and_then(|kept| kept.rules.iter_mut().find(|known| known.id == rule))
    else {
        return Err(IntentError::UnknownRule);
    };
    if kept.enabled == enabled {
        return Ok(());
    }
    let mut changed = kept.clone();
    changed.enabled = enabled;
    if let Err(refusal) = validate_rule(&changed) {
        tracing::info!(dialog, "rules: switch refused, the rule is not valid");
        show_toast(state, refusal.to_string());
        return Ok(());
    }
    kept.enabled = enabled;
    tracing::info!(dialog, enabled, "rules: switch saved");
    out.commands.push(UiCommand::UpsertMessageRule(changed));
    Ok(())
}

fn show_toast(state: &mut AppState, text: String) {
    if let Some(dialog) = state.rules.dialog.as_mut() {
        let number = dialog.toast.as_ref().map_or(1, |shown| shown.number + 1);
        dialog.toast = Some(DialogToastDto { number, text });
    }
}

/// Delete: GNOME asks first.
fn ask_to_delete(state: &mut AppState, dialog: u32, rule: RuleId) -> Result<(), IntentError> {
    let account = shown_account(state, dialog)?;
    listed_ids(state, account, &[rule])?;
    ask(state, dialog, |id| Question::Delete { id, rule })?;
    tracing::info!(dialog, "rules: asking before a delete");
    Ok(())
}

/// Ask the dialog's next question.
fn ask(
    state: &mut AppState,
    dialog: u32,
    question: impl FnOnce(u32) -> Question,
) -> Result<(), IntentError> {
    let open = dialog_mut(state, dialog)?;
    open.last_question = open.last_question.wrapping_add(1);
    open.question = Some(question(open.last_question));
    Ok(())
}

/// "Use server instead…": GNOME asks "Replace server filters?" first. An
/// account whose server cannot take Alcedo's rules is refused with a
/// message (GNOME offers the button only while another program's filters
/// are there).
fn ask_to_use_server(state: &mut AppState, dialog: u32) -> Result<(), IntentError> {
    let account = shown_account(state, dialog)?;
    if let Some(refusal) = adopt_refusal(server_status(state, account)) {
        tracing::info!(
            dialog,
            "rules: use server refused, the server cannot take them"
        );
        show_toast(state, refusal.to_string());
        return Ok(());
    }
    ask(state, dialog, |id| Question::ReplaceServer { id, account })?;
    tracing::info!(dialog, "rules: asking before using the server");
    Ok(())
}

/// The answer to the dialog's question. Delete sends the engine the delete;
/// the row goes with the engine's next list. Replace sends
/// `AdoptServerRules` when the account still has another program's filters;
/// its answer is the next `RulesUpdated` (or a refusal), and nothing waits
/// for it. Cancel, or an answer to a question no longer asked, does nothing.
fn answer_question(
    state: &mut AppState,
    dialog: u32,
    question: u32,
    accept: bool,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let open = dialog_mut(state, dialog)?;
    let Some(asked) = open.question.filter(|asked| asked.id() == question) else {
        return Ok(());
    };
    open.question = None;
    if !accept {
        tracing::info!(dialog, "rules: question cancelled");
        return Ok(());
    }
    match asked {
        Question::Delete { rule, .. } => {
            tracing::info!(dialog, "rules: delete sent");
            out.commands.push(UiCommand::DeleteMessageRule { id: rule });
        }
        Question::ReplaceServer { account, .. } => {
            if let Some(refusal) = adopt_refusal(server_status(state, account)) {
                tracing::info!(
                    dialog,
                    "rules: use server refused, the server cannot take them"
                );
                show_toast(state, refusal.to_string());
                return Ok(());
            }
            tracing::info!(dialog, "rules: use server sent");
            out.commands.push(UiCommand::AdoptServerRules(account));
        }
    }
    Ok(())
}

/// What the engine last said about the account's server.
fn server_status(state: &AppState, account: AccountId) -> &ServerRulesStatus {
    state
        .rules
        .accounts
        .get(&account)
        .map_or(&ServerRulesStatus::Unknown, |kept| &kept.server)
}

/// An engine error. The engine's refusal of `AdoptServerRules` for the
/// account the dialog shows is the answer to "Use server instead…": it shows
/// in the dialog too (the main window's error toast still shows it, as for
/// any engine error). Other errors say nothing about rules.
pub(super) fn engine_refused(state: &mut AppState, account: Option<AccountId>, message: &str) {
    let shown = state.rules.dialog.as_ref().and_then(|open| open.account);
    if message != SERVER_RULES_UNSUPPORTED || account.is_none() || account != shown {
        return;
    }
    tracing::info!("rules: the engine refused to use the server");
    show_toast(state, server_cannot_run_rules().to_string());
}

/// A new order from Move Up, Move Down or a drop: shown at once, then sent.
/// `None` (the first rule moved up, a rule dropped on itself) does nothing.
fn send_order(
    state: &mut AppState,
    dialog: u32,
    account: AccountId,
    ids: Option<Vec<RuleId>>,
    out: &mut Outcome,
) {
    let Some(ids) = ids else {
        return;
    };
    let Some(kept) = state.rules.accounts.get_mut(&account) else {
        return;
    };
    let current: Vec<RuleId> = kept.rules.iter().map(|rule| rule.id).collect();
    if current == ids {
        return;
    }
    kept.rules = reorder_rules(&kept.rules, &ids);
    tracing::info!(dialog, rules = ids.len(), "rules: new order sent");
    out.commands
        .push(UiCommand::ReorderMessageRules { account, ids });
}

/// Run: the folder picker over the dialog's account ("Run Rules", "Run"),
/// when a rule is switched on (GNOME's Run button is off otherwise).
fn open_run_picker(state: &mut AppState, out: &mut Outcome) {
    let Some(account) = state.rules.dialog.as_ref().and_then(|open| open.account) else {
        return;
    };
    if enabled_rule_ids(account_rules(state, account)).is_empty() {
        return;
    }
    overlays::open_account_picker(state, PickerMode::RunRules, account, out);
}

/// The account the dialog opens on when none is named.
fn dialog_account(state: &AppState) -> Option<AccountId> {
    let on_screen = match state.view {
        ViewKey::Folder { id } => state.folder(id).map(|folder| folder.account_id),
        ViewKey::Everything | ViewKey::Search | ViewKey::Extension { .. } => None,
    };
    let current = state
        .settings
        .last_account
        .filter(|id| state.accounts.iter().any(|known| known.id == *id));
    on_screen
        .or(current)
        .or_else(|| state.ordered_accounts().first().map(|account| account.id))
}

/// An account's rules from the engine. They replace what this window showed
/// (its switches and reorders included). A question about a rule that is
/// gone, or "Replace server filters?" once the other program's filters are
/// no longer there, is dropped.
pub(super) fn rules_updated(
    state: &mut AppState,
    account: AccountId,
    rules: Vec<MessageRule>,
    server: ServerRulesStatus,
    preview: Option<ServerRulesPreview>,
) {
    tracing::debug!(rules = rules.len(), "rules updated");
    state.rules.accounts.insert(
        account,
        AccountRules {
            rules,
            server,
            preview,
        },
    );
    drop_stale_question(state);
}

fn drop_stale_question(state: &mut AppState) {
    let Some(open) = state.rules.dialog.as_ref() else {
        return;
    };
    let Some(asked) = open.question else {
        return;
    };
    let still_asked = match asked {
        Question::Delete { rule, .. } => open
            .account
            .is_some_and(|account| account_rules(state, account).iter().any(|r| r.id == rule)),
        Question::ReplaceServer { account, .. } => {
            open.account == Some(account) && offers_server_adoption(server_status(state, account))
        }
    };
    if !still_asked && let Some(open) = state.rules.dialog.as_mut() {
        open.question = None;
    }
}

/// The account is gone: its rules are forgotten, and a dialog showing it
/// moves to the account it would open on now.
pub(super) fn account_removed(state: &mut AppState, account: AccountId) {
    state.rules.accounts.remove(&account);
    editor::account_removed(state, account);
    let shows_it = state
        .rules
        .dialog
        .as_ref()
        .is_some_and(|dialog| dialog.account == Some(account));
    if shows_it {
        let next = dialog_account(state);
        if let Some(dialog) = state.rules.dialog.as_mut() {
            dialog.account = next;
            dialog.question = None;
        }
    }
}

/// `OpenFolderPicker` in a rules mode: Run on the open dialog's account. A
/// rule's folder is asked for by its editor row
/// ([`RulesAction::ChooseRuleFolder`]), which says which row it is for.
pub(super) fn open_picker(
    state: &mut AppState,
    mode: PickerMode,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    match mode {
        PickerMode::RunRules => {
            if state.rules.dialog.is_none() {
                return Err(IntentError::NoRulesDialog);
            }
            open_run_picker(state, out);
            Ok(())
        }
        PickerMode::RuleFolder { .. } | PickerMode::Move | PickerMode::Copy => {
            Err(IntentError::UnknownAction)
        }
    }
}

/// A folder chosen in a picker of a rules mode. Run sends the rules switched
/// on now (GNOME reads them when the folder is chosen) and waits for nothing:
/// the engine answers with the messages' changes, the folder's list and a
/// status line.
pub(super) fn picker_answered(
    state: &mut AppState,
    mode: PickerMode,
    account: AccountId,
    folder: FolderId,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    match mode {
        PickerMode::RunRules => {
            let chosen = state
                .folder(folder)
                .filter(|known| known.account_id == account)
                .ok_or(IntentError::UnknownFolder)?;
            if !chosen.selectable {
                return Err(IntentError::FolderNotAllowed);
            }
            let rule_ids = enabled_rule_ids(account_rules(state, account));
            // Run is off with no rule switched on; the modal picker keeps it so.
            if rule_ids.is_empty() {
                tracing::info!("rules: run skipped, no rule is switched on");
                return Ok(());
            }
            tracing::info!(rules = rule_ids.len(), folder = folder.0, "rules: run sent");
            out.commands.push(UiCommand::RunMessageRules {
                account,
                folder,
                rule_ids: Some(rule_ids),
            });
            Ok(())
        }
        PickerMode::RuleFolder { .. } => editor::folder_chosen(state, account, folder),
        PickerMode::Move | PickerMode::Copy => Err(IntentError::UnknownAction),
    }
}

/// Send the dialog if what it shows changed.
pub(super) fn refresh(state: &mut AppState, out: &mut Outcome) {
    let dto = state.rules_dto();
    if state.rules.shown == dto {
        return;
    }
    state.rules.shown = dto.clone();
    out.patch(PatchKind::Rules {
        rules: Box::new(dto),
    });
}

impl AppState {
    pub(super) fn rules_dto(&self) -> RulesDto {
        RulesDto {
            dialog: self
                .rules
                .dialog
                .as_ref()
                .map(|dialog| self.dialog_dto(dialog)),
            editor: editor::dto(self).map(Box::new),
        }
    }

    fn dialog_dto(&self, dialog: &Dialog) -> RulesDialogDto {
        let accounts = self.ordered_accounts();
        let kept = dialog
            .account
            .and_then(|account| self.rules.accounts.get(&account));
        let rules = kept.map_or(&[][..], |kept| kept.rules.as_slice());
        let server = kept.map_or(&ServerRulesStatus::Unknown, |kept| &kept.server);
        let folders = dialog
            .account
            .map(|account| self.account_folders(account))
            .unwrap_or_default();
        let has_account = dialog.account.is_some();
        let preview = kept.and_then(|kept| shown_server_preview(kept.preview.as_ref()));
        let server_group = preview.map(|preview| Box::new(server_group(preview, folders)));
        let has_server_group = server_group.is_some();
        RulesDialogDto {
            id: dialog.id,
            account: dialog.account,
            title: tr!("Message Rules"),
            close: tr!("Close"),
            help: tr!("Help"),
            accounts: (accounts.len() > 1).then(|| RulesAccountsDto {
                title: tr!("Account"),
                options: accounts
                    .iter()
                    .map(|account| RulesAccountDto {
                        id: account.id,
                        label: account.label().to_string(),
                    })
                    .collect(),
            }),
            banner: if has_account {
                banner_message(server).to_string()
            } else {
                String::new()
            },
            use_server: (has_account && offers_server_adoption(server))
                .then(|| tr!("Use server instead…")),
            none_here: (has_account && rules.is_empty() && server_group.is_some())
                .then(|| tr!("None on this computer")),
            server: server_group,
            list_label: tr!("Message rules"),
            rows: rule_rows(rules, folders, server),
            empty: empty_page(has_account, rules, has_server_group),
            toolbar: toolbar(has_account, rules),
            question: dialog.question.and_then(|asked| question_dto(asked, rules)),
            toast: dialog.toast.clone(),
        }
    }
}

/// The rows, in the order the rules run.
fn rule_rows(
    rules: &[MessageRule],
    folders: &[Folder],
    server: &ServerRulesStatus,
) -> Vec<RuleRowDto> {
    let last = rules.len().saturating_sub(1);
    rules
        .iter()
        .enumerate()
        .map(|(index, rule)| RuleRowDto {
            id: rule.id,
            name: rule.name.clone(),
            summary: list_subtitle(rule, folders, server, rules),
            enabled: rule.enabled,
            switch_label: trf!("Enable {rule}", rule = rule.name),
            can_move_up: index > 0,
            can_move_down: index < last,
        })
        .collect()
}

/// GNOME's "On the server" group, from the engine's preview.
fn server_group(preview: &ServerRulesPreview, folders: &[Folder]) -> ServerRulesDto {
    ServerRulesDto {
        title: tr!("On the server"),
        description: tr!("Already running on this account. Alcedo cannot edit them here."),
        list_label: tr!("Server rules"),
        rows: preview
            .rules
            .iter()
            .map(|filter| ServerRuleRowDto {
                name: filter.name.clone(),
                summary: server_rule_summary(filter, folders),
            })
            .collect(),
        other: (preview.unsupported_count > 0).then(|| ServerOtherFiltersDto {
            title: tr!("Other server filters"),
            detail: other_server_filters_detail(preview.unsupported_count),
        }),
    }
}

/// What shows instead of the list: no account yet, or no rule yet and no
/// server filter shown (with server filters, "None on this computer").
fn empty_page(
    has_account: bool,
    rules: &[MessageRule],
    has_server_group: bool,
) -> Option<RulesEmptyDto> {
    if !has_account {
        return Some(RulesEmptyDto {
            title: tr!("Message Rules"),
            description: tr!("Add an account to create rules."),
            button: tr!("Add Account"),
            action: RulesEmptyAction::AddAccount,
            enabled: true,
        });
    }
    shows_rules_empty_page(!rules.is_empty(), has_server_group).then(|| RulesEmptyDto {
        title: tr!("No message rules"),
        description: tr!("Rules file, star, or delete mail automatically when it arrives."),
        button: tr!("Add Rule"),
        action: RulesEmptyAction::AddRule,
        enabled: true,
    })
}

fn toolbar(has_account: bool, rules: &[MessageRule]) -> RulesToolbarDto {
    RulesToolbarDto {
        add: tr!("Add Rule"),
        edit: tr!("Edit Rule"),
        delete: tr!("Delete Rule"),
        move_up: tr!("Move Up"),
        move_down: tr!("Move Down"),
        run: tr!("Run Rules"),
        reorder: tr!("Reorder rule"),
        show_add: has_account,
        can_add: has_account,
        can_edit: has_account,
        can_run: rules.iter().any(|rule| rule.enabled),
    }
}

/// The question asked: "Delete rule?" while its rule is still listed, or
/// GNOME's "Replace server filters?" (Cancel first, Replace destructive).
fn question_dto(asked: Question, rules: &[MessageRule]) -> Option<ConfirmDto> {
    match asked {
        Question::Delete { id, rule } => delete_question(id, rule, rules),
        Question::ReplaceServer { id, .. } => Some(ConfirmDto {
            id,
            title: tr!("Replace server filters?"),
            body: tr!(
                "Alcedo will turn on its own server rules. Existing server filters stay on the server but will not run."
            ),
            accept_label: tr!("Replace"),
            cancel_label: tr!("Cancel"),
            other_label: None,
            date: None,
            detail: None,
            is_destructive: true,
        }),
    }
}

fn delete_question(id: u32, rule: RuleId, rules: &[MessageRule]) -> Option<ConfirmDto> {
    let rule = rules.iter().find(|known| known.id == rule)?;
    Some(ConfirmDto {
        id,
        title: tr!("Delete rule?"),
        body: trf!(
            "“{name}” will no longer apply to incoming mail.",
            name = rule.name
        ),
        accept_label: tr!("Delete"),
        cancel_label: tr!("Cancel"),
        other_label: None,
        date: None,
        detail: None,
        is_destructive: true,
    })
}
