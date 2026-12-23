//! Delete, permanent delete, undo and the engine's answers to them: what each
//! does to the rows, the selection and the engine. The bookkeeping is in
//! `removals`; moves are in `moving`.

use std::collections::HashSet;

use alcedo_core::{
    Envelope, EnvelopeListKind, FolderId, MessageId, SpecialUse, UiCommand, redact_url_userinfo,
};
use chrono::{DateTime, TimeZone};

use super::asking::{self, Ask};
use super::removals::{UndoKind, Undoable};
use super::{AppState, Outcome, extensions, moving};
use crate::activity_log::{ActivityOutcome, KIND_MAIL};
use crate::contract::{PatchKind, ViewKey};
use crate::delete_text::DeleteToast;
use crate::pending_delete::{
    DeleteSplit, delete_disposition, list_replacement_is_placeholder, pending_ids_released,
    release_pending_absent, release_pending_replaced, scope_for_delete_confirm,
    strip_pending_envelopes,
};

/// Delete the selected messages: to Trash at once, unless some of them can only
/// be deleted for good. Then the whole selection is asked about first, and
/// nothing moves until the answer is Yes (Phase 2 review finding 6). A view
/// of an extension that handles Delete itself takes them instead.
pub(super) fn delete_selection<Tz: TimeZone>(
    state: &mut AppState,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    let ids: Vec<MessageId> = state.selected_rows().iter().map(|row| row.id).collect();
    if extensions::delete_in_view(state, &ids, out) {
        state.drop_rows(&ids.into_iter().collect(), now, out);
        return;
    }
    let split = DeleteSplit::new(state.selected_rows().into_iter().map(|envelope| {
        let disposition = delete_disposition(
            state.is_trash(envelope.folder_id),
            state.has_trash(envelope.account_id),
        );
        (envelope.id, disposition)
    }));
    if split.needs_question() {
        asking::ask(state, Ask::Delete(split), out);
    } else {
        remove(state, split, now, out);
    }
}

/// Delete Permanently: always asks first.
pub(super) fn ask_to_expunge_selection(state: &mut AppState, out: &mut Outcome) {
    // As in GNOME, not in a view whose extension handles Delete.
    if extensions::handles_delete(state) {
        return;
    }
    let split = DeleteSplit::all_permanent(state.selected_rows().iter().map(|e| e.id));
    if split.is_empty() {
        return;
    }
    asking::ask(state, Ask::Delete(split), out);
}

/// The delete asked about was accepted.
pub(super) fn delete_asked_about<Tz: TimeZone>(
    state: &mut AppState,
    split: DeleteSplit,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    remove(state, split, now, out);
}

/// Take the rows out of the list at once, move to the neighbouring row and
/// send the commands. The rows stay hidden until the engine confirms. Both
/// parts of a mixed delete are one batch, so one toast speaks for them and its
/// Undo brings back the part that went to Trash.
fn remove<Tz: TimeZone>(
    state: &mut AppState,
    split: DeleteSplit,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    remove_known(state, split, &[], DeleteToast::Default, now, out);
}

