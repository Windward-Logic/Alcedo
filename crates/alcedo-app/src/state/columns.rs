//! The list's sort and columns on screen: which apply to the view, and what a
//! header click, the column menu, a header drag and a resize change and save.
//! The rules themselves are in `message_list::{columns, order}`.

use std::collections::HashSet;

use alcedo_core::{MessageListMode, SpecialUse, folder_display_name};

use super::list::ListOrder;
use super::settings;
use super::{AppState, IntentError, Outcome};
use crate::contract::{
    ColumnChange, ColumnDto, PatchKind, SettingsDto, SortColumn, SortDto, ViewKey,
};
use crate::message_list::columns::{self, ColumnScope, ColumnSpec};
use crate::message_list::order::{Sort, SortKey, SortLabels};

/// The widest a column can be dragged.
const MAX_COLUMN_WIDTH: u32 = 2000;

/// The sort chosen: the one that is saved, and Trash's own while it is open.
#[derive(Debug, Default)]
pub(super) struct ListSort {
    chosen: Sort,
    in_trash: Option<Sort>,
}

impl ListSort {
    pub(super) fn saved(settings: &SettingsDto) -> Self {
        Self {
            chosen: Sort::saved(settings.sort_column, settings.sort_order),
            in_trash: None,
        }
    }
}

impl AppState {
    pub(super) fn is_trash_view(&self) -> bool {
        match self.view {
            ViewKey::Folder { id } => self
                .folder(id)
                .is_some_and(|folder| folder.special == SpecialUse::Trash),
            ViewKey::Everything | ViewKey::Search | ViewKey::Extension { .. } => false,
        }
    }

    /// The sort of the view: Trash opens on "last deleted first", as in GNOME.
    fn current_sort(&self) -> Sort {
        if self.is_trash_view() {
            self.sort.in_trash.unwrap_or(Sort::LAST_DELETED_FIRST)
        } else {
            self.sort.chosen
        }
    }

    /// The order of the view's rows, with the names it compares.
    pub(super) fn list_order(&self) -> ListOrder {
        let sort = self.current_sort();
        let mut labels = SortLabels::default();
        match sort.key() {
            Some(SortKey::Folder) => {
                labels.folders = self
                    .folders
                    .values()
                    .flatten()
                    .map(|folder| (folder.id, folder_display_name(folder)))
                    .collect();
            }
            Some(SortKey::Account) => {
                labels.accounts = self
                    .accounts
                    .iter()
                    .map(|account| (account.id, account.label().to_string()))
                    .collect();
            }
            _ => {}
        }
        let conversations =
            (self.list_mode() == MessageListMode::Conversation).then(|| self.expanded.clone());
        ListOrder {
            sort,
            labels,
            conversations,
        }
    }

    /// Where the view's own column layout is saved.
    fn column_scope(&self) -> ColumnScope {
        match self.view {
            ViewKey::Everything => ColumnScope::UnifiedInbox,
            // An extension's list is a search of its own kind: it shares the
            // results' layout.
            ViewKey::Search | ViewKey::Extension { .. } => ColumnScope::Search,
            ViewKey::Folder { id } => {
                self.folder(id)
                    .map_or(ColumnScope::Folder(id), |folder| ColumnScope::Mailbox {
                        account: folder.account_id,
                        imap_name: folder.imap_name.clone(),
                    })
            }
        }
    }

    pub(super) fn visible_column_ids(&self) -> HashSet<String> {
        columns::visible_for(&self.settings.column_visible, &self.column_scope())
    }

    /// The columns on screen, left to right.
    fn shown_columns(&self) -> Vec<&'static ColumnSpec> {
        let mut visible = self.visible_column_ids();
        // Results come from many places, so while searching these show where
        // from, whatever is saved.
        if self.view == ViewKey::Search {
            visible.extend(columns::SEARCH_COLUMNS.iter().map(|id| id.to_string()));
        }
        columns::shown_columns(
            &columns::order_for(&self.settings.column_order, &self.column_scope()),
            &visible,
            self.is_trash_view(),
        )
    }

    pub(super) fn sort_dto(&self) -> SortDto {
        let sort = self.current_sort();
        SortDto {
            column: sort.column.to_string(),
            ascending: sort.is_ascending,
        }
    }

    pub(super) fn column_dtos(&self) -> Vec<ColumnDto> {
        let widths = columns::widths_for(&self.settings.column_widths, &self.column_scope());
        let shown = self.shown_columns();
        let ids: Vec<&str> = shown.iter().map(|column| column.id).collect();
        let expand = columns::preferred_expand_column(&ids);
        shown
            .iter()
            .map(|column| ColumnDto {
                id: column.id.to_string(),
                label: (column.label)().to_string(),
                width: widths
                    .get(column.id)
                    .copied()
                    .unwrap_or(column.default_width),
                min_width: column.min_width,
                resizable: column.is_resizable,
                sort: column
                    .sort_key
                    .and_then(|_| SortColumn::of_column(column.id)),
                expand: expand == Some(column.id),
            })
            .collect()
    }
}

