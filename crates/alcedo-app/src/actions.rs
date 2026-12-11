//! The one table of actions: id, label, default keys, when an action applies
//! and what it does. Shortcuts and the row menu use it; the command palette
//! will. A new action is a new entry in [`ACTIONS`], not a new branch, and
//! [`ROW_MENU`] says where the menu shows it.
//!
//! Ids, labels, keys and scopes are those of the GNOME command catalog
//! (`alcedo-ui/src/commands.rs`), so the `keyboard-shortcut-overrides` setting
//! applies to both apps. Keys are written as GNOME accelerators (`<Primary>a`)
//! and reach the front end already parsed.

use std::collections::HashSet;

use alcedo_core::{AccountId, FolderId, MessageId};
use alcedo_i18n::trs;

use crate::contract::{
    ActionDto, ActionScope, ColumnChange, Intent, KeyDto, MenuDto, MenuItemDto, PickerMode,
    SearchScope, SelectMode, Target, ViewKey,
};
use crate::folder_menu::{
    FOLDER_ACCOUNT_SETTINGS, FOLDER_DELETE, FOLDER_DELETE_BEFORE, FOLDER_EMPTY, FOLDER_MARK_READ,
    FOLDER_NEW, FOLDER_RENAME, FOLDER_SEARCH, FOLDER_SYNC, FOLDER_TOGGLE_ACCOUNT_HIDDEN,
    FOLDER_TOGGLE_EXPAND, FolderMenuKind, FolderMenuSpec, folder_menu_entries, without_mnemonic,
};
use crate::message_list::columns::{column, user_column_ids, would_hide_last_text_column};

/// The folder-pane row a menu is open on, as the folder actions see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderFacts {
    pub kind: FolderMenuKind,
    /// The view the row opens; `None` for a heading or empty space.
    pub view: Option<ViewKey>,
    /// A folder row's folder and server path.
    pub folder: Option<(FolderId, String)>,
    /// The account a new folder goes to.
    pub account: Option<AccountId>,
    pub is_mutable: bool,
    pub has_unread: bool,
    pub can_expand: bool,
    /// A date delete of this folder has not finished.
    pub is_busy: bool,
    /// A date delete runs in some folder.
    pub is_date_delete_running: bool,
}

/// The header menu's switch for one column; the ids are GNOME's.
macro_rules! column_action {
    ($id:literal) => {
        ActionSpec {
            id: concat!("cols.", $id),
            label: || column($id).map_or($id, |column| (column.label)()),
            scope: ActionScope::Window,
            default_keys: &[],
            enabled_when: |context| !would_hide_last_text_column(&context.visible_columns, $id),
            intent: |context| {
                Some(Intent::SetColumns {
                    change: ColumnChange::Show {
                        column: $id.to_string(),
                        visible: !context.visible_columns.contains($id),
                    },
                })
            },
        }
    };
}

/// What the actions need to know about the list and its selection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActionContext {
    pub total: u32,
    pub selected: u32,
    pub any_unseen: bool,
    pub any_seen: bool,
    pub any_unstarred: bool,
    pub any_starred: bool,
    pub any_junk: bool,
    pub any_not_junk: bool,
    pub any_not_archive: bool,
    /// A delete or move can still be taken back.
    pub can_undo: bool,
    /// The row the keyboard is on, when it is selected.
    pub focus: Option<MessageId>,
    /// The rows below and above the keyboard cursor, kept inside the list; the
    /// first row when there is no cursor.
    pub next: Option<MessageId>,
    pub previous: Option<MessageId>,
    /// Set while a folder menu is open.
    pub folder: Option<FolderFacts>,
    /// The list's columns that are switched on in this view.
    pub visible_columns: HashSet<String>,
    /// The scope of the search on screen, while there is one.
    pub search_scope: Option<SearchScope>,
}

pub struct ActionSpec {
    pub id: &'static str,
    /// A function, so the label is translated when asked for.
    pub label: fn() -> &'static str,
    pub scope: ActionScope,
    pub default_keys: &'static [&'static str],
    pub enabled_when: fn(&ActionContext) -> bool,
    /// What running the action asks of the screen.
    pub intent: fn(&ActionContext) -> Option<Intent>,
}

fn select(id: Option<MessageId>, mode: SelectMode) -> Option<Intent> {
    id.map(|id| Intent::Select {
        ids: vec![id],
        mode,
    })
}

