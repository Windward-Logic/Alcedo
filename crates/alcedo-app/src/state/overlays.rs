//! What lies over the window, and the folder picker and menus themselves. The
//! picker's rows come from `folder_picker`; `moving` carries out a choice. The
//! folder dialog is in `folder_editing`, the question in `asking`.
//!
//! A selection spanning accounts gets one picker per account in turn, as in
//! GNOME.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use alcedo_core::{AccountId, MessageId, SpecialUse};
use alcedo_i18n::tr;
use chrono::{DateTime, TimeZone};

use super::asking::Question;
use super::folder_editing::FolderEditor;
use super::palette::Palette;
use super::selecting::action_context;
use super::{AppState, IntentError, Outcome, folder_menus, moving, rules};
use crate::actions::{
    column_menu_dto, forward_menu_dto, main_menu_dto, reply_menu_dto, row_menu_dto,
    view_options_menu_dto,
};
use crate::contract::{
    FolderKind, FolderPickerDto, MenuDto, MenuTarget, PatchKind, PickerMode, PickerRowDto,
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

/// The right-click menu that is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpenMenu {
    /// Of the selected rows.
    Row,
    Folder(MenuTarget),
    /// Of the list's header.
    Columns,
    /// Of the View Options button.
    ViewOptions,
    Main,
    /// Of the Reply button.
    Reply,
    /// Of the Forward button.
    Forward,
}

#[derive(Debug, Default)]
pub(super) struct Overlays {
    picker: Option<Picker>,
    /// Accounts still waiting for their own picker.
    waiting: VecDeque<(AccountId, Vec<MessageId>)>,
    menu: Option<OpenMenu>,
    pub palette: Option<Palette>,
    pub editor: Option<FolderEditor>,
    /// The questions over the main window, in the order they were asked.
    /// The first that can still be asked is on screen; the rest wait for it.
    pub questions: VecDeque<Question>,
    /// The question over each composer window, by the composer's id.
    pub window_questions: BTreeMap<u32, Question>,
    /// The question over each message window, by the mail's id.
    pub message_questions: HashMap<MessageId, Question>,
    last_id: u32,
}

impl Overlays {
    /// Numbers a dialog, so an answer to one already closed is ignored.
    pub fn next_id(&mut self) -> u32 {
        self.last_id = self.last_id.wrapping_add(1);
        self.last_id
    }

    pub fn folder_menu_target(&self) -> Option<MenuTarget> {
        match self.menu {
            Some(OpenMenu::Folder(target)) => Some(target),
            Some(
                OpenMenu::Row
                | OpenMenu::Columns
                | OpenMenu::ViewOptions
                | OpenMenu::Main
                | OpenMenu::Reply
                | OpenMenu::Forward,
            )
            | None => None,
        }
    }

    pub fn is_main_menu_open(&self) -> bool {
        self.menu == Some(OpenMenu::Main)
    }

    pub fn is_palette_open(&self) -> bool {
        self.palette.is_some()
    }

