//! What selecting rows, marking them read or starred, and the action table's
//! view of the selection do to the screen.

use alcedo_core::{Envelope, MessageId, MessageListMode, SpecialUse, UiCommand, folder_is_mutable};
use chrono::{DateTime, TimeZone};

use super::{AppState, IntentError, Outcome, folder_menus};
use crate::actions::{ActionContext, Overrides, ViewFolder};
use crate::contract::{PatchKind, SelectMode, Target, ViewKey};
use crate::message_list::conversations::star_click_targets;

/// One read or star change.
#[derive(Clone, Copy, Debug)]
pub(super) enum FlagChange {
    Seen(bool),
    Flagged(bool),
}

impl FlagChange {
    fn changes(self, envelope: &Envelope) -> bool {
        match self {
            Self::Seen(seen) => envelope.seen != seen,
            Self::Flagged(flagged) => envelope.flagged != flagged,
        }
    }

    fn apply(self, envelope: &mut Envelope) {
        match self {
            Self::Seen(seen) => envelope.seen = seen,
            Self::Flagged(flagged) => envelope.flagged = flagged,
        }
    }

    /// The `seen` and `flagged` fields of an engine command.
    fn parts(self) -> (Option<bool>, Option<bool>) {
        match self {
            Self::Seen(seen) => (Some(seen), None),
            Self::Flagged(flagged) => (None, Some(flagged)),
        }
    }
}

/// A click or key in the list. Every id must be listed; a range runs over the
/// whole list, including rows the front end never fetched.
pub(super) fn select(
    state: &mut AppState,
    ids: &[MessageId],
    mode: SelectMode,
) -> Result<(), IntentError> {
    let rows: Option<Vec<usize>> = ids.iter().map(|id| state.list.position(*id)).collect();
    let rows = rows.ok_or(IntentError::UnknownMessage)?;
    match mode {
        SelectMode::Replace => state.selection.replace(ids),
        SelectMode::Toggle => ids.iter().for_each(|id| state.selection.toggle(*id)),
        SelectMode::Range => {
            let (Some(&target), Some(&row)) = (ids.last(), rows.last()) else {
                return Ok(());
            };
            let anchor = state
                .selection
                .anchor()
                .or(state.selection.focus())
                .unwrap_or(target);
            let from = state.list.position(anchor).unwrap_or(row);
            state
                .selection
                .set_range(state.list.ids_between(from, row), anchor, target);
        }
    }
    Ok(())
}

/// Mark rows read or starred, here at once and then in the engine. A single row
/// is always sent (GNOME's `ToggleFlag`), except that unstarring a
/// conversation's first row unstars its starred messages
/// ([`star_click_targets`]); a selection sends only the messages that differ
/// (GNOME's `apply_flags_to_selection`).
pub(super) fn change_flags<Tz: TimeZone>(
    state: &mut AppState,
    target: Target,
    change: FlagChange,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let (seen, flagged) = change.parts();
    let ids = match target {
        Target::Message { id } => {
            state.list.position(id).ok_or(IntentError::UnknownMessage)?;
            let ids = row_targets(state, id, change);
            out.commands.push(match ids[..] {
                [id] => UiCommand::SetFlag { id, seen, flagged },
                _ => UiCommand::SetFlags {
                    ids: ids.clone(),
                    seen,
                    flagged,
                },
            });
            ids
        }
        Target::Selection => {
            let ids: Vec<MessageId> = state
                .selected_rows()
                .into_iter()
                .filter(|envelope| change.changes(envelope))
                .map(|envelope| envelope.id)
                .collect();
            if ids.is_empty() {
                return Ok(());
            }
            out.commands.push(UiCommand::SetFlags {
                ids: ids.clone(),
                seen,
                flagged,
            });
            ids
        }
    };
    let open = state.reader.as_ref().map(|reader| reader.id);
    for id in &ids {
        state.list.edit(*id, |envelope| change.apply(envelope));
    }
    out.patch(PatchKind::ListChanged {
        list: state.list_meta(),
    });
    out.patch(PatchKind::Status {
        status: state.status_dto(),
    });
    if open.is_some_and(|open| ids.contains(&open)) {
        out.patch(PatchKind::Reader {
            reader: state.reader_dto(now),
        });
    }
    Ok(())
}

