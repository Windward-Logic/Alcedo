//! What taking mail out of a list leaves outstanding: the rows a delete keeps
//! hidden until the engine confirms, what Undo would bring back (after a delete
//! or a move) and the toasts, a folder's date delete among them. It keeps ids
//! and text; `deleting`, `moving` and `folding` apply it to the screen.
//!
//! There is one Undo: the latest delete or move owns it.
//!
//! Moves hide nothing: the engine sends no confirmation for one that worked,
//! and lists the source folder again for one that failed.
//!
//! Ported from the GNOME window (`mail/delete.rs`, `undo_move.rs` and the
//! delete arms of `mail/sync_events/list.rs`), with one change: see
//! [`Removals::released`].

use std::collections::{HashMap, HashSet};

use alcedo_core::{AccountId, Envelope, FolderId, MessageId, UiCommand};
use alcedo_i18n::tr;

use crate::contract::ToastDto;
use crate::delete_text::{
    DeleteToast, delete_failure_title, delete_pending_title, delete_success_title,
};

/// How long a finished or failed delete stays on screen.
const TOAST_MS: u32 = 8_000;
/// How long the result of a date delete stays, as in GNOME.
const FOLDER_TOAST_MS: u32 = 4_000;

/// The messages of the last delete.
#[derive(Debug)]
struct Batch {
    kind: DeleteToast,
    /// Not yet confirmed by the engine.
    unconfirmed: HashSet<MessageId>,
    /// All of them that have not failed: moved to Trash, or erased for good.
    moved: HashSet<MessageId>,
    permanent: HashSet<MessageId>,
    /// False once a later move has taken the toast and Undo.
    owns_toast: bool,
}

/// How the messages Undo restores left their folders.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum UndoKind {
    #[default]
    Delete,
    Move,
}

/// What Undo would restore.
#[derive(Debug, Default)]
pub(super) struct Undoable {
    pub kind: UndoKind,
    /// Each message with the folder to put it back in.
    pub items: Vec<(MessageId, FolderId)>,
    /// Their rows, to show at once.
    pub envelopes: Vec<Envelope>,
    /// The engine marks them read: they went to Trash with the setting on.
    pub marked_read: bool,
}

impl Undoable {
    /// What makes the mail that was unread before it went to Trash unread
    /// again. It must follow the commands that move the mail back.
    pub fn unread_again(&self) -> Option<UiCommand> {
        let unread = self.envelopes.iter().filter(|envelope| !envelope.seen);
        let ids: Vec<MessageId> = unread.map(|envelope| envelope.id).collect();
        (self.marked_read && !ids.is_empty()).then_some(UiCommand::SetFlags {
            ids,
            seen: Some(false),
            flagged: None,
        })
    }
}

#[derive(Debug, Default)]
pub(super) struct Removals {
    /// Rows hidden until the engine confirms, with the folder each was in.
    pub pending: HashMap<MessageId, FolderId>,
    batch: Option<Batch>,
    /// Earlier deletes a later one overtook before the engine answered them.
    /// They no longer show, but a failure among them still has to be said.
    overtaken: Vec<Batch>,
    undo: Undoable,
    /// Moved messages the engine has listed in their old folder again.
    listed_again: HashSet<MessageId>,
    /// The latest delete or move; it carries Undo.
    toast: Option<ToastDto>,
    /// Anything else to say: a failed delete, a copy, a move that cannot be.
    notice: Option<ToastDto>,
    /// A folder's date delete that has not finished.
    running: Option<ToastDto>,
    /// Lines for the activity log: what finished since it was last drained.
    journal: Vec<String>,
    last_id: u32,
}

impl Removals {
    pub fn can_undo(&self) -> bool {
        self.toast.as_ref().is_some_and(|toast| toast.undo)
    }

    /// Whether toast `id` is the one with Undo for the latest delete or move.
    pub fn offers_undo(&self, id: u32) -> bool {
        self.toast
            .as_ref()
            .is_some_and(|toast| toast.id == id && toast.undo)
    }

    /// What finished since the last call, for the activity log.
    pub fn take_journal(&mut self) -> Vec<String> {
        std::mem::take(&mut self.journal)
    }