    fn open_next(&mut self, mode: PickerMode) {
        let next = self.waiting.pop_front();
        self.picker = next.map(|(account, messages)| Picker {
            id: self.next_id(),
            mode,
            account,
            messages,
            query: String::new(),
            collapsed: HashSet::new(),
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

/// The picker over one account's folders with no message behind it: Run
/// Rules, and a rule's folder. It takes the place of any picker open.
pub(super) fn open_account_picker(
    state: &mut AppState,
    mode: PickerMode,
    account: AccountId,
    out: &mut Outcome,
) {
    state.overlays.waiting.clear();
    state.overlays.picker = Some(Picker {
        id: state.overlays.next_id(),
        mode,
        account,
        messages: Vec::new(),
        query: String::new(),
        collapsed: HashSet::new(),
    });
    out.patch(picker_patch(state));
}

/// Longest picker filter taken from the front end, in characters: far longer
/// than any folder name, as for the palette.
const MAX_PICKER_QUERY_CHARS: usize = 200;

pub(super) fn filter_picker(
    state: &mut AppState,
    id: u32,
    query: String,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if query.chars().count() > MAX_PICKER_QUERY_CHARS {
        return Err(IntentError::QueryTooLong);
    }
    if let Some(picker) = state.overlays.picker_mut(id) {
        picker.query = query;
        out.patch(picker_patch(state));
    }
    Ok(())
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
        PickerMode::RunRules | PickerMode::RuleFolder { .. } => {
            rules::picker_answered(state, picker.mode, picker.account, folder, out)
        }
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
    state.list.position(id).ok_or(IntentError::UnknownMessage)?;
    if !state.selection.contains(id) {
        state.selection.replace(&[id]);
        state.list.touch();
        state.show_selection(now, out);
    }
    state.overlays.menu = Some(OpenMenu::Row);
    out.patch(menu_patch(state));
    Ok(())
}

pub(super) fn open_main_menu(state: &mut AppState, out: &mut Outcome) {
    state.overlays.menu = Some(OpenMenu::Main);
    out.patch(menu_patch(state));
}

pub(super) fn open_reply_menu(state: &mut AppState, out: &mut Outcome) {
    state.overlays.menu = Some(OpenMenu::Reply);
    out.patch(menu_patch(state));
}

pub(super) fn open_forward_menu(state: &mut AppState, out: &mut Outcome) {
    state.overlays.menu = Some(OpenMenu::Forward);
    out.patch(menu_patch(state));
}

pub(super) fn open_column_menu(state: &mut AppState, out: &mut Outcome) {
    state.overlays.menu = Some(OpenMenu::Columns);
    out.patch(menu_patch(state));
}

pub(super) fn open_view_options(state: &mut AppState, out: &mut Outcome) {
    state.overlays.menu = Some(OpenMenu::ViewOptions);
    out.patch(menu_patch(state));
}

pub(super) fn open_folder_menu(state: &mut AppState, target: MenuTarget, out: &mut Outcome) {
    state.overlays.menu = Some(OpenMenu::Folder(target));
    out.patch(menu_patch(state));
}

pub(super) fn close_menu(state: &mut AppState, out: &mut Outcome) {
    if state.overlays.menu.take().is_some() {
        out.patch(menu_patch(state));
    }
}

fn picker_patch(state: &AppState) -> PatchKind {
    PatchKind::Picker {
        picker: state.picker_dto(),
    }
}

pub(super) fn menu_patch(state: &AppState) -> PatchKind {
    PatchKind::Menu {
        menu: state.menu_dto(),
    }
}

impl AppState {
    #[expect(clippy::too_many_lines)]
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
        // GNOME's rule pickers list no recent folders.
        let recents = match picker.mode {
            PickerMode::Move | PickerMode::Copy => self.settings.recent_move_folders.as_slice(),
            PickerMode::RunRules | PickerMode::RuleFolder { .. } => &[],
        };
        // The one account needs no heading, so its name is not looked up.
        let rows = folder_picker_rows(
            &[(String::new(), folders)],
            &picker.query,
            &disabled,
            recents,
            &picker.collapsed,
        );
        let (title, accept_label) = match picker.mode {
            PickerMode::Move => (tr!("Move to Folder"), tr!("Move")),
            PickerMode::Copy => (tr!("Copy to Folder"), tr!("Copy")),
            PickerMode::RunRules => (tr!("Run Rules"), tr!("Run")),
            // GNOME's rule editor opens its picker in Move mode.
            PickerMode::RuleFolder { .. } => (tr!("Move to Folder"), tr!("Move")),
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

    pub(super) fn menu_dto(&self) -> Option<MenuDto> {
        match self.overlays.menu? {
            OpenMenu::Row => Some(super::extensions::with_message_items(
                self,
                row_menu_dto(&action_context(self)),
            )),
            OpenMenu::Folder(target) => folder_menus::dto(self, target),
            OpenMenu::Columns => Some(column_menu_dto(&action_context(self))),
            OpenMenu::ViewOptions => Some(view_options_menu_dto(&action_context(self))),
            OpenMenu::Main => Some(super::extensions::with_help_items(
                self,
                main_menu_dto(&action_context(self)),
            )),
            OpenMenu::Reply => Some(reply_menu_dto(&action_context(self))),
            OpenMenu::Forward => Some(forward_menu_dto(&action_context(self))),
        }
    }
}