fn mark_seen(seen: bool) -> Option<Intent> {
    Some(Intent::SetSeen {
        target: Target::Selection,
        seen,
    })
}

fn has_rows(context: &ActionContext) -> bool {
    context.total > 0
}

fn has_selection(context: &ActionContext) -> bool {
    context.selected > 0
}

/// For actions whose feature has not arrived yet: listed, never enabled.
fn not_yet(_: &ActionContext) -> bool {
    false
}

fn new_folder_here(context: &ActionContext) -> Option<Intent> {
    let facts = context.folder.as_ref()?;
    Some(Intent::NewFolder {
        account: facts.account?,
        parent: facts.folder.as_ref().map(|(id, _)| *id),
    })
}

/// An intent about the folder of the row the menu is open on.
fn on_folder(context: &ActionContext, intent: fn(FolderId) -> Intent) -> Option<Intent> {
    let (id, _) = context.folder.as_ref()?.folder.as_ref()?;
    Some(intent(*id))
}

/// An intent about the view that row opens.
fn on_view(context: &ActionContext, intent: fn(ViewKey) -> Intent) -> Option<Intent> {
    context.folder.as_ref()?.view.map(intent)
}

fn is_mutable_folder(context: &ActionContext) -> bool {
    context
        .folder
        .as_ref()
        .is_some_and(|facts| facts.is_mutable)
}

/// A folder that holds mail and has no date delete running.
fn can_remove_mail(context: &ActionContext) -> bool {
    context
        .folder
        .as_ref()
        .is_some_and(|facts| facts.kind == FolderMenuKind::Selectable && !facts.is_busy)
}

fn can_start_date_delete(context: &ActionContext) -> bool {
    can_remove_mail(context)
        && context
            .folder
            .as_ref()
            .is_some_and(|facts| !facts.is_date_delete_running)
}

fn open_picker(mode: PickerMode) -> Option<Intent> {
    Some(Intent::OpenFolderPicker { mode })
}

