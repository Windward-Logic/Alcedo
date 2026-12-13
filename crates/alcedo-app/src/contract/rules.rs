//! Message rules on screen: GNOME's Rules dialog (an account's rules, their
//! order, Run, the server-rules banner) and the rule editor, which also
//! opens on its own ("Create Rule…" from a message). Everything the page
//! sends about rules is one [`RulesAction`] inside `Intent::Rules`;
//! everything it shows is in [`RulesDto`]. Tasks 5.12 to 5.14 grow both here.
//!
//! Rule matching stays in `alcedo-core`; the page only draws and sends. No
//! type here is logged: rule values hold addresses and folder names.

use alcedo_core::{AccountId, FolderId, RuleAction, RuleField, RuleId, RuleMatchMode, RuleOp};
use serde::{Deserialize, Serialize};

use super::{ConfirmDto, DialogToastDto};
use crate::rule_editor_rules::{
    FIELDS, OPS, action_at, action_kind_index, field_index, is_folder_action_index, match_mode_at,
    match_row_index, op_index,
};

/// One action on the rules dialog or the rule editor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RulesAction {
    /// "Message Rules" (main menu, Preferences): the dialog, on `account`
    /// or on the account on screen.
    Open {
        #[cfg_attr(feature = "ts", ts(type = "string | null"))]
        account: Option<AccountId>,
    },
    /// The dialog's close button or Escape.
    Close { dialog: u32 },
    /// The account picker at the top, when there are several.
    ChooseAccount {
        dialog: u32,
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        account: AccountId,
    },
    /// A row's on/off switch; saved at once.
    SetEnabled {
        dialog: u32,
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        rule: RuleId,
        enabled: bool,
    },
    /// "Add Rule": the editor for a new rule of the dialog's account.
    Add { dialog: u32 },
    /// "Edit": the editor for `rule`.
    Edit {
        dialog: u32,
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        rule: RuleId,
    },
    /// "Delete": asks first.
    Delete {
        dialog: u32,
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        rule: RuleId,
    },
    /// The answer to the dialog's question `question` (a delete, or
    /// "Replace server filters?").
    AnswerQuestion {
        dialog: u32,
        question: u32,
        accept: bool,
    },
    MoveUp {
        dialog: u32,
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        rule: RuleId,
    },
    MoveDown {
        dialog: u32,
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        rule: RuleId,
    },
    /// A row dragged onto another: `rule` goes in front of `before` (GNOME's
    /// `reorder_ids_insert_before`).
    Drop {
        dialog: u32,
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        rule: RuleId,
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        before: RuleId,
    },
    /// "Run": the folder picker in `RunRules` mode.
    Run { dialog: u32 },
    /// "Use server instead…": asks "Replace server filters?" first.
    UseServer { dialog: u32 },
    /// "Create Rule…" on the message open: the editor on its own, with
    /// `From is <sender>`.
    CreateFromMessage,
    /// Something changed in the rule editor `editor`.
    EditRule {
        editor: u32,
        change: RuleEditorChange,
    },
    /// The folder button of the editor's action row `action`: the folder
    /// picker in `RuleFolder` mode.
    ChooseRuleFolder { editor: u32, action: u32 },
    /// Save in the editor; only a rule `validate_rule` passes.
    SaveRule { editor: u32 },
    /// Cancel, Escape or the close button of the editor.
    CloseRule { editor: u32 },
}

/// One change in the rule editor, sent as it happens. `index` counts the
/// condition or action rows from the top.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum RuleEditorChange {
    Name {
        value: String,
    },
    MatchMode {
        mode: RuleMatchChoice,
    },
    AddCondition,
    RemoveCondition {
        index: u32,
    },
    ConditionField {
        index: u32,
        field: RuleFieldChoice,
    },
    ConditionOp {
        index: u32,
        op: RuleOpChoice,
    },
    ConditionValue {
        index: u32,
        value: String,
    },
    AddAction,
    RemoveAction {
        index: u32,
    },
    ActionKind {
        index: u32,
        kind: RuleActionChoice,
    },
    /// "Stop after this rule".
    StopAfter {
        on: bool,
    },
    /// "Also apply to messages in this folder".
    AlsoApply {
        on: bool,
    },
}

