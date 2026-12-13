//! Folder-tree and sidebar rules: which rows to show, in which order, and how a
//! saved last folder is matched. The widgets that draw them stay in `alcedo-ui`.

use std::collections::{HashMap, HashSet};

use alcedo_core::{
    Account, AccountId, ExtensionListId, Folder, FolderId, SpecialUse, folder_display_name,
};
use alcedo_i18n::{ntr, tr, trf};

use crate::contract::FolderPaneAccounts;

use crate::extension_views::{MailViewSpec, ViewSection};

/// Planned folder-bar rows for tests and populate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderBarSection {
    Extension(ExtensionListId),
    Unified,
    Separator,
    /// Header of an extension view section, by title.
    SectionHeader(String),
    Waiting,
    Folder(FolderId),
}

pub fn folder_bar_sections(
    folders: &[Folder],
    collapsed: &HashSet<String>,
    waiting_for_folders: bool,
    extension_views: &[MailViewSpec],
) -> Vec<FolderBarSection> {
    let mut sections = Vec::new();
    if waiting_for_folders {
        sections.push(FolderBarSection::Waiting);
    }
    sections.push(FolderBarSection::Unified);
    sections.extend(
        extension_views
            .iter()
            .filter(|spec| spec.section.is_none())
            .map(|spec| FolderBarSection::Extension(spec.id)),
    );
    let tree = build_folder_tree(folders, collapsed);
    if !tree.is_empty() {
        sections.push(FolderBarSection::Separator);
        for entry in &tree {
            sections.push(FolderBarSection::Folder(entry.folder.id));
        }
    }
    for (section, specs) in extension_sections(extension_views) {
        sections.push(FolderBarSection::Separator);
        if section.title.is_empty() {
            sections.extend(
                specs
                    .iter()
                    .map(|spec| FolderBarSection::Extension(spec.id)),
            );
            continue;
        }
        sections.push(FolderBarSection::SectionHeader(section.title.clone()));
        if !section.collapsed {
            sections.extend(
                specs
                    .iter()
                    .map(|spec| FolderBarSection::Extension(spec.id)),
            );
        }
    }
    sections
}

/// Sectioned extension views grouped by section title, in first-seen order.
/// A section is collapsed when its first view says so.
pub fn extension_sections(views: &[MailViewSpec]) -> Vec<(&ViewSection, Vec<&MailViewSpec>)> {
    let mut groups: Vec<(&ViewSection, Vec<&MailViewSpec>)> = Vec::new();
    for spec in views {
        let Some(section) = &spec.section else {
            continue;
        };
        match groups
            .iter_mut()
            .find(|(seen, _)| seen.title == section.title)
        {
            Some((_, specs)) => specs.push(spec),
            None => groups.push((section, vec![spec])),
        }
    }
    groups
}

/// One sidebar row after IMAP paths are expanded into a tree.
#[derive(Clone, Debug)]
pub struct FolderTreeEntry {
    pub folder: Folder,
    pub depth: u32,
    pub has_children: bool,
    pub is_expanded: bool,
    /// Unread inside subfolders that a collapsed row hides; 0 when expanded.
    pub hidden_unread: u32,
}

fn special_use_rank(special: &SpecialUse) -> u8 {
    match special {
        SpecialUse::Inbox => 0,
        SpecialUse::Drafts => 1,
        SpecialUse::Sent => 2,
        SpecialUse::Archive => 3,
        SpecialUse::Snoozed => 4,
        SpecialUse::Outbox => 5,
        SpecialUse::Junk => 6,
        SpecialUse::Trash => 7,
        SpecialUse::All => 8,
        SpecialUse::Other => 9,
    }
}

/// CSS class for tinting a folder icon by special-use.
pub fn folder_icon_css_class(special: &SpecialUse) -> &'static str {
    match special {
        SpecialUse::Inbox => "alcedo-folder-icon-inbox",
        SpecialUse::Drafts => "alcedo-folder-icon-drafts",
        SpecialUse::Sent => "alcedo-folder-icon-sent",
        SpecialUse::Junk => "alcedo-folder-icon-junk",
        SpecialUse::Trash => "alcedo-folder-icon-trash",
        SpecialUse::Snoozed => "alcedo-folder-icon-snoozed",
        SpecialUse::Outbox => "alcedo-folder-icon-outbox",
        SpecialUse::Archive => "alcedo-folder-icon-archive",
        SpecialUse::All | SpecialUse::Other => "alcedo-folder-icon-folder",
    }
}

/// Immediate parent IMAP name, if `imap_name` contains `delimiter`.
pub fn folder_parent_name(imap_name: &str, delimiter: &str) -> Option<String> {
    if delimiter.is_empty() {
        return None;
    }
    let (parent, child) = imap_name.rsplit_once(delimiter)?;
    if parent.is_empty() || child.is_empty() {
        None
    } else {
        Some(parent.to_string())
    }
}

/// Nearest ancestor that exists in `known_names` (skips missing intermediate paths).
pub fn folder_effective_parent(
    imap_name: &str,
    delimiter: &str,
    known_names: &HashSet<String>,
) -> Option<String> {
    let mut current = folder_parent_name(imap_name, delimiter)?;
    loop {
        if known_names.contains(&current) {
            return Some(current);
        }
        current = folder_parent_name(&current, delimiter)?;
    }
}

