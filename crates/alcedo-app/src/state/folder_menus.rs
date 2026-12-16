//! The folder pane's right-click menu: which row it is open on and what that
//! row can do. The items come from `folder_menu`, the rules from the action
//! table.

use std::collections::HashSet;

use alcedo_core::{Folder, SpecialUse, folder_display_name, folder_is_mutable};

use super::selecting::action_context;
use super::{AppState, IntentError, Outcome, extensions, overlays};
use crate::actions::{FolderFacts, folder_menu_dto};
use crate::contract::{MenuDto, MenuTarget, ViewKey};
use crate::folder_bar::build_folder_tree;
use crate::folder_menu::{FolderMenuKind, FolderMenuSpec};

pub(super) fn open(
    state: &mut AppState,
    target: MenuTarget,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let has_menu = match target {
        // An extension's row has a menu only when there is something on it.
        MenuTarget::View {
            view: ViewKey::Extension { id },
        } => extensions::view_menu_dto(state, id).is_some(),
        _ => row_of(state, target).is_some(),
    };
    if !has_menu {
        return Err(match target {
            MenuTarget::Account { .. } => IntentError::UnknownAccount,
            MenuTarget::View { .. } | MenuTarget::Pane => IntentError::UnknownFolder,
        });
    }
    overlays::open_folder_menu(state, target, out);
    Ok(())
}

/// A folder-pane row as its menu sees it.
struct Row<'a> {
    kind: FolderMenuKind,
    view: Option<ViewKey>,
    folder: Option<&'a Folder>,
}

fn row_of(state: &AppState, target: MenuTarget) -> Option<Row<'_>> {
    let header = |kind| Row {
        kind,
        view: None,
        folder: None,
    };
    Some(match target {
        // Only an inbox-like extension row is a row to the actions (its
        // Sync); its menu's items are the extension's, see [`dto`].
        MenuTarget::View {
            view: view @ ViewKey::Extension { id },
        } => {
            if !extensions::is_inbox_like(state, id) {
                return None;
            }
            Row {
                view: Some(view),
                ..header(FolderMenuKind::Unified)
            }
        }
        MenuTarget::View {
            view: ViewKey::Everything,
        } => Row {
            view: Some(ViewKey::Everything),
            ..header(FolderMenuKind::Unified)
        },
        MenuTarget::View {
            view: view @ ViewKey::Folder { id },
        } => {
            let folder = state.folder(id)?;
            Row {
                kind: if folder.selectable {
                    FolderMenuKind::Selectable
                } else {
                    FolderMenuKind::Inert
                },
                view: Some(view),
                folder: Some(folder),
            }
        }
        MenuTarget::Account { account } => {
            state.accounts.iter().find(|a| a.id == account)?;
            header(if state.settings.hidden_accounts.contains(&account) {
                FolderMenuKind::HiddenAccountHeader
            } else {
                FolderMenuKind::AccountHeader
            })
        }
        MenuTarget::Pane => header(FolderMenuKind::AccountRoot),
        // The search has no row in the folder pane.
        MenuTarget::View {
            view: ViewKey::Search,
        } => return None,
    })
}

/// Whether the folder has subfolders, and if so whether they show.
fn expansion(state: &AppState, folder: &Folder) -> Option<bool> {
    let folders = state.folders.get(&folder.account_id)?;
    // The pane's own tree, so a row has the same subfolders in both.
    let entry = build_folder_tree(folders, &HashSet::new())
        .into_iter()
        .find(|entry| entry.folder.id == folder.id)?;
    entry.has_children.then(|| {
        !state
            .collapsed_paths(folder.account_id)
            .contains(&folder.imap_name)
    })
}

pub(super) fn facts(state: &AppState, target: MenuTarget) -> Option<FolderFacts> {
    let row = row_of(state, target)?;
    let account = match target {
        MenuTarget::Account { account } => Some(account),
        // The pane's own menu creates in the account on screen, else the first.
        MenuTarget::Pane | MenuTarget::View { .. } => row
            .folder
            .map(|folder| folder.account_id)
            .or_else(|| state.account_on_screen()),
    };
    let unread = match (row.view, row.folder) {
        (Some(ViewKey::Everything), _) => state.inbox_folders().any(|folder| folder.unread > 0),
        (_, folder) => folder.is_some_and(|folder| folder.unread > 0),
    };
    Some(FolderFacts {
        kind: row.kind,
        view: row.view,
        folder: row
            .folder
            .map(|folder| (folder.id, folder.imap_name.clone())),
        account,
        is_mutable: row.folder.is_some_and(folder_is_mutable),
        has_unread: unread,
        can_expand: row
            .folder
            .and_then(|folder| expansion(state, folder))
            .is_some(),
        is_busy: row
            .folder
            .is_some_and(|folder| state.is_date_deleting(folder.id)),
        is_date_delete_running: state.is_date_delete_running(),
    })
}

fn spec(state: &AppState, target: MenuTarget) -> Option<FolderMenuSpec> {
    let row = row_of(state, target)?;
    let (special, unread, total) = match row.folder {
        Some(folder) => (folder.special.clone(), folder.unread, folder.total),
        None if row.kind == FolderMenuKind::Unified => (SpecialUse::Inbox, 0, 0),
        None => (SpecialUse::Other, 0, 0),
    };
    Some(FolderMenuSpec {
        kind: row.kind,
        special,
        unread,
        total,
        expand: row.folder.and_then(|folder| expansion(state, folder)),
        display_name: row.folder.map(folder_display_name).unwrap_or_default(),
    })
}

/// The menu to draw, or `None` when its row is gone.
pub(super) fn dto(state: &AppState, target: MenuTarget) -> Option<MenuDto> {
    if let MenuTarget::View {
        view: ViewKey::Extension { id },
    } = target
    {
        return extensions::view_menu_dto(state, id);
    }
    Some(folder_menu_dto(
        &spec(state, target)?,
        &action_context(state),
    ))
}