/// "Match": all conditions or any (GNOME's `RuleMatchMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RuleMatchChoice {
    All,
    Any,
}

/// A condition's field (GNOME's `RuleField`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RuleFieldChoice {
    From,
    To,
    Cc,
    Recipient,
    Subject,
    HasAttachment,
}

/// A condition's operator (GNOME's `RuleOp`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RuleOpChoice {
    Contains,
    NotContains,
    Is,
    IsNot,
    StartsWith,
    EndsWith,
}

/// An action's type (GNOME's `RuleAction`, without its folder).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RuleActionChoice {
    MoveToFolder,
    CopyToFolder,
    MarkRead,
    MarkUnread,
    Star,
    Unstar,
    MoveToTrash,
}

impl RuleMatchChoice {
    /// In the editor's order.
    pub const ALL: [Self; 2] = [Self::All, Self::Any];
}

impl From<RuleMatchMode> for RuleMatchChoice {
    fn from(mode: RuleMatchMode) -> Self {
        Self::ALL[match_row_index(mode) as usize]
    }
}

impl From<RuleMatchChoice> for RuleMatchMode {
    fn from(choice: RuleMatchChoice) -> Self {
        match_mode_at(choice as u32)
    }
}

impl RuleFieldChoice {
    /// In the editor's order ([`FIELDS`]).
    pub const ALL: [Self; 6] = [
        Self::From,
        Self::To,
        Self::Cc,
        Self::Recipient,
        Self::Subject,
        Self::HasAttachment,
    ];
}

impl From<RuleField> for RuleFieldChoice {
    fn from(field: RuleField) -> Self {
        Self::ALL[field_index(field) as usize]
    }
}

impl From<RuleFieldChoice> for RuleField {
    fn from(choice: RuleFieldChoice) -> Self {
        FIELDS[choice as usize]
    }
}

impl RuleOpChoice {
    /// In the editor's order ([`OPS`]).
    pub const ALL: [Self; 6] = [
        Self::Contains,
        Self::NotContains,
        Self::Is,
        Self::IsNot,
        Self::StartsWith,
        Self::EndsWith,
    ];
}

impl From<RuleOp> for RuleOpChoice {
    fn from(op: RuleOp) -> Self {
        Self::ALL[op_index(op) as usize]
    }
}

impl From<RuleOpChoice> for RuleOp {
    fn from(choice: RuleOpChoice) -> Self {
        OPS[choice as usize]
    }
}

impl RuleActionChoice {
    /// In the editor's order (`rule_editor_rules::action_labels`).
    pub const ALL: [Self; 7] = [
        Self::MoveToFolder,
        Self::CopyToFolder,
        Self::MarkRead,
        Self::MarkUnread,
        Self::Star,
        Self::Unstar,
        Self::MoveToTrash,
    ];

    /// The type of `action`.
    pub fn of(action: &RuleAction) -> Self {
        Self::ALL[action_kind_index(action) as usize]
    }

    /// The action of this type; `folder` is used by Move and Copy only.
    pub fn with_folder(self, folder: FolderId) -> RuleAction {
        action_at(self as u32, folder)
    }

    /// Move and Copy take a folder.
    pub fn takes_folder(self) -> bool {
        is_folder_action_index(self as u32)
    }
}

/// The rules' part of the screen. Empty while none of it is shown.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RulesDto {
    /// The Rules dialog, while it is open.
    pub dialog: Option<RulesDialogDto>,
    /// The rule editor, while it is open: over the dialog (Add, Edit), or on
    /// its own ("Create Rule…" from a message). Boxed: the snapshot holds
    /// every area inline, and this one is large.
    pub editor: Option<Box<RuleEditorDto>>,
}

