//! The pure rules of moving and copying mail: which messages move and where
//! to, which accounts a selection spans, and what a drag onto a folder does.
//!
//! Ported from the GNOME window (`alcedo-ui/src/mail/list_actions.rs`,
//! `undo_move.rs`, `window_actions.rs` and `message_list/drag.rs`), tests
//! included. GNOME still holds its own copy, so a change here belongs there
//! too.

use alcedo_core::{AccountId, Envelope, Folder, FolderId, MessageId, SpecialUse};

/// A move whose destination is a folder with a role, one per account. A new
/// one is a new variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpecialMove {
    Archive,
    Junk,
    /// Out of Junk, back to the inbox.
    NotJunk,
}

impl SpecialMove {
    /// The role of the destination folder.
    pub fn destination(self) -> SpecialUse {
        match self {
            Self::Archive => SpecialUse::Archive,
            Self::Junk => SpecialUse::Junk,
            Self::NotJunk => SpecialUse::Inbox,
        }
    }

    /// Whether mail in a folder of role `source` is moved at all.
    pub fn moves_from(self, source: &SpecialUse) -> bool {
        match self {
            Self::Archive => *source != SpecialUse::Archive,
            Self::Junk => *source != SpecialUse::Junk,
            Self::NotJunk => *source == SpecialUse::Junk,
        }
    }
}

/// What a [`SpecialMove`] does with a set of rows.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SpecialPlan {
    /// The messages that move, each with the folder it leaves.
    pub moves: Vec<(MessageId, FolderId)>,
    /// Some account has no folder for this move and the user should hear so.
    /// (GNOME says nothing when only the inbox is missing.)
    pub missing_folder: bool,
}

/// The folder of this account that plays `special`, if it can hold mail.
pub fn special_folder<'a>(folders: &'a [Folder], special: &SpecialUse) -> Option<&'a Folder> {
    folders
        .iter()
        .find(|folder| folder.selectable && folder.special == *special)
}

/// Which of `rows` move. `folders_of` gives an account's folders; a row whose
/// folder is not among them is left alone.
pub fn plan_special_move<'a>(
    rows: impl IntoIterator<Item = &'a Envelope>,
    movement: SpecialMove,
    folders_of: impl Fn(AccountId) -> &'a [Folder],
) -> SpecialPlan {
    let destination = movement.destination();
    let mut plan = SpecialPlan::default();
    for row in rows {
        let folders = folders_of(row.account_id);
        let Some(source) = folders.iter().find(|folder| folder.id == row.folder_id) else {
            continue;
        };
        if !movement.moves_from(&source.special) {
            continue;
        }
        if special_folder(folders, &destination).is_some() {
            plan.moves.push((row.id, row.folder_id));
        } else if movement != SpecialMove::NotJunk {
            plan.missing_folder = true;
        }
    }
    plan
}

/// What moving or copying rows into one chosen folder does.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct FolderPlan {
    /// The messages that go, each with the folder it is in now.
    pub moves: Vec<(MessageId, FolderId)>,
    /// Some rows belong to another account and stay where they are.
    pub other_account: bool,
}

/// Which of `rows` can go into `dest`: those of its account that are not
/// already there.
pub fn plan_folder_move<'a>(
    rows: impl IntoIterator<Item = &'a Envelope>,
    dest: &Folder,
) -> FolderPlan {
    let mut plan = FolderPlan::default();
    for row in rows {
        if row.account_id != dest.account_id {
            plan.other_account = true;
        } else if row.folder_id != dest.id {
            plan.moves.push((row.id, row.folder_id));
        }
    }
    plan
}

/// What dragging the row `hit` carries: the whole selection when the row is
/// part of it, else that row alone.
pub fn list_drag_payload(hit: Option<MessageId>, selected: &[MessageId]) -> Option<Vec<MessageId>> {
    let hit = hit?;
    if selected.contains(&hit) {
        Some(selected.to_vec())
    } else {
        Some(vec![hit])
    }
}

