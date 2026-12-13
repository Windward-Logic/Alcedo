//! How the mock answers the message-rule commands: as an account worker does
//! (`alcedo-sync/src/worker/mod.rs:922-949`, `worker/rules.rs`) over the
//! store's one rule table (`alcedo-store/src/rules.rs`), with each account's
//! server holding what [`MockServerScript`] says.
//!
//! Every rule command goes to the account's worker, so a command for an
//! account the engine does not have gets no answer at all (`runtime.rs:154-
//! 166`); a delete with an id no account has is only logged
//! (`route_rule_command`, `runtime.rs:849-869`). After an upsert, a delete or
//! a reorder the worker sets where each rule runs and sends the account's
//! `RulesUpdated` (`after_rule_mutation`); after Adopt too. A run sends the
//! message changes, the folder's list again when mail left it, and then a
//! `Status` line, never `RulesUpdated`.
//!
//! Not modelled: a lost connection (the worker retries a run after
//! reconnecting), a server that refuses the upload (the account falls back to
//! `Unavailable`), and the "IDLE" status a worker sends after each command
//! other than a run (the demo's flag and move answers leave it out too). A
//! run sends it, so the run's status line is replaced at once, as on the real
//! engine.

use std::collections::{HashMap, HashSet};

use alcedo_core::{
    AccountId, FolderId, MessageId, MessageRule, RuleId, RulePlan, SpecialUse, SyncEvent,
    plan_rules,
};
use alcedo_i18n::{ntr, tr};

use super::folders::then_idle;
use super::moves::{Destination, error};
use super::{EngineState, entry_of};
use crate::mock::{MockServerScript, refresh_rule_executions, rules_updated_event};

/// The flag changes of one run, grouped as the engine sends them: one batch
/// per (seen, flagged) change.
type FlagBatches = Vec<((Option<bool>, Option<bool>), Vec<MessageId>)>;

impl EngineState {
    /// The `RulesUpdated` each connected account's worker sends at start
    /// (`worker/session.rs:692-694`). An account waiting for sign-in never
    /// gets that far, so it sends none.
    pub(super) fn startup_rules(&mut self) -> Vec<SyncEvent> {
        let accounts: Vec<AccountId> = self
            .fixture
            .accounts
            .iter()
            .map(|account| account.id)
            .filter(|id| !self.fixture.account_state.needs_sign_in.contains_key(id))
            .collect();
        accounts
            .into_iter()
            .map(|account| self.rules_settled(account))
            .collect()
    }

    /// `after_rule_mutation` (`worker/rules.rs:175-187`): set where each of
    /// the account's rules runs, then its `RulesUpdated`.
    pub(super) fn rules_settled(&mut self, account: AccountId) -> SyncEvent {
        let folders = self.account_folders(account);
        let script = self.fixture.server_scripts.get(&account);
        refresh_rule_executions(&mut self.fixture.rules, account, script, &folders);
        rules_updated_event(account, &self.fixture.rules, script)
    }

    /// The store's `upsert_rule` (`rules.rs:136-188`): a negative position
    /// appends after the account's last rule; an id already stored keeps its
    /// account and when it was made (`ON CONFLICT(id) DO UPDATE` leaves those
    /// columns), the rest is replaced.
    pub(super) fn upsert_rule(&mut self, rule: MessageRule) -> Vec<SyncEvent> {
        let account = rule.account_id;
        if !self.has_worker(account) {
            return Vec::new();
        }
        let now = (self.clock)();
        let table = &mut self.fixture.rules;
        let position = if rule.position < 0 {
            table
                .iter()
                .filter(|stored| stored.account_id == account)
                .map(|stored| stored.position)
                .max()
                .unwrap_or(-1)
                + 1
        } else {
            rule.position
        };
        match table.iter_mut().find(|stored| stored.id == rule.id) {
            Some(stored) => {
                *stored = MessageRule {
                    id: stored.id,
                    account_id: stored.account_id,
                    created_at: stored.created_at,
                    position,
                    updated_at: now,
                    ..rule
                };
            }
            None => table.push(MessageRule {
                position,
                updated_at: now,
                ..rule
            }),
        }
        vec![self.rules_settled(account)]
    }

