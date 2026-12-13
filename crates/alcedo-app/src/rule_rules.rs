//! The Rules dialog's own rules, shared with GNOME's dialog (`alcedo-ui`
//! `rules.rs` and `mail/rules.rs` call these): the order after a drag or a
//! Move Up/Down, the order shown before the engine answers, a row's summary,
//! the line above the list, the rules a Run sends, and what the dialog shows
//! of the server's own filters. Pure: rule matching itself stays in
//! `alcedo-core`.

use std::collections::{HashMap, HashSet};

use alcedo_core::{
    Folder, MessageRule, RuleExecution, RuleId, ServerRulesPreview, ServerRulesStatus, rule_summary,
};
use alcedo_i18n::{ntr, trs};

/// A row dragged onto another: `dragged` goes in front of `target` (GNOME's
/// drop). False when they are the same rule or `dragged` is not listed; the
/// caller checks that `target` is listed, as GNOME's rows always are.
pub fn reorder_ids_insert_before(ids: &mut Vec<RuleId>, dragged: RuleId, target: RuleId) -> bool {
    if dragged == target {
        return false;
    }
    let Some(from) = ids.iter().position(|id| *id == dragged) else {
        return false;
    };
    ids.remove(from);
    let Some(to) = ids.iter().position(|id| *id == target) else {
        return false;
    };
    ids.insert(to, dragged);
    true
}

/// Move Up: `rule` changes place with the rule above it. `None` for the
/// first rule or a rule not listed.
pub fn ids_moved_up(ids: &[RuleId], rule: RuleId) -> Option<Vec<RuleId>> {
    let at = ids.iter().position(|id| *id == rule)?;
    let above = at.checked_sub(1)?;
    let mut moved = ids.to_vec();
    moved.swap(above, at);
    Some(moved)
}

/// Move Down: `rule` changes place with the rule below it. `None` for the
/// last rule or a rule not listed.
pub fn ids_moved_down(ids: &[RuleId], rule: RuleId) -> Option<Vec<RuleId>> {
    let at = ids.iter().position(|id| *id == rule)?;
    if at + 1 >= ids.len() {
        return None;
    }
    let mut moved = ids.to_vec();
    moved.swap(at, at + 1);
    Some(moved)
}

/// The order shown at once after a reorder, before the engine's
/// `RulesUpdated` (GNOME `mail/rules.rs:42-61`): the rules named in `ids`
/// first, in that order, then the others in their old order, numbered again
/// from 0. An id named twice or not in `rules` is skipped.
pub fn reorder_rules(rules: &[MessageRule], ids: &[RuleId]) -> Vec<MessageRule> {
    let by_id: HashMap<RuleId, &MessageRule> = rules.iter().map(|rule| (rule.id, rule)).collect();
    let mut placed: HashSet<RuleId> = HashSet::with_capacity(rules.len());
    let named = ids.iter().filter_map(|id| by_id.get(id).copied());
    let mut reordered: Vec<MessageRule> = Vec::with_capacity(rules.len());
    for rule in named.chain(rules.iter()) {
        if !placed.insert(rule.id) {
            continue;
        }
        let mut rule = rule.clone();
        rule.position = i32::try_from(reordered.len()).unwrap_or(i32::MAX);
        reordered.push(rule);
    }
    reordered
}

/// The rules a Run applies: those switched on, in order (GNOME's Run).
pub fn enabled_rule_ids(rules: &[MessageRule]) -> Vec<RuleId> {
    rules
        .iter()
        .filter(|rule| rule.enabled)
        .map(|rule| rule.id)
        .collect()
}

/// The line above the list: where the account's rules run.
pub fn banner_message(server_rules: &ServerRulesStatus) -> &'static str {
    match server_rules {
        ServerRulesStatus::Ready => {
            trs!("These rules run on the server, including when Alcedo is closed.")
        }
        ServerRulesStatus::ForeignActive { .. } => {
            trs!("This account already has server filters. Alcedo rules run on this computer.")
        }
        ServerRulesStatus::Unavailable | ServerRulesStatus::Unknown => {
            trs!("These rules run on this computer when Alcedo checks the Inbox.")
        }
    }
}

/// Whether the dialog offers "Use server instead…": only while another mail
/// program's filters run on the server (GNOME's button).
pub fn offers_server_adoption(server_rules: &ServerRulesStatus) -> bool {
    matches!(server_rules, ServerRulesStatus::ForeignActive { .. })
}