/// Whether a drop of `rows` on `dest` does anything.
pub fn can_drop_messages_on_folder<'a>(
    dest: Option<&Folder>,
    rows: impl IntoIterator<Item = &'a Envelope>,
) -> bool {
    let Some(dest) = dest.filter(|folder| folder.selectable) else {
        return false;
    };
    rows.into_iter()
        .any(|row| row.account_id == dest.account_id && row.folder_id != dest.id)
}

/// The folder all rows are in, when they are all in one.
pub fn homogeneous_folder<'a>(rows: impl IntoIterator<Item = &'a Envelope>) -> Option<FolderId> {
    let mut rows = rows.into_iter();
    let first = rows.next()?.folder_id;
    rows.all(|row| row.folder_id == first).then_some(first)
}

/// Group rows by account, keeping first-seen order: the folder picker is
/// shown once for each.
pub fn group_ids_by_account<'a>(
    rows: impl IntoIterator<Item = &'a Envelope>,
) -> Vec<(AccountId, Vec<MessageId>)> {
    group_in_order(rows.into_iter().map(|row| (row.account_id, row.id)))
}

/// Group `(message, source folder)` pairs by folder, keeping first-seen order
/// so each folder gets one batched move.
pub fn group_ids_by_folder(sources: &[(MessageId, FolderId)]) -> Vec<(FolderId, Vec<MessageId>)> {
    group_in_order(sources.iter().map(|&(id, folder)| (folder, id)))
}