    /// `route_rule_command` finds the account holding the rule, whose worker
    /// deletes it (`rules.rs:190-196`).
    pub(super) fn delete_rule(&mut self, id: RuleId) -> Vec<SyncEvent> {
        let Some(account) = self.rule_owner(id) else {
            tracing::warn!(?id, "mock engine: delete rule: rule not found");
            return Vec::new();
        };
        self.fixture.rules.retain(|rule| rule.id != id);
        vec![self.rules_settled(account)]
    }

    /// The store's `reorder_rules` (`rules.rs:198-214`): each listed rule of
    /// the account takes its index as position (the last mention wins); rules
    /// not listed keep theirs, and ids of other accounts change nothing.
    pub(super) fn reorder_rules(&mut self, account: AccountId, ids: &[RuleId]) -> Vec<SyncEvent> {
        if !self.has_worker(account) {
            return Vec::new();
        }
        let now = (self.clock)();
        let positions: HashMap<RuleId, usize> = ids
            .iter()
            .enumerate()
            .map(|(position, id)| (*id, position))
            .collect();
        for rule in self
            .fixture
            .rules
            .iter_mut()
            .filter(|rule| rule.account_id == account)
        {
            if let Some(position) = positions.get(&rule.id) {
                rule.position = i32::try_from(*position).unwrap_or(i32::MAX);
                rule.updated_at = now;
            }
        }
        vec![self.rules_settled(account)]
    }

    /// `run_message_rules` (`worker/rules.rs:365-390`): the account's rules
    /// (only `rule_ids` when given) planned over the folder's messages by
    /// `plan_rules`, applied, then "Ran rules: …".
    pub(super) fn run_rules(
        &mut self,
        account: AccountId,
        folder: FolderId,
        rule_ids: Option<Vec<RuleId>>,
    ) -> Vec<SyncEvent> {
        if !self.has_worker(account) {
            return Vec::new();
        }
        let envelopes = self.sorted(|envelope| envelope.folder_id == folder);
        let wanted: Option<HashSet<RuleId>> = rule_ids.map(|ids| ids.into_iter().collect());
        let rules: Vec<MessageRule> = self
            .fixture
            .rules
            .iter()
            .filter(|rule| rule.account_id == account)
            .filter(|rule| wanted.as_ref().is_none_or(|ids| ids.contains(&rule.id)))
            .cloned()
            .collect();
        let plans = plan_rules(&rules, &envelopes, None);
        self.apply_rule_plans(account, folder, &plans)
    }

    /// `apply_rule_plans` (`worker/rules.rs:206-300`): each plan's copies at
    /// once (a refused copy stops the run there); then one flag batch per
    /// change, the moves to Trash, and one move batch per folder, through the
    /// demo's own flag and move answers (the engine runs the same worker
    /// functions for the user's own flag and move commands). The engine keeps
    /// the batches in hash maps, so their order varies; the demo sends them in
    /// the order first met. Any failure ends with one `Error` (a refused copy
    /// first, else the first refused batch) and no "Ran rules" line. Either way the
    /// worker then reports itself ready again, so "IDLE" replaces the status
    /// line at once (`worker/session.rs:418-424`, after each command batch).
    fn apply_rule_plans(
        &mut self,
        account: AccountId,
        folder: FolderId,
        plans: &[RulePlan],
    ) -> Vec<SyncEvent> {
        let mut updated = 0u32;
        let mut flag_batches: FlagBatches = Vec::new();
        let mut trash: Vec<MessageId> = Vec::new();
        let mut moves: Vec<(FolderId, Vec<MessageId>)> = Vec::new();
        let mut copy_failure: Option<String> = None;
        for plan in plans {
            if let Err(message) = self.copy_for_rules(account, plan) {
                copy_failure = Some(message);
                break;
            }
            updated += 1;
            if let Some(seen) = plan.seen {
                entry_of(&mut flag_batches, (Some(seen), None)).push(plan.message_id);
            }
            if let Some(flagged) = plan.flagged {
                entry_of(&mut flag_batches, (None, Some(flagged))).push(plan.message_id);
            }
            if plan.trash {
                trash.push(plan.message_id);
            } else if let Some(dest) = plan.moves {
                entry_of(&mut moves, dest).push(plan.message_id);
            }
        }

        let mut events = Vec::new();
        let mut batch_failure: Option<String> = None;
        for ((seen, flagged), ids) in flag_batches {
            events.extend(self.set_flags(&ids, seen, flagged));
        }
        if !trash.is_empty() {
            let answer = self.move_messages(&trash, Destination::Special(SpecialUse::Trash));
            keep_first_error(answer, &mut events, &mut batch_failure);
        }
        for (dest, ids) in moves {
            let answer = self.move_messages(&ids, Destination::Folder(dest));
            keep_first_error(answer, &mut events, &mut batch_failure);
        }
        // A clean move sends no removal, so the folder's list follows once,
        // after the whole run, failed or not (`resend_list_if_mail_left`).
        if plans.iter().any(RulePlan::takes_mail_out) {
            events.extend(self.restored_list(folder));
        }
        if let Some(message) = copy_failure.or(batch_failure) {
            events.push(error(Some(account), &message));
            return then_idle(account, events);
        }
        events.push(SyncEvent::Status {
            account,
            text: ntr!(
                "Ran rules: {n} message updated.",
                "Ran rules: {n} messages updated.",
                updated
            ),
        });
        then_idle(account, events)
    }