/// Why Alcedo's rules cannot be put on this account's server, or `None` when
/// they can (another program's filters are there now). `Ready` is refused
/// too: Alcedo's rules already run there, so there is nothing to replace.
pub fn adopt_refusal(server_rules: &ServerRulesStatus) -> Option<&'static str> {
    match server_rules {
        ServerRulesStatus::ForeignActive { .. } => None,
        ServerRulesStatus::Ready => Some(trs!(
            "These rules run on the server, including when Alcedo is closed."
        )),
        ServerRulesStatus::Unavailable | ServerRulesStatus::Unknown => {
            Some(server_cannot_run_rules())
        }
    }
}

/// The words for an account whose server cannot run Alcedo's rules: the
/// refusal of "Use server instead…", from Rust or from the engine.
pub fn server_cannot_run_rules() -> &'static str {
    trs!("This account cannot run rules on the server.")
}

/// The server's filters the dialog shows under "On the server": a preview
/// with filters Alcedo can show or filters it cannot (GNOME shows the group
/// whatever the status; the engine sends a preview only for another
/// program's script).
pub fn shown_server_preview(preview: Option<&ServerRulesPreview>) -> Option<&ServerRulesPreview> {
    preview.filter(|preview| !preview.rules.is_empty() || preview.unsupported_count > 0)
}

/// The "Other server filters" row's second line: how many filters Alcedo
/// cannot show.
pub fn other_server_filters_detail(count: u32) -> String {
    ntr!(
        "{n} more filter Alcedo can’t display",
        "{n} more filters Alcedo can’t display",
        count
    )
}

/// What shows when the account has no rule of its own: GNOME's "No message
/// rules" page when the server shows nothing either; with the server's
/// filters above, only "None on this computer".
pub fn shows_rules_empty_page(has_rules: bool, shows_server_preview: bool) -> bool {
    !has_rules && !shows_server_preview
}

/// A row's second line: the first condition and the first action, and where
/// the rule runs when the server runs rules or the rules run in both places.
pub fn list_subtitle(
    rule: &MessageRule,
    folders: &[Folder],
    server_rules: &ServerRulesStatus,
    rules: &[MessageRule],
) -> String {
    let base = rule_summary(rule, folders);
    let has_server = rules.iter().any(|r| r.execution == RuleExecution::Server);
    let has_client = rules.iter().any(|r| r.execution == RuleExecution::Client);
    let mixed = has_server && has_client;
    let show_suffix = matches!(server_rules, ServerRulesStatus::Ready) || mixed;
    if !show_suffix {
        return base;
    }
    let suffix = if rule.execution == RuleExecution::Server {
        trs!(" · On the server")
    } else {
        trs!(" · On this computer")
    };
    format!("{base}{suffix}")
}

#[cfg(test)]
mod tests {
    use alcedo_core::{AccountId, RuleAction, RuleCondition, RuleField, RuleMatchMode, RuleOp};
    use chrono::{TimeZone, Utc};
    use uuid::Uuid;

    use super::*;

    fn rule_id(n: u8) -> RuleId {
        RuleId(Uuid::from_bytes([n; 16]))
    }

    fn a_rule(n: u8, enabled: bool, execution: RuleExecution) -> MessageRule {
        let at = Utc.with_ymd_and_hms(2026, 1, 5, 9, 0, 0).unwrap();
        MessageRule {
            id: rule_id(n),
            account_id: AccountId(Uuid::from_u128(1)),
            name: format!("Rule {n}"),
            enabled,
            position: i32::from(n),
            match_mode: RuleMatchMode::All,
            stop_processing: false,
            conditions: vec![RuleCondition {
                field: RuleField::Subject,
                op: RuleOp::Contains,
                value: "invoice".into(),
            }],
            actions: vec![RuleAction::Star],
            execution,
            created_at: at,
            updated_at: at,
        }
    }

    fn ids(rules: &[MessageRule]) -> Vec<RuleId> {
        rules.iter().map(|rule| rule.id).collect()
    }

    // GNOME's six tests of the drop, moved with it.

    #[test]
    fn reorder_ids_insert_before_moves_later_item_before_first() {
        let (a, b, c) = (rule_id(1), rule_id(2), rule_id(3));
        let mut ids = vec![a, b, c];
        assert!(reorder_ids_insert_before(&mut ids, c, a));
        assert_eq!(ids, vec![c, a, b]);
    }