/// Sort siblings: special-use rank, then display name.
pub fn sort_folders(folders: &mut [Folder]) {
    folders.sort_by(|a, b| {
        special_use_rank(&a.special)
            .cmp(&special_use_rank(&b.special))
            .then_with(|| folder_display_name(a).cmp(&folder_display_name(b)))
            .then_with(|| a.imap_name.cmp(&b.imap_name))
    });
}

/// True when `child_imap` is nested under `ancestor_imap` using `delimiter`.
pub fn folder_is_under(child_imap: &str, ancestor_imap: &str, delimiter: &str) -> bool {
    if delimiter.is_empty() || ancestor_imap.is_empty() || child_imap == ancestor_imap {
        return false;
    }
    child_imap
        .strip_prefix(ancestor_imap)
        .is_some_and(|rest| rest.starts_with(delimiter))
}

/// IMAP names of existing ancestors, nearest parent first.
pub fn imap_ancestor_names(
    imap_name: &str,
    delimiter: &str,
    known_names: &HashSet<String>,
) -> Vec<String> {
    let mut names = Vec::new();
    let mut current = folder_effective_parent(imap_name, delimiter, known_names);
    while let Some(parent) = current {
        names.push(parent.clone());
        current = folder_effective_parent(&parent, delimiter, known_names);
    }
    names
}

/// Depth-first tree order so children sit directly under their IMAP parent.
pub fn build_folder_tree(folders: &[Folder], collapsed: &HashSet<String>) -> Vec<FolderTreeEntry> {
    let visible: Vec<Folder> = folders
        .iter()
        .filter(|folder| !matches!(folder.special, SpecialUse::Snoozed | SpecialUse::Outbox))
        .cloned()
        .collect();
    let known_names: HashSet<String> = visible.iter().map(|f| f.imap_name.clone()).collect();
    let mut children: HashMap<Option<String>, Vec<Folder>> = HashMap::new();
    for folder in &visible {
        let parent = folder_effective_parent(&folder.imap_name, &folder.delimiter, &known_names);
        children.entry(parent).or_default().push(folder.clone());
    }
    for siblings in children.values_mut() {
        sort_folders(siblings);
    }

    let mut out = Vec::with_capacity(visible.len());
    walk_folder_tree(&children, None, 0, collapsed, &mut out);
    out
}

fn walk_folder_tree(
    children: &HashMap<Option<String>, Vec<Folder>>,
    parent: Option<String>,
    depth: u32,
    collapsed: &HashSet<String>,
    out: &mut Vec<FolderTreeEntry>,
) {
    let Some(siblings) = children.get(&parent) else {
        return;
    };
    for folder in siblings.iter() {
        let has_children = children
            .get(&Some(folder.imap_name.clone()))
            .is_some_and(|kids| !kids.is_empty());
        let is_expanded = !collapsed.contains(&folder.imap_name);
        let hidden_unread = if has_children && !is_expanded {
            descendant_unread(children, &folder.imap_name)
        } else {
            0
        };
        out.push(FolderTreeEntry {
            folder: folder.clone(),
            depth,
            has_children,
            is_expanded,
            hidden_unread,
        });
        if has_children && is_expanded {
            walk_folder_tree(
                children,
                Some(folder.imap_name.clone()),
                depth + 1,
                collapsed,
                out,
            );
        }
    }
}

/// Unread across every folder nested under `imap_name`, at any depth.
fn descendant_unread(children: &HashMap<Option<String>, Vec<Folder>>, imap_name: &str) -> u32 {
    let Some(kids) = children.get(&Some(imap_name.to_string())) else {
        return 0;
    };
    kids.iter()
        .map(|kid| {
            kid.unread
                .saturating_add(descendant_unread(children, &kid.imap_name))
        })
        .fold(0, u32::saturating_add)
}

/// Inbox if selectable, otherwise the first selectable folder.
pub fn find_default_folder(folders: &[Folder]) -> Option<FolderId> {
    folders
        .iter()
        .find(|folder| folder.selectable && matches!(folder.special, SpecialUse::Inbox))
        .or_else(|| folders.iter().find(|folder| folder.selectable))
        .map(|folder| folder.id)
}

fn folder_imap_name_matches(folder: &Folder, imap_name: &str) -> bool {
    folder.imap_name.eq_ignore_ascii_case(imap_name)
}

pub fn find_restore_folder<'a>(folders: &'a [Folder], imap_name: &str) -> Option<&'a Folder> {
    folders
        .iter()
        .find(|folder| folder.imap_name == imap_name)
        .or_else(|| {
            folders
                .iter()
                .find(|folder| folder_imap_name_matches(folder, imap_name))
        })
}

/// How a deferred last-folder restore should react to one account folder snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderRestoreMatch {
    Found(FolderId),
    Wait,
}

/// Keep waiting until the saved IMAP name appears. Do not substitute Inbox or
/// Unified Inbox — that would persist a different folder than the user left on.
pub fn match_pending_folder_restore(folders: &[Folder], imap_name: &str) -> FolderRestoreMatch {
    match find_restore_folder(folders, imap_name) {
        Some(folder) => FolderRestoreMatch::Found(folder.id),
        None => FolderRestoreMatch::Wait,
    }
}