/// The messages a change on one row's own button changes.
fn row_targets(state: &AppState, id: MessageId, change: FlagChange) -> Vec<MessageId> {
    let FlagChange::Flagged(star) = change else {
        return vec![id];
    };
    let conversation: Vec<(MessageId, bool)> = state
        .list
        .find(id)
        .and_then(|envelope| state.list.thread(envelope.thread_id))
        .map(|thread| {
            thread
                .members
                .iter()
                .filter_map(|member| state.list.find(*member))
                .map(|envelope| (envelope.id, envelope.flagged))
                .collect()
        })
        .unwrap_or_default();
    star_click_targets(id, star, &conversation)
}

/// What the selection says about the actions: how many rows, and what they
/// have. One pass, in no order, so it is cheap for 50,000 selected rows; the
/// rest of the context is left empty.
pub(super) fn selection_facts(state: &AppState) -> ActionContext {
    let mut facts = ActionContext {
        total: state.list.len() as u32,
        overrides: Overrides::saved(&state.settings.keyboard_shortcut_overrides),
        ..ActionContext::default()
    };
    for envelope in state
        .selection
        .ids()
        .iter()
        .filter_map(|id| state.list.find(*id))
    {
        facts.selected += 1;
        facts.any_unseen |= !envelope.seen;
        facts.any_seen |= envelope.seen;
        facts.any_unstarred |= !envelope.flagged;
        facts.any_starred |= envelope.flagged;
        let role = state
            .folder(envelope.folder_id)
            .map(|folder| &folder.special);
        if let Some(role) = role {
            facts.any_junk |= *role == SpecialUse::Junk;
            facts.any_not_junk |= *role != SpecialUse::Junk;
            facts.any_not_archive |= *role != SpecialUse::Archive;
        }
    }
    facts
}

pub(super) fn action_context(state: &AppState) -> ActionContext {
    let total = state.list.len();
    let cursor = state
        .selection
        .focus()
        .and_then(|id| state.list.position(id));
    let id_at = |row: Option<usize>| state.list.get(row.unwrap_or(0)).map(|e| e.id);
    ActionContext {
        can_undo: state.removals.can_undo(),
        visible_columns: state.visible_column_ids(),
        search_scope: state.search_scope(),
        focus: state
            .selection
            .focus()
            .filter(|id| state.selection.contains(*id)),
        next: id_at(cursor.map(|row| (row + 1).min(total.saturating_sub(1)))),
        previous: id_at(cursor.map(|row| row.saturating_sub(1))),
        folder: state
            .overlays
            .folder_menu_target()
            .and_then(|target| folder_menus::facts(state, target)),
        sync_view: sync_view_of(state),
        account: state.account_on_screen(),
        view_folder: match state.view {
            ViewKey::Folder { id } => state.folder(id).map(|folder| ViewFolder {
                id,
                is_mutable: folder_is_mutable(folder),
            }),
            ViewKey::Everything | ViewKey::Search => None,
        },
        show_preview: state.settings.show_message_preview,
        grouped: state.list_mode() == MessageListMode::Conversation,
        rail_visible: state.settings.rail_visible,
        is_main_menu_open: state.overlays.is_main_menu_open(),
        is_palette_open: state.overlays.is_palette_open(),
        pro_installed: state.config.pro_installed,
        ..selection_facts(state)
    }
}

/// The view Sync Folder asks the server about: the one on screen, or the one
/// a search was started from. None before there is an account to ask.
fn sync_view_of(state: &AppState) -> Option<ViewKey> {
    if state.accounts.is_empty() {
        return None;
    }
    Some(state.search_origin().unwrap_or(state.view))
}
