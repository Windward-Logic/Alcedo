//! What a delete leaves outstanding: the rows to keep hidden until the engine
//! confirms, what Undo would bring back, the permanent-delete question and the
//! toasts. It keeps ids and text; `deleting` applies it to the screen.
//!
//! Ported from the GNOME window (`mail/delete.rs` and the delete arms of
//! `mail/sync_events/list.rs`), with one change: see [`Deletes::released`].

use std::collections::{HashMap, HashSet};

use alcedo_core::{Envelope, FolderId, MessageId};
use alcedo_i18n::tr;

use crate::contract::{ConfirmDto, ToastDto};
use crate::delete_text::{
    DeleteToast, delete_failure_title, delete_pending_title, delete_success_title,
    permanent_delete_dialog_copy,
};

/// How long a finished or failed delete stays on screen.
const TOAST_MS: u32 = 8_000;

/// The messages of the last delete.
#[derive(Debug)]
struct Batch {
    kind: DeleteToast,
    /// Not yet confirmed by the engine.
    unconfirmed: HashSet<MessageId>,
    /// All of them that have not failed: moved to Trash, or erased for good.
    moved: HashSet<MessageId>,
    permanent: HashSet<MessageId>,
}

/// What Undo would restore.
#[derive(Debug, Default)]
pub(super) struct Undoable {
    /// Each message with the folder to put it back in.
    pub items: Vec<(MessageId, FolderId)>,
    /// Their rows, to show at once.
    pub envelopes: Vec<Envelope>,
}

#[derive(Debug)]
struct Question {
    id: u32,
    ids: Vec<MessageId>,
}

#[derive(Debug, Default)]
pub(super) struct Deletes {
    /// Rows hidden until the engine confirms, with the folder each was in.
    pub pending: HashMap<MessageId, FolderId>,
    batch: Option<Batch>,
    undo: Undoable,
    question: Option<Question>,
    /// The running or finished delete; it carries Undo.
    toast: Option<ToastDto>,
    /// A delete that failed.
    notice: Option<ToastDto>,
    last_id: u32,
}

impl Deletes {
    pub fn can_undo(&self) -> bool {
        self.toast.as_ref().is_some_and(|toast| toast.undo)
    }

    pub fn toasts(&self) -> Vec<ToastDto> {
        self.toast.iter().chain(&self.notice).cloned().collect()
    }

    pub fn confirm(&self) -> Option<ConfirmDto> {
        let question = self.question.as_ref()?;
        let (title, body, accept_label) = permanent_delete_dialog_copy(question.ids.len());
        Some(ConfirmDto {
            id: question.id,
            title,
            body,
            accept_label,
            cancel_label: tr!("Cancel"),
        })
    }

    /// Ask before erasing `ids`.
    pub fn ask(&mut self, ids: Vec<MessageId>) {
        let id = self.next_id();
        self.question = Some(Question { id, ids });
    }

    /// The answer to question `id`: the messages to erase, if it was accepted.
    /// An answer to a question no longer asked does nothing.
    pub fn answer(&mut self, id: u32, accept: bool) -> Option<Vec<MessageId>> {
        if self.question.as_ref()?.id != id {
            return None;
        }
        let question = self.question.take()?;
        accept.then_some(question.ids)
    }

    /// A delete was sent to the engine. `sources` are the rows it took from the
    /// list; `undoable` is empty when the messages are erased for good.
    pub fn begin(
        &mut self,
        kind: DeleteToast,
        ids: &[MessageId],
        sources: impl IntoIterator<Item = (MessageId, FolderId)>,
        undoable: Undoable,
    ) {
        self.pending.extend(sources);
        let moved: HashSet<MessageId> = undoable.items.iter().map(|(id, _)| *id).collect();
        let permanent = ids
            .iter()
            .copied()
            .filter(|id| !moved.contains(id))
            .collect();
        self.batch = Some(Batch {
            kind,
            unconfirmed: ids.iter().copied().collect(),
            moved,
            permanent,
        });
        self.undo = undoable;
        self.show_running();
    }

    /// The ids of the last delete that the engine has not confirmed.
    pub fn unconfirmed(&self) -> Vec<MessageId> {
        self.batch
            .iter()
            .flat_map(|batch| batch.unconfirmed.iter().copied())
            .collect()
    }