pub const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        id: "win.mail-next-message",
        label: || trs!("Next Message"),
        scope: ActionScope::List,
        default_keys: &["Down"],
        enabled_when: has_rows,
        intent: |context| select(context.next, SelectMode::Replace),
    },
    ActionSpec {
        id: "win.mail-previous-message",
        label: || trs!("Previous Message"),
        scope: ActionScope::List,
        default_keys: &["Up"],
        enabled_when: has_rows,
        intent: |context| select(context.previous, SelectMode::Replace),
    },
    ActionSpec {
        id: "win.mail-extend-next",
        label: || trs!("Extend Selection Down"),
        scope: ActionScope::List,
        default_keys: &["<Shift>Down"],
        enabled_when: has_rows,
        intent: |context| select(context.next, SelectMode::Range),
    },
    ActionSpec {
        id: "win.mail-extend-previous",
        label: || trs!("Extend Selection Up"),
        scope: ActionScope::List,
        default_keys: &["<Shift>Up"],
        enabled_when: has_rows,
        intent: |context| select(context.previous, SelectMode::Range),
    },
    ActionSpec {
        id: "win.mail-select-all",
        label: || trs!("Select All"),
        scope: ActionScope::Window,
        default_keys: &["<Primary>a"],
        enabled_when: |context| context.selected < context.total,
        intent: |_| Some(Intent::SelectAll),
    },
    // GNOME binds this in `app.rs`, outside its command catalog.
    ActionSpec {
        id: "focus-search",
        label: || trs!("Search"),
        scope: ActionScope::Window,
        default_keys: &["<Primary>f"],
        enabled_when: |_| true,
        intent: |_| Some(Intent::FocusSearch { view: None }),
    },
    // Escape leaves a multi-selection: back to the row the keyboard is on, or
    // to nothing when that row is not part of it.
    ActionSpec {
        id: "win.mail-collapse-selection",
        label: || trs!("Clear Selection"),
        scope: ActionScope::Window,
        default_keys: &["Escape"],
        // As in GNOME, Escape leaves a search before it touches the selection.
        enabled_when: |context| context.search_scope.is_some() || context.selected > 1,
        intent: |context| {
            if let Some(scope) = context.search_scope {
                return Some(Intent::Search {
                    query: String::new(),
                    scope,
                    filter: None,
                });
            }
            Some(Intent::Select {
                ids: context.focus.into_iter().collect(),
                mode: SelectMode::Replace,
            })
        },
    },
    // As in GNOME, the star key unstars when every selected message already
    // has a star.
    ActionSpec {
        id: "win.mail-star",
        label: || trs!("Star"),
        scope: ActionScope::List,
        default_keys: &["s"],
        enabled_when: |context| context.any_unstarred || context.any_starred,
        intent: |context| {
            Some(Intent::SetFlagged {
                target: Target::Selection,
                flagged: context.any_unstarred,
            })
        },
    },
    ActionSpec {
        id: "win.mail-mark-read",
        label: || trs!("Mark as Read"),
        scope: ActionScope::List,
        default_keys: &["<Shift>i"],
        enabled_when: |context| context.any_unseen,
        intent: |_| mark_seen(true),
    },
    ActionSpec {
        id: "win.mail-mark-unread",
        label: || trs!("Mark as Unread"),
        scope: ActionScope::List,
        default_keys: &["u"],
        enabled_when: |context| context.any_seen,
        intent: |_| mark_seen(false),
    },
    // GNOME binds `#` in its table and the Delete key beside it.
    ActionSpec {
        id: "win.mail-delete",
        label: || trs!("Delete"),
        scope: ActionScope::List,
        default_keys: &["numbersign", "Delete"],
        enabled_when: has_selection,
        intent: |_| Some(Intent::Delete),
    },
    ActionSpec {
        id: "win.mail-delete-permanently",
        label: || trs!("Delete Permanently…"),
        scope: ActionScope::List,
        default_keys: &["<Shift>Delete"],
        enabled_when: has_selection,
        intent: |_| Some(Intent::DeletePermanently),
    },
    ActionSpec {
        id: "win.mail-archive",
        label: || trs!("Archive"),
        scope: ActionScope::List,
        default_keys: &["e"],
        enabled_when: |context| context.any_not_archive,
        intent: |_| Some(Intent::Archive),
    },
    ActionSpec {
        id: "win.mail-mark-spam",
        label: || trs!("Mark as Spam"),
        scope: ActionScope::List,
        default_keys: &[],
        enabled_when: |context| context.any_not_junk,
        intent: |_| Some(Intent::MarkJunk { junk: true }),
    },
    ActionSpec {
        id: "win.mail-mark-not-spam",
        label: || trs!("Mark as Not Spam"),
        scope: ActionScope::List,
        default_keys: &[],
        enabled_when: |context| context.any_junk,
        intent: |_| Some(Intent::MarkJunk { junk: false }),
    },
    ActionSpec {
        id: "win.mail-choose-move-folder",
        label: || trs!("Move to Folder…"),
        scope: ActionScope::List,
        default_keys: &["v"],
        enabled_when: has_selection,
        intent: |_| open_picker(PickerMode::Move),
    },
    ActionSpec {
        id: "win.mail-choose-copy-folder",
        label: || trs!("Copy to Folder…"),
        scope: ActionScope::List,
        default_keys: &[],
        enabled_when: has_selection,
        intent: |_| open_picker(PickerMode::Copy),
    },
    // The star key above toggles; the menu also has a plain Unstar.
    ActionSpec {
        id: "win.mail-unstar",
        label: || trs!("Unstar"),
        scope: ActionScope::List,
        default_keys: &[],
        enabled_when: |context| context.any_starred,
        intent: |_| {
            Some(Intent::SetFlagged {
                target: Target::Selection,
                flagged: false,
            })
        },
    },
    // Writing mail arrives in Phase 3 and rules in Phase 5. The keys come with
    // them, so a disabled action holds none.
    ActionSpec {
        id: "win.mail-reply",
        label: || trs!("Reply"),
        scope: ActionScope::List,
        default_keys: &[],
        enabled_when: not_yet,
        intent: |_| None,
    },
    ActionSpec {
        id: "win.mail-reply-all",
        label: || trs!("Reply All"),
        scope: ActionScope::List,
        default_keys: &[],
        enabled_when: not_yet,
        intent: |_| None,
    },
    ActionSpec {
        id: "win.mail-forward",
        label: || trs!("Forward"),
        scope: ActionScope::List,
        default_keys: &[],
        enabled_when: not_yet,
        intent: |_| None,
    },
    ActionSpec {
        id: "win.mail-create-rule",
        label: || trs!("Create Rule…"),
        scope: ActionScope::List,
        default_keys: &[],
        enabled_when: not_yet,
        intent: |_| None,
    },
    // GNOME has no command or key for this: its Undo is the toast's button.
    ActionSpec {
        id: "win.mail-undo",
        label: || trs!("Undo"),
        scope: ActionScope::List,
        default_keys: &[],
        enabled_when: |context| context.can_undo,
        intent: |_| Some(Intent::Undo),
    },
    // The folder pane's menu. Labels are GNOME's menu labels; the menu itself
    // names the folder (`folder_menu`). None has a key.
    ActionSpec {
        id: FOLDER_NEW,
        label: || trs!("_New Folder…"),
        scope: ActionScope::Window,
        default_keys: &[],
        enabled_when: |context| context.folder.as_ref().is_some_and(|f| f.account.is_some()),
        intent: new_folder_here,
    },
    ActionSpec {
        id: FOLDER_RENAME,
        label: || trs!("_Rename…"),
        scope: ActionScope::Window,
        default_keys: &[],
        enabled_when: is_mutable_folder,
        intent: |context| on_folder(context, |folder| Intent::RenameFolder { folder }),
    },
    ActionSpec {
        id: FOLDER_DELETE,
        label: || trs!("_Delete…"),
        scope: ActionScope::Window,
        default_keys: &[],
        enabled_when: is_mutable_folder,
        intent: |context| on_folder(context, |folder| Intent::DeleteFolder { folder }),
    },
    ActionSpec {
        id: FOLDER_SYNC,
        label: || trs!("_Sync This Folder"),
        scope: ActionScope::Window,
        default_keys: &[],
        enabled_when: |context| {
            context.folder.as_ref().is_some_and(|f| {
                matches!(f.kind, FolderMenuKind::Unified | FolderMenuKind::Selectable)
            })
        },
        intent: |context| on_view(context, |view| Intent::SyncView { view }),
    },
    ActionSpec {
        id: FOLDER_MARK_READ,
        label: || trs!("Mark All as _Read"),
        scope: ActionScope::Window,
        default_keys: &[],
        enabled_when: |context| context.folder.as_ref().is_some_and(|f| f.has_unread),
        intent: |context| on_view(context, |view| Intent::MarkViewRead { view }),
    },
    ActionSpec {
        id: FOLDER_SEARCH,
        label: || trs!("_Search This Folder"),
        scope: ActionScope::Window,
        default_keys: &[],
        enabled_when: |context| {
            context.folder.as_ref().is_some_and(|f| {
                matches!(f.kind, FolderMenuKind::Unified | FolderMenuKind::Selectable)
            })
        },
        intent: |context| on_view(context, |view| Intent::FocusSearch { view: Some(view) }),
    },
    ActionSpec {
        id: FOLDER_TOGGLE_EXPAND,
        label: || trs!("_Expand"),
        scope: ActionScope::Window,
        default_keys: &[],
        enabled_when: |context| context.folder.as_ref().is_some_and(|f| f.can_expand),
        intent: |context| {
            let facts = context.folder.as_ref()?;
            Some(Intent::ToggleFolder {
                account: facts.account?,
                path: facts.folder.as_ref()?.1.clone(),
            })
        },
    },
    ActionSpec {
        id: FOLDER_EMPTY,
        label: || trs!("Empty Folder"),
        scope: ActionScope::Window,
        default_keys: &[],
        enabled_when: can_remove_mail,
        intent: |context| on_folder(context, |folder| Intent::EmptyFolder { folder }),
    },
    ActionSpec {
        id: FOLDER_DELETE_BEFORE,
        label: || trs!("_Delete All From Date…"),
        scope: ActionScope::Window,
        default_keys: &[],
        enabled_when: can_start_date_delete,
        intent: |context| on_folder(context, |folder| Intent::DeleteFolderBefore { folder }),
    },
    // Account settings and hiding an account arrive in later phases.
    ActionSpec {
        id: FOLDER_ACCOUNT_SETTINGS,
        label: || trs!("Account _Settings…"),
        scope: ActionScope::Window,
        default_keys: &[],
        enabled_when: not_yet,
        intent: |_| None,
    },
    ActionSpec {
        id: FOLDER_TOGGLE_ACCOUNT_HIDDEN,
        label: || trs!("_Hide Account"),
        scope: ActionScope::Window,
        default_keys: &[],
        enabled_when: not_yet,
        intent: |_| None,
    },
    column_action!("unread"),
    column_action!("from"),
    column_action!("folder"),
    column_action!("account"),
    column_action!("account-chip"),
    column_action!("subject"),
    column_action!("attachments"),
    column_action!("star"),
    column_action!("size"),
    column_action!("date"),
];