    /// The plan's copies, as `copy_message_to_folder` with `sync_dest: false`
    /// (`worker/moves.rs:371-407`, `plan_message_to_folder` 69-94): no event;
    /// a folder the account lacks or that holds no mail is refused, a copy
    /// into the message's own folder does nothing.
    fn copy_for_rules(&mut self, account: AccountId, plan: &RulePlan) -> Result<(), String> {
        let Some(original) = self
            .fixture
            .envelopes
            .iter()
            .find(|envelope| envelope.id == plan.message_id)
            .cloned()
        else {
            return Ok(());
        };
        let folders = self.account_folders(account);
        for dest in &plan.copies {
            if *dest == original.folder_id {
                continue;
            }
            let Some(folder) = folders.iter().find(|folder| folder.id == *dest) else {
                return Err(tr!("Folder not found"));
            };
            if !folder.selectable {
                return Err(tr!("Folder cannot hold messages"));
            }
            if self.fixture.failing_moves.contains(&original.id) {
                return Err("imap: UID COPY failed".to_string());
            }
            self.add_copy(original.clone(), *dest);
        }
        Ok(())
    }

    /// `adopt_server_rules` (`worker/rules.rs:190-204`, `worker/mod.rs:
    /// 945-949`): an account whose server cannot run rules is refused; any
    /// other gets Alcedo's rules on its server in place of the script there,
    /// each rule set to run where it can, and its `RulesUpdated`.
    pub(super) fn adopt_server_rules(&mut self, account: AccountId) -> Vec<SyncEvent> {
        if !self.has_worker(account) {
            return Vec::new();
        }
        let Some(script) = self.fixture.server_scripts.get_mut(&account) else {
            return vec![error(
                Some(account),
                "this account cannot run rules on the server",
            )];
        };
        *script = MockServerScript::Alcedo;
        vec![self.rules_settled(account)]
    }

    /// The account holding rule `id`, if any.
    /// Every rule the demo holds, for tests.
    #[cfg(test)]
    pub(crate) fn rules_held(&self) -> &[MessageRule] {
        &self.fixture.rules
    }

    pub(super) fn rule_owner(&self, id: RuleId) -> Option<AccountId> {
        self.fixture
            .rules
            .iter()
            .find(|rule| rule.id == id)
            .map(|rule| rule.account_id)
    }

    /// Removing an account deletes its rules with it (`ON DELETE CASCADE`,
    /// `migrations/011_message_rules.sql:3`), and its worker's server state.
    pub(super) fn forget_rules_of(&mut self, account: AccountId) {
        self.fixture.rules.retain(|rule| rule.account_id != account);
        self.fixture.server_scripts.remove(&account);
    }

    /// Whether the engine runs a worker for `account`, which every rule
    /// command needs.
    fn has_worker(&self, account: AccountId) -> bool {
        let known = self.fixture.accounts.iter().any(|a| a.id == account);
        if !known {
            tracing::debug!("mock engine: no worker for a rule command");
        }
        known
    }
}

/// Pass on `answer` without its `Error`s, keeping the first one's text: the
/// worker reports a run's failures as one error at the end.
fn keep_first_error(
    answer: Vec<SyncEvent>,
    events: &mut Vec<SyncEvent>,
    failure: &mut Option<String>,
) {
    for event in answer {
        match event {
            SyncEvent::Error { message, .. } => {
                failure.get_or_insert(message);
            }
            other => events.push(other),
        }
    }
}
