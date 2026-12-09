//! The messages of the view on screen, newest first, and the rules for how
//! engine list events change them. Ported from the GNOME window
//! (`alcedo-ui/src/mail/list.rs` and `sync_events/list.rs`), flat mode only.

use alcedo_core::{Envelope, EnvelopeListKind, FolderId, MessageId};
use std::cmp::Ordering;

use crate::contract::ViewKey;
use crate::message_list::sort::envelope_sort_keys_changed;

/// Sorted messages of one view plus counters the status bar needs.
#[derive(Debug, Default)]
pub(super) struct ViewList {
    envelopes: Vec<Envelope>,
    /// Grows by one on every change, so the front end knows its rows are stale.
    version: u32,
    unread: u32,
    starred: u32,
}

/// Newest first; equal dates by id, newest id first (the engine's order).
fn newest_first(a: &Envelope, b: &Envelope) -> Ordering {
    b.date.cmp(&a.date).then_with(|| b.id.0.cmp(&a.id.0))
}

/// Does a list the engine sent belong to the view on screen? A reply for a
/// folder the user already left must not replace the list.
pub(super) fn list_kind_matches_view(view: ViewKey, kind: EnvelopeListKind) -> bool {
    match (view, kind) {
        (ViewKey::Everything, EnvelopeListKind::UnifiedInbox) => true,
        (ViewKey::Folder { id }, EnvelopeListKind::Folder(folder)) => id == folder,
        _ => false,
    }
}

impl ViewList {
    pub(super) fn version(&self) -> u32 {
        self.version
    }

    pub(super) fn len(&self) -> usize {
        self.envelopes.len()
    }

    pub(super) fn unread(&self) -> u32 {
        self.unread
    }

    pub(super) fn starred(&self) -> u32 {
        self.starred
    }

    pub(super) fn get(&self, index: usize) -> Option<&Envelope> {
        self.envelopes.get(index)
    }

    pub(super) fn position(&self, id: MessageId) -> Option<usize> {
        self.envelopes.iter().position(|envelope| envelope.id == id)
    }

    pub(super) fn find(&self, id: MessageId) -> Option<&Envelope> {
        self.envelopes.iter().find(|envelope| envelope.id == id)
    }

    /// Rows `start..start + len`, cut to the list's end.
    pub(super) fn window(&self, start: usize, len: usize) -> &[Envelope] {
        let start = start.min(self.envelopes.len());
        let end = start.saturating_add(len).min(self.envelopes.len());
        &self.envelopes[start..end]
    }

    /// Empty the list for a new view.
    pub(super) fn clear(&mut self) {
        self.envelopes.clear();
        self.changed();
    }

    pub(super) fn replace(&mut self, mut envelopes: Vec<Envelope>) {
        envelopes.sort_by(newest_first);
        self.envelopes = envelopes;
        self.changed();
    }

    /// Swap in a fresh copy of one folder's messages (the engine sends the
    /// whole folder, not only new mail), keeping every other folder's rows.
    pub(super) fn merge_folder(&mut self, folder: FolderId, envelopes: Vec<Envelope>) {
        self.envelopes
            .retain(|envelope| envelope.folder_id != folder);
        self.envelopes.extend(envelopes);
        self.envelopes.sort_by(newest_first);
        self.changed();
    }

    /// Update a listed message in place; re-sort only when its sort keys
    /// changed. Returns false when the message is not listed.
    pub(super) fn update(&mut self, envelope: Envelope) -> bool {
        let Some(slot) = self.envelopes.iter_mut().find(|e| e.id == envelope.id) else {
            return false;
        };
        let resort = envelope_sort_keys_changed(slot, &envelope);
        *slot = envelope;
        if resort {
            self.envelopes.sort_by(newest_first);
        }
        self.changed();
        true
    }

    /// Change one listed message with `edit`. Returns false when not listed.
    pub(super) fn edit(&mut self, id: MessageId, edit: impl FnOnce(&mut Envelope)) -> bool {
        let Some(envelope) = self.envelopes.iter_mut().find(|e| e.id == id) else {
            return false;
        };
        edit(envelope);
        self.changed();
        true
    }

    pub(super) fn remove(&mut self, id: MessageId) -> bool {
        let before = self.envelopes.len();
        self.envelopes.retain(|envelope| envelope.id != id);
        let removed = self.envelopes.len() != before;
        if removed {
            self.changed();
        }
        removed
    }

    pub(super) fn retain(&mut self, keep: impl Fn(&Envelope) -> bool) {
        let before = self.envelopes.len();
        self.envelopes.retain(keep);
        if self.envelopes.len() != before {
            self.changed();
        }
    }

    /// The row to move to when `id` goes away: the next one below, else the
    /// one above (GNOME's `adjacent_after_removed` for a single message).
    pub(super) fn neighbour_of(&self, id: MessageId) -> Option<MessageId> {
        let position = self.position(id)?;
        self.envelopes
            .get(position + 1)
            .or_else(|| self.envelopes.get(position.checked_sub(1)?))
            .map(|envelope| envelope.id)
    }

    fn changed(&mut self) {
        self.version = self.version.wrapping_add(1);
        self.unread = self.envelopes.iter().filter(|e| !e.seen).count() as u32;
        self.starred = self.envelopes.iter().filter(|e| e.flagged).count() as u32;
    }
}
