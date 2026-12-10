//! Rules of the New Folder / Edit Folder dialog: which places a folder can go,
//! which one is picked first, and whether a name can be used. Ported from the
//! GNOME app (`alcedo-ui/src/folder_editor.rs`); the dialog is drawn elsewhere.

use std::collections::HashSet;

use alcedo_core::{
    AccountId, Folder, FolderId, SpecialUse, folder_delimiter_for_parent, folder_display_name,
    imap_name_exists, join_mailbox_path, validate_folder_leaf,
};
use alcedo_i18n::{tr, trs};

use crate::folder_bar::{
    FolderTreeEntry, build_folder_tree, folder_effective_parent, folder_is_under,
    imap_ancestor_names,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderEditorMode {
    Create {
        account: AccountId,
        parent: Option<FolderId>,
    },
    Edit {
        folder_id: FolderId,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderEditorSubmit {
    pub account: AccountId,
    pub parent: Option<FolderId>,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderEditorLocRow {
    pub id: Option<FolderId>,
    pub label: String,
    pub depth: usize,
    pub imap_name: Option<String>,
    /// `None` for the account root.
    pub special: Option<SpecialUse>,
    pub has_children: bool,
    pub is_expanded: bool,
}

fn account_for_mode(mode: &FolderEditorMode, folders: &[Folder]) -> Option<AccountId> {
    match mode {
        FolderEditorMode::Create { account, .. } => Some(*account),
        FolderEditorMode::Edit { folder_id } => folders
            .iter()
            .find(|folder| folder.id == *folder_id)
            .map(|folder| folder.account_id),
    }
}

/// The server path of the folder `parent` names; `None` for the account root.
pub fn parent_imap(folders: &[Folder], parent: Option<FolderId>) -> Option<&str> {
    parent.and_then(|id| {
        folders
            .iter()
            .find(|folder| folder.id == id)
            .map(|folder| folder.imap_name.as_str())
    })
}

/// Editable name: the last path segment, decoded from modified UTF-7 because
/// saving encodes it again.
pub fn folder_leaf_name(folder: &Folder) -> String {
    let leaf = if folder.delimiter.is_empty() {
        folder.imap_name.as_str()
    } else {
        folder
            .imap_name
            .rsplit(&folder.delimiter)
            .next()
            .unwrap_or(&folder.imap_name)
    };
    alcedo_core::decode_mailbox_name(leaf)
}

fn parent_folder_id(folders: &[Folder], folder: &Folder) -> Option<FolderId> {
    let known_names: HashSet<String> = folders.iter().map(|f| f.imap_name.clone()).collect();
    let parent_imap = folder_effective_parent(&folder.imap_name, &folder.delimiter, &known_names)?;
    folders
        .iter()
        .find(|f| f.imap_name == parent_imap)
        .map(|f| f.id)
}

fn should_exclude_from_location(
    folder: &Folder,
    exclude_id: FolderId,
    exclude_imap: &str,
    delimiter: &str,
) -> bool {
    folder.id == exclude_id || folder_is_under(&folder.imap_name, exclude_imap, delimiter)
}

/// The folder tree to choose a location from. A folder being edited cannot go
/// inside itself, so it and its subfolders are left out.
fn location_tree(
    mode: &FolderEditorMode,
    folders: &[Folder],
    collapsed: &HashSet<String>,
) -> Vec<FolderTreeEntry> {
    let exclude = match mode {
        FolderEditorMode::Edit { folder_id } => {
            folders.iter().find(|folder| folder.id == *folder_id)
        }
        FolderEditorMode::Create { .. } => None,
    };
    let Some(exclude) = exclude else {
        return build_folder_tree(folders, collapsed);
    };
    let filtered: Vec<Folder> = folders
        .iter()
        .filter(|folder| {
            !should_exclude_from_location(
                folder,
                exclude.id,
                &exclude.imap_name,
                &exclude.delimiter,
            )
        })
        .cloned()
        .collect();
    build_folder_tree(&filtered, collapsed)
}

/// Location rows for the folder editor: account root, then the folder tree.
pub fn location_rows(
    mode: &FolderEditorMode,
    folders: &[Folder],
    collapsed: &HashSet<String>,
) -> Vec<FolderEditorLocRow> {
    let mut rows = vec![FolderEditorLocRow {
        id: None,
        label: tr!("Account root"),
        depth: 0,
        imap_name: None,
        special: None,
        has_children: false,
        is_expanded: true,
    }];
    rows.extend(
        location_tree(mode, folders, collapsed)
            .into_iter()
            .map(|entry| FolderEditorLocRow {
                id: Some(entry.folder.id),
                label: folder_display_name(&entry.folder),
                depth: entry.depth as usize,
                special: Some(entry.folder.special),
                has_children: entry.has_children,
                is_expanded: entry.is_expanded,
                imap_name: Some(entry.folder.imap_name),
            }),
    );
    rows
}

/// Ensure a folder row is visible in the location tree by expanding its ancestors.
pub fn expand_ancestors_for_location(
    folders: &[Folder],
    collapsed: &mut HashSet<String>,
    folder_id: FolderId,
) {
    let Some(folder) = folders.iter().find(|entry| entry.id == folder_id) else {
        return;
    };
    let known_names: HashSet<String> = folders
        .iter()
        .map(|entry| entry.imap_name.clone())
        .collect();
    for ancestor in imap_ancestor_names(&folder.imap_name, &folder.delimiter, &known_names) {
        collapsed.remove(&ancestor);
    }
}

/// Default parent folder for create/edit (`None` = account root).
pub fn default_location(mode: &FolderEditorMode, folders: &[Folder]) -> Option<FolderId> {
    match mode {
        FolderEditorMode::Create { parent, .. } => *parent,
        FolderEditorMode::Edit { folder_id } => {
            let folder = folders.iter().find(|folder| folder.id == *folder_id)?;
            parent_folder_id(folders, folder)
        }
    }
}

/// Validate a folder name and parent before submit.
pub fn validate_submit(
    mode: &FolderEditorMode,
    folders: &[Folder],
    name: &str,
    parent: Option<FolderId>,
) -> Result<FolderEditorSubmit, String> {
    let account = account_for_mode(mode, folders).ok_or_else(|| "Folder not found".to_string())?;
    let delimiter = folder_delimiter_for_parent(folders, parent);
    validate_folder_leaf(name, &delimiter)?;
    let leaf = name.trim();
    let imap_name = join_mailbox_path(parent_imap(folders, parent), &delimiter, leaf);

    let own_imap = match mode {
        FolderEditorMode::Edit { folder_id } => folders
            .iter()
            .find(|folder| folder.id == *folder_id)
            .map(|folder| folder.imap_name.as_str()),
        FolderEditorMode::Create { .. } => None,
    };
    if imap_name_exists(folders, &imap_name) && own_imap != Some(imap_name.as_str()) {
        return Err(tr!("A folder with this name already exists"));
    }

    Ok(FolderEditorSubmit {
        account,
        parent,
        name: leaf.to_string(),
    })
}

/// The dialog's title and the label of its main button.
pub fn mode_labels(mode: &FolderEditorMode) -> (&'static str, &'static str) {
    match mode {
        FolderEditorMode::Create { .. } => (trs!("New Folder"), trs!("Create")),
        FolderEditorMode::Edit { .. } => (trs!("Edit Folder"), trs!("Save")),
    }
}

/// Saving an edit that changed neither the name nor the location just closes.
pub fn submit_unchanged(
    mode: &FolderEditorMode,
    folders: &[Folder],
    name: &str,
    parent: Option<FolderId>,
) -> bool {
    let FolderEditorMode::Edit { folder_id } = mode else {
        return false;
    };
    let Some(folder) = folders.iter().find(|folder| folder.id == *folder_id) else {
        return false;
    };
    name.trim() == folder_leaf_name(folder) && parent == parent_folder_id(folders, folder)
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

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

    fn sample_folders() -> Vec<Folder> {
        vec![
            {
                let mut inbox = sample_folder(1, "INBOX", true);
                inbox.special = SpecialUse::Inbox;
                inbox
            },
            sample_folder(2, "Projects", true),
            sample_folder(3, "Projects/Work", true),
            sample_folder(4, "Projects/Personal", true),
            sample_folder(5, "Archive", true),
        ]
    }

    fn create_at(parent: Option<FolderId>) -> FolderEditorMode {
        FolderEditorMode::Create {
            account: AccountId(Uuid::from_u128(1)),
            parent,
        }
    }

    fn edit(id: i64) -> FolderEditorMode {
        FolderEditorMode::Edit {
            folder_id: FolderId(id),
        }
    }

    #[test]
    fn location_rows_start_with_account_root() {
        let rows = location_rows(&create_at(None), &sample_folders(), &HashSet::new());
        assert!(!rows.is_empty());
        assert_eq!(rows[0].label, "Account root");
        assert_eq!(rows[0].id, None);
        assert_eq!(rows[0].depth, 0);
    }

    #[test]
    fn location_rows_edit_omits_self_and_children() {
        let rows = location_rows(&edit(2), &sample_folders(), &HashSet::new());
        assert!(rows.iter().all(|row| row.id != Some(FolderId(2))));
        assert!(rows.iter().all(|row| row.id != Some(FolderId(3))));
        assert!(rows.iter().all(|row| row.id != Some(FolderId(4))));
        assert!(rows.iter().any(|row| row.id == Some(FolderId(5))));
    }

    #[test]
    fn validate_submit_rejects_empty_name() {
        let err =
            validate_submit(&create_at(None), &sample_folders(), "   ", None).expect_err("empty");
        assert_eq!(err, "Enter a folder name");
    }

    #[test]
    fn validate_submit_collision_on_sibling() {
        let err = validate_submit(&create_at(None), &sample_folders(), "Projects", None)
            .expect_err("collision");
        assert_eq!(err, "A folder with this name already exists");
    }

    #[test]
    fn validate_submit_edit_allows_own_name() {
        let submit =
            validate_submit(&edit(2), &sample_folders(), "Projects", None).expect("own name");
        assert_eq!(submit.name, "Projects");
        assert_eq!(submit.parent, None);
    }

    #[test]
    fn default_location_create_uses_parent_hint() {
        let mode = create_at(Some(FolderId(2)));
        assert_eq!(
            default_location(&mode, &sample_folders()),
            Some(FolderId(2))
        );
    }

    #[test]
    fn default_location_edit_uses_current_parent() {
        assert_eq!(
            default_location(&edit(3), &sample_folders()),
            Some(FolderId(2))
        );
    }

    #[test]
    fn expand_ancestors_for_location_reveals_nested_default() {
        let folders = sample_folders();
        let mut collapsed = HashSet::from(["Projects".to_string()]);
        expand_ancestors_for_location(&folders, &mut collapsed, FolderId(3));
        let rows = location_rows(&create_at(Some(FolderId(3))), &folders, &collapsed);
        assert!(rows.iter().any(|row| row.id == Some(FolderId(3))));
    }

    #[test]
    fn location_rows_hide_nested_folder_when_ancestor_collapsed() {
        let collapsed = HashSet::from(["Projects".to_string()]);
        let mode = create_at(Some(FolderId(3)));
        let rows = location_rows(&mode, &sample_folders(), &collapsed);
        assert!(!rows.iter().any(|row| row.id == Some(FolderId(3))));
    }

    #[test]
    fn saving_an_untouched_folder_changes_nothing() {
        let folders = sample_folders();
        assert!(submit_unchanged(
            &edit(3),
            &folders,
            " Work ",
            Some(FolderId(2))
        ));
        assert!(!submit_unchanged(
            &edit(3),
            &folders,
            "Work2",
            Some(FolderId(2))
        ));
        assert!(!submit_unchanged(&edit(3), &folders, "Work", None));
        assert!(!submit_unchanged(&create_at(None), &folders, "Work", None));
    }
}