/// An item of the row menu: an action id, and a narrower rule than the
/// action's own for offering it, where the menu needs one.
type MenuEntry = (&'static str, Option<fn(&ActionContext) -> bool>);

/// The row menu, section by section, in the order of GNOME's
/// `mail_selection_menu`.
const ROW_MENU: &[&[MenuEntry]] = &[
    &[
        ("win.mail-reply", None),
        ("win.mail-reply-all", None),
        ("win.mail-forward", None),
    ],
    &[
        ("win.mail-mark-read", None),
        ("win.mail-mark-unread", None),
        // The action also unstars; the menu item only adds stars.
        ("win.mail-star", Some(|context| context.any_unstarred)),
        ("win.mail-unstar", None),
    ],
    &[
        ("win.mail-mark-spam", None),
        ("win.mail-mark-not-spam", None),
    ],
    &[
        ("win.mail-choose-move-folder", None),
        ("win.mail-choose-copy-folder", None),
        ("win.mail-create-rule", None),
    ],
    &[
        ("win.mail-archive", None),
        ("win.mail-delete", None),
        ("win.mail-delete-permanently", None),
    ],
];

pub fn row_menu_dto(context: &ActionContext) -> MenuDto {
    let item = |&(id, narrower): &MenuEntry| {
        let action = find(id)?;
        Some(MenuItemDto {
            action: action.id.to_string(),
            label: without_mnemonic((action.label)()),
            enabled: narrower.unwrap_or(action.enabled_when)(context),
            checked: None,
        })
    };
    MenuDto {
        sections: ROW_MENU
            .iter()
            .map(|section| section.iter().filter_map(item).collect())
            .collect(),
    }
}

/// The folder pane's menu: the items of `folder_menu`, each as its action
/// allows.
pub fn folder_menu_dto(spec: &FolderMenuSpec, context: &ActionContext) -> MenuDto {
    let item = |(label, id): (String, &'static str)| {
        let action = find(id)?;
        Some(MenuItemDto {
            action: action.id.to_string(),
            label,
            enabled: (action.enabled_when)(context),
            checked: None,
        })
    };
    MenuDto {
        sections: folder_menu_entries(spec)
            .into_iter()
            .map(|section| section.into_iter().filter_map(item).collect())
            .collect(),
    }
}

/// The list header's menu: every column, switched on or off.
pub fn column_menu_dto(context: &ActionContext) -> MenuDto {
    let item = |id: &str| {
        let action = find(&format!("cols.{id}"))?;
        Some(MenuItemDto {
            action: action.id.to_string(),
            label: (action.label)().to_string(),
            enabled: (action.enabled_when)(context),
            checked: Some(context.visible_columns.contains(id)),
        })
    };
    MenuDto {
        sections: vec![user_column_ids().filter_map(item).collect()],
    }
}

pub fn find(id: &str) -> Option<&'static ActionSpec> {
    ACTIONS.iter().find(|action| action.id == id)
}

