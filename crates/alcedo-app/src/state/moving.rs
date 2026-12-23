//! Archive, junk, move, copy and drop on a folder: which rows go where (the
//! rules are in `move_rules`), what leaves the list, what the engine is asked
//! and how a move is taken back. The toast and its Undo are in `removals`.

use std::collections::{HashMap, HashSet};

use alcedo_core::mail_feedback::{MoveFeedback, move_toast_title, undo_move_toast_title};
use alcedo_core::{
    Envelope, Folder, FolderId, MessageId, SpecialUse, UiCommand, folder_display_name,
};
use alcedo_i18n::{tr, trf, trs};
use chrono::{DateTime, TimeZone};

use super::deleting::{restore_rows, toasts_patch};
use super::removals::{UndoKind, Undoable};
use super::{AppState, Effect, IntentError, Outcome};
use crate::folder_picker::push_recent_move_folder;
use crate::move_rules::{
    SpecialMove, can_drop_messages_on_folder, group_ids_by_folder, list_drag_payload,
    plan_folder_move, plan_special_move,
};

/// Archive, junk or un-junk the selection, each message to its own account's
/// folder.
pub(super) fn special_move<Tz: TimeZone>(
    state: &mut AppState,
    movement: SpecialMove,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    let plan = plan_special_move(state.selected_rows(), movement, |account| {
        state.folders.get(&account).map_or(&[], Vec::as_slice)
    });
    if plan.missing_folder {
        let name = match movement {
            SpecialMove::Archive => trs!("Archive"),
            _ => trs!("Junk"),
        };
        // TRANSLATORS: {name} is a folder name, "Junk" or "Archive".
        notify(
            state,
            trf!("No {name} folder on this account", name = name),
            out,
        );
    }
    if plan.moves.is_empty() {
        return;
    }
    out.commands.push(UiCommand::MoveMessages {
        ids: plan.moves.iter().map(|(id, _)| *id).collect(),
        dest: movement.destination(),
    });
    let feedback = match movement {
        SpecialMove::Archive => MoveFeedback::Archived,
        SpecialMove::Junk => MoveFeedback::MarkedSpam,
        SpecialMove::NotJunk => MoveFeedback::NotSpam,
    };
    let title = move_toast_title(feedback, plan.moves.len());
    take_out(state, plan.moves, title, false, now, out);
}

/// Move `ids` into a folder of their account.
pub(super) fn move_to_folder<Tz: TimeZone>(
    state: &mut AppState,
    ids: &[MessageId],
    folder: FolderId,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let Some(dest) = destination(state, folder, out)? else {
        return Ok(());
    };
    let plan = plan_folder_move(rows(state, ids), &dest);
    if plan.other_account {
        notify(state, tr!("Cannot move messages from another account"), out);
    }
    if plan.moves.is_empty() {
        return Ok(());
    }
    out.commands.push(UiCommand::MoveMessagesToFolder {
        ids: plan.moves.iter().map(|(id, _)| *id).collect(),
        dest: dest.id,
    });
    let name = folder_display_name(&dest);
    let title = move_toast_title(MoveFeedback::MovedTo(&name), plan.moves.len());
    let to_trash = dest.special == SpecialUse::Trash;
    take_out(state, plan.moves, title, to_trash, now, out);
    remember_folder(state, dest.id, out);
    Ok(())
}

/// Copy `ids` into a folder of their account. The rows stay.
pub(super) fn copy_to_folder(
    state: &mut AppState,
    ids: &[MessageId],
    folder: FolderId,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let Some(dest) = destination(state, folder, out)? else {
        return Ok(());
    };
    let plan = plan_folder_move(rows(state, ids), &dest);
    if plan.moves.is_empty() {
        if plan.other_account {
            notify(state, tr!("Cannot copy messages to another account"), out);
        }
        return Ok(());
    }
    out.commands.extend(
        plan.moves
            .iter()
            .map(|&(id, _)| UiCommand::CopyMessageToFolder { id, dest: dest.id }),
    );
    let name = folder_display_name(&dest);
    let title = move_toast_title(MoveFeedback::CopiedTo(&name), plan.moves.len());
    notify(state, title, out);
    remember_folder(state, dest.id, out);
    Ok(())
}

