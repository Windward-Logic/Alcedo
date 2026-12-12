//! The pure rules of a delete the engine has not confirmed yet: which rows to
//! keep hidden, when a list from the engine proves a message is gone, and
//! which row to move to.
//!
//! Ported from the GNOME window (`alcedo-ui/src/mail/delete.rs` and
//! `list_actions.rs`), tests included. GNOME still holds its own copy, so a
//! change here belongs there too. Its conversation-row rule
//! (`strip_pending_conversations`) needs no copy here: the held rows are
//! stripped from a grouped list's messages before they are grouped.

use std::collections::{HashMap, HashSet};

use alcedo_core::{Envelope, EnvelopeListKind, FolderId, MessageId};

use crate::contract::ViewKey;

/// Keep rows of messages still being deleted out of a list from the engine.
pub fn strip_pending_envelopes(
    envelopes: &mut Vec<Envelope>,
    pending: &HashMap<MessageId, FolderId>,
) {
    if pending.is_empty() {
        return;
    }
    envelopes.retain(|env| !pending.contains_key(&env.id));
}

/// The ids among `before` that are no longer pending.
pub fn pending_ids_released(
    before: &[MessageId],
    pending: &HashMap<MessageId, FolderId>,
) -> Vec<MessageId> {
    before
        .iter()
        .copied()
        .filter(|id| !pending.contains_key(id))
        .collect()
}

/// The ids of a delete still waiting to be confirmed once `hit` have failed.
pub fn confirm_ids_surviving_failure(
    confirm_ids: &[MessageId],
    hit: &[MessageId],
) -> Vec<MessageId> {
    let hit: HashSet<MessageId> = hit.iter().copied().collect();
    confirm_ids
        .iter()
        .copied()
        .filter(|id| !hit.contains(id))
        .collect()
}

/// What deleting a message does, decided by where it lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeleteDisposition {
    MoveToTrash,
    Permanent,
}

pub fn delete_disposition(in_trash: bool, account_has_trash: bool) -> DeleteDisposition {
    if in_trash || !account_has_trash {
        DeleteDisposition::Permanent
    } else {
        DeleteDisposition::MoveToTrash
    }
}

/// A delete selection cut in two: the mail that goes to Trash (and can be
/// undone) and the mail only a permanent delete can remove.
///
/// Phase 2 review finding 6, the owner's choice: when any of it is permanent,
/// the whole selection is asked about before anything moves, so the question
/// never leaves a half-done delete behind. Both apps use this.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeleteSplit {
    pub to_trash: Vec<MessageId>,
    pub permanent: Vec<MessageId>,
}

impl DeleteSplit {
    pub fn new(items: impl IntoIterator<Item = (MessageId, DeleteDisposition)>) -> Self {
        let mut split = Self::default();
        for (id, disposition) in items {
            match disposition {
                DeleteDisposition::MoveToTrash => split.to_trash.push(id),
                DeleteDisposition::Permanent => split.permanent.push(id),
            }
        }
        split
    }

    /// Every message erased for good, as the Delete Permanently command does.
    pub fn all_permanent(ids: impl IntoIterator<Item = MessageId>) -> Self {
        Self {
            to_trash: Vec::new(),
            permanent: ids.into_iter().collect(),
        }
    }

    /// A permanent delete never runs without a question.
    pub fn needs_question(&self) -> bool {
        !self.permanent.is_empty()
    }

    /// Some of it goes to Trash and some does not.
    pub fn is_mixed(&self) -> bool {
        !self.to_trash.is_empty() && !self.permanent.is_empty()
    }