/// An account's folder tree split into its system rows and GNOME's "Folders"
/// group of user-created folders.
#[derive(Clone, Debug)]
pub struct GroupedFolderTree {
    pub system: Vec<FolderTreeEntry>,
    pub personal: Vec<FolderTreeEntry>,
    /// Unread across every personal folder, including ones hidden by a per-folder collapse.
    pub personal_unread: u32,
}

struct PersonalRoots {
    names: HashSet<String>,
    unread: u32,
}

/// A top-level folder tree is personal when none of its folders has a special-use role.
/// A namespace parent such as `[Gmail]` that holds Sent, Trash or All Mail stays with the
/// system rows, and `INBOX/Work` stays nested under Inbox.
fn find_personal_roots(folders: &[Folder]) -> PersonalRoots {
    let full_tree = build_folder_tree(folders, &HashSet::new());
    let mut roots = PersonalRoots {
        names: HashSet::new(),
        unread: 0,
    };
    for tree in full_tree.chunk_by(|_, next| next.depth > 0) {
        let all_user_created = tree
            .iter()
            .all(|entry| matches!(entry.folder.special, SpecialUse::Other));
        if !all_user_created {
            continue;
        }
        roots.names.insert(tree[0].folder.imap_name.clone());
        roots.unread = tree.iter().fold(roots.unread, |sum, entry| {
            sum.saturating_add(entry.folder.unread)
        });
    }
    roots
}

/// The folder tree with its user-created top-level trees moved into the
/// "Folders" group (GNOME `folder_bar_personal.rs`).
pub fn build_grouped_folder_tree(
    folders: &[Folder],
    collapsed: &HashSet<String>,
) -> GroupedFolderTree {
    let roots = find_personal_roots(folders);
    let mut grouped = GroupedFolderTree {
        system: Vec::new(),
        personal: Vec::new(),
        personal_unread: roots.unread,
    };
    let mut in_personal_tree = false;
    for entry in build_folder_tree(folders, collapsed) {
        if entry.depth == 0 {
            in_personal_tree = roots.names.contains(&entry.folder.imap_name);
        }
        if in_personal_tree {
            grouped.personal.push(entry);
        } else {
            grouped.system.push(entry);
        }
    }
    grouped
}

/// Saved order first; accounts missing from it follow in their existing order.
/// Ids of accounts that are gone are passed over.
pub fn order_accounts<'a>(accounts: &'a [Account], order: &[AccountId]) -> Vec<&'a Account> {
    let rank: HashMap<AccountId, usize> = order
        .iter()
        .enumerate()
        .map(|(index, id)| (*id, index))
        .collect();
    let mut ordered: Vec<(usize, &Account)> = accounts.iter().enumerate().collect();
    ordered.sort_by_key(|(index, account)| {
        (rank.get(&account.id).copied().unwrap_or(usize::MAX), *index)
    });
    ordered.into_iter().map(|(_, account)| account).collect()
}

/// Move `dragged` to `target`'s position, so it lands in front of `target`.
/// `None` when the two are the same or either is not in `ids`.
pub fn reorder_account_ids(
    ids: &[AccountId],
    dragged: AccountId,
    target: AccountId,
) -> Option<Vec<AccountId>> {
    if dragged == target {
        return None;
    }
    let mut ids = ids.to_vec();
    let from = ids.iter().position(|id| *id == dragged)?;
    ids.remove(from);
    let to = ids.iter().position(|id| *id == target)?;
    ids.insert(to, dragged);
    Some(ids)
}

/// The heading of the stacked pane's area of hidden accounts.
pub fn hidden_accounts_label(count: usize) -> String {
    ntr!("Hidden Accounts ({n})", "Hidden Accounts ({n})", count)
}

/// True when hydrate has started and the restore account is not among the loaded set.
/// An empty list means accounts have not arrived yet — not that the account was deleted.
pub fn should_abandon_pending_restore(restore_account: AccountId, known_ids: &[AccountId]) -> bool {
    !known_ids.is_empty() && !known_ids.contains(&restore_account)
}

/// Stacked only pays off with two or more accounts; one account uses the picker.
pub fn uses_stacked_accounts(mode: FolderPaneAccounts, account_count: usize) -> bool {
    mode == FolderPaneAccounts::Stacked && account_count >= 2
}

pub fn account_switcher_caption(account_count: usize) -> Option<String> {
    (account_count >= 2).then(|| ntr!("{n} account", "{n} accounts", account_count))
}

/// Second line on the account picker button.
#[derive(Debug, PartialEq, Eq)]
pub struct SwitcherCaption {
    pub text: String,
    /// True when an account needs the person to sign in, so the line is colored.
    pub needs_attention: bool,
}

