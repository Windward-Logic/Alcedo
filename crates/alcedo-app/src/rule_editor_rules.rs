//! The rule editor's own rules, shared with GNOME's editor (`alcedo-ui`
//! `rule_editor.rs` and `mail/rules.rs` call these): the order and words of
//! its drop-downs, the index helpers GNOME's drop-downs use, a blank rule for
//! an account and the rule "Create Rule…" builds from a message. Pure: the id
//! and the time are given, and checking a rule is `alcedo_core::validate_rule`.

use alcedo_core::{
    AccountId, Envelope, FolderId, MessageRule, RuleAction, RuleCondition, RuleExecution,
    RuleField, RuleId, RuleMatchMode, RuleOp, default_stop_processing,
};
use alcedo_i18n::{trf, trs};
use chrono::{DateTime, Utc};

/// The condition fields, in the order the editor lists them.
pub const FIELDS: [RuleField; 6] = [
    RuleField::From,
    RuleField::To,
    RuleField::Cc,
    RuleField::Recipient,
    RuleField::Subject,
    RuleField::HasAttachment,
];

/// The operators, in the order the editor lists them.
pub const OPS: [RuleOp; 6] = [
    RuleOp::Contains,
    RuleOp::NotContains,
    RuleOp::Is,
    RuleOp::IsNot,
    RuleOp::StartsWith,
    RuleOp::EndsWith,
];

/// The action types' indexes, in the order the editor lists them. Indexes 0
/// and 1 take a folder.
pub const ACTION_KINDS: u32 = 7;

pub fn field_index(field: RuleField) -> u32 {
    FIELDS.iter().position(|f| *f == field).unwrap_or(0) as u32
}

pub fn op_index(op: RuleOp) -> u32 {
    OPS.iter().position(|o| *o == op).unwrap_or(0) as u32
}

/// The field at a drop-down index; From for an index past the end.
pub fn field_at(index: u32) -> RuleField {
    FIELDS
        .get(index as usize)
        .copied()
        .unwrap_or(RuleField::From)
}

/// The operator at a drop-down index; "contains" for an index past the end.
pub fn op_at(index: u32) -> RuleOp {
    OPS.get(index as usize).copied().unwrap_or(RuleOp::Contains)
}

/// The words of [`FIELDS`], in that order.
pub fn field_labels() -> Vec<&'static str> {
    vec![
        trs!("From"),
        trs!("To"),
        trs!("Cc"),
        trs!("Recipient"),
        trs!("Subject"),
        trs!("Has attachment"),
    ]
}

/// The words of [`OPS`], in that order.
pub fn op_labels() -> Vec<&'static str> {
    vec![
        trs!("contains"),
        trs!("does not contain"),
        trs!("is"),
        trs!("is not"),
        trs!("starts with"),
        trs!("ends with"),
    ]
}

/// The words of the action types, by [`action_kind_index`].
pub fn action_labels() -> Vec<&'static str> {
    vec![
        trs!("Move to folder"),
        trs!("Copy to folder"),
        trs!("Mark as read"),
        trs!("Mark as unread"),
        trs!("Star"),
        trs!("Unstar"),
        trs!("Move to Trash"),
    ]
}

pub fn action_kind_index(action: &RuleAction) -> u32 {
    match action {
        RuleAction::MoveToFolder(_) => 0,
        RuleAction::CopyToFolder(_) => 1,
        RuleAction::MarkRead => 2,
        RuleAction::MarkUnread => 3,
        RuleAction::Star => 4,
        RuleAction::Unstar => 5,
        RuleAction::MoveToTrash => 6,
    }
}

/// The action at a drop-down index, with `folder` for the two that take one;
/// Move to Trash for an index past the end (GNOME's last entry).
pub fn action_at(index: u32, folder: FolderId) -> RuleAction {
    match index {
        0 => RuleAction::MoveToFolder(folder),
        1 => RuleAction::CopyToFolder(folder),
        2 => RuleAction::MarkRead,
        3 => RuleAction::MarkUnread,
        4 => RuleAction::Star,
        5 => RuleAction::Unstar,
        _ => RuleAction::MoveToTrash,
    }
}

/// Whether the action at `index` takes a folder (Move and Copy).
pub fn is_folder_action_index(index: u32) -> bool {
    index == 0 || index == 1
}

pub fn match_row_index(mode: RuleMatchMode) -> u32 {
    match mode {
        RuleMatchMode::All => 0,
        RuleMatchMode::Any => 1,
    }
}

pub fn match_mode_at(index: u32) -> RuleMatchMode {
    if index == 1 {
        RuleMatchMode::Any
    } else {
        RuleMatchMode::All
    }
}

/// A blank rule for `account` ("Add Rule"): on, appended after the others
/// (`position` -1), all conditions, nothing to stop.
pub fn new_rule_for_account(account: AccountId, id: RuleId, now: DateTime<Utc>) -> MessageRule {
    MessageRule {
        id,
        account_id: account,
        name: String::new(),
        enabled: true,
        position: -1,
        match_mode: RuleMatchMode::All,
        stop_processing: default_stop_processing(&[]),
        conditions: Vec::new(),
        actions: Vec::new(),
        execution: RuleExecution::Client,
        created_at: now,
        updated_at: now,
    }
}

