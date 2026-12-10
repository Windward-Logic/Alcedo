//! The New Folder and Edit Folder dialog while it is open: its places, which
//! of them are folded and what was wrong with the last try. The rules are in
//! `folder_editor`. The front end holds the typed name and the chosen place.

use std::collections::HashSet;

use alcedo_core::{AccountId, Folder, FolderId, SpecialUse, folder_is_mutable};
use alcedo_i18n::{tr, trf};

use super::{AppState, IntentError, Outcome, folding};
use crate::contract::{DetailDto, EditorRowDto, FolderEditorDto, FolderKind, PatchKind, ViewKey};
use crate::folder_editor::{
    FolderEditorMode, default_location, expand_ancestors_for_location, folder_leaf_name,
    location_rows, mode_labels, submit_unchanged, validate_submit,
};

#[derive(Debug)]
pub(super) struct FolderEditor {
    id: u32,
    mode: FolderEditorMode,
    account: AccountId,
    /// Server paths of the folders closed in this dialog.
    collapsed: HashSet<String>,
    /// The place picked when the dialog opened.
    location: Option<FolderId>,
    error: Option<String>,
}

pub(super) fn open_create(
    state: &mut AppState,
    account: AccountId,
    parent: Option<FolderId>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if !state.accounts.iter().any(|a| a.id == account) {
        return Err(IntentError::UnknownAccount);
    }
    if parent.is_some_and(|id| state.folder(id).is_none_or(|f| f.account_id != account)) {
        return Err(IntentError::UnknownFolder);
    }
    open(
        state,
        FolderEditorMode::Create { account, parent },
        account,
        out,
    );
    Ok(())
}

pub(super) fn open_edit(
    state: &mut AppState,
    folder_id: FolderId,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let folder = state.folder(folder_id).ok_or(IntentError::UnknownFolder)?;
    if !folder_is_mutable(folder) {
        return Err(IntentError::FolderNotAllowed);
    }
    let account = folder.account_id;
    open(state, FolderEditorMode::Edit { folder_id }, account, out);
    Ok(())
}

fn open(state: &mut AppState, mode: FolderEditorMode, account: AccountId, out: &mut Outcome) {
    let folders = state.account_folders(account);
    let mut collapsed = state.collapsed_paths(account);
    // As in GNOME: the folder on screen and the starting place both show.
    if let ViewKey::Folder { id } = state.view {
        expand_ancestors_for_location(folders, &mut collapsed, id);
    }
    let location = default_location(&mode, folders);
    if let Some(shown) = match mode {
        FolderEditorMode::Create { parent, .. } => parent,
        FolderEditorMode::Edit { folder_id } => Some(folder_id),
    } {
        expand_ancestors_for_location(folders, &mut collapsed, shown);
    }
    let id = state.overlays.next_id();
    state.overlays.editor = Some(FolderEditor {
        id,
        mode,
        account,
        collapsed,
        location,
        error: None,
    });
    out.patch(editor_patch(state));
}

/// Open or close a folder's subfolders in dialog `id`.
pub(super) fn toggle(state: &mut AppState, id: u32, path: String, out: &mut Outcome) {
    let Some(editor) = state.overlays.editor.as_mut().filter(|e| e.id == id) else {
        return;
    };
    if !editor.collapsed.remove(&path) {
        editor.collapsed.insert(path);
    }
    out.patch(editor_patch(state));
}

/// Whether the dialog lists `parent` as a place, however far its tree is
/// closed. The account root is always one.
fn is_offered(mode: &FolderEditorMode, folders: &[Folder], parent: Option<FolderId>) -> bool {
    location_rows(mode, folders, &HashSet::new())
        .iter()
        .any(|row| row.id == parent)
}

/// Create or Save, or Cancel when `name` is `None`. A name that cannot be used
/// keeps the dialog open and says why.
pub(super) fn answer(
    state: &mut AppState,
    id: u32,
    name: Option<String>,
    parent: Option<FolderId>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let Some(editor) = state.overlays.editor.as_ref().filter(|e| e.id == id) else {
        return Ok(());
    };
    let (mode, account) = (editor.mode.clone(), editor.account);
    let folders = state.account_folders(account);
    if name.is_some() && !is_offered(&mode, folders, parent) {
        return Err(IntentError::FolderNotAllowed);
    }
    let submit = match name {
        Some(name) if !submit_unchanged(&mode, folders, &name, parent) => {
            Some(validate_submit(&mode, folders, &name, parent))
        }
        _ => None,
    };
    match submit {
        Some(Err(error)) => {
            if let Some(editor) = state.overlays.editor.as_mut() {
                editor.error = Some(error);
            }
        }
        Some(Ok(submit)) => {
            state.overlays.editor = None;
            match mode {
                FolderEditorMode::Create { .. } => folding::create_folder(state, submit, out),
                FolderEditorMode::Edit { folder_id } => {
                    out.commands.push(alcedo_core::UiCommand::RenameFolder {
                        id: folder_id,
                        parent: submit.parent,
                        name: submit.name,
                    });
                }
            }
        }
        None => state.overlays.editor = None,
    }
    out.patch(editor_patch(state));
    Ok(())
}

fn editor_patch(state: &AppState) -> PatchKind {
    PatchKind::FolderEditor {
        editor: state.folder_editor_dto(),
    }
}

fn details(folder: &Folder) -> Vec<DetailDto> {
    vec![
        DetailDto {
            label: tr!("IMAP path"),
            value: folder.imap_name.clone(),
        },
        DetailDto {
            label: tr!("Messages"),
            value: trf!(
                "{unread} unread, {total} total",
                unread = folder.unread,
                total = folder.total
            ),
        },
    ]
}

impl AppState {
    pub(super) fn folder_editor_dto(&self) -> Option<FolderEditorDto> {
        let editor = self.overlays.editor.as_ref()?;
        let folders = self.account_folders(editor.account);
        let edited = match editor.mode {
            FolderEditorMode::Edit { folder_id } => folders.iter().find(|f| f.id == folder_id),
            FolderEditorMode::Create { .. } => None,
        };
        let (title, accept_label) = mode_labels(&editor.mode);
        let rows = location_rows(&editor.mode, folders, &editor.collapsed)
            .into_iter()
            .map(|row| EditorRowDto {
                id: row.id,
                label: row.label,
                depth: row.depth as u32,
                kind: row
                    .special
                    .as_ref()
                    .map(<FolderKind as From<&SpecialUse>>::from),
                has_children: row.has_children,
                expanded: row.is_expanded,
                path: row.imap_name,
            })
            .collect();
        Some(FolderEditorDto {
            id: editor.id,
            title: title.to_string(),
            accept_label: accept_label.to_string(),
            cancel_label: tr!("Cancel"),
            name_label: tr!("Name"),
            name: edited.map(folder_leaf_name).unwrap_or_default(),
            location_label: tr!("Location"),
            location: editor.location,
            rows,
            details: edited.map(details).unwrap_or_default(),
            error: editor.error.clone(),
        })
    }
}
