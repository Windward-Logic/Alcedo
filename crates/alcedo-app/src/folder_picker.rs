//! The rows of the "Move to Folder" and "Copy to Folder" picker, and the
//! recently used folders it lists first.
//!
//! Ported from the GNOME dialog (`alcedo-ui/src/folder_picker.rs` and
//! `settings.rs`), tests included. GNOME still holds its own copy, so a change
//! here belongs there too. GNOME's rows name an icon; these carry the folder's
//! role.

use std::collections::{HashMap, HashSet};

use alcedo_core::{Folder, FolderId, SpecialUse, folder_display_name};
use alcedo_i18n::tr;

use crate::folder_bar::{FolderTreeEntry, build_folder_tree};

/// How many recently used folders are kept.
const RECENT_FOLDERS: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderPickerRow {
    /// `None` for a heading.
    pub id: Option<FolderId>,
    pub label: String,
    pub depth: u32,
    /// Whether the folder can hold mail.
    pub selectable: bool,
    /// Whether it can be chosen now.
    pub sensitive: bool,
    /// The folder's role, for its icon.
    pub special: Option<SpecialUse>,
    pub has_children: bool,
    pub is_expanded: bool,
    /// Identifies the row for collapsing.
    pub imap_name: Option<String>,
}

fn folder_lookup(accounts: &[(String, Vec<Folder>)]) -> HashMap<FolderId, (&str, &Folder)> {
    let mut map = HashMap::new();
    for (email, folders) in accounts {
        for folder in folders {
            map.insert(folder.id, (email.as_str(), folder));
        }
    }
    map
}

fn push_header(rows: &mut Vec<FolderPickerRow>, label: &str) {
    rows.push(FolderPickerRow {
        id: None,
        label: label.to_string(),
        depth: 0,
        selectable: false,
        sensitive: false,
        special: None,
        has_children: false,
        is_expanded: false,
        imap_name: None,
    });
}

fn push_folder_row(
    rows: &mut Vec<FolderPickerRow>,
    entry: &FolderTreeEntry,
    disabled: &HashSet<i64>,
) {
    let folder = &entry.folder;
    let selectable = folder.selectable;
    rows.push(FolderPickerRow {
        id: Some(folder.id),
        label: folder_display_name(folder),
        depth: entry.depth,
        selectable,
        sensitive: selectable && !disabled.contains(&folder.id.0),
        special: Some(folder.special.clone()),
        has_children: entry.has_children,
        is_expanded: entry.is_expanded,
        imap_name: Some(folder.imap_name.clone()),
    });
}

fn dest_row(
    id: FolderId,
    label: String,
    folder: &Folder,
    disabled: &HashSet<i64>,
) -> FolderPickerRow {
    FolderPickerRow {
        id: Some(id),
        label,
        depth: 0,
        selectable: true,
        sensitive: !disabled.contains(&id.0),
        special: Some(folder.special.clone()),
        has_children: false,
        is_expanded: false,
        imap_name: None,
    }
}

/// The picker for `accounts` (email and folders). With a filter text it lists
/// the matching folders flat; without, the recent ones and then each tree.
pub fn folder_picker_rows(
    accounts: &[(String, Vec<Folder>)],
    query: &str,
    disabled: &HashSet<i64>,
    recents: &[FolderId],
    collapsed: &HashSet<String>,
) -> Vec<FolderPickerRow> {
    let q = query.trim().to_ascii_lowercase();
    if !q.is_empty() {
        let mut rows = Vec::new();
        let multi_account = accounts.len() > 1;
        for (email, folders) in accounts {
            for folder in folders.iter().filter(|folder| folder.selectable) {
                let display = folder_display_name(folder);
                let matches = display.to_ascii_lowercase().contains(&q)
                    || folder.imap_name.to_ascii_lowercase().contains(&q);
                if !matches {
                    continue;
                }
                let label = if multi_account {
                    format!("{email} / {display}")
                } else {
                    display
                };
                rows.push(dest_row(folder.id, label, folder, disabled));
            }
        }
        return rows;
    }

    let lookup = folder_lookup(accounts);
    let mut rows = Vec::new();

    let recent_rows: Vec<_> = recents
        .iter()
        .filter_map(|folder_id| {
            lookup
                .get(folder_id)
                .map(|(_, folder)| (*folder_id, *folder))
        })
        .collect();
    if !recent_rows.is_empty() {
        push_header(&mut rows, &tr!("Recent"));
        for (folder_id, folder) in recent_rows {
            rows.push(dest_row(
                folder_id,
                folder_display_name(folder),
                folder,
                disabled,
            ));
        }
    }

    let multi_account = accounts.len() > 1;
    for (email, folders) in accounts {
        if multi_account {
            push_header(&mut rows, email);
        }
        for entry in build_folder_tree(folders, collapsed) {
            push_folder_row(&mut rows, &entry, disabled);
        }
    }

    rows
}

