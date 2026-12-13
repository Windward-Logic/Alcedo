//! Message rules on screen: GNOME's Rules dialog (an account's rules, their
//! order, Run, the server-rules banner) and the rule editor, which also
//! opens on its own ("Create Rule…" from a message). Everything the page
//! sends about rules is one [`RulesAction`] inside `Intent::Rules`;
//! everything it shows is in [`RulesDto`]. Tasks 5.12 to 5.14 grow both here.
//!
//! Rule matching stays in `alcedo-core`; the page only draws and sends. No
//! type here is logged: rule values hold addresses and folder names.

use alcedo_core::{AccountId, RuleId};
use serde::{Deserialize, Serialize};

use super::{ConfirmDto, DialogToastDto};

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

/// The rules' part of the screen. Empty while none of it is shown.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RulesDto {
    /// The Rules dialog, while it is open.
    pub dialog: Option<RulesDialogDto>,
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
    /// The list's name for screen readers.
    pub list_label: String,
    /// The account's rules, in the order they run.
    pub rows: Vec<RuleRowDto>,
    /// What shows instead of the list when there is no rule or no account.
    pub empty: Option<RulesEmptyDto>,
    pub toolbar: RulesToolbarDto,
    /// "Delete rule?", while it is asked.
    pub question: Option<ConfirmDto>,
    /// A refusal, shown for a few seconds in the dialog.
    pub toast: Option<DialogToastDto>,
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
    /// Whether Add and Edit open the editor (5.13 builds it).
    pub can_add: bool,
    pub can_edit: bool,
    /// Run needs a rule switched on.
    pub can_run: bool,
}
