//! The folder picker and the row menu: what is open and what it shows. The
//! picker's rows come from `folder_picker`; `moving` carries out a choice.
//!
//! A selection spanning accounts gets one picker per account in turn, as in
//! GNOME.

use std::collections::{HashSet, VecDeque};

use alcedo_core::{AccountId, MessageId, SpecialUse};
use alcedo_i18n::tr;
use chrono::{DateTime, TimeZone};

use super::selecting::action_context;
use super::{AppState, IntentError, Outcome, moving};
use crate::actions::row_menu_dto;
use crate::contract::{
    FolderKind, FolderPickerDto, PatchKind, PickerMode, PickerRowDto, RowMenuDto,
};
use crate::folder_picker::folder_picker_rows;
use crate::move_rules::{group_ids_by_account, homogeneous_folder};

#[derive(Debug)]
struct Picker {
    id: u32,
    mode: PickerMode,
    account: AccountId,
    /// The messages that were selected when it opened.
    messages: Vec<MessageId>,
    query: String,
    /// Server paths of the folders closed in this picker.
    collapsed: HashSet<String>,
}

#[derive(Debug, Default)]
pub(super) struct Overlays {
    picker: Option<Picker>,
    /// Accounts still waiting for their own picker.
    waiting: VecDeque<(AccountId, Vec<MessageId>)>,
    row_menu: bool,
    last_id: u32,
}

impl Overlays {
    fn open_next(&mut self, mode: PickerMode) {
        self.picker = self.waiting.pop_front().map(|(account, messages)| {
            self.last_id = self.last_id.wrapping_add(1);
            Picker {
                id: self.last_id,
                mode,
                account,
                messages,
                query: String::new(),
                collapsed: HashSet::new(),
            }
        });
    }

    fn picker_mut(&mut self, id: u32) -> Option<&mut Picker> {
        self.picker.as_mut().filter(|picker| picker.id == id)
    }
}

pub(super) fn open_picker(state: &mut AppState, mode: PickerMode, out: &mut Outcome) {
    let batches = group_ids_by_account(state.selected_rows());
    if batches.is_empty() {
        return;
    }
    state.overlays.waiting = batches.into();
    state.overlays.open_next(mode);
    out.patch(picker_patch(state));
}

pub(super) fn filter_picker(state: &mut AppState, id: u32, query: String, out: &mut Outcome) {
    if let Some(picker) = state.overlays.picker_mut(id) {
        picker.query = query;
        out.patch(picker_patch(state));
    }
}

pub(super) fn toggle_picker_folder(state: &mut AppState, id: u32, path: String, out: &mut Outcome) {
    if let Some(picker) = state.overlays.picker_mut(id) {
        if !picker.collapsed.remove(&path) {
            picker.collapsed.insert(path);
        }
        out.patch(picker_patch(state));
    }
}

/// A folder was chosen in picker `id`, or it was cancelled, which also drops
/// the accounts still waiting. An answer to a picker no longer open does
/// nothing.
pub(super) fn answer_picker<Tz: TimeZone>(
    state: &mut AppState,
    id: u32,
    folder: Option<alcedo_core::FolderId>,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if state.overlays.picker_mut(id).is_none() {
        return Ok(());
    }
    let Some(picker) = state.overlays.picker.take() else {
        return Ok(());
    };
    let Some(folder) = folder else {
        state.overlays.waiting.clear();
        out.patch(picker_patch(state));
        return Ok(());
    };
    // A message may have left the list while the picker was open.
    let messages: Vec<MessageId> = picker
        .messages
        .into_iter()
        .filter(|id| state.list.find(*id).is_some())
        .collect();
    state.overlays.open_next(picker.mode);
    out.patch(picker_patch(state));
    match picker.mode {
        PickerMode::Move => moving::move_to_folder(state, &messages, folder, now, out),
        PickerMode::Copy => moving::copy_to_folder(state, &messages, folder, out),
    }
}

/// A right-click: on a row outside the selection it selects that row first, as
/// in GNOME.
pub(super) fn open_row_menu<Tz: TimeZone>(
    state: &mut AppState,
    id: MessageId,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    state.list.find(id).ok_or(IntentError::UnknownMessage)?;
    if !state.selection.contains(id) {
        state.selection.replace(&[id]);
        state.list.touch();
        state.show_selection(now, out);
    }
    state.overlays.row_menu = true;
    out.patch(row_menu_patch(state));
    Ok(())
}

pub(super) fn close_row_menu(state: &mut AppState, out: &mut Outcome) {
    if std::mem::take(&mut state.overlays.row_menu) {
        out.patch(row_menu_patch(state));
    }
}

fn picker_patch(state: &AppState) -> PatchKind {
    PatchKind::Picker {
        picker: state.picker_dto(),
    }
}

fn row_menu_patch(state: &AppState) -> PatchKind {
    PatchKind::RowMenu {
        menu: state.row_menu_dto(),
    }
}

impl AppState {
    pub(super) fn picker_dto(&self) -> Option<FolderPickerDto> {
        let picker = self.overlays.picker.as_ref()?;
        let folders = self
            .folders
            .get(&picker.account)
            .cloned()
            .unwrap_or_default();
        let source =
            homogeneous_folder(picker.messages.iter().filter_map(|id| self.list.find(*id)));
        let disabled = source.into_iter().map(|folder| folder.0).collect();
        // The one account needs no heading, so its name is not looked up.
        let rows = folder_picker_rows(
            &[(String::new(), folders)],
            &picker.query,
            &disabled,
            &self.settings.recent_move_folders,
            &picker.collapsed,
        );
        let (title, accept_label) = match picker.mode {
            PickerMode::Move => (tr!("Move to Folder"), tr!("Move")),
            PickerMode::Copy => (tr!("Copy to Folder"), tr!("Copy")),
        };
        let filtering = !picker.query.trim().is_empty();
        Some(FolderPickerDto {
            id: picker.id,
            title,
            accept_label,
            cancel_label: tr!("Cancel"),
            filter_label: tr!("Filter folders"),
            query: picker.query.clone(),
            rows: rows
                .into_iter()
                .map(|row| PickerRowDto {
                    id: row.id,
                    label: row.label,
                    depth: row.depth,
                    kind: row
                        .special
                        .as_ref()
                        .map(<FolderKind as From<&SpecialUse>>::from),
                    enabled: row.sensitive,
                    has_children: row.has_children,
                    expanded: row.is_expanded,
                    path: row.imap_name,
                })
                .collect(),
            empty_title: if filtering {
                tr!("No matching folders")
            } else {
                tr!("No folders")
            },
            empty_detail: if filtering {
                tr!("Try a different folder name.")
            } else {
                String::new()
            },
        })
    }

    pub(super) fn row_menu_dto(&self) -> Option<RowMenuDto> {
        self.overlays
            .row_menu
            .then(|| row_menu_dto(&action_context(self)))
    }
}