/// Re-sort the list in the view's order. True when the order changed.
fn reorder(state: &mut AppState) -> bool {
    let order = state.list_order();
    state.list.set_order(order)
}

fn patch_list(state: &AppState, out: &mut Outcome) {
    out.patch(PatchKind::ListChanged {
        list: state.list_meta(),
    });
}

/// The selected row's place in the list is part of the status line.
fn patch_status(state: &AppState, out: &mut Outcome) {
    out.patch(PatchKind::Status {
        status: state.status_dto(),
    });
}

/// A click on the header of the column sorting by `column`.
pub(super) fn sort_by(
    state: &mut AppState,
    column: SortColumn,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let sort = state
        .current_sort()
        .clicked(column.id())
        .filter(|sort| state.shown_columns().iter().any(|c| c.id == sort.column))
        .ok_or(IntentError::ColumnNotAllowed)?;
    if state.is_trash_view() {
        state.sort.in_trash = Some(sort);
    } else {
        state.sort.chosen = sort;
    }
    // GNOME never saves the Deleted sort.
    if sort.key() != Some(SortKey::Deleted) {
        state.settings.sort_column =
            SortColumn::of_column(sort.column).map_or(SortColumn::Date, SortColumn::saved);
        state.settings.sort_order = sort.order();
        settings::save(state, out);
    }
    reorder(state);
    patch_list(state, out);
    patch_status(state, out);
    Ok(())
}

/// Another view is on screen (its list still empty): Trash's own sort is
/// forgotten, and leaving Trash brings back the saved one.
pub(super) fn view_switched(state: &mut AppState, left_trash: bool) {
    if left_trash {
        state.sort = ListSort::saved(&state.settings);
    }
    state.sort.in_trash = None;
    reorder(state);
}

/// Folders or accounts changed, and with them perhaps the view's columns, the
/// names its rows show and the order they sort in.
pub(super) fn names_changed(state: &mut AppState, out: &mut Outcome) {
    let reordered = reorder(state);
    let shows_names = state
        .shown_columns()
        .iter()
        .any(|c| matches!(c.id, "folder" | "account" | "account-chip"));
    if !reordered && shows_names {
        state.list.touch();
    }
    patch_list(state, out);
    if reordered {
        patch_status(state, out);
    }
}

/// A column the user can show, hide and move.
fn user_column(id: &str) -> Result<&'static ColumnSpec, IntentError> {
    columns::column(id)
        .filter(|column| column.is_user)
        .ok_or(IntentError::ColumnNotAllowed)
}

/// Show, hide, move or resize a column of the view on screen, and save it.
pub(super) fn change(
    state: &mut AppState,
    change: ColumnChange,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let scope = state.column_scope();
    match change {
        ColumnChange::Show { column, visible } => {
            let spec = user_column(&column)?;
            let mut shown = state.visible_column_ids();
            if visible {
                shown.insert(spec.id.to_string());
            } else if columns::would_hide_last_text_column(&shown, spec.id) {
                return Err(IntentError::ColumnNotAllowed);
            } else {
                shown.remove(spec.id);
            }
            columns::set_visible_for(&mut state.settings.column_visible, &scope, &shown);
        }
        ColumnChange::Move { column, before } => {
            let spec = user_column(&column)?;
            let before = before.as_deref().map(user_column).transpose()?;
            let order = columns::order_for(&state.settings.column_order, &scope);
            let order = columns::place_column(&order, spec.id, before.map(|c| c.id));
            columns::set_order_for(&mut state.settings.column_order, &scope, &order);
        }
        ColumnChange::Resize { column, width } => {
            let spec = columns::column(&column)
                .filter(|c| c.is_resizable && c.saves_width)
                .ok_or(IntentError::ColumnNotAllowed)?;
            let width = i32::try_from(width.min(MAX_COLUMN_WIDTH)).unwrap_or(spec.min_width);
            let mut widths = columns::widths_for(&state.settings.column_widths, &scope);
            widths.insert(spec.id.to_string(), width.max(spec.min_width));
            columns::set_widths_for(&mut state.settings.column_widths, &scope, &widths);
        }
    }
    settings::save(state, out);
    patch_list(state, out);
    Ok(())
}
