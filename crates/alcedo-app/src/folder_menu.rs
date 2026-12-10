//! Which items a folder's right-click menu holds, by the kind of row. Ported
//! from the GNOME app (`alcedo-ui/src/menu.rs`). Each item names an entry of
//! the action table ([`crate::actions`]), which says when it can be chosen.

use alcedo_core::SpecialUse;
use alcedo_i18n::{fill, tr};

pub const FOLDER_NEW: &str = "win.folder-ctx-new";
pub const FOLDER_SYNC: &str = "win.folder-ctx-sync";
pub const FOLDER_MARK_READ: &str = "win.folder-ctx-mark-read";
pub const FOLDER_SEARCH: &str = "win.folder-ctx-search";
pub const FOLDER_TOGGLE_EXPAND: &str = "win.folder-ctx-toggle-expand";
pub const FOLDER_EMPTY: &str = "win.folder-ctx-empty";
pub const FOLDER_DELETE_BEFORE: &str = "win.folder-ctx-delete-on-or-before";
pub const FOLDER_ACCOUNT_SETTINGS: &str = "win.folder-ctx-account-settings";
pub const FOLDER_TOGGLE_ACCOUNT_HIDDEN: &str = "win.folder-ctx-toggle-account-hidden";
pub const FOLDER_RENAME: &str = "win.folder-ctx-rename";
pub const FOLDER_DELETE: &str = "win.folder-ctx-delete";

/// Which folder-pane row opened the context menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderMenuKind {
    Unified,
    Selectable,
    Inert,
    /// Empty space in the folder pane (create at account root).
    AccountRoot,
    /// Account header row in the stacked folder pane.
    AccountHeader,
    /// Account header row inside the expanded "Hidden Accounts" area.
    HiddenAccountHeader,
}

/// Inputs for building a folder context menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderMenuSpec {
    pub kind: FolderMenuKind,
    pub special: SpecialUse,
    pub unread: u32,
    pub total: u32,
    /// `Some(is_expanded)` when the row has child folders.
    pub expand: Option<bool>,
    /// The folder pane's label for the row (empty when the menu has no empty
    /// action).
    pub display_name: String,
}