/// The table as the front end gets it.
pub fn action_dtos() -> Vec<ActionDto> {
    ACTIONS
        .iter()
        .map(|action| ActionDto {
            id: action.id.to_string(),
            label: without_mnemonic((action.label)()),
            scope: action.scope,
            keys: action
                .default_keys
                .iter()
                .filter_map(|accelerator| parse_accelerator(accelerator))
                .collect(),
        })
        .collect()
}

/// A GNOME accelerator in the web's terms: modifiers plus the value a browser
/// reports as `KeyboardEvent.key`. `None` for a key name not known here.
pub fn parse_accelerator(accelerator: &str) -> Option<KeyDto> {
    let (mut ctrl, mut shift, mut alt) = (false, false, false);
    let mut rest = accelerator.trim();
    while let Some(after) = rest.strip_prefix('<') {
        let (modifier, tail) = after.split_once('>')?;
        match modifier.to_ascii_lowercase().as_str() {
            "primary" | "control" | "ctrl" => ctrl = true,
            "shift" => shift = true,
            "alt" => alt = true,
            _ => return None,
        }
        rest = tail;
    }
    Some(KeyDto {
        key: web_key(rest)?,
        ctrl,
        shift,
        alt,
    })
}

/// GDK key names that differ from the browser's, then the ones that match.
fn web_key(name: &str) -> Option<String> {
    let web = match name {
        "Down" => "ArrowDown",
        "Up" => "ArrowUp",
        "Left" => "ArrowLeft",
        "Right" => "ArrowRight",
        "Return" => "Enter",
        "numbersign" => "#",
        "comma" => ",",
        "question" => "?",
        "Delete" | "Escape" | "Home" | "End" => name,
        _ => {
            let function_key = name
                .strip_prefix('F')
                .is_some_and(|n| n.parse::<u8>().is_ok_and(|n| (1..=12).contains(&n)));
            if function_key || name.chars().count() == 1 {
                name
            } else {
                return None;
            }
        }
    };
    Some(web.to_string())
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn key(key: &str, ctrl: bool, shift: bool) -> KeyDto {
        KeyDto {
            key: key.to_string(),
            ctrl,
            shift,
            alt: false,
        }
    }

    #[test]
    fn gnome_accelerators_become_browser_keys() {
        assert_eq!(parse_accelerator("<Primary>a"), Some(key("a", true, false)));
        assert_eq!(parse_accelerator("<Shift>i"), Some(key("i", false, true)));
        assert_eq!(
            parse_accelerator("<Shift>Down"),
            Some(key("ArrowDown", false, true))
        );
        assert_eq!(
            parse_accelerator("numbersign"),
            Some(key("#", false, false))
        );
        assert_eq!(parse_accelerator("F5"), Some(key("F5", false, false)));
        assert_eq!(parse_accelerator("<Super>a"), None);
        assert_eq!(parse_accelerator("KP_Delete"), None);
    }

    #[test]
    fn every_default_key_is_understood_and_belongs_to_one_action() {
        let mut ids = HashSet::new();
        let mut keys = HashSet::new();
        for action in ACTIONS {
            assert!(ids.insert(action.id), "{} listed twice", action.id);
            for accelerator in action.default_keys {
                let parsed = parse_accelerator(accelerator);
                assert!(parsed.is_some(), "{accelerator} does not parse");
                assert!(keys.insert(format!("{parsed:?}")), "{accelerator} is taken");
            }
        }
    }

    #[test]
    fn every_row_menu_item_is_an_action() {
        let menu = row_menu_dto(&ActionContext::default());
        let shown: usize = menu.sections.iter().map(Vec::len).sum();
        let listed: usize = ROW_MENU.iter().map(|section| section.len()).sum();
        assert_eq!(shown, listed);
    }

    #[test]
    fn column_menu_switches_every_column_and_keeps_the_last_text_one() {
        let context = ActionContext {
            visible_columns: ["unread", "subject"].map(String::from).into(),
            ..ActionContext::default()
        };
        let items = column_menu_dto(&context).sections.concat();
        let listed: Vec<&str> = items
            .iter()
            .filter_map(|item| item.action.strip_prefix("cols."))
            .collect();
        assert_eq!(listed, user_column_ids().collect::<Vec<_>>());
        let item = |action: &str| items.iter().find(|item| item.action == action).unwrap();
        assert_eq!(item("cols.subject").checked, Some(true));
        assert!(!item("cols.subject").enabled);
        assert_eq!(item("cols.from").checked, Some(false));
        assert!(item("cols.from").enabled);
    }

    #[test]
    fn row_menu_offers_star_only_while_something_has_none() {
        let enabled = |any_unstarred| {
            row_menu_dto(&ActionContext {
                selected: 1,
                any_unstarred,
                any_starred: true,
                ..ActionContext::default()
            })
            .sections
            .into_iter()
            .flatten()
            .find(|item| item.action == "win.mail-star")
            .expect("star item")
            .enabled
        };
        assert!(enabled(true));
        assert!(!enabled(false));
    }

    #[test]
    fn star_key_unstars_only_when_every_selected_message_has_a_star() {
        let star = find("win.mail-star").unwrap();
        let wanted = |any_unstarred| {
            (star.intent)(&ActionContext {
                any_unstarred,
                any_starred: true,
                ..ActionContext::default()
            })
        };
        let flagged = |flagged| {
            Some(Intent::SetFlagged {
                target: Target::Selection,
                flagged,
            })
        };
        assert_eq!(wanted(true), flagged(true));
        assert_eq!(wanted(false), flagged(false));
    }
}