/// GNOME's Rules dialog (640×620).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RulesDialogDto {
    /// Grows with each opening.
    pub id: u32,
    /// The account whose rules it shows; `None` while there is none.
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub account: Option<AccountId>,
    pub title: String,
    pub close: String,
    /// The "?" button, which opens help at Message Rules.
    pub help: String,
    /// The account picker at the top, when there are several accounts.
    pub accounts: Option<RulesAccountsDto>,
    /// Where the account's rules run; empty while there is no account.
    pub banner: String,
    /// "Use server instead…", while another mail program's filters run on
    /// the account's server.
    pub use_server: Option<String>,
    /// "On the server": the server's own filters, read-only. Boxed: the
    /// snapshot holds every area inline.
    pub server: Option<Box<ServerRulesDto>>,
    /// "None on this computer", when the account has no rule of its own but
    /// the server's filters are shown (in place of the empty page).
    pub none_here: Option<String>,
    /// The list's name for screen readers.
    pub list_label: String,
    /// The account's rules, in the order they run.
    pub rows: Vec<RuleRowDto>,
    /// What shows instead of the list when there is no rule or no account.
    pub empty: Option<RulesEmptyDto>,
    pub toolbar: RulesToolbarDto,
    /// "Delete rule?" or "Replace server filters?", while it is asked.
    pub question: Option<ConfirmDto>,
    /// A refusal, shown for a few seconds in the dialog.
    pub toast: Option<DialogToastDto>,
}

/// GNOME's "On the server" group: what another mail program's script on
/// the server does, as far as Alcedo can read it. Nothing here can be
/// changed or selected.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ServerRulesDto {
    pub title: String,
    pub description: String,
    /// The list's name for screen readers.
    pub list_label: String,
    /// The filters Alcedo can show, in the script's order.
    pub rows: Vec<ServerRuleRowDto>,
    /// "Other server filters", when the script has filters Alcedo cannot
    /// show.
    pub other: Option<ServerOtherFiltersDto>,
}

/// One server filter: its name as the script gives it (shown as text,
/// never as markup) and its first condition and action.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ServerRuleRowDto {
    pub name: String,
    pub summary: String,
}

/// The row counting the filters Alcedo cannot show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ServerOtherFiltersDto {
    pub title: String,
    /// "{n} more filters Alcedo can’t display".
    pub detail: String,
}

/// GNOME's "Account" combo row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RulesAccountsDto {
    pub title: String,
    /// In the folder pane's order.
    pub options: Vec<RulesAccountDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RulesAccountDto {
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub id: AccountId,
    pub label: String,
}

/// One rule in the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RuleRowDto {
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub id: RuleId,
    pub name: String,
    /// The first condition and action, and where it runs when that differs.
    pub summary: String,
    /// The switch; a rule switched off is drawn dimmed.
    pub enabled: bool,
    /// "Enable {rule}", the switch's name for screen readers.
    pub switch_label: String,
    /// Whether Move Up and Move Down can move it (not the first, not the last).
    pub can_move_up: bool,
    pub can_move_down: bool,
}

/// GNOME's status page in place of the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RulesEmptyDto {
    pub title: String,
    pub description: String,
    pub button: String,
    pub action: RulesEmptyAction,
    pub enabled: bool,
}

/// What the status page's button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RulesEmptyAction {
    /// "Add Rule": the editor for a new rule ([`RulesAction::Add`]).
    AddRule,
    /// "Add Account" (no account yet): `Intent::OpenAddAccount`.
    AddAccount,
}

/// The toolbar under the list. Edit, Delete and the moves act on the row the
/// page has selected; each row says whether it can move.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RulesToolbarDto {
    pub add: String,
    pub edit: String,
    pub delete: String,
    pub move_up: String,
    pub move_down: String,
    pub run: String,
    /// The drag handle's name.
    pub reorder: String,
    /// Add is shown only when there is an account (GNOME hides it).
    pub show_add: bool,
    /// Add needs an account; Edit an account and, on the page, a selected
    /// row.
    pub can_add: bool,
    pub can_edit: bool,
    /// Run needs a rule switched on.
    pub can_run: bool,
}

