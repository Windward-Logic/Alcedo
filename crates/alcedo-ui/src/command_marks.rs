//! Which engine errors answer something the person just did.
//!
//! The toast rule for sync errors hides network failures in the first 30
//! seconds after start, while offline, and after one toast per outage. That is
//! right for background sync and wrong for the answer to a save: a rule or a
//! folder that failed to save would then be lost without a word. The engine
//! does not say which error answers which command, so each command of the
//! person's own marks its account, and the first error for that account inside
//! the grace period always shows. Time is passed in; nothing here reads a clock.

use std::collections::HashMap;
use std::time::Instant;

use alcedo_core::{AccountId, FolderId, SYNC_NETWORK_TOAST_GRACE, UiCommand};

/// The account a command of the person's own speaks for, as the engine names
/// it in an error. `None` for a command that is not marked: "Sync now" is the
/// background sync the filter is for, and contact saves send from their own
/// component. `folder_account` finds the account a folder belongs to.
pub(crate) fn command_marks_account(
    command: &UiCommand,
    folder_account: impl Fn(FolderId) -> Option<AccountId>,
) -> Option<AccountId> {
    match command {
        UiCommand::UpsertMessageRule(rule) => Some(rule.account_id),
        UiCommand::ReorderMessageRules { account, .. }
        | UiCommand::RunMessageRules { account, .. }
        | UiCommand::AdoptServerRules(account)
        | UiCommand::CreateFolder { account, .. }
        | UiCommand::UpdateAccount { id: account, .. } => Some(*account),
        UiCommand::RenameFolder { id, .. }
        | UiCommand::DeleteFolder(id)
        | UiCommand::EmptyFolder(id) => folder_account(*id),
        UiCommand::UpsertIdentity(identity) => Some(identity.account_id),
        UiCommand::UpsertSignature(signature) => Some(signature.account_id),
        _ => None,
    }
}

/// When the person last sent a marked command, per account. At most one entry
/// per account.
#[derive(Debug, Default)]
pub(crate) struct CommandMarks {
    sent_at: HashMap<AccountId, Instant>,
}

impl CommandMarks {
    pub(crate) fn mark(&mut self, account: AccountId, now: Instant) {
        self.sent_at.insert(account, now);
    }

    /// Whether an engine error for `account` answers a command sent within the
    /// grace period. The mark is used up either way: only the first error after
    /// a command is its answer.
    pub(crate) fn take_answer(&mut self, account: Option<AccountId>, now: Instant) -> bool {
        let Some(sent_at) = account.and_then(|account| self.sent_at.remove(&account)) else {
            return false;
        };
        now.saturating_duration_since(sent_at) < SYNC_NETWORK_TOAST_GRACE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const ACCOUNT: AccountId = AccountId(uuid::Uuid::from_u128(1));
    const OTHER: AccountId = AccountId(uuid::Uuid::from_u128(2));

    fn after(start: Instant, seconds: u64) -> Instant {
        start + Duration::from_secs(seconds)
    }

    #[test]
    fn the_first_error_after_a_save_answers_it_and_the_next_does_not() {
        let start = Instant::now();
        let mut marks = CommandMarks::default();
        marks.mark(ACCOUNT, start);

        assert!(marks.take_answer(Some(ACCOUNT), after(start, 3)));
        assert!(!marks.take_answer(Some(ACCOUNT), after(start, 4)));
    }

    #[test]
    fn the_mark_ends_with_the_grace_period_and_is_used_up_by_a_late_error() {
        let start = Instant::now();
        let mut marks = CommandMarks::default();
        marks.mark(ACCOUNT, start);

        assert!(!marks.take_answer(Some(ACCOUNT), after(start, 30)));
        assert!(!marks.take_answer(Some(ACCOUNT), after(start, 31)));
    }

    #[test]
    fn a_mark_is_for_its_own_account_and_never_for_an_error_naming_none() {
        let start = Instant::now();
        let mut marks = CommandMarks::default();
        marks.mark(ACCOUNT, start);

        assert!(!marks.take_answer(Some(OTHER), after(start, 1)));
        assert!(!marks.take_answer(None, after(start, 1)));
        assert!(marks.take_answer(Some(ACCOUNT), after(start, 2)));
    }

    #[test]
    fn only_the_persons_own_saves_and_edits_mark_an_account() {
        let folder_account = |id: FolderId| (id == FolderId(7)).then_some(ACCOUNT);

        let marked = [
            UiCommand::AdoptServerRules(ACCOUNT),
            UiCommand::DeleteFolder(FolderId(7)),
            UiCommand::EmptyFolder(FolderId(7)),
        ];
        for command in &marked {
            assert_eq!(
                command_marks_account(command, folder_account),
                Some(ACCOUNT),
                "{command:?}"
            );
        }
        // A folder the app no longer knows names no account.
        assert_eq!(
            command_marks_account(&UiCommand::DeleteFolder(FolderId(8)), folder_account),
            None
        );
        // "Sync now" stays under the filter.
        assert_eq!(
            command_marks_account(&UiCommand::SyncFolder(FolderId(7)), folder_account),
            None
        );
    }
}