/// The rule "Create Rule…" starts from (GNOME `mail/rules.rs:141-183`): named
/// "Mail from {sender}", `From is <address>`, Move to a folder not chosen yet,
/// stop after it. The sender is the first From address's name, else its
/// address, else "sender".
pub fn rule_from_message(envelope: &Envelope, id: RuleId, now: DateTime<Utc>) -> MessageRule {
    let from = envelope.from.first();
    let shown = from
        .and_then(|address| address.name.as_deref())
        .filter(|name| !name.is_empty())
        .or_else(|| from.map(|address| address.email.as_str()))
        .unwrap_or("sender");
    MessageRule {
        id,
        account_id: envelope.account_id,
        name: trf!("Mail from {sender}", sender = shown),
        enabled: true,
        position: -1,
        match_mode: RuleMatchMode::All,
        stop_processing: true,
        conditions: vec![RuleCondition {
            field: RuleField::From,
            op: RuleOp::Is,
            value: from
                .map(|address| address.email.clone())
                .unwrap_or_default(),
        }],
        actions: vec![RuleAction::MoveToFolder(FolderId(0))],
        execution: RuleExecution::Client,
        created_at: now,
        updated_at: now,
    }
}

#[cfg(test)]
mod tests {
    use alcedo_core::{Address, validate_rule};
    use chrono::TimeZone;
    use uuid::Uuid;

    use super::*;

    fn at() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 13, 9, 0, 0).unwrap()
    }

    fn account() -> AccountId {
        AccountId(Uuid::from_u128(1))
    }

    fn id() -> RuleId {
        RuleId(Uuid::from_u128(42))
    }

    /// A demo message of `account()`, from `from`.
    fn envelope(from: Vec<Address>) -> Envelope {
        let mut envelope = crate::mock_engine::MockFixture::standard(at()).envelopes[0].clone();
        envelope.account_id = account();
        envelope.folder_id = FolderId(12);
        envelope.from = from;
        envelope
    }

    #[test]
    fn every_field_and_operator_round_trips_through_its_index() {
        for (index, field) in FIELDS.iter().enumerate() {
            assert_eq!(field_index(*field), index as u32);
            assert_eq!(field_at(index as u32), *field);
        }
        for (index, op) in OPS.iter().enumerate() {
            assert_eq!(op_index(*op), index as u32);
            assert_eq!(op_at(index as u32), *op);
        }
        assert_eq!(field_labels().len(), FIELDS.len());
        assert_eq!(op_labels().len(), OPS.len());
    }

    #[test]
    fn an_index_past_the_end_falls_back_to_the_first_choice() {
        assert_eq!(field_at(99), RuleField::From);
        assert_eq!(op_at(99), RuleOp::Contains);
        assert_eq!(match_mode_at(99), RuleMatchMode::All);
        assert_eq!(action_at(99, FolderId(3)), RuleAction::MoveToTrash);
    }

    #[test]
    fn every_action_round_trips_and_only_move_and_copy_keep_the_folder() {
        let folder = FolderId(3);
        assert_eq!(action_labels().len(), ACTION_KINDS as usize);
        for index in 0..ACTION_KINDS {
            let action = action_at(index, folder);
            assert_eq!(action_kind_index(&action), index);
            let keeps = matches!(
                action,
                RuleAction::MoveToFolder(kept) | RuleAction::CopyToFolder(kept) if kept == folder
            );
            assert_eq!(keeps, is_folder_action_index(index), "index {index}");
        }
    }

    #[test]
    fn match_mode_round_trips() {
        for mode in [RuleMatchMode::All, RuleMatchMode::Any] {
            assert_eq!(match_mode_at(match_row_index(mode)), mode);
        }
    }

    #[test]
    fn a_new_rule_is_on_appended_and_not_yet_valid() {
        let rule = new_rule_for_account(account(), id(), at());
        assert_eq!((rule.id, rule.account_id), (id(), account()));
        assert!(rule.enabled);
        assert_eq!(rule.position, -1);
        assert!(!rule.stop_processing);
        assert_eq!(rule.execution, RuleExecution::Client);
        assert_eq!((rule.created_at, rule.updated_at), (at(), at()));
        assert_eq!(validate_rule(&rule), Err("Enter a name."));
    }

    #[test]
    fn a_rule_from_a_message_matches_its_sender_and_waits_for_a_folder() {
        let from = vec![Address {
            name: Some("Northwind Deals".into()),
            email: "deals@northwind.example".into(),
        }];
        let rule = rule_from_message(&envelope(from), id(), at());
        assert_eq!(rule.name, "Mail from Northwind Deals");
        assert_eq!(rule.account_id, account());
        assert_eq!(
            rule.conditions,
            vec![RuleCondition {
                field: RuleField::From,
                op: RuleOp::Is,
                value: "deals@northwind.example".into(),
            }]
        );
        assert_eq!(rule.actions, vec![RuleAction::MoveToFolder(FolderId(0))]);
        assert!(rule.stop_processing);
        assert_eq!(rule.position, -1);
        assert_eq!(validate_rule(&rule), Err("Choose a folder."));
    }

    #[test]
    fn a_sender_without_a_name_is_named_by_address_and_none_by_sender() {
        let bare = vec![Address {
            name: Some(String::new()),
            email: "bob@example.com".into(),
        }];
        let named = rule_from_message(&envelope(bare), id(), at());
        assert_eq!(named.name, "Mail from bob@example.com");

        let nobody = rule_from_message(&envelope(Vec::new()), id(), at());
        assert_eq!(nobody.name, "Mail from sender");
        assert_eq!(nobody.conditions[0].value, "");
        assert_eq!(validate_rule(&nobody), Err("Add a condition."));
    }
}