/// A row dragged onto a folder. A drop that can do nothing is ignored, as in
/// GNOME.
pub(super) fn drop_on_folder<Tz: TimeZone>(
    state: &mut AppState,
    folder: FolderId,
    id: MessageId,
    copy: bool,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    state.list.position(id).ok_or(IntentError::UnknownMessage)?;
    let selected: Vec<MessageId> = state.selected_rows().iter().map(|e| e.id).collect();
    let ids = list_drag_payload(Some(id), &selected).unwrap_or_default();
    let dest = state.folder(folder).ok_or(IntentError::UnknownFolder)?;
    if !can_drop_messages_on_folder(Some(dest), rows(state, &ids)) {
        return Ok(());
    }
    if copy {
        copy_to_folder(state, &ids, folder, out)
    } else {
        move_to_folder(state, &ids, folder, now, out)
    }
}

/// Send the moved messages back where they were.
pub(super) fn undo_move<Tz: TimeZone>(
    state: &mut AppState,
    undo: Undoable,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    out.commands.extend(
        group_ids_by_folder(&undo.items)
            .into_iter()
            .map(|(dest, ids)| UiCommand::MoveMessagesToFolder { ids, dest }),
    );
    out.commands.extend(undo.unread_again());
    // When the destination is on screen the messages leave it now: the engine
    // sends no list for a move that works.
    let old: HashMap<MessageId, FolderId> = undo.items.iter().copied().collect();
    let leaving: HashSet<MessageId> = rows(state, &old.keys().copied().collect::<Vec<_>>())
        .into_iter()
        .filter(|envelope| old.get(&envelope.id) != Some(&envelope.folder_id))
        .map(|envelope| envelope.id)
        .collect();
    if !leaving.is_empty() {
        state.drop_rows(&leaving, now, out);
    }
    notify(state, undo_move_toast_title(undo.items.len()), out);
    restore_rows(state, undo.envelopes, now, out);
}

/// The folder chosen, or `None` after saying why it cannot take mail.
fn destination(
    state: &mut AppState,
    folder: FolderId,
    out: &mut Outcome,
) -> Result<Option<Folder>, IntentError> {
    let dest = state
        .folder(folder)
        .ok_or(IntentError::UnknownFolder)?
        .clone();
    if !dest.selectable {
        notify(state, tr!("Folder cannot hold messages"), out);
        return Ok(None);
    }
    Ok(Some(dest))
}

/// The listed rows of `ids`, in the order given.
fn rows<'a>(state: &'a AppState, ids: &[MessageId]) -> Vec<&'a Envelope> {
    ids.iter().filter_map(|id| state.list.find(*id)).collect()
}

fn take_out<Tz: TimeZone>(
    state: &mut AppState,
    moves: Vec<(MessageId, FolderId)>,
    title: String,
    to_trash: bool,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    let ids: Vec<MessageId> = moves.iter().map(|(id, _)| *id).collect();
    let envelopes = rows(state, &ids).into_iter().cloned().collect();
    // Ids and counts only: folder names are the user's.
    tracing::info!(count = ids.len(), "desktop: move");
    state.removals.moved(
        title,
        Undoable {
            kind: UndoKind::Move,
            items: moves,
            envelopes,
            marked_read: to_trash && state.settings.mark_trash_read,
        },
    );
    state.drop_rows(&ids.into_iter().collect(), now, out);
    out.patch(toasts_patch(state));
}

fn notify(state: &mut AppState, text: String, out: &mut Outcome) {
    state.removals.notify(text);
    out.patch(toasts_patch(state));
}

fn remember_folder(state: &mut AppState, folder: FolderId, out: &mut Outcome) {
    push_recent_move_folder(&mut state.settings.recent_move_folders, folder);
    out.effects.push(Effect::SaveSettings {
        settings: Box::new(state.settings.clone()),
    });
}