/// Caption for the picker button. A broken account wins over the plain count,
/// whether or not it is the selected one, so the problem is visible without
/// opening the picker.
pub fn account_switcher_status(
    accounts: &[Account],
    selected: Option<AccountId>,
    auth_required: &HashMap<AccountId, String>,
) -> Option<SwitcherCaption> {
    let broken: Vec<&Account> = accounts
        .iter()
        .filter(|account| auth_required.contains_key(&account.id))
        .collect();
    let attention = |text: String| SwitcherCaption {
        text,
        needs_attention: true,
    };
    match broken.as_slice() {
        [] => account_switcher_caption(accounts.len()).map(|text| SwitcherCaption {
            text,
            needs_attention: false,
        }),
        [only] if selected == Some(only.id) => Some(attention(tr!("Sign-in required"))),
        [only] => Some(attention(trf!(
            "{account} needs sign-in",
            account = only.label()
        ))),
        several => Some(attention(trf!(
            "{n} accounts need sign-in",
            n = several.len()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn sample_folder(special: SpecialUse, imap_name: &str, delimiter: &str) -> Folder {
        Folder {
            id: FolderId(1),
            account_id: AccountId(Uuid::nil()),
            imap_name: imap_name.to_string(),
            delimiter: delimiter.to_string(),
            special,
            selectable: true,
            uidvalidity: None,
            uidnext: None,
            highest_modseq: None,
            unread: 0,
            total: 0,
        }
    }

    fn named(id: i64, special: SpecialUse, imap_name: &str) -> Folder {
        let mut folder = sample_folder(special, imap_name, "/");
        folder.id = FolderId(id);
        folder
    }

    fn ext_spec(n: u128, section: Option<(&str, bool)>) -> MailViewSpec {
        MailViewSpec {
            id: ExtensionListId(Uuid::from_u128(n)),
            title: format!("View {n}"),
            icon_name: "folder-symbolic",
            tooltip: String::new(),
            unread: 1,
            status_detail: String::new(),
            column_scope: format!("ext:{n}"),
            search_query: None,
            section: section.map(|(title, collapsed)| ViewSection {
                title: title.to_string(),
                collapsed,
            }),
            reorderable: false,
            restore_on_start: false,
            inbox_like: false,
            sort_newest_first: false,
            loading: false,
            empty_title: "Empty",
            empty_description: None,
            header_toggle: None,
            handles_delete: false,
        }
    }

    #[test]
    fn folder_icon_css_class_maps_special_use() {
        assert_eq!(
            folder_icon_css_class(&SpecialUse::Inbox),
            "alcedo-folder-icon-inbox"
        );
        assert_eq!(
            folder_icon_css_class(&SpecialUse::Drafts),
            "alcedo-folder-icon-drafts"
        );
        assert_eq!(
            folder_icon_css_class(&SpecialUse::Sent),
            "alcedo-folder-icon-sent"
        );
        assert_eq!(
            folder_icon_css_class(&SpecialUse::Junk),
            "alcedo-folder-icon-junk"
        );
        assert_eq!(
            folder_icon_css_class(&SpecialUse::Trash),
            "alcedo-folder-icon-trash"
        );
        assert_eq!(
            folder_icon_css_class(&SpecialUse::Archive),
            "alcedo-folder-icon-archive"
        );
        assert_eq!(
            folder_icon_css_class(&SpecialUse::Other),
            "alcedo-folder-icon-folder"
        );
    }

    #[test]
    fn folder_display_name_inbox_special_use() {
        let folder = sample_folder(SpecialUse::Inbox, "INBOX", "/");
        assert_eq!(folder_display_name(&folder), "Inbox");
    }

    #[test]
    fn folder_display_name_last_segment() {
        let folder = sample_folder(SpecialUse::Other, "[Gmail]/Sent Mail", "/");
        assert_eq!(folder_display_name(&folder), "Sent Mail");
    }

    #[test]
    fn folder_display_name_empty_delimiter() {
        let folder = sample_folder(SpecialUse::Other, "INBOX", "");
        assert_eq!(folder_display_name(&folder), "INBOX");
    }

    #[test]
    fn folder_parent_name_nested_and_root() {
        assert_eq!(folder_parent_name("INBOX", "/"), None);
        assert_eq!(
            folder_parent_name("[Gmail]/Sent Mail", "/").as_deref(),
            Some("[Gmail]")
        );
        assert_eq!(folder_parent_name("a/b/c", "/").as_deref(), Some("a/b"));
        assert_eq!(
            folder_parent_name("INBOX.Sent", ".").as_deref(),
            Some("INBOX")
        );
    }

    #[test]
    fn sort_folders_special_use_order() {
        let mut folders = vec![
            sample_folder(SpecialUse::Other, "Misc", "/"),
            sample_folder(SpecialUse::Sent, "Sent", "/"),
            sample_folder(SpecialUse::Inbox, "INBOX", "/"),
        ];
        folders[0].id = FolderId(3);
        folders[1].id = FolderId(2);
        folders[2].id = FolderId(1);

        sort_folders(&mut folders);

        assert_eq!(folders[0].id, FolderId(1));
        assert_eq!(folders[1].id, FolderId(2));
        assert_eq!(folders[2].id, FolderId(3));
    }

    #[test]
    fn build_folder_tree_nests_under_existing_parents_only() {
        let folders = vec![
            named(1, SpecialUse::Inbox, "INBOX"),
            named(2, SpecialUse::Sent, "[Gmail]/Sent Mail"),
            named(3, SpecialUse::Other, "[Gmail]"),
            named(4, SpecialUse::Other, "[Gmail]/All Mail"),
            named(5, SpecialUse::Trash, "Trash"),
            named(6, SpecialUse::Other, "Projects/Work"),
            named(7, SpecialUse::Other, "Projects"),
        ];
        let mut gmail = folders[2].clone();
        gmail.selectable = false;

        let mut input = folders;
        input[2] = gmail;

        let tree = build_folder_tree(&input, &HashSet::new());
        let names: Vec<&str> = tree.iter().map(|e| e.folder.imap_name.as_str()).collect();
        assert_eq!(
            names,
            [
                "INBOX",
                "Trash",
                "Projects",
                "Projects/Work",
                "[Gmail]",
                "[Gmail]/Sent Mail",
                "[Gmail]/All Mail",
            ]
        );

        let by_name: HashMap<&str, &FolderTreeEntry> = tree
            .iter()
            .map(|e| (e.folder.imap_name.as_str(), e))
            .collect();
        assert_eq!(by_name["INBOX"].depth, 0);
        assert_eq!(by_name["[Gmail]"].depth, 0);
        assert_eq!(by_name["[Gmail]/Sent Mail"].depth, 1);
        assert_eq!(by_name["[Gmail]/All Mail"].depth, 1);
        assert_eq!(by_name["Projects/Work"].depth, 1);
        assert!(by_name["[Gmail]"].has_children);
        assert!(by_name["Projects"].has_children);
        assert!(by_name["[Gmail]"].is_expanded);
        assert!(!by_name["INBOX"].has_children);
    }

    #[test]
    fn build_folder_tree_hides_children_when_collapsed() {
        let folders = vec![
            named(1, SpecialUse::Inbox, "INBOX"),
            named(2, SpecialUse::Other, "Projects"),
            named(3, SpecialUse::Other, "Projects/Work"),
            named(4, SpecialUse::Other, "[Gmail]"),
            named(5, SpecialUse::Sent, "[Gmail]/Sent Mail"),
        ];
        let collapsed = HashSet::from(["Projects".to_string(), "[Gmail]".to_string()]);
        let tree = build_folder_tree(&folders, &collapsed);
        let names: Vec<&str> = tree.iter().map(|e| e.folder.imap_name.as_str()).collect();
        assert_eq!(names, ["INBOX", "Projects", "[Gmail]"]);
        let by_name: HashMap<&str, &FolderTreeEntry> = tree
            .iter()
            .map(|e| (e.folder.imap_name.as_str(), e))
            .collect();
        assert!(by_name["Projects"].has_children);
        assert!(!by_name["Projects"].is_expanded);
        assert!(by_name["[Gmail]"].has_children);
        assert!(!by_name["[Gmail]"].is_expanded);
    }

    #[test]
    fn folder_is_under_nested_imap_paths() {
        assert!(folder_is_under("Projects/Work", "Projects", "/"));
        assert!(folder_is_under("[Gmail]/Sent Mail", "[Gmail]", "/"));
        assert!(!folder_is_under("Projects", "Projects", "/"));
        assert!(!folder_is_under("INBOX", "Projects", "/"));
        assert!(!folder_is_under("ProjectsWork", "Projects", "/"));
    }

    #[test]
    fn imap_ancestor_names_skips_missing_intermediates() {
        let known = HashSet::from(["[Gmail]".to_string(), "[Gmail]/Sent Mail".to_string()]);
        assert_eq!(
            imap_ancestor_names("[Gmail]/Sent Mail", "/", &known),
            vec!["[Gmail]".to_string()]
        );
        assert!(imap_ancestor_names("INBOX", "/", &known).is_empty());
    }

    #[test]
    fn build_folder_tree_orphan_nested_path_is_root() {
        let folders = vec![named(1, SpecialUse::Other, "MissingParent/Child")];
        let tree = build_folder_tree(&folders, &HashSet::new());
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].depth, 0);
        assert_eq!(tree[0].folder.imap_name, "MissingParent/Child");
    }

    #[test]
    fn find_default_folder_prefers_selectable_inbox() {
        let mut folders = vec![
            sample_folder(SpecialUse::Other, "[Gmail]", "/"),
            sample_folder(SpecialUse::Sent, "Sent", "/"),
            sample_folder(SpecialUse::Inbox, "INBOX", "/"),
        ];
        folders[0].selectable = false;
        folders[0].id = FolderId(4);
        folders[1].id = FolderId(2);
        folders[2].id = FolderId(1);

        assert_eq!(find_default_folder(&folders), Some(FolderId(1)));
    }

    #[test]
    fn find_default_folder_falls_back_to_first_selectable() {
        let mut folder = sample_folder(SpecialUse::Sent, "Sent", "/");
        folder.id = FolderId(2);
        assert_eq!(find_default_folder(&[folder]), Some(FolderId(2)));
    }

    #[test]
    fn folder_bar_sections_puts_extension_sections_last_with_header() {
        let views = [
            ext_spec(1, Some(("Saved", false))),
            ext_spec(2, Some(("Saved", false))),
        ];
        let sections = folder_bar_sections(&[], &HashSet::new(), false, &views);
        let unified = sections
            .iter()
            .position(|section| matches!(section, FolderBarSection::Unified))
            .expect("unified");
        let header = sections
            .iter()
            .position(|section| *section == FolderBarSection::SectionHeader("Saved".into()))
            .expect("section header");
        assert!(unified < header);
        assert_eq!(sections[header - 1], FolderBarSection::Separator);
        assert_eq!(
            &sections[header + 1..],
            [
                FolderBarSection::Extension(views[0].id),
                FolderBarSection::Extension(views[1].id),
            ]
        );
    }

    #[test]
    fn untitled_section_has_rows_without_header() {
        let views = [
            ext_spec(1, Some(("", false))),
            ext_spec(2, Some(("", false))),
        ];
        let sections = folder_bar_sections(&[], &HashSet::new(), false, &views);
        assert_eq!(
            sections,
            [
                FolderBarSection::Unified,
                FolderBarSection::Separator,
                FolderBarSection::Extension(views[0].id),
                FolderBarSection::Extension(views[1].id),
            ]
        );
    }

    #[test]
    fn folder_bar_sections_collapsed_section_keeps_header_hides_rows() {
        let views = [ext_spec(1, Some(("Saved", true)))];
        let sections = folder_bar_sections(&[], &HashSet::new(), false, &views);
        assert_eq!(
            sections.last(),
            Some(&FolderBarSection::SectionHeader("Saved".into()))
        );
        assert!(!sections.contains(&FolderBarSection::Extension(views[0].id)));
    }

    #[test]
    fn extension_sections_group_by_title_in_first_seen_order() {
        let views = [
            ext_spec(1, Some(("B", false))),
            ext_spec(2, None),
            ext_spec(3, Some(("A", false))),
            ext_spec(4, Some(("B", false))),
        ];
        let groups = extension_sections(&views);
        let titles: Vec<&str> = groups.iter().map(|(s, _)| s.title.as_str()).collect();
        assert_eq!(titles, ["B", "A"]);
        assert_eq!(groups[0].1.len(), 2);
        assert_eq!(groups[1].1.len(), 1);
    }

    #[test]
    fn folder_bar_sections_without_extensions_has_no_section_header() {
        let sections = folder_bar_sections(&[], &HashSet::new(), false, &[]);
        assert!(
            sections
                .iter()
                .all(|section| !matches!(section, FolderBarSection::SectionHeader(_)))
        );
        assert_eq!(sections, [FolderBarSection::Unified]);
    }

    #[test]
    fn folder_bar_sections_extension_views_after_unified() {
        let without = folder_bar_sections(&[], &HashSet::new(), false, &[]);
        assert!(
            !without
                .iter()
                .any(|section| matches!(section, FolderBarSection::Extension(_)))
        );
        let spec = ext_spec(7, None);
        let id = spec.id;
        let with = folder_bar_sections(&[], &HashSet::new(), false, &[spec]);
        let unified = with
            .iter()
            .position(|section| matches!(section, FolderBarSection::Unified))
            .expect("unified");
        assert_eq!(with[unified + 1], FolderBarSection::Extension(id));
    }

    #[test]
    fn folder_bar_sections_puts_imap_folders_after_unified() {
        let mut inbox = sample_folder(SpecialUse::Inbox, "INBOX", "/");
        inbox.id = FolderId(1);
        let sections = folder_bar_sections(&[inbox], &HashSet::new(), false, &[]);
        let unified = sections
            .iter()
            .position(|section| matches!(section, FolderBarSection::Unified))
            .expect("unified");
        let folder = sections
            .iter()
            .position(|section| matches!(section, FolderBarSection::Folder(_)))
            .expect("imap folder");
        assert_eq!(unified, 0);
        assert!(unified < folder);
        assert!(matches!(sections[folder - 1], FolderBarSection::Separator));
    }

    #[test]
    fn find_default_folder_skips_non_selectable_only() {
        let mut folder = sample_folder(SpecialUse::Other, "[Gmail]", "/");
        folder.selectable = false;
        assert_eq!(find_default_folder(&[folder]), None);
    }

    #[test]
    fn find_restore_folder_matches_imap_case_insensitively() {
        let mut inbox = sample_folder(SpecialUse::Inbox, "Inbox", "/");
        inbox.id = FolderId(3);
        assert_eq!(
            find_restore_folder(&[inbox], "INBOX").map(|folder| folder.id),
            Some(FolderId(3))
        );
    }

    #[test]
    fn should_abandon_pending_restore_waits_until_accounts_arrive() {
        let restore = AccountId(Uuid::parse_str("aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa").unwrap());
        let other = AccountId(Uuid::parse_str("bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb").unwrap());
        assert!(!should_abandon_pending_restore(restore, &[]));
        assert!(!should_abandon_pending_restore(restore, &[restore, other]));
        assert!(should_abandon_pending_restore(restore, &[other]));
    }

    #[test]
    fn match_pending_folder_restore_waits_on_empty_snapshot() {
        assert_eq!(
            match_pending_folder_restore(&[], "INBOX"),
            FolderRestoreMatch::Wait
        );
    }

    #[test]
    fn match_pending_folder_restore_waits_when_saved_mailbox_absent() {
        let mut sent = sample_folder(SpecialUse::Sent, "Sent", "/");
        sent.id = FolderId(2);
        let mut inbox = sample_folder(SpecialUse::Inbox, "INBOX", "/");
        inbox.id = FolderId(1);
        assert_eq!(
            match_pending_folder_restore(&[sent.clone(), inbox.clone()], "Archive"),
            FolderRestoreMatch::Wait
        );
        assert_eq!(
            match_pending_folder_restore(&[sent, inbox], "Sent"),
            FolderRestoreMatch::Found(FolderId(2))
        );
    }

    #[test]
    fn build_folder_tree_hides_snoozed_and_outbox() {
        let folders = vec![
            named(1, SpecialUse::Inbox, "INBOX"),
            named(2, SpecialUse::Snoozed, "Snoozed"),
            named(3, SpecialUse::Outbox, "Alcedo/Outbox"),
            named(4, SpecialUse::Sent, "Sent"),
        ];
        let tree = build_folder_tree(&folders, &HashSet::new());
        let names: Vec<&str> = tree.iter().map(|e| e.folder.imap_name.as_str()).collect();
        assert_eq!(names, ["INBOX", "Sent"]);
    }

    #[test]
    fn uses_stacked_accounts_needs_two_accounts() {
        assert!(!uses_stacked_accounts(FolderPaneAccounts::Picker, 5));
        assert!(!uses_stacked_accounts(FolderPaneAccounts::Stacked, 0));
        assert!(!uses_stacked_accounts(FolderPaneAccounts::Stacked, 1));
        assert!(uses_stacked_accounts(FolderPaneAccounts::Stacked, 2));
    }

    #[test]
    fn account_switcher_caption_hidden_for_zero_or_one() {
        assert_eq!(account_switcher_caption(0), None);
        assert_eq!(account_switcher_caption(1), None);
    }

    #[test]
    fn account_switcher_caption_shows_plural_count() {
        assert_eq!(account_switcher_caption(2).as_deref(), Some("2 accounts"));
        assert_eq!(account_switcher_caption(12).as_deref(), Some("12 accounts"));
    }

    fn sample_account(id: u128, display_name: &str) -> Account {
        Account {
            id: AccountId(Uuid::from_u128(id)),
            email: format!("user{id}@example.com"),
            username: String::new(),
            split_credentials: false,
            smtp_username: String::new(),
            display_name: display_name.to_string(),
            sender_name: String::new(),
            imap_host: String::new(),
            imap_port: 993,
            smtp_host: String::new(),
            smtp_port: 465,
            smtp_starttls: false,
            auth: alcedo_core::AuthMethod::Password,
            accent_color: String::new(),
            avatar_text: String::new(),
            avatar_image: Vec::new(),
        }
    }

    fn offline(accounts: &[&Account]) -> HashMap<AccountId, String> {
        accounts
            .iter()
            .map(|account| (account.id, "auth".to_string()))
            .collect()
    }

    #[test]
    fn switcher_status_selected_broken_account_says_sign_in_required() {
        let gmail = sample_account(1, "Gmail");
        let status = account_switcher_status(
            std::slice::from_ref(&gmail),
            Some(gmail.id),
            &offline(&[&gmail]),
        );
        assert_eq!(
            status,
            Some(SwitcherCaption {
                text: "Sign-in required".to_string(),
                needs_attention: true,
            })
        );
    }

    #[test]
    fn switcher_status_names_a_broken_account_that_is_not_selected() {
        let work = sample_account(1, "Work");
        let gmail = sample_account(2, "Gmail");
        let status = account_switcher_status(
            &[work.clone(), gmail.clone()],
            Some(work.id),
            &offline(&[&gmail]),
        );
        assert_eq!(
            status,
            Some(SwitcherCaption {
                text: "Gmail needs sign-in".to_string(),
                needs_attention: true,
            })
        );
    }

    #[test]
    fn switcher_status_counts_several_broken_accounts() {
        let work = sample_account(1, "Work");
        let gmail = sample_account(2, "Gmail");
        let status = account_switcher_status(
            &[work.clone(), gmail.clone()],
            Some(work.id),
            &offline(&[&work, &gmail]),
        );
        assert_eq!(
            status,
            Some(SwitcherCaption {
                text: "2 accounts need sign-in".to_string(),
                needs_attention: true,
            })
        );
    }

    #[test]
    fn switcher_status_falls_back_to_the_plain_count_without_problems() {
        let work = sample_account(1, "Work");
        let gmail = sample_account(2, "Gmail");
        let status =
            account_switcher_status(&[work.clone(), gmail], Some(work.id), &HashMap::new());
        assert_eq!(
            status,
            Some(SwitcherCaption {
                text: "2 accounts".to_string(),
                needs_attention: false,
            })
        );
    }

    // Moved from GNOME's `folder_bar_accounts.rs`.

    #[test]
    fn order_accounts_follows_saved_order() {
        let a = sample_account(1, "A");
        let b = sample_account(2, "B");
        let c = sample_account(3, "C");
        let accounts = [a.clone(), b.clone(), c.clone()];
        let order = [c.id, a.id];
        let ordered = order_accounts(&accounts, &order);
        let ids: Vec<AccountId> = ordered.iter().map(|account| account.id).collect();
        assert_eq!(ids, vec![c.id, a.id, b.id]);
    }

    #[test]
    fn order_accounts_appends_unknown_in_existing_order() {
        let a = sample_account(1, "A");
        let b = sample_account(2, "B");
        let accounts = [a.clone(), b.clone()];
        let ordered = order_accounts(&accounts, &[]);
        let ids: Vec<AccountId> = ordered.iter().map(|account| account.id).collect();
        assert_eq!(ids, vec![a.id, b.id]);
    }

    #[test]
    fn order_accounts_ignores_stale_ids() {
        let a = sample_account(1, "A");
        let stale = AccountId(Uuid::from_u128(99));
        let accounts = [a.clone()];
        let ordered = order_accounts(&accounts, &[stale, a.id]);
        let ids: Vec<AccountId> = ordered.iter().map(|account| account.id).collect();
        assert_eq!(ids, vec![a.id]);
    }

    #[test]
    fn reorder_account_ids_moves_down_and_up() {
        let a = AccountId(Uuid::from_u128(1));
        let b = AccountId(Uuid::from_u128(2));
        let c = AccountId(Uuid::from_u128(3));
        let ids = [a, b, c];
        assert_eq!(reorder_account_ids(&ids, c, a), Some(vec![c, a, b]));
        assert_eq!(reorder_account_ids(&ids, a, c), Some(vec![b, a, c]));
    }

    #[test]
    fn reorder_account_ids_same_or_unknown_is_none() {
        let a = AccountId(Uuid::from_u128(1));
        let b = AccountId(Uuid::from_u128(2));
        assert!(reorder_account_ids(&[a, b], a, a).is_none());
        let missing = AccountId(Uuid::from_u128(9));
        assert!(reorder_account_ids(&[a, b], missing, a).is_none());
    }

    #[test]
    fn hidden_accounts_label_includes_count() {
        assert_eq!(hidden_accounts_label(2), "Hidden Accounts (2)");
    }

    // Moved from GNOME's `folder_bar_personal.rs`.

    fn grouped_folder(id: i64, imap_name: &str, special: SpecialUse, unread: u32) -> Folder {
        let mut folder = named(id, special, imap_name);
        folder.unread = unread;
        folder
    }

    fn entry_names(entries: &[FolderTreeEntry]) -> Vec<&str> {
        entries
            .iter()
            .map(|entry| entry.folder.imap_name.as_str())
            .collect()
    }

    #[test]
    fn user_created_folders_group_apart_from_special_use_folders() {
        let folders = vec![
            grouped_folder(1, "INBOX", SpecialUse::Inbox, 0),
            grouped_folder(2, "Sent", SpecialUse::Sent, 0),
            grouped_folder(3, "Business", SpecialUse::Other, 0),
            grouped_folder(4, "Business/Banking", SpecialUse::Other, 0),
            grouped_folder(5, "Olympia", SpecialUse::Other, 0),
        ];
        let grouped = build_grouped_folder_tree(&folders, &HashSet::new());
        assert_eq!(entry_names(&grouped.system), ["INBOX", "Sent"]);
        assert_eq!(
            entry_names(&grouped.personal),
            ["Business", "Business/Banking", "Olympia"]
        );
    }

    #[test]
    fn user_folder_nested_under_inbox_stays_with_inbox() {
        let folders = vec![
            grouped_folder(1, "INBOX", SpecialUse::Inbox, 0),
            grouped_folder(2, "INBOX/Work", SpecialUse::Other, 0),
        ];
        let grouped = build_grouped_folder_tree(&folders, &HashSet::new());
        assert_eq!(entry_names(&grouped.system), ["INBOX", "INBOX/Work"]);
        assert!(grouped.personal.is_empty());
    }

    #[test]
    fn namespace_parent_holding_special_folders_stays_system() {
        let mut gmail = grouped_folder(1, "[Gmail]", SpecialUse::Other, 0);
        gmail.selectable = false;
        let folders = vec![
            gmail,
            grouped_folder(2, "[Gmail]/Sent Mail", SpecialUse::Sent, 0),
            grouped_folder(3, "Receipts", SpecialUse::Other, 0),
        ];
        let grouped = build_grouped_folder_tree(&folders, &HashSet::new());
        assert_eq!(
            entry_names(&grouped.system),
            ["[Gmail]", "[Gmail]/Sent Mail"]
        );
        assert_eq!(entry_names(&grouped.personal), ["Receipts"]);
    }

    #[test]
    fn per_folder_collapse_applies_inside_the_group() {
        let folders = vec![
            grouped_folder(1, "Business", SpecialUse::Other, 0),
            grouped_folder(2, "Business/Banking", SpecialUse::Other, 0),
        ];
        let collapsed: HashSet<String> = ["Business".to_string()].into();
        let grouped = build_grouped_folder_tree(&folders, &collapsed);
        assert_eq!(entry_names(&grouped.personal), ["Business"]);
        assert!(grouped.personal[0].has_children);
        assert!(!grouped.personal[0].is_expanded);
    }

    #[test]
    fn group_unread_counts_folders_hidden_by_per_folder_collapse() {
        let folders = vec![
            grouped_folder(1, "Business", SpecialUse::Other, 2),
            grouped_folder(2, "Business/Banking", SpecialUse::Other, 5),
            grouped_folder(3, "INBOX", SpecialUse::Inbox, 9),
        ];
        let collapsed: HashSet<String> = ["Business".to_string()].into();
        let grouped = build_grouped_folder_tree(&folders, &collapsed);
        assert_eq!(grouped.personal_unread, 7);
    }

    #[test]
    fn account_without_user_folders_has_no_group() {
        let folders = vec![grouped_folder(1, "INBOX", SpecialUse::Inbox, 0)];
        let grouped = build_grouped_folder_tree(&folders, &HashSet::new());
        assert!(grouped.personal.is_empty());
        assert_eq!(grouped.personal_unread, 0);
    }
}