fn group_in_order<K: PartialEq>(
    pairs: impl IntoIterator<Item = (K, MessageId)>,
) -> Vec<(K, Vec<MessageId>)> {
    let mut groups: Vec<(K, Vec<MessageId>)> = Vec::new();
    for (key, id) in pairs {
        match groups.iter_mut().find(|(existing, _)| *existing == key) {
            Some((_, ids)) => ids.push(id),
            None => groups.push((key, vec![id])),
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use alcedo_core::ThreadId;
    use chrono::{TimeZone, Utc};
    use uuid::Uuid;

    use super::*;

    fn account(n: u128) -> AccountId {
        AccountId(Uuid::from_u128(n))
    }

    fn row(id: i64, account_n: u128, folder: i64) -> Envelope {
        Envelope {
            id: MessageId(id),
            account_id: account(account_n),
            folder_id: FolderId(folder),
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

    fn folder(id: i64, special: SpecialUse, selectable: bool) -> Folder {
        Folder {
            id: FolderId(id),
            account_id: account(1),
            imap_name: format!("folder-{id}"),
            delimiter: "/".to_string(),
            special,
            selectable,
            uidvalidity: None,
            uidnext: None,
            highest_modseq: None,
            unread: 0,
            total: 0,
        }
    }

    #[test]
    fn groups_by_source_folder_in_first_seen_order() {
        let sources = [
            (MessageId(1), FolderId(10)),
            (MessageId(2), FolderId(20)),
            (MessageId(3), FolderId(10)),
        ];
        assert_eq!(
            group_ids_by_folder(&sources),
            vec![
                (FolderId(10), vec![MessageId(1), MessageId(3)]),
                (FolderId(20), vec![MessageId(2)]),
            ]
        );
    }

    #[test]
    fn empty_sources_have_no_groups() {
        assert!(group_ids_by_folder(&[]).is_empty());
    }

    #[test]
    fn drag_carries_the_selection_only_when_the_row_is_in_it() {
        let selected = [MessageId(10), MessageId(20)];
        assert_eq!(list_drag_payload(None, &selected), None);
        assert_eq!(
            list_drag_payload(Some(MessageId(20)), &selected),
            Some(selected.to_vec())
        );
        assert_eq!(
            list_drag_payload(Some(MessageId(30)), &selected),
            Some(vec![MessageId(30)])
        );
    }

    #[test]
    fn nothing_dragged_cannot_be_dropped() {
        let dest = folder(2, SpecialUse::Other, true);
        assert!(!can_drop_messages_on_folder(Some(&dest), []));
    }

    #[test]
    fn nothing_drops_on_a_missing_or_unselectable_folder() {
        let rows = [row(10, 1, 1)];
        assert!(!can_drop_messages_on_folder(None, &rows));
        let inert = folder(2, SpecialUse::Other, false);
        assert!(!can_drop_messages_on_folder(Some(&inert), &rows));
    }

    #[test]
    fn rows_already_in_the_folder_cannot_be_dropped_on_it() {
        let dest = folder(2, SpecialUse::Other, true);
        assert!(!can_drop_messages_on_folder(Some(&dest), &[row(10, 1, 2)]));
    }

    #[test]
    fn a_drop_needs_one_row_of_the_account_from_another_folder() {
        let dest = folder(2, SpecialUse::Other, true);
        assert!(can_drop_messages_on_folder(Some(&dest), &[row(10, 1, 1)]));
        let mixed = [row(10, 1, 1), row(11, 2, 1)];
        assert!(can_drop_messages_on_folder(Some(&dest), &mixed));
    }

    #[test]
    fn folder_move_leaves_out_other_accounts_and_rows_already_there() {
        let dest = folder(2, SpecialUse::Other, true);
        let rows = [row(10, 1, 1), row(11, 2, 1), row(12, 1, 2)];
        assert_eq!(
            plan_folder_move(&rows, &dest),
            FolderPlan {
                moves: vec![(MessageId(10), FolderId(1))],
                other_account: true,
            }
        );
    }

    fn plan(rows: &[Envelope], movement: SpecialMove, folders: &[Folder]) -> SpecialPlan {
        plan_special_move(
            rows,
            movement,
            |id| {
                if id == account(1) { folders } else { &[] }
            },
        )
    }

    #[test]
    fn archive_and_junk_skip_rows_already_there() {
        let folders = [
            folder(1, SpecialUse::Inbox, true),
            folder(2, SpecialUse::Archive, true),
            folder(3, SpecialUse::Junk, true),
        ];
        let rows = [row(10, 1, 1), row(11, 1, 2), row(12, 1, 3)];
        let moved = |movement| {
            plan(&rows, movement, &folders)
                .moves
                .iter()
                .map(|(id, _)| id.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(moved(SpecialMove::Archive), vec![10, 12]);
        assert_eq!(moved(SpecialMove::Junk), vec![10, 11]);
        assert_eq!(moved(SpecialMove::NotJunk), vec![12]);
    }

    #[test]
    fn archive_without_an_archive_folder_says_so_and_moves_nothing() {
        let folders = [
            folder(1, SpecialUse::Inbox, true),
            folder(2, SpecialUse::Archive, false),
        ];
        assert_eq!(
            plan(&[row(10, 1, 1)], SpecialMove::Archive, &folders),
            SpecialPlan {
                moves: Vec::new(),
                missing_folder: true,
            }
        );
    }

    #[test]
    fn not_junk_without_an_inbox_says_nothing() {
        let folders = [folder(3, SpecialUse::Junk, true)];
        assert_eq!(
            plan(&[row(10, 1, 3)], SpecialMove::NotJunk, &folders),
            SpecialPlan::default()
        );
    }

    #[test]
    fn selection_spanning_folders_has_no_common_folder() {
        assert_eq!(
            homogeneous_folder(&[row(1, 1, 5), row(2, 1, 5)]),
            Some(FolderId(5))
        );
        assert_eq!(homogeneous_folder(&[row(1, 1, 5), row(2, 1, 6)]), None);
        assert_eq!(homogeneous_folder([]), None);
    }

    #[test]
    fn accounts_group_in_first_seen_order() {
        let rows = [row(1, 2, 1), row(2, 1, 1), row(3, 2, 1)];
        assert_eq!(
            group_ids_by_account(&rows),
            vec![
                (account(2), vec![MessageId(1), MessageId(3)]),
                (account(1), vec![MessageId(2)]),
            ]
        );
    }
}