/// GNOME's rule editor (720×640): Cancel, the title and Save; the account,
/// the name, Match, the conditions, the actions and the switches. The page
/// keeps the name and the values as typed and sends each change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RuleEditorDto {
    /// Grows with each opening.
    pub id: u32,
    /// "New Rule" or "Edit Rule".
    pub title: String,
    pub cancel: String,
    pub save: String,
    /// `validate_rule` passes on what the editor holds now.
    pub can_save: bool,
    /// Why Save is off: `validate_rule`'s words, while it refuses.
    pub problem: Option<String>,
    /// The account row's title and the account's address.
    pub account_title: String,
    pub account: String,
    pub name_title: String,
    /// The name when the editor opened.
    pub name: String,
    pub match_title: String,
    pub match_mode: RuleMatchChoice,
    pub match_options: Vec<RuleMatchOptionDto>,
    pub conditions: Vec<RuleConditionRowDto>,
    pub field_options: Vec<RuleFieldOptionDto>,
    pub op_options: Vec<RuleOpOptionDto>,
    pub actions: Vec<RuleActionRowDto>,
    pub action_options: Vec<RuleActionOptionDto>,
    pub labels: RuleEditorLabelsDto,
    /// "Stop after this rule".
    pub stop_after: bool,
    /// "Also apply to messages in this folder", offered only for a rule made
    /// from a message.
    pub also_apply: Option<bool>,
    /// The longest name or value Rust takes, in characters.
    pub max_chars: u32,
    /// A refusal of Save, shown for a few seconds in the editor.
    pub toast: Option<DialogToastDto>,
}

/// One condition row. `key` stays with the row while rows above it go.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RuleConditionRowDto {
    pub key: u32,
    pub field: RuleFieldChoice,
    pub op: RuleOpChoice,
    /// The value when the row was made.
    pub value: String,
    /// "Has attachment" hides the operator and the value.
    pub shows_value: bool,
}

/// One action row. `folder` is the folder button's words, for Move and Copy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RuleActionRowDto {
    pub key: u32,
    pub kind: RuleActionChoice,
    pub folder: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RuleMatchOptionDto {
    pub value: RuleMatchChoice,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RuleFieldOptionDto {
    pub value: RuleFieldChoice,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RuleOpOptionDto {
    pub value: RuleOpChoice,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RuleActionOptionDto {
    pub value: RuleActionChoice,
    pub label: String,
}

/// The editor's other words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RuleEditorLabelsDto {
    pub conditions: String,
    pub add_condition: String,
    pub actions: String,
    pub add_action: String,
    /// The drop-downs' and the value's names (GNOME's tooltips).
    pub field: String,
    pub operator: String,
    pub value: String,
    pub action: String,
    pub folder: String,
    pub remove: String,
    pub stop_title: String,
    pub stop_detail: String,
    pub also_apply: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rule_editor_rules::{ACTION_KINDS, field_at, op_at};

    #[test]
    fn each_choice_lists_in_the_editors_order_and_maps_both_ways() {
        for (index, choice) in RuleFieldChoice::ALL.into_iter().enumerate() {
            let field = field_at(index as u32);
            assert_eq!(RuleField::from(choice), field);
            assert_eq!(RuleFieldChoice::from(field), choice);
        }
        for (index, choice) in RuleOpChoice::ALL.into_iter().enumerate() {
            let op = op_at(index as u32);
            assert_eq!(RuleOp::from(choice), op);
            assert_eq!(RuleOpChoice::from(op), choice);
        }
        for choice in RuleMatchChoice::ALL {
            assert_eq!(RuleMatchChoice::from(RuleMatchMode::from(choice)), choice);
        }
        assert_eq!(RuleActionChoice::ALL.len(), ACTION_KINDS as usize);
        let folder = FolderId(4);
        for choice in RuleActionChoice::ALL {
            let action = choice.with_folder(folder);
            assert_eq!(RuleActionChoice::of(&action), choice);
            let kept = matches!(action, RuleAction::MoveToFolder(id) | RuleAction::CopyToFolder(id) if id == folder);
            assert_eq!(kept, choice.takes_folder(), "{choice:?}");
        }
    }
}