    /// The engine has confirmed `ids`. Returns true when the toast changed.
    ///
    /// GNOME shows "Moved to Trash" for each part as it is confirmed, and its
    /// Undo then restores only that part. Here the result is shown once the
    /// whole delete is confirmed, so Undo restores all of it.
    pub fn released(&mut self, ids: &[MessageId]) -> bool {
        let Some(batch) = self.batch.as_mut() else {
            return false;
        };
        let before = batch.unconfirmed.len();
        for id in ids {
            batch.unconfirmed.remove(id);
        }
        if batch.unconfirmed.len() == before || !batch.unconfirmed.is_empty() {
            return false;
        }
        self.show_result();
        true
    }

    /// The engine could not delete `ids`. Returns true when the toasts changed.
    pub fn failed(&mut self, ids: &[MessageId], reason: &str) -> bool {
        for id in ids {
            self.pending.remove(id);
        }
        let Some(batch) = self.batch.as_mut() else {
            return false;
        };
        let hit: Vec<MessageId> = ids
            .iter()
            .copied()
            .filter(|id| batch.unconfirmed.contains(id))
            .collect();
        if hit.is_empty() {
            return false;
        }
        let moved_hit = hit.iter().filter(|id| batch.moved.contains(id)).count();
        let title = delete_failure_title(batch.kind, moved_hit, reason);
        for id in &hit {
            batch.unconfirmed.remove(id);
            batch.moved.remove(id);
            batch.permanent.remove(id);
        }
        let nothing_left = batch.moved.is_empty() && batch.permanent.is_empty();
        let all_confirmed = batch.unconfirmed.is_empty();
        let hit: HashSet<MessageId> = hit.into_iter().collect();
        self.undo.items.retain(|(id, _)| !hit.contains(id));
        self.undo.envelopes.retain(|env| !hit.contains(&env.id));
        if nothing_left {
            self.batch = None;
            self.toast = None;
        } else if all_confirmed {
            self.show_result();
        } else {
            self.show_running();
        }
        self.notice = Some(self.toast_dto(title, false, Some(TOAST_MS)));
        true
    }

    /// Take what Undo restores, and stop treating those messages as deleted.
    pub fn take_undo(&mut self) -> Option<Undoable> {
        if !self.can_undo() {
            return None;
        }
        let undo = std::mem::take(&mut self.undo);
        for (id, _) in &undo.items {
            self.pending.remove(id);
        }
        self.batch = None;
        self.toast = None;
        Some(undo)
    }

    /// A toast timed out or was closed. Returns true when it was showing.
    pub fn dismiss(&mut self, id: u32) -> bool {
        if self.toast.as_ref().is_some_and(|toast| toast.id == id) {
            self.toast = None;
            self.undo = Undoable::default();
            return true;
        }
        if self.notice.as_ref().is_some_and(|toast| toast.id == id) {
            self.notice = None;
            return true;
        }
        false
    }

    /// The toast that stays up until the engine answers.
    fn show_running(&mut self) {
        let Some(batch) = &self.batch else {
            return;
        };
        let title = delete_pending_title(batch.kind, batch.moved.len(), batch.permanent.len());
        let undo = !self.undo.items.is_empty();
        self.toast = Some(self.toast_dto(title, undo, None));
    }

    /// The whole delete is confirmed.
    fn show_result(&mut self) {
        let Some(batch) = self.batch.take() else {
            return;
        };
        let title = delete_success_title(batch.kind, batch.moved.len(), batch.permanent.len());
        let undo = !self.undo.items.is_empty();
        self.toast = Some(self.toast_dto(title, undo, Some(TOAST_MS)));
    }

    fn toast_dto(&mut self, text: String, undo: bool, timeout_ms: Option<u32>) -> ToastDto {
        ToastDto {
            id: self.next_id(),
            text,
            undo_label: if undo { tr!("Undo") } else { String::new() },
            undo,
            timeout_ms,
        }
    }

    fn next_id(&mut self) -> u32 {
        self.last_id = self.last_id.wrapping_add(1);
        self.last_id
    }
}