/// A menu item: the label to show and the action it runs.
pub type FolderMenuEntry = (String, &'static str);

/// GTK marks the keyboard letter of a menu label with `_`; this app's menus
/// have none.
pub(crate) fn without_mnemonic(label: &str) -> String {
    label.replacen('_', "", 1)
}

fn item(label: String, action: &'static str) -> FolderMenuEntry {
    (without_mnemonic(&label), action)
}

fn folder_crud_section(spec: &FolderMenuSpec) -> Vec<FolderMenuEntry> {
    let new = item(tr!("_New Folder…"), FOLDER_NEW);
    match spec.kind {
        FolderMenuKind::Selectable if spec.special == SpecialUse::Other => vec![
            new,
            item(tr!("_Rename…"), FOLDER_RENAME),
            item(tr!("_Delete…"), FOLDER_DELETE),
        ],
        FolderMenuKind::Selectable
        | FolderMenuKind::Unified
        | FolderMenuKind::Inert
        | FolderMenuKind::AccountRoot
        | FolderMenuKind::AccountHeader
        | FolderMenuKind::HiddenAccountHeader => vec![new],
    }
}

fn expand_section(expand: Option<bool>) -> Option<Vec<FolderMenuEntry>> {
    expand.map(|expanded| {
        let label = if expanded {
            tr!("_Collapse")
        } else {
            tr!("_Expand")
        };
        vec![item(label, FOLDER_TOGGLE_EXPAND)]
    })
}

fn account_section(hide_label: String) -> Vec<FolderMenuEntry> {
    vec![
        item(tr!("Account _Settings…"), FOLDER_ACCOUNT_SETTINGS),
        item(hide_label, FOLDER_TOGGLE_ACCOUNT_HIDDEN),
    ]
}

/// Context-menu sections for a folder pane row.
pub fn folder_menu_entries(spec: &FolderMenuSpec) -> Vec<Vec<FolderMenuEntry>> {
    let mut sections = vec![folder_crud_section(spec)];

    match spec.kind {
        FolderMenuKind::Unified => {
            sections.push(vec![item(tr!("_Sync Unified Inbox"), FOLDER_SYNC)]);
            sections.push(vec![
                item(tr!("Mark All as _Read"), FOLDER_MARK_READ),
                item(tr!("_Search Unified Inbox"), FOLDER_SEARCH),
            ]);
        }
        FolderMenuKind::Selectable => {
            sections.push(vec![item(tr!("_Sync This Folder"), FOLDER_SYNC)]);
            sections.push(vec![
                item(tr!("Mark All as _Read"), FOLDER_MARK_READ),
                item(tr!("_Search This Folder"), FOLDER_SEARCH),
            ]);
            // The underscore leaves the template before the name goes in, so a
            // folder name keeps its own underscores.
            // TRANSLATORS: menu item; {folder} is a folder name such as "Trash". Keep one underscore for the mnemonic.
            let template = without_mnemonic(&tr!("E_mpty {folder}"));
            sections.push(vec![
                (
                    fill(&template, &[("folder", &spec.display_name)]),
                    FOLDER_EMPTY,
                ),
                item(tr!("_Delete All From Date…"), FOLDER_DELETE_BEFORE),
            ]);
            sections.extend(expand_section(spec.expand));
        }
        FolderMenuKind::Inert => sections.extend(expand_section(spec.expand)),
        FolderMenuKind::AccountHeader => sections.push(account_section(tr!("_Hide Account"))),
        FolderMenuKind::HiddenAccountHeader => {
            sections.push(account_section(tr!("Un_hide Account")))
        }
        FolderMenuKind::AccountRoot => {}
    }

    sections.retain(|section| !section.is_empty());
    sections
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(sections: &[Vec<FolderMenuEntry>]) -> Vec<String> {
        sections
            .iter()
            .flat_map(|section| section.iter().map(|(label, _)| label.replace('_', "")))
            .collect()
    }

    #[test]
    fn folder_menu_inbox_has_new_not_rename_delete() {
        let entries = folder_menu_entries(&FolderMenuSpec {
            kind: FolderMenuKind::Selectable,
            special: SpecialUse::Inbox,
            unread: 3,
            total: 10,
            expand: None,
            display_name: "Inbox".to_string(),
        });
        let labels = labels(&entries);
        assert!(labels.iter().any(|label| label.contains("New Folder")));
        assert!(!labels.iter().any(|label| label.contains("Rename")));
        assert!(!labels.iter().any(|label| label == "Delete…"));
    }

    #[test]
    fn folder_menu_inbox_has_sync_mark_search_empty_folder() {
        let entries = folder_menu_entries(&FolderMenuSpec {
            kind: FolderMenuKind::Selectable,
            special: SpecialUse::Inbox,
            unread: 3,
            total: 10,
            expand: None,
            display_name: "Inbox".to_string(),
        });
        let labels = labels(&entries);
        assert!(
            labels
                .iter()
                .any(|label| label.contains("Sync This Folder"))
        );
        assert!(labels.iter().any(|label| label.contains("Mark All as")));
        assert!(
            labels
                .iter()
                .any(|label| label.contains("Search This Folder"))
        );
        assert!(labels.iter().any(|label| label == "Empty Inbox"));
        assert!(!labels.iter().any(|label| label.contains("Empty Junk")));
        assert!(!labels.iter().any(|label| label.contains("Empty Trash")));
        assert!(
            labels
                .iter()
                .any(|label| label.contains("Delete All From Date"))
        );
        assert!(entries.iter().any(|section| {
            let section_labels: Vec<String> = section
                .iter()
                .map(|(label, _)| label.replace('_', ""))
                .collect();
            section_labels.iter().any(|label| label == "Empty Inbox")
                && section_labels
                    .iter()
                    .any(|label| label.contains("Delete All From Date"))
        }));
    }

    #[test]
    fn folder_menu_other_selectable_has_new_rename_delete() {
        let entries = folder_menu_entries(&FolderMenuSpec {
            kind: FolderMenuKind::Selectable,
            special: SpecialUse::Other,
            unread: 0,
            total: 0,
            expand: None,
            display_name: "Work".to_string(),
        });
        let labels = labels(&entries);
        assert!(labels.iter().any(|label| label.contains("New Folder")));
        assert!(labels.iter().any(|label| label.contains("Rename")));
        assert!(labels.iter().any(|label| label.contains("Delete")));
        assert!(labels.iter().any(|label| label == "Empty Work"));
        assert!(
            labels
                .iter()
                .any(|label| label.contains("Delete All From Date"))
        );
    }

    #[test]
    fn folder_menu_trash_has_empty_trash_not_junk() {
        let entries = folder_menu_entries(&FolderMenuSpec {
            kind: FolderMenuKind::Selectable,
            special: SpecialUse::Trash,
            unread: 0,
            total: 0,
            expand: None,
            display_name: "Trash".to_string(),
        });
        let labels = labels(&entries);
        assert!(labels.iter().any(|label| label.contains("New Folder")));
        assert!(!labels.iter().any(|label| label.contains("Rename")));
        assert!(labels.iter().any(|label| label.contains("Empty Trash")));
        assert!(!labels.iter().any(|label| label.contains("Empty Junk")));
        assert!(!labels.iter().any(|label| label == "Empty folder"));
        assert!(
            labels
                .iter()
                .any(|label| label.contains("Delete All From Date"))
        );
    }

    #[test]
    fn folder_menu_junk_has_empty_junk() {
        let entries = folder_menu_entries(&FolderMenuSpec {
            kind: FolderMenuKind::Selectable,
            special: SpecialUse::Junk,
            unread: 0,
            total: 0,
            expand: None,
            display_name: "Junk".to_string(),
        });
        let labels = labels(&entries);
        assert!(labels.iter().any(|label| label.contains("Empty Junk")));
        assert!(!labels.iter().any(|label| label == "Empty folder"));
        assert!(
            labels
                .iter()
                .any(|label| label.contains("Delete All From Date"))
        );
    }

    #[test]
    fn folder_menu_inert_parent_has_new_and_expand() {
        let entries = folder_menu_entries(&FolderMenuSpec {
            kind: FolderMenuKind::Inert,
            special: SpecialUse::Other,
            unread: 0,
            total: 0,
            expand: Some(false),
            display_name: String::new(),
        });
        let labels = labels(&entries);
        assert!(labels.iter().any(|label| label.contains("New Folder")));
        assert!(labels.iter().any(|label| label == "Expand"));
        assert!(
            !labels
                .iter()
                .any(|label| label.contains("Delete All From Date"))
        );
    }

    #[test]
    fn folder_menu_inert_leaf_has_new_only() {
        let entries = folder_menu_entries(&FolderMenuSpec {
            kind: FolderMenuKind::Inert,
            special: SpecialUse::Other,
            unread: 0,
            total: 0,
            expand: None,
            display_name: String::new(),
        });
        let labels = labels(&entries);
        assert_eq!(labels, vec!["New Folder…".to_string()]);
        assert!(
            !labels
                .iter()
                .any(|label| label.contains("Delete All From Date"))
        );
    }

    #[test]
    fn folder_menu_account_root_has_new_only() {
        let entries = folder_menu_entries(&FolderMenuSpec {
            kind: FolderMenuKind::AccountRoot,
            special: SpecialUse::Other,
            unread: 0,
            total: 0,
            expand: None,
            display_name: String::new(),
        });
        let labels = labels(&entries);
        assert_eq!(labels, vec!["New Folder…".to_string()]);
        assert!(!labels.iter().any(|label| label.contains("Sync")));
        assert!(!labels.iter().any(|label| label.contains("Search")));
        assert!(!labels.iter().any(|label| label.contains("Rename")));
    }

    #[test]
    fn labels_carry_no_mnemonic_and_keep_the_folder_name() {
        let entries = folder_menu_entries(&FolderMenuSpec {
            kind: FolderMenuKind::Selectable,
            special: SpecialUse::Other,
            unread: 0,
            total: 0,
            expand: Some(true),
            display_name: "old_mail".to_string(),
        });
        let labels: Vec<&str> = entries
            .iter()
            .flatten()
            .map(|(label, _)| label.as_str())
            .collect();
        assert_eq!(
            labels,
            [
                "New Folder…",
                "Rename…",
                "Delete…",
                "Sync This Folder",
                "Mark All as Read",
                "Search This Folder",
                "Empty old_mail",
                "Delete All From Date…",
                "Collapse",
            ]
        );
    }
}
