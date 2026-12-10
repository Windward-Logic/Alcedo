//! The messages of the view on screen, newest first, and the rules for how
//! engine list events change them. Ported from the GNOME window
//! (`alcedo-ui/src/mail/list.rs` and `sync_events/list.rs`), flat mode only.

use alcedo_core::{Envelope, EnvelopeListKind, FolderId, MessageId};
use std::cmp::Ordering;
use std::collections::HashMap;

use crate::contract::ViewKey;
use crate::message_list::sort::envelope_sort_keys_changed;

/// How a view orders its rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum ListOrder {
    #[default]
    NewestFirst,
    /// Trash: by when each message was deleted, then newest first.
    LastDeletedFirst,
}

impl ListOrder {
    fn compare(self, a: &Envelope, b: &Envelope) -> Ordering {
        match self {
            Self::NewestFirst => newest_first(a, b),
            Self::LastDeletedFirst => b
                .deleted_at
                .cmp(&a.deleted_at)
                .then_with(|| newest_first(a, b)),
        }
    }
}

/// Sorted messages of one view plus counters the status bar needs.
#[derive(Debug, Default)]
pub(super) struct ViewList {
    envelopes: Vec<Envelope>,
    /// Row of every listed message, so a lookup never scans the list.
    positions: HashMap<MessageId, usize>,
    /// Grows by one on every change, so the front end knows its rows are stale.
    version: u32,
    unread: u32,
    starred: u32,
    order: ListOrder,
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
        self.positions.get(&id).copied()
    }

    pub(super) fn find(&self, id: MessageId) -> Option<&Envelope> {
        self.envelopes.get(self.position(id)?)
    }

    pub(super) fn ids(&self) -> impl Iterator<Item = MessageId> {
        self.envelopes.iter().map(|envelope| envelope.id)
    }

    /// The ids between two rows, both included, in list order.
    pub(super) fn ids_between(&self, a: usize, b: usize) -> impl Iterator<Item = MessageId> {
        let (first, last) = (a.min(b), a.max(b));
        self.window(first, last - first + 1)
            .iter()
            .map(|envelope| envelope.id)
    }

    /// Rows `start..start + len`, cut to the list's end.
    pub(super) fn window(&self, start: usize, len: usize) -> &[Envelope] {
        let start = start.min(self.envelopes.len());
        let end = start.saturating_add(len).min(self.envelopes.len());
        &self.envelopes[start..end]
    }

    /// Empty the list for a new view.
    pub(super) fn clear(&mut self) {
        self.order = ListOrder::default();
        self.envelopes.clear();
        self.rows_moved();
    }

    pub(super) fn replace(&mut self, envelopes: Vec<Envelope>, order: ListOrder) {
        self.order = order;
        self.envelopes = envelopes;
        self.sort();
    }

    /// Swap in a fresh copy of one folder's messages (the engine sends the
    /// whole folder, not only new mail), keeping every other folder's rows.
    pub(super) fn merge_folder(&mut self, folder: FolderId, envelopes: Vec<Envelope>) {
        self.envelopes
            .retain(|envelope| envelope.folder_id != folder);
        self.envelopes.extend(envelopes);
        self.sort();
    }

    /// Put rows back, skipping any already listed.
    pub(super) fn insert(&mut self, envelopes: Vec<Envelope>) {
        let missing = envelopes
            .into_iter()
            .filter(|envelope| !self.positions.contains_key(&envelope.id))
            .collect::<Vec<_>>();
        self.envelopes.extend(missing);
        self.sort();
    }

    /// Update a listed message in place; re-sort only when its sort keys
    /// changed. Returns false when nothing changed: the message is not listed,
    /// or the copy equals the row (the engine echoing a change made here).
    pub(super) fn update(&mut self, envelope: Envelope) -> bool {
        let Some(position) = self.position(envelope.id) else {
            return false;
        };
        if self.envelopes[position] == envelope {
            return false;
        }
        let resort = envelope_sort_keys_changed(&self.envelopes[position], &envelope);
        self.edit_row(position, |slot| *slot = envelope);
        if resort {
            self.sort();
        }
        true
    }

    /// Change one listed message with `edit`. Returns false when not listed.
    pub(super) fn edit(&mut self, id: MessageId, edit: impl FnOnce(&mut Envelope)) -> bool {
        let Some(position) = self.position(id) else {
            return false;
        };
        self.edit_row(position, edit);
        true
    }

    pub(super) fn remove(&mut self, id: MessageId) -> bool {
        let Some(position) = self.position(id) else {
            return false;
        };
        self.envelopes.remove(position);
        self.rows_moved();
        true
    }

    pub(super) fn retain(&mut self, keep: impl Fn(&Envelope) -> bool) {
        let before = self.envelopes.len();
        self.envelopes.retain(keep);
        if self.envelopes.len() != before {
            self.rows_moved();
        }
    }

    /// The rows look different (their selection changed): the front end's copy
    /// is stale.
    pub(super) fn touch(&mut self) {
        self.version = self.version.wrapping_add(1);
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

    fn sort(&mut self) {
        let order = self.order;
        self.envelopes.sort_by(|a, b| order.compare(a, b));
        self.rows_moved();
    }

    /// Change the message in one row, moving the counts by its difference so
    /// that many changes in a row stay cheap.
    fn edit_row(&mut self, position: usize, edit: impl FnOnce(&mut Envelope)) {
        let envelope = &mut self.envelopes[position];
        let (was_unread, was_starred) = (!envelope.seen, envelope.flagged);
        edit(envelope);
        self.unread = self.unread + u32::from(!envelope.seen) - u32::from(was_unread);
        self.starred = self.starred + u32::from(envelope.flagged) - u32::from(was_starred);
        self.touch();
    }

    /// Rows were added, removed or reordered: index and count them again.
    fn rows_moved(&mut self) {
        self.positions = self
            .envelopes
            .iter()
            .enumerate()
            .map(|(position, envelope)| (envelope.id, position))
            .collect();
        self.unread = self.envelopes.iter().filter(|e| !e.seen).count() as u32;
        self.starred = self.envelopes.iter().filter(|e| e.flagged).count() as u32;
        self.touch();
    }
}