    #[test]
    fn reorder_ids_insert_before_moves_first_before_last() {
        let (a, b, c) = (rule_id(1), rule_id(2), rule_id(3));
        let mut ids = vec![a, b, c];
        assert!(reorder_ids_insert_before(&mut ids, a, c));
        assert_eq!(ids, vec![b, a, c]);
    }

    #[test]
    fn reorder_ids_insert_before_adjacent_identity() {
        let (a, b) = (rule_id(1), rule_id(2));
        let mut ids = vec![a, b];
        let before = ids.clone();
        assert!(reorder_ids_insert_before(&mut ids, a, b));
        assert_eq!(ids, before);
    }

    #[test]
    fn reorder_ids_insert_before_rejects_self() {
        let (a, b) = (rule_id(1), rule_id(2));
        let mut ids = vec![a, b];
        assert!(!reorder_ids_insert_before(&mut ids, a, a));
        assert_eq!(ids, vec![a, b]);
    }

    #[test]
    fn reorder_ids_insert_before_rejects_missing_id() {
        let (a, b, missing) = (rule_id(1), rule_id(2), rule_id(9));
        let mut ids = vec![a, b];
        assert!(!reorder_ids_insert_before(&mut ids, missing, a));
        assert_eq!(ids, vec![a, b]);
    }

    #[test]
    fn reorder_ids_insert_before_two_item_swap() {
        let (a, b) = (rule_id(1), rule_id(2));
        let mut ids = vec![a, b];
        assert!(reorder_ids_insert_before(&mut ids, b, a));
        assert_eq!(ids, vec![b, a]);
    }

    #[test]
    fn move_up_swaps_with_the_rule_above_and_not_past_the_top() {
        let (a, b, c) = (rule_id(1), rule_id(2), rule_id(3));
        assert_eq!(ids_moved_up(&[a, b, c], c), Some(vec![a, c, b]));
        assert_eq!(ids_moved_up(&[a, b, c], a), None);
        assert_eq!(ids_moved_up(&[a, b], rule_id(9)), None);
    }

    #[test]
    fn move_down_swaps_with_the_rule_below_and_not_past_the_end() {
        let (a, b, c) = (rule_id(1), rule_id(2), rule_id(3));
        assert_eq!(ids_moved_down(&[a, b, c], a), Some(vec![b, a, c]));
        assert_eq!(ids_moved_down(&[a, b, c], c), None);
        assert_eq!(ids_moved_down(&[a, b], rule_id(9)), None);
    }

    #[test]
    fn the_order_shown_puts_the_named_rules_first_and_numbers_them_again() {
        let rules = [1, 2, 3].map(|n| a_rule(n, true, RuleExecution::Client));
        let shown = reorder_rules(&rules, &[rule_id(3), rule_id(1)]);
        assert_eq!(ids(&shown), vec![rule_id(3), rule_id(1), rule_id(2)]);
        let positions: Vec<i32> = shown.iter().map(|rule| rule.position).collect();
        assert_eq!(positions, vec![0, 1, 2]);
        assert_eq!(shown[0].name, "Rule 3", "the rules themselves are kept");
    }

    #[test]
    fn the_order_shown_skips_unknown_and_repeated_ids() {
        let rules = [1, 2].map(|n| a_rule(n, true, RuleExecution::Client));
        let shown = reorder_rules(&rules, &[rule_id(9), rule_id(2), rule_id(2)]);
        assert_eq!(ids(&shown), vec![rule_id(2), rule_id(1)]);
    }

    #[test]
    fn a_run_sends_only_the_rules_switched_on_in_order() {
        let rules = [
            a_rule(1, true, RuleExecution::Client),
            a_rule(2, false, RuleExecution::Client),
            a_rule(3, true, RuleExecution::Client),
        ];
        assert_eq!(enabled_rule_ids(&rules), vec![rule_id(1), rule_id(3)]);
        assert!(enabled_rule_ids(&[a_rule(1, false, RuleExecution::Client)]).is_empty());
    }

    #[test]
    fn the_banner_says_where_the_rules_run() {
        let local = "These rules run on this computer when Alcedo checks the Inbox.";
        assert_eq!(banner_message(&ServerRulesStatus::Unknown), local);
        assert_eq!(banner_message(&ServerRulesStatus::Unavailable), local);
        assert_eq!(
            banner_message(&ServerRulesStatus::Ready),
            "These rules run on the server, including when Alcedo is closed."
        );
        let foreign = ServerRulesStatus::ForeignActive {
            name: "roundcube".into(),
        };
        assert_eq!(
            banner_message(&foreign),
            "This account already has server filters. Alcedo rules run on this computer."
        );
    }