    pub fn len(&self) -> usize {
        self.to_trash.len() + self.permanent.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Drop holds whose folder is in `scope_folders` and whose id is absent.
/// No-op when `snapshot_ids` is empty, so a blank appended page is not
/// treated as "the folder is empty".
pub fn release_pending_absent(
    pending: &mut HashMap<MessageId, FolderId>,
    snapshot_ids: &HashSet<MessageId>,
    scope_folders: &HashSet<FolderId>,
) {
    if snapshot_ids.is_empty() || scope_folders.is_empty() {
        return;
    }
    pending.retain(|id, folder| !scope_folders.contains(folder) || snapshot_ids.contains(id));
}

/// Folders a full list replacement may release pending deletes from.
///
/// A folder list always includes that folder, even when the list is now
/// empty. A virtual inbox also includes every inbox that still has a pending
/// delete, because that inbox may have no rows left in the snapshot.
pub fn scope_for_delete_confirm(
    kind: EnvelopeListKind,
    snapshot_folders: HashSet<FolderId>,
    pending_inbox_folders: impl IntoIterator<Item = FolderId>,
) -> HashSet<FolderId> {
    let mut scope = snapshot_folders;
    if let EnvelopeListKind::Folder(folder_id) = kind {
        scope.insert(folder_id);
    }
    if matches!(kind, EnvelopeListKind::UnifiedInbox) {
        scope.extend(pending_inbox_folders);
    }
    scope
}

/// True for the empty list a folder or virtual inbox can emit before its
/// fetch finishes. That result must not complete a delete.
pub fn list_replacement_is_placeholder(
    kind: EnvelopeListKind,
    snapshot_empty: bool,
    pending_folder_sync: Option<FolderId>,
    pending_virtual_sync: Option<ViewKey>,
) -> bool {
    if !snapshot_empty {
        return false;
    }
    match kind {
        EnvelopeListKind::Folder(folder_id) => pending_folder_sync == Some(folder_id),
        EnvelopeListKind::UnifiedInbox => pending_virtual_sync == Some(ViewKey::Everything),
        _ => false,
    }
}

/// Drop holds in `scope_folders` that are missing from a full replacement.
/// An empty snapshot drops every hold in scope: the folder or view has no
/// rows left.
pub fn release_pending_replaced(
    pending: &mut HashMap<MessageId, FolderId>,
    snapshot_ids: &HashSet<MessageId>,
    scope_folders: &HashSet<FolderId>,
) {
    if scope_folders.is_empty() {
        return;
    }
    pending.retain(|id, folder| !scope_folders.contains(folder) || snapshot_ids.contains(id));
}

/// The row to move to once `delete_set` leaves `rows` (given as ids in list
/// order): the first one after the last deleted row, else the nearest one
/// before the first.
pub fn adjacent_after_removed(
    rows: &[MessageId],
    delete_set: &HashSet<MessageId>,
) -> Option<MessageId> {
    let first = rows.iter().position(|id| delete_set.contains(id))?;
    let last = rows.iter().rposition(|id| delete_set.contains(id))?;
    rows[last + 1..]
        .iter()
        .chain(rows[..first].iter().rev())
        .find(|id| !delete_set.contains(id))
        .copied()
}

#[cfg(test)]
mod tests {
    use alcedo_core::{AccountId, ThreadId};
    use chrono::{TimeZone, Utc};
    use uuid::Uuid;

    use super::*;

    fn envelope_with_id(id: i64) -> Envelope {
        Envelope {
            id: MessageId(id),
            account_id: AccountId(Uuid::from_u128(1)),
            folder_id: FolderId(1),
            uid: id as u32,
            thread_id: ThreadId(Uuid::from_u128(2)),
            date: Utc.with_ymd_and_hms(2026, 9, 9, 12, 0, 0).unwrap(),
            subject: String::new(),
            from: vec![],
            to: vec![],
            cc: vec![],
            reply_to: Vec::new(),
            sender: Vec::new(),
            routing: None,
            snippet: String::new(),
            seen: true,
            flagged: false,
            answered: false,
            draft: false,
            has_attachments: false,
            deleted_at: None,
            account_accent: String::new(),
            account_avatar: String::new(),
            size_bytes: 0,
        }
    }

    #[test]
    fn pending_delete_released_ids_are_those_missing_from_the_map() {
        let before = [MessageId(1), MessageId(2)];
        let pending = HashMap::from([(MessageId(1), FolderId(1))]);
        assert_eq!(pending_ids_released(&before, &pending), vec![MessageId(2)]);
    }

    #[test]
    fn pending_delete_failure_keeps_ids_not_in_the_hit() {
        assert_eq!(
            confirm_ids_surviving_failure(&[MessageId(1), MessageId(2)], &[MessageId(1)]),
            vec![MessageId(2)]
        );
    }

    #[test]
    fn delete_is_permanent_when_in_trash_or_account_has_no_trash() {
        assert_eq!(
            delete_disposition(false, true),
            DeleteDisposition::MoveToTrash
        );
        assert_eq!(delete_disposition(true, true), DeleteDisposition::Permanent);
        assert_eq!(
            delete_disposition(false, false),
            DeleteDisposition::Permanent
        );
        assert_eq!(
            delete_disposition(true, false),
            DeleteDisposition::Permanent
        );
    }

    #[test]
    fn a_delete_split_sorts_by_disposition_and_asks_when_any_is_permanent() {
        let to_trash = DeleteSplit::new([(MessageId(1), DeleteDisposition::MoveToTrash)]);
        assert!(!to_trash.needs_question() && !to_trash.is_mixed());

        let mixed = DeleteSplit::new([
            (MessageId(1), DeleteDisposition::MoveToTrash),
            (MessageId(2), DeleteDisposition::Permanent),
            (MessageId(3), DeleteDisposition::MoveToTrash),
        ]);
        assert_eq!(mixed.to_trash, [MessageId(1), MessageId(3)]);
        assert_eq!(mixed.permanent, [MessageId(2)]);
        assert!(mixed.needs_question() && mixed.is_mixed());
        assert_eq!(mixed.len(), 3);

        let permanent = DeleteSplit::all_permanent([MessageId(4)]);
        assert!(permanent.needs_question() && !permanent.is_mixed());
        assert!(DeleteSplit::default().is_empty());
    }

    #[test]
    fn pending_delete_strip_removes_held_id_only() {
        let mut envelopes = vec![
            envelope_with_id(1),
            envelope_with_id(2),
            envelope_with_id(3),
        ];
        let pending = HashMap::from([(MessageId(2), FolderId(1))]);
        strip_pending_envelopes(&mut envelopes, &pending);
        assert_eq!(envelopes.len(), 2);
        assert!(envelopes.iter().all(|env| env.id != MessageId(2)));
    }

    #[test]
    fn pending_delete_release_drops_id_missing_from_same_folder() {
        let mut pending = HashMap::from([(MessageId(2), FolderId(1))]);
        let snapshot_ids = HashSet::from([MessageId(1), MessageId(3)]);
        let scope_folders = HashSet::from([FolderId(1)]);
        release_pending_absent(&mut pending, &snapshot_ids, &scope_folders);
        assert!(!pending.contains_key(&MessageId(2)));
    }

    #[test]
    fn pending_delete_release_keeps_other_folder() {
        let mut pending = HashMap::from([(MessageId(2), FolderId(9))]);
        let snapshot_ids = HashSet::from([MessageId(1), MessageId(3)]);
        let scope_folders = HashSet::from([FolderId(1)]);
        release_pending_absent(&mut pending, &snapshot_ids, &scope_folders);
        assert!(pending.contains_key(&MessageId(2)));
    }

    #[test]
    fn pending_delete_release_ignores_empty_snapshot() {
        let mut pending = HashMap::from([(MessageId(2), FolderId(1))]);
        let snapshot_ids = HashSet::new();
        let scope_folders = HashSet::from([FolderId(1)]);
        release_pending_absent(&mut pending, &snapshot_ids, &scope_folders);
        assert!(pending.contains_key(&MessageId(2)));
    }

    #[test]
    fn empty_folder_replacement_releases_that_folders_pending_delete() {
        let scope =
            scope_for_delete_confirm(EnvelopeListKind::Folder(FolderId(4)), HashSet::new(), []);
        assert_eq!(scope, HashSet::from([FolderId(4)]));
        let mut pending = HashMap::from([(MessageId(2), FolderId(4))]);
        release_pending_replaced(&mut pending, &HashSet::new(), &scope);
        assert!(pending.is_empty());
    }

    #[test]
    fn virtual_inbox_replacement_releases_an_inbox_that_left_the_snapshot() {
        let scope = scope_for_delete_confirm(
            EnvelopeListKind::UnifiedInbox,
            HashSet::from([FolderId(2)]),
            [FolderId(1)],
        );
        assert!(scope.contains(&FolderId(1)));
        let mut pending = HashMap::from([(MessageId(7), FolderId(1))]);
        let snapshot_ids = HashSet::from([MessageId(8)]);
        release_pending_replaced(&mut pending, &snapshot_ids, &scope);
        assert!(pending.is_empty());
    }

    #[test]
    fn folder_replacement_does_not_release_a_different_folder() {
        let scope = scope_for_delete_confirm(
            EnvelopeListKind::Folder(FolderId(9)),
            HashSet::from([FolderId(9)]),
            [FolderId(1)],
        );
        assert_eq!(scope, HashSet::from([FolderId(9)]));
        let mut pending = HashMap::from([(MessageId(7), FolderId(1))]);
        release_pending_replaced(&mut pending, &HashSet::new(), &scope);
        assert!(pending.contains_key(&MessageId(7)));
    }

    #[test]
    fn placeholder_empty_list_does_not_count_as_a_finished_delete() {
        assert!(list_replacement_is_placeholder(
            EnvelopeListKind::Folder(FolderId(4)),
            true,
            Some(FolderId(4)),
            None,
        ));
        assert!(!list_replacement_is_placeholder(
            EnvelopeListKind::Folder(FolderId(4)),
            true,
            None,
            None,
        ));
        assert!(!list_replacement_is_placeholder(
            EnvelopeListKind::Folder(FolderId(4)),
            false,
            Some(FolderId(4)),
            None,
        ));
        assert!(list_replacement_is_placeholder(
            EnvelopeListKind::UnifiedInbox,
            true,
            None,
            Some(ViewKey::Everything),
        ));
    }

    fn rows(ids: &[i64]) -> Vec<MessageId> {
        ids.iter().copied().map(MessageId).collect()
    }

    #[test]
    fn adjacent_after_removed_bottom_row_selects_above() {
        let delete_set = HashSet::from([MessageId(3)]);
        assert_eq!(
            adjacent_after_removed(&rows(&[1, 2, 3]), &delete_set),
            Some(MessageId(2))
        );
    }

    #[test]
    fn adjacent_after_removed_prefers_the_row_below_the_last_deleted() {
        let delete_set = HashSet::from([MessageId(2), MessageId(4)]);
        assert_eq!(
            adjacent_after_removed(&rows(&[1, 2, 3, 4, 5]), &delete_set),
            Some(MessageId(5))
        );
        assert_eq!(
            adjacent_after_removed(&rows(&[1, 2, 3, 4]), &delete_set),
            Some(MessageId(1))
        );
        assert_eq!(
            adjacent_after_removed(&rows(&[2, 3, 4]), &delete_set),
            None,
            "GNOME does not look between two deleted rows"
        );
    }

    #[test]
    fn adjacent_after_removed_is_none_when_nothing_listed_is_deleted() {
        let delete_set = HashSet::from([MessageId(9)]);
        assert_eq!(adjacent_after_removed(&rows(&[1, 2]), &delete_set), None);
    }
}
