//! Conversation mode: the setting, expanding a conversation, and which of the
//! engine's lists the mode takes. Ported from the GNOME window
//! (`mail/list.rs` and `sync_events/list.rs`). The grouping itself is in
//! `message_list::conversations`.

use alcedo_core::{Envelope, EnvelopeListKind, FolderId, MessageId, MessageListMode, UiCommand};
use chrono::{DateTime, TimeZone};

use super::list::list_kind_matches_view;
use super::{AppState, IntentError, Outcome, deleting, extensions};
use crate::contract::{PatchKind, ViewKey};

/// Whether the view on screen takes a full list of `kind` that is grouped
/// (`mode` is conversation) or not. The one rule for it: the list of the
/// other mode is turned down, except an extension's list for its own view,
/// which is shown in the shape the extension sent it.
pub(super) fn accepts_list(
    state: &AppState,
    kind: EnvelopeListKind,
    mode: MessageListMode,
) -> bool {
    let is_searching = state.search.is_some();
    if !list_kind_matches_view(state.view, kind, is_searching) {
        return false;
    }
    let is_extensions_own = matches!(kind, EnvelopeListKind::Extension(_)) && !is_searching;
    is_extensions_own || state.list_mode() == mode
}

/// A full list from the engine, grouped (`mode` is conversation) or not. The
/// list of the other mode only counts as news of what is still in the store,
/// except an extension's list for its own view: as in GNOME, that one is
/// shown in the shape the extension sent it.
pub(super) fn list_replaced<Tz: TimeZone>(
    state: &mut AppState,
    mut envelopes: Vec<Envelope>,
    kind: EnvelopeListKind,
    mode: MessageListMode,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    // Before the view check: a list for another view can still show that a
    // delete is done.
    deleting::confirm_from_replacement(state, kind, &envelopes, out);
    state.removals.listed(&envelopes);
    if !accepts_list(state, kind, mode) {
        return;
    }
    let is_searching = state.search.is_some();
    // Before `list_order` below, which arranges the rows by this shape.
    if let EnvelopeListKind::Extension(list) = kind
        && !is_searching
    {
        state.extension_list_mode = Some((list, mode));
    }
    // A folder's first answer can be empty while the engine fetches.
    if !envelopes.is_empty() || is_searching || state.view == ViewKey::Everything {
        state.awaiting_list = None;
    }
    deleting::prepare_rows(state, &mut envelopes, None);
    let order = state.list_order();
    state.list.replace(envelopes, order);
    state.settle_list(now, out);
}

/// The engine's fresh copy of one folder in the view.
pub(super) fn folder_appended<Tz: TimeZone>(
    state: &mut AppState,
    folder: FolderId,
    mut envelopes: Vec<Envelope>,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    // The engine sends the folder's whole list again, not only new mail.
    state.removals.listed(&envelopes);
    // As in GNOME, a folder's new mail does not change a search's results.
    if state.search.is_some() || !state.view_covers(folder) {
        return;
    }
    if state.list_mode() == MessageListMode::Conversation {
        // Only the store can group: a folder's grouped list follows by itself,
        // the unified inbox's has to be asked for.
        match state.view {
            ViewKey::Everything => out.commands.extend(state.reselect_command()),
            ViewKey::Folder { .. } => state.awaiting_list = None,
            // `view_covers` never holds for an extension's list.
            ViewKey::Search | ViewKey::Extension { .. } => {}
        }
        return;
    }
    deleting::confirm_from_folder(state, folder, &envelopes, out);
    deleting::prepare_rows(state, &mut envelopes, Some(folder));
    if state.view == ViewKey::Everything {
        state.list.merge_folder(folder, envelopes);
    } else {
        state.awaiting_list = None;
        let order = state.list_order();
        state.list.replace(envelopes, order);
    }
    state.settle_list(now, out);
}

/// Group replies into conversations or not, then ask for the list that way.
/// [`super::settings::set`] saves the choice.
pub(super) fn set_mode<Tz: TimeZone>(
    state: &mut AppState,
    mode: MessageListMode,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    if state.list_mode() == mode {
        return;
    }
    state.settings.message_list_mode = mode.into();
    // As in GNOME, nothing stays selected across the change.
    state.selection.clear();
    state.reader = None;
    state.list.set_order(state.list_order());
    out.commands.extend(state.reselect_command());
    refill_extension_list(state, mode, out);
    out.patch(PatchKind::Reader { reader: None });
    state.show_selection(now, out);
}

/// An extension's own list keeps its shape until the extension sends another,
/// so the extension is asked again, as GNOME reissues the view's list. The
/// engine fills such lists in the mode it last heard of, and only a list
/// request tells it; the unified inbox's is the cheapest, and its answer is
/// ignored here. Search-backed views are asked by `reselect_command`.
fn refill_extension_list(state: &mut AppState, mode: MessageListMode, out: &mut Outcome) {
    let view = state.view;
    if !matches!(view, ViewKey::Extension { .. }) || state.search.is_some() {
        return;
    }
    out.commands.push(UiCommand::SelectUnifiedInbox { mode });
    extensions::view_switched(state, view, view, out);
}

/// The expander on the first row of the conversation holding `id`.
pub(super) fn toggle_thread<Tz: TimeZone>(
    state: &mut AppState,
    id: MessageId,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let thread = state
        .list
        .position(id)
        .and_then(|row| state.list.get(row))
        .ok_or(IntentError::UnknownMessage)?
        .thread_id;
    if state.list.thread(thread).is_none() {
        return Ok(());
    }
    let expand = !state.expanded.remove(&thread);
    if expand {
        state.expanded.insert(thread);
    }
    state.list.set_expanded(thread, expand);
    // As in GNOME, a reply folded away stays in the reader, and is selected
    // again when its conversation is opened.
    state.drop_unlisted_selection();
    if state.selection.is_empty()
        && let Some(open) = state.open_id()
        && state.list.position(open).is_some()
    {
        state.selection.replace(&[open]);
    }
    state.show_selection(now, out);
    Ok(())
}