    fn foreign() -> ServerRulesStatus {
        ServerRulesStatus::ForeignActive {
            name: "roundcube".into(),
        }
    }

    fn preview(filters: usize, unsupported: u32) -> ServerRulesPreview {
        let filter = alcedo_core::ServerRuleView {
            name: "Receipts".into(),
            match_mode: RuleMatchMode::All,
            stop_processing: false,
            conditions: Vec::new(),
            actions: vec![alcedo_core::ServerRuleAction::Star],
        };
        ServerRulesPreview {
            script_name: "roundcube".into(),
            fingerprint: "f".into(),
            rules: vec![filter; filters],
            unsupported_count: unsupported,
        }
    }

    #[test]
    fn the_banner_never_names_the_other_programs_script() {
        let named = ServerRulesStatus::ForeignActive {
            name: "secret-script".into(),
        };
        assert!(!banner_message(&named).contains("secret-script"));
    }

    #[test]
    fn only_another_programs_filters_offer_to_use_the_server_instead() {
        assert!(offers_server_adoption(&foreign()));
        for status in [
            ServerRulesStatus::Unknown,
            ServerRulesStatus::Unavailable,
            ServerRulesStatus::Ready,
        ] {
            assert!(!offers_server_adoption(&status), "{status:?}");
        }
    }

    #[test]
    fn an_account_whose_server_cannot_run_rules_refuses_adoption_with_a_reason() {
        let cannot = "This account cannot run rules on the server.";
        assert_eq!(adopt_refusal(&ServerRulesStatus::Unavailable), Some(cannot));
        assert_eq!(adopt_refusal(&ServerRulesStatus::Unknown), Some(cannot));
        assert_eq!(
            adopt_refusal(&ServerRulesStatus::Ready),
            Some("These rules run on the server, including when Alcedo is closed.")
        );
        assert_eq!(adopt_refusal(&foreign()), None);
    }

    #[test]
    fn the_server_group_shows_only_a_preview_with_something_in_it() {
        assert!(shown_server_preview(None).is_none());
        assert!(shown_server_preview(Some(&preview(0, 0))).is_none());
        let shown = preview(3, 0);
        assert_eq!(shown_server_preview(Some(&shown)), Some(&shown));
        let hidden_only = preview(0, 2);
        assert_eq!(shown_server_preview(Some(&hidden_only)), Some(&hidden_only));
    }

    #[test]
    fn the_filters_alcedo_cannot_show_are_counted_in_singular_and_plural() {
        assert_eq!(
            other_server_filters_detail(1),
            "1 more filter Alcedo can’t display"
        );
        assert_eq!(
            other_server_filters_detail(2),
            "2 more filters Alcedo can’t display"
        );
    }

    #[test]
    fn with_no_rule_the_empty_page_shows_only_when_the_server_shows_nothing() {
        assert!(shows_rules_empty_page(false, false));
        assert!(
            !shows_rules_empty_page(false, true),
            "None on this computer"
        );
        assert!(!shows_rules_empty_page(true, false));
        assert!(!shows_rules_empty_page(true, true));
    }

    #[test]
    fn a_rule_running_here_only_shows_its_summary() {
        let rule = a_rule(1, true, RuleExecution::Client);
        let subtitle = list_subtitle(
            &rule,
            &[],
            &ServerRulesStatus::Unavailable,
            std::slice::from_ref(&rule),
        );
        assert_eq!(subtitle, "Subject contains invoice → Star");
    }

    #[test]
    fn with_the_server_ready_each_row_says_where_it_runs() {
        let on_server = a_rule(1, true, RuleExecution::Server);
        let here = a_rule(2, true, RuleExecution::Client);
        let rules = [on_server.clone(), here.clone()];
        let ready = ServerRulesStatus::Ready;
        assert_eq!(
            list_subtitle(&on_server, &[], &ready, &rules),
            "Subject contains invoice → Star · On the server"
        );
        assert_eq!(
            list_subtitle(&here, &[], &ready, &rules),
            "Subject contains invoice → Star · On this computer"
        );
    }

    #[test]
    fn rules_split_between_server_and_computer_say_where_even_when_not_ready() {
        let on_server = a_rule(1, true, RuleExecution::Server);
        let here = a_rule(2, true, RuleExecution::Client);
        let rules = [on_server, here.clone()];
        assert_eq!(
            list_subtitle(&here, &[], &ServerRulesStatus::Unknown, &rules),
            "Subject contains invoice → Star · On this computer"
        );
    }
}