/// [`remove`] for messages the list may not hold (a notification's): `known`
/// are their rows, so Undo can bring them back. `trash_toast` is the toast's
/// kind when some go to Trash.
pub(super) fn remove_known<Tz: TimeZone>(
    state: &mut AppState,
    split: DeleteSplit,
    known: &[Envelope],
    trash_toast: DeleteToast,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    let all: Vec<MessageId> = split
        .to_trash
        .iter()
        .chain(&split.permanent)
        .copied()
        .collect();
    let envelopes: Vec<Envelope> = all
        .iter()
        .filter_map(|id| {
            state
                .list
                .find(*id)
                .or_else(|| known.iter().find(|envelope| envelope.id == *id))
                .cloned()
        })
        .collect();
    let sources: Vec<(MessageId, FolderId)> =
        envelopes.iter().map(|e| (e.id, e.folder_id)).collect();
    let to_trash: HashSet<MessageId> = split.to_trash.iter().copied().collect();
    let (undo_items, undo_envelopes): (Vec<_>, Vec<_>) = envelopes
        .into_iter()
        .filter(|envelope| to_trash.contains(&envelope.id))
        .map(|envelope| ((envelope.id, envelope.folder_id), envelope))
        .unzip();
    let undoable = Undoable {
        kind: UndoKind::Delete,
        items: undo_items,
        envelopes: undo_envelopes,
        marked_read: state.settings.mark_trash_read,
    };
    let kind = if split.to_trash.is_empty() {
        DeleteToast::Permanent
    } else {
        trash_toast
    };
    state.removals.begin(kind, &all, sources, undoable);
    if !split.to_trash.is_empty() {
        out.commands.push(UiCommand::DeleteMessages {
            ids: split.to_trash,
        });
    }
    if !split.permanent.is_empty() {
        out.commands.push(UiCommand::ExpungeMessages {
            ids: split.permanent,
        });
    }
    state.drop_rows(&all.iter().copied().collect(), now, out);
    out.patch(toasts_patch(state));
}

/// Take back the last delete or move and select what came back. (GNOME
/// restores the rows but leaves the neighbour selected.)
pub(super) fn undo<Tz: TimeZone>(state: &mut AppState, now: &DateTime<Tz>, out: &mut Outcome) {
    let Some(undo) = state.removals.take_undo() else {
        return;
    };
    if undo.kind == UndoKind::Move {
        return moving::undo_move(state, undo, now, out);
    }
    out.commands.extend(
        undo.items
            .iter()
            .map(|&(id, dest)| UiCommand::UndeleteMessage { id, dest }),
    );
    out.commands.extend(undo.unread_again());
    out.patch(toasts_patch(state));
    let ids = restore_rows(state, undo.envelopes, now, out);
    state.restoring.hold(ids);
}

/// Put back the rows this view shows and select them. Returns their ids.
pub(super) fn restore_rows<Tz: TimeZone>(
    state: &mut AppState,
    envelopes: Vec<Envelope>,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) -> HashSet<MessageId> {
    let restored: Vec<Envelope> = envelopes
        .into_iter()
        .filter(|envelope| state.view_covers(envelope.folder_id))
        .collect();
    let ids: HashSet<MessageId> = restored.iter().map(|e| e.id).collect();
    if ids.is_empty() {
        return ids;
    }
    state.list.insert(restored);
    let in_list_order: Vec<MessageId> = state.list.ids().filter(|id| ids.contains(id)).collect();
    // Replies back in a collapsed conversation are not rows to select.
    if !in_list_order.is_empty() {
        state.selection.replace(&in_list_order);
    }
    state.list.touch();
    state.show_selection(now, out);
    ids
}

pub(super) fn dismiss_toast(state: &mut AppState, id: u32, out: &mut Outcome) {
    if state.removals.dismiss(id) || super::sending::dismiss(state, id) || state.notices.dismiss(id)
    {
        out.patch(toasts_patch(state));
    }
}

/// A full list from the engine, for this view or another, may show that a
/// pending delete is done.
pub(super) fn confirm_from_replacement(
    state: &mut AppState,
    kind: EnvelopeListKind,
    envelopes: &[Envelope],
    out: &mut Outcome,
) {
    if state.removals.pending.is_empty() {
        return;
    }
    let (awaited_folder, awaited_virtual) = match state.awaiting_list {
        Some(ViewKey::Folder { id }) => (Some(id), None),
        other => (None, other),
    };
    if list_replacement_is_placeholder(kind, envelopes.is_empty(), awaited_folder, awaited_virtual)
    {
        return;
    }
    let snapshot_ids: HashSet<MessageId> = envelopes.iter().map(|e| e.id).collect();
    let snapshot_folders: HashSet<FolderId> = envelopes.iter().map(|e| e.folder_id).collect();
    let pending_inboxes: Vec<FolderId> = state
        .removals
        .pending
        .values()
        .copied()
        .filter(|folder| state.is_inbox(*folder))
        .collect();
    let scope = scope_for_delete_confirm(kind, snapshot_folders, pending_inboxes);
    release_pending_replaced(&mut state.removals.pending, &snapshot_ids, &scope);
    confirm_released(state, out);
}

