//! Message rules on screen: GNOME's Rules dialog and the rule editor.
//!
//! - "Message Rules" opens the dialog on the account asked for, else on the
//!   account of the folder on screen, else the current account, else the
//!   first (GNOME's `rules_account`). An open dialog stays as it is.
//! - The engine sends each account's rules and server-rules status in
//!   `RulesUpdated`, at connect and after each change; they are kept per
//!   account ([`rules_updated`]) and forgotten with the account.
//! - Some rule commands get no answer from the engine (notes §2), so nothing
//!   here may wait for one.
//! - The folder picker's `RunRules` and `RuleFolder` modes are opened and
//!   answered here. Every other action answers [`IntentError::NotYet`] until
//!   5.12 to 5.14 build it.
//!
//! The dialog is redrawn after every event and intent ([`refresh`]); a patch
//! goes out only when what it shows changed.

use std::collections::HashMap;

use alcedo_core::{AccountId, FolderId, MessageRule, ServerRulesPreview, ServerRulesStatus};
use alcedo_i18n::tr;

use super::{AppState, IntentError, Outcome};
use crate::contract::{PatchKind, PickerMode, RulesAction, RulesDialogDto, RulesDto, ViewKey};

#[derive(Debug, Default)]
pub(super) struct Rules {
    /// Number of the last dialog opened.
    last: u32,
    dialog: Option<Dialog>,
    /// What the engine last sent for each account.
    pub(super) accounts: HashMap<AccountId, AccountRules>,
    /// What was last sent.
    shown: RulesDto,
}

#[derive(Debug)]
struct Dialog {
    id: u32,
    account: Option<AccountId>,
}

/// One account's rules, as its `RulesUpdated` said.
#[derive(Debug)]
#[allow(
    dead_code,
    reason = "the dialog's rows read it from 5.12 on; tests read it now"
)]
pub(super) struct AccountRules {
    pub(super) rules: Vec<MessageRule>,
    pub(super) server: ServerRulesStatus,
    pub(super) preview: Option<ServerRulesPreview>,
}

const NOT_YET: IntentError = IntentError::NotYet {
    what: "this rules action",
};

pub(super) fn act(
    state: &mut AppState,
    action: RulesAction,
    _out: &mut Outcome,
) -> Result<(), IntentError> {
    match action {
        RulesAction::Open { account } => open(state, account),
        RulesAction::Close { dialog } => close(state, dialog),
        _ => Err(NOT_YET),
    }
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
    });
    Ok(())
}

fn close(state: &mut AppState, dialog: u32) -> Result<(), IntentError> {
    if state
        .rules
        .dialog
        .as_ref()
        .is_none_or(|open| open.id != dialog)
    {
        return Err(IntentError::NoRulesDialog);
    }
    tracing::info!(dialog, "rules closed");
    state.rules.dialog = None;
    Ok(())
}

/// The account the dialog opens on when none is named.
fn dialog_account(state: &AppState) -> Option<AccountId> {
    let on_screen = match state.view {
        ViewKey::Folder { id } => state.folder(id).map(|folder| folder.account_id),
        ViewKey::Everything | ViewKey::Search => None,
    };
    let current = state
        .settings
        .last_account
        .filter(|id| state.accounts.iter().any(|known| known.id == *id));
    on_screen
        .or(current)
        .or_else(|| state.ordered_accounts().first().map(|account| account.id))
}

/// An account's rules from the engine.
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
}

/// The account is gone: its rules are forgotten, and a dialog showing it
/// moves to the account it would open on now.
pub(super) fn account_removed(state: &mut AppState, account: AccountId) {
    state.rules.accounts.remove(&account);
    let shows_it = state
        .rules
        .dialog
        .as_ref()
        .is_some_and(|dialog| dialog.account == Some(account));
    if shows_it {
        let next = dialog_account(state);
        if let Some(dialog) = state.rules.dialog.as_mut() {
            dialog.account = next;
        }
    }
}

/// `OpenFolderPicker` in a rules mode (Run, a rule's folder).
pub(super) fn open_picker(
    _state: &mut AppState,
    _mode: PickerMode,
    _out: &mut Outcome,
) -> Result<(), IntentError> {
    Err(NOT_YET)
}

/// A folder chosen in a picker of a rules mode.
pub(super) fn picker_answered(
    _state: &mut AppState,
    _mode: PickerMode,
    _folder: FolderId,
    _out: &mut Outcome,
) -> Result<(), IntentError> {
    Err(NOT_YET)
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
            dialog: self.rules.dialog.as_ref().map(|dialog| RulesDialogDto {
                id: dialog.id,
                account: dialog.account,
                title: tr!("Message Rules"),
                close: tr!("Close"),
            }),
        }
    }
}