    pub fn toasts(&self) -> Vec<ToastDto> {
        self.running
            .iter()
            .chain(&self.toast)
            .chain(&self.notice)
            .cloned()
            .collect()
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
        if let Some(mut earlier) = self.batch.take()
            && !earlier.unconfirmed.is_empty()
        {
            earlier.owns_toast = false;
            self.overtaken.push(earlier);
        }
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
            owns_toast: true,
        });
        self.offer(undoable);
        self.show_running();
    }

    /// Messages were moved: say so, with Undo. A delete still running keeps
    /// its rows hidden but no longer shows.
    pub fn moved(&mut self, title: String, undoable: Undoable) {
        if let Some(batch) = &mut self.batch {
            batch.owns_toast = false;
        }
        self.offer(undoable);
        self.journal.push(title.clone());
        self.toast = Some(self.toast_dto(title, true, Some(TOAST_MS)));
    }

    /// Say something that has no Undo.
    pub fn notify(&mut self, text: String) {
        self.notice = Some(self.toast_dto(text, false, Some(TOAST_MS)));
    }

    /// Say that a date delete is running, until [`Self::finished`] or
    /// [`Self::running_ended`].
    pub fn running(&mut self, text: String) {
        self.running = Some(self.toast_dto(text, false, None));
    }

    pub fn running_ended(&mut self) {
        self.running = None;
    }

    /// A date delete finished.
    pub fn finished(&mut self, text: String) {
        self.running = None;
        self.journal.push(text.clone());
        self.notice = Some(self.toast_dto(text, false, Some(FOLDER_TOAST_MS)));
    }

    /// The engine listed `envelopes`. A move that failed lists the messages in
    /// their old folder before it reports the error.
    pub fn listed(&mut self, envelopes: &[Envelope]) {
        if self.undo.kind != UndoKind::Move || self.undo.items.is_empty() {
            return;
        }
        let old: HashMap<MessageId, FolderId> = self.undo.items.iter().copied().collect();
        self.listed_again.extend(
            envelopes
                .iter()
                .filter(|envelope| old.get(&envelope.id) == Some(&envelope.folder_id))
                .map(|envelope| envelope.id),
        );
    }

    /// `account` reported an error (`None`: no account named): its messages
    /// the engine has listed in their old folder never moved, so there is
    /// nothing to undo for them. Returns true when the toasts changed.
    pub fn move_failed(&mut self, account: Option<AccountId>) -> bool {
        let in_account: HashSet<MessageId> = self
            .undo
            .envelopes
            .iter()
            .filter(|envelope| account.is_none_or(|account| envelope.account_id == account))
            .map(|envelope| envelope.id)
            .collect();
        let (stayed, elsewhere): (HashSet<MessageId>, HashSet<MessageId>) =
            std::mem::take(&mut self.listed_again)
                .into_iter()
                .partition(|id| in_account.contains(id));
        self.listed_again = elsewhere;
        if stayed.is_empty() {
            return false;
        }
        self.undo.items.retain(|(id, _)| !stayed.contains(id));
        self.undo.envelopes.retain(|env| !stayed.contains(&env.id));
        if !self.undo.items.is_empty() {
            return false;
        }
        self.toast = None;
        true
    }

    /// `account` was removed: its messages went with it, so Undo has nothing
    /// of them to bring back. When nothing is left to undo, the toast that
    /// offered it goes. Returns true when the toasts changed.
    pub fn account_removed(&mut self, account: AccountId) -> bool {
        let gone: HashSet<MessageId> = self
            .undo
            .envelopes
            .iter()
            .filter(|envelope| envelope.account_id == account)
            .map(|envelope| envelope.id)
            .collect();
        if gone.is_empty() {
            return false;
        }
        self.undo.items.retain(|(id, _)| !gone.contains(id));
        self.undo.envelopes.retain(|env| !gone.contains(&env.id));
        self.listed_again.retain(|id| !gone.contains(id));
        if !self.undo.items.is_empty() {
            return false;
        }
        self.toast = None;
        true
    }

    fn offer(&mut self, undoable: Undoable) {
        self.undo = undoable;
        self.listed_again.clear();
    }

    /// The ids of the last delete that the engine has not confirmed.
    pub fn unconfirmed(&self) -> Vec<MessageId> {
        self.batch
            .iter()
            .chain(&self.overtaken)
            .flat_map(|batch| batch.unconfirmed.iter().copied())
            .collect()
    }

    /// The engine has confirmed `ids`. Returns true when the toast changed.
    ///
    /// GNOME shows "Moved to Trash" for each part as it is confirmed, and its
    /// Undo then restores only that part. Here the result is shown once the
    /// whole delete is confirmed, so Undo restores all of it.
    pub fn released(&mut self, ids: &[MessageId]) -> bool {
        for earlier in &mut self.overtaken {
            for id in ids {
                earlier.unconfirmed.remove(id);
            }
        }
        self.overtaken
            .retain(|earlier| !earlier.unconfirmed.is_empty());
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

    /// The engine could not delete `ids`. Returns the failure it now shows,
    /// or `None` when they were no delete it knew of.
    pub fn failed(&mut self, ids: &[MessageId], reason: &str) -> Option<String> {
        for id in ids {
            self.pending.remove(id);
        }
        if let Some(title) = self.overtaken_failed(ids, reason) {
            self.notice = Some(self.toast_dto(title.clone(), false, Some(TOAST_MS)));
            return Some(title);
        }
        let batch = self.batch.as_mut()?;
        let hit: Vec<MessageId> = ids
            .iter()
            .copied()
            .filter(|id| batch.unconfirmed.contains(id))
            .collect();
        if hit.is_empty() {
            return None;
        }
        let moved_hit = hit.iter().filter(|id| batch.moved.contains(id)).count();
        let title = delete_failure_title(batch.kind, moved_hit, reason);
        let owns_toast = batch.owns_toast;
        for id in &hit {
            batch.unconfirmed.remove(id);
            batch.moved.remove(id);
            batch.permanent.remove(id);
        }
        let nothing_left = batch.moved.is_empty() && batch.permanent.is_empty();
        let all_confirmed = batch.unconfirmed.is_empty();
        if owns_toast {
            let hit: HashSet<MessageId> = hit.into_iter().collect();
            self.undo.items.retain(|(id, _)| !hit.contains(id));
            self.undo.envelopes.retain(|env| !hit.contains(&env.id));
        }
        if nothing_left {
            self.batch = None;
            if owns_toast {
                self.toast = None;
            }
        } else if all_confirmed {
            self.show_result();
        } else {
            self.show_running();
        }
        self.notice = Some(self.toast_dto(title.clone(), false, Some(TOAST_MS)));
        Some(title)
    }

    /// The failure title when `ids` belong to an overtaken delete, which is
    /// then forgotten as far as they go. Its Undo went to the later action.
    fn overtaken_failed(&mut self, ids: &[MessageId], reason: &str) -> Option<String> {
        let earlier = self
            .overtaken
            .iter_mut()
            .find(|earlier| ids.iter().any(|id| earlier.unconfirmed.contains(id)))?;
        let hit: Vec<MessageId> = ids
            .iter()
            .copied()
            .filter(|id| earlier.unconfirmed.remove(id))
            .collect();
        let moved_hit = hit.iter().filter(|id| earlier.moved.contains(id)).count();
        let title = delete_failure_title(earlier.kind, moved_hit, reason);
        self.overtaken
            .retain(|earlier| !earlier.unconfirmed.is_empty());
        Some(title)
    }

    /// Take what Undo restores, and stop treating those messages as deleted.
    pub fn take_undo(&mut self) -> Option<Undoable> {
        if !self.can_undo() {
            return None;
        }
        let undo = std::mem::take(&mut self.undo);
        self.listed_again.clear();
        if undo.kind == UndoKind::Delete {
            let undone: HashSet<MessageId> = undo.items.iter().map(|(id, _)| *id).collect();
            for id in &undone {
                self.pending.remove(id);
            }
            // A mixed delete keeps its erased part: it can still finish or fail,
            // and either must be said.
            if let Some(batch) = self.batch.as_mut() {
                batch.unconfirmed.retain(|id| !undone.contains(id));
                batch.moved.retain(|id| !undone.contains(id));
            }
            if self
                .batch
                .as_ref()
                .is_some_and(|batch| batch.unconfirmed.is_empty())
            {
                self.batch = None;
            }
        }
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
        if self.running.as_ref().is_some_and(|toast| toast.id == id) {
            self.running = None;
            return true;
        }
        false
    }

    /// The toast that stays up until the engine answers.
    fn show_running(&mut self) {
        let Some(batch) = self.batch.as_ref().filter(|batch| batch.owns_toast) else {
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
        if !batch.owns_toast {
            return;
        }
        let title = delete_success_title(batch.kind, batch.moved.len(), batch.permanent.len());
        let undo = !self.undo.items.is_empty();
        self.journal.push(title.clone());
        self.toast = Some(self.toast_dto(title, undo, Some(TOAST_MS)));
    }

    fn toast_dto(&mut self, text: String, undo: bool, timeout_ms: Option<u32>) -> ToastDto {
        ToastDto {
            id: self.next_id(),
            text,
            undo_label: if undo { tr!("Undo") } else { String::new() },
            undo,
            action_label: None,
            timeout_ms,
            window: None,
            message_window: None,
        }
    }

    pub(super) fn next_id(&mut self) -> u32 {
        self.last_id = self.last_id.wrapping_add(1);
        self.last_id
    }
}