/// The engine's fresh copy of one folder in the view.
pub(super) fn confirm_from_folder(
    state: &mut AppState,
    folder: FolderId,
    envelopes: &[Envelope],
    out: &mut Outcome,
) {
    if state.removals.pending.is_empty() {
        return;
    }
    let snapshot_ids: HashSet<MessageId> = envelopes.iter().map(|e| e.id).collect();
    let scope = HashSet::from([folder]);
    release_pending_absent(&mut state.removals.pending, &snapshot_ids, &scope);
    confirm_released(state, out);
}

/// The engine removed a message that was waiting to be deleted.
pub(super) fn confirm_removed(state: &mut AppState, id: MessageId, out: &mut Outcome) {
    if state.removals.pending.remove(&id).is_some() && state.removals.released(&[id]) {
        out.patch(toasts_patch(state));
    }
}

fn confirm_released(state: &mut AppState, out: &mut Outcome) {
    let released = pending_ids_released(&state.removals.unconfirmed(), &state.removals.pending);
    if state.removals.released(&released) {
        out.patch(toasts_patch(state));
    }
}

/// Make a list from the engine ready to show: without the rows being deleted,
/// with the rows Undo restored. `only` names the folder when the list holds
/// just that folder's share of the view.
pub(super) fn prepare_rows(
    state: &mut AppState,
    envelopes: &mut Vec<Envelope>,
    only: Option<FolderId>,
) {
    strip_pending_envelopes(envelopes, &state.removals.pending);
    let restored_rows: Vec<Envelope> = state
        .restoring
        .ids()
        .filter_map(|id| state.list.find(id))
        .filter(|envelope| only.is_none_or(|folder| envelope.folder_id == folder))
        .cloned()
        .collect();
    state.restoring.carry_over(envelopes, restored_rows);
}

/// Bring the rows back by asking for the list again, and say what failed.
pub(super) fn delete_failed(
    state: &mut AppState,
    ids: &[MessageId],
    reason: &str,
    out: &mut Outcome,
) {
    state.restoring.release(ids);
    // The reason can hold server text, so only the ids are counted.
    tracing::info!(count = ids.len(), "desktop: delete failed");
    let email = state.email_of_pending(ids);
    let failure = state.removals.failed(ids, reason);
    out.commands.extend(state.reselect_command());
    if let Some(title) = failure {
        // As GNOME writes it: the account, and the reason without a password.
        state.record_activity(
            KIND_MAIL,
            ActivityOutcome::Failure,
            title,
            &email,
            redact_url_userinfo(reason),
        );
        out.patch(toasts_patch(state));
    }
}

pub(super) fn toasts_patch(state: &AppState) -> PatchKind {
    PatchKind::Toasts {
        toasts: state.toasts(),
    }
}

impl AppState {
    /// The address of the account the first of these held messages is in.
    fn email_of_pending(&self, ids: &[MessageId]) -> String {
        ids.iter()
            .find_map(|id| self.removals.pending.get(id))
            .and_then(|folder| self.folder(*folder))
            .and_then(|folder| self.accounts.iter().find(|a| a.id == folder.account_id))
            .map(|account| account.email.clone())
            .unwrap_or_default()
    }

    pub(super) fn is_trash(&self, folder: FolderId) -> bool {
        self.folder(folder)
            .is_some_and(|folder| folder.special == SpecialUse::Trash)
    }

    pub(super) fn has_trash(&self, account: alcedo_core::AccountId) -> bool {
        self.folders.get(&account).is_some_and(|folders| {
            folders
                .iter()
                .any(|folder| folder.selectable && folder.special == SpecialUse::Trash)
        })
    }
}