/// Remember `id` as the folder used last.
pub fn push_recent_move_folder(recents: &mut Vec<FolderId>, id: FolderId) {
    recents.retain(|existing| *existing != id);
    recents.insert(0, id);
    recents.truncate(RECENT_FOLDERS);
}

#[cfg(test)]
mod tests {
    use alcedo_core::AccountId;
    use uuid::Uuid;

    use super::*;

    fn sample_folder(id: i64, imap_name: &str, selectable: bool) -> Folder {
        Folder {
            id: FolderId(id),
            account_id: AccountId(Uuid::from_u128(1)),
            imap_name: imap_name.to_string(),
            delimiter: "/".to_string(),
            special: SpecialUse::Other,
            selectable,
            uidvalidity: None,
            uidnext: None,
            highest_modseq: None,
            unread: 0,
            total: 0,
        }
    }

    fn alice_folders() -> Vec<Folder> {
        vec![
            {
                let mut inbox = sample_folder(1, "INBOX", true);
                inbox.special = SpecialUse::Inbox;
                inbox
            },
            sample_folder(2, "Projects", true),
            sample_folder(3, "Projects/Work", true),
            { sample_folder(4, "[Gmail]", false) },
        ]
    }

    #[test]
    fn folder_picker_rows_includes_recent_header() {
        let accounts = vec![("alice@example.com".to_string(), alice_folders())];
        let rows = folder_picker_rows(
            &accounts,
            "",
            &HashSet::new(),
            &[FolderId(3)],
            &HashSet::new(),
        );
        assert!(rows.iter().any(|row| row.label == "Recent"));
        assert!(rows.iter().any(|row| row.id == Some(FolderId(3))));
    }

    #[test]
    fn folder_picker_rows_filter_work_matches_display_name() {
        let accounts = vec![("alice@example.com".to_string(), alice_folders())];
        let rows = folder_picker_rows(&accounts, "work", &HashSet::new(), &[], &HashSet::new());
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].label, "Work");
        assert_eq!(rows[0].id, Some(FolderId(3)));
    }

    #[test]
    fn folder_picker_rows_disabled_is_insensitive() {
        let accounts = vec![("alice@example.com".to_string(), alice_folders())];
        let disabled = HashSet::from([2_i64]);
        let rows = folder_picker_rows(&accounts, "", &disabled, &[], &HashSet::new());
        let projects = rows
            .iter()
            .find(|row| row.id == Some(FolderId(2)))
            .expect("projects row");
        assert!(!projects.sensitive);
    }

    #[test]
    fn folder_picker_rows_multi_account_has_email_headers() {
        let mut bob_inbox = sample_folder(10, "INBOX", true);
        bob_inbox.account_id = AccountId(Uuid::from_u128(2));
        bob_inbox.special = SpecialUse::Inbox;
        let accounts = vec![
            ("alice@example.com".to_string(), alice_folders()),
            ("bob@example.com".to_string(), vec![bob_inbox]),
        ];
        let rows = folder_picker_rows(&accounts, "", &HashSet::new(), &[], &HashSet::new());
        assert!(rows.iter().any(|row| row.label == "alice@example.com"));
        assert!(rows.iter().any(|row| row.label == "bob@example.com"));
    }

    #[test]
    fn folder_picker_rows_collapsed_hides_children() {
        let accounts = vec![("alice@example.com".to_string(), alice_folders())];
        let collapsed = HashSet::from(["Projects".to_string()]);
        let rows = folder_picker_rows(&accounts, "", &HashSet::new(), &[], &collapsed);
        let projects = rows
            .iter()
            .find(|row| row.id == Some(FolderId(2)))
            .expect("projects row");
        assert!(projects.has_children);
        assert!(!projects.is_expanded);
        assert!(!rows.iter().any(|row| row.id == Some(FolderId(3))));
    }

    #[test]
    fn recent_move_folders_push_prepend_dedupe_and_cap() {
        let ids = |list: &[i64]| list.iter().copied().map(FolderId).collect::<Vec<_>>();
        let mut recents = ids(&[2, 3, 4, 5, 6]);
        push_recent_move_folder(&mut recents, FolderId(7));
        assert_eq!(recents, ids(&[7, 2, 3, 4, 5]));

        push_recent_move_folder(&mut recents, FolderId(3));
        assert_eq!(recents, ids(&[3, 7, 2, 4, 5]));
    }
}
