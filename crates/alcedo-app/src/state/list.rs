//! The messages of the view on screen, in its sort order, and the rules for how
//! engine list events change them. Ported from the GNOME window
//! (`alcedo-ui/src/mail/list.rs` and `sync_events/list.rs`).
//!
//! In conversation mode the rows are each conversation's first message and,
//! when it is expanded, its replies. The replies of a collapsed conversation
//! are kept aside: they can be read and changed, but they are not rows.

use alcedo_core::{Envelope, EnvelopeListKind, FolderId, MessageId, ThreadId};
use std::collections::{HashMap, HashSet};

use crate::contract::ViewKey;
use crate::message_list::conversations::{ThreadSummary, group_rows};
use crate::message_list::order::{Sort, SortLabels, sort_envelopes};
use crate::message_list::sort::envelope_sort_keys_changed;

/// How a view orders its rows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ListOrder {
    pub sort: Sort,
    /// The names the Folder and Account sorts compare.
    pub labels: SortLabels,
    /// The expanded conversations, in conversation mode. `None` lists every
    /// message.
    pub conversations: Option<HashSet<ThreadId>>,
}

/// Sorted messages of one view plus counters the status bar needs.
#[derive(Debug, Default)]
pub(super) struct ViewList {
    /// The rows, in screen order.
    envelopes: Vec<Envelope>,
    /// Row of every listed message, so a lookup never scans the list.
    positions: HashMap<MessageId, usize>,
    /// Replies of collapsed conversations.
    folded: HashMap<MessageId, Envelope>,
    /// Conversations of two messages or more.
    threads: HashMap<ThreadId, ThreadSummary>,
    /// Grows by one on every change, so the front end knows its rows are stale.
    version: u32,
    unread: u32,
    starred: u32,
    order: ListOrder,
}

/// Does a list the engine sent belong to the view on screen? A reply for a
/// folder the user already left must not replace the list. `is_searching`:
/// an extension view filled by a saved search also takes the search results.
pub(super) fn list_kind_matches_view(
    view: ViewKey,
    kind: EnvelopeListKind,
    is_searching: bool,
) -> bool {
    match (view, kind) {
        (ViewKey::Extension { .. }, EnvelopeListKind::Search) => is_searching,
        (ViewKey::Everything, EnvelopeListKind::UnifiedInbox) => true,
        (ViewKey::Folder { id }, EnvelopeListKind::Folder(folder)) => id == folder,
        (ViewKey::Search, EnvelopeListKind::Search) => true,
        (ViewKey::Extension { id }, EnvelopeListKind::Extension(list)) => id == list,
        _ => false,
    }
}

impl ViewList {
    pub(super) fn version(&self) -> u32 {
        self.version
    }

    /// The number of rows.
    pub(super) fn len(&self) -> usize {
        self.envelopes.len()
    }

    /// The number of messages, rows or not.
    pub(super) fn message_count(&self) -> usize {
        self.envelopes.len() + self.folded.len()
    }

    /// Every message of the view, rows or not.
    pub(super) fn messages(&self) -> impl Iterator<Item = &Envelope> {
        self.envelopes.iter().chain(self.folded.values())
    }

    /// The conversation of a listed message, if it has two messages or more.
    pub(super) fn thread(&self, thread: ThreadId) -> Option<&ThreadSummary> {
        self.threads.get(&thread)
    }

    /// Whether the message is in the view but folded into its conversation.
    pub(super) fn is_folded(&self, id: MessageId) -> bool {
        self.folded.contains_key(&id)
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
        match self.position(id) {
            Some(row) => self.envelopes.get(row),
            None => self.folded.get(&id),
        }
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
        self.envelopes.clear();
        self.folded.clear();
        self.threads.clear();
        self.rows_moved();
    }

    /// Re-sort when the order differs. True when it did.
    pub(super) fn set_order(&mut self, order: ListOrder) -> bool {
        if self.order == order {
            return false;
        }
        self.order = order;
        self.arrange();
        true
    }

    /// Open or close one conversation in place: its replies move between the
    /// folded set and the rows right under its first message, which is where
    /// a full regroup puts them (oldest first, whatever the sort). The rest of
    /// the list is not grouped again, so this stays cheap in a large view.
    /// Falls back to a full regroup when the rows are not laid out as
    /// expected.
    pub(super) fn set_expanded(&mut self, thread: ThreadId, expand: bool) {
        let Some(expanded) = self.order.conversations.as_mut() else {
            return;
        };
        let changed = if expand {
            expanded.insert(thread)
        } else {
            expanded.remove(&thread)
        };
        if changed && !self.splice_replies(thread, expand) {
            self.arrange();
        }
    }

    /// Move a conversation's replies in or out of the rows. False, with
    /// nothing changed, when they are not where a regroup would have put them.
    fn splice_replies(&mut self, thread: ThreadId, expand: bool) -> bool {
        let Some(summary) = self.threads.get(&thread) else {
            return false;
        };
        let Some(root_row) = self.position(summary.root) else {
            return false;
        };
        let replies = summary.members.get(1..).unwrap_or_default();
        let start = root_row + 1;
        if expand {
            if !replies.iter().all(|id| self.folded.contains_key(id)) {
                return false;
            }
            let rows: Vec<Envelope> = replies
                .iter()
                .filter_map(|id| self.folded.remove(id))
                .collect();
            self.envelopes.splice(start..start, rows);
        } else {
            let end = start + replies.len();
            let in_place = self.envelopes.get(start..end).is_some_and(|rows| {
                rows.iter()
                    .map(|envelope| envelope.id)
                    .eq(replies.iter().copied())
            });
            if !in_place {
                return false;
            }
            for envelope in self.envelopes.drain(start..end) {
                self.positions.remove(&envelope.id);
                self.folded.insert(envelope.id, envelope);
            }
        }
        self.reindex_from(start);
        self.touch();
        true
    }

    /// Rows from `start` on moved; the messages and their counts did not.
    fn reindex_from(&mut self, start: usize) {
        for (position, envelope) in self.envelopes.iter().enumerate().skip(start) {
            self.positions.insert(envelope.id, position);
        }
    }

    pub(super) fn replace(&mut self, envelopes: Vec<Envelope>, order: ListOrder) {
        self.order = order;
        self.folded.clear();
        self.envelopes = envelopes;
        self.arrange();
    }

    /// Swap in a fresh copy of one folder's messages (the engine sends the
    /// whole folder, not only new mail), keeping every other folder's rows.
    pub(super) fn merge_folder(&mut self, folder: FolderId, envelopes: Vec<Envelope>) {
        self.envelopes
            .retain(|envelope| envelope.folder_id != folder);
        self.folded
            .retain(|_, envelope| envelope.folder_id != folder);
        self.envelopes.extend(envelopes);
        self.arrange();
    }

    /// Put rows back, skipping any already listed.
    pub(super) fn insert(&mut self, envelopes: Vec<Envelope>) {
        let missing = envelopes
            .into_iter()
            .filter(|envelope| self.find(envelope.id).is_none())
            .collect::<Vec<_>>();
        self.envelopes.extend(missing);
        self.arrange();
    }

    /// Update a listed message in place; re-sort only when its sort keys
    /// changed. Returns false when nothing changed: the message is not listed,
    /// or the copy equals the row (the engine echoing a change made here).
    pub(super) fn update(&mut self, envelope: Envelope) -> bool {
        let id = envelope.id;
        let Some(old) = self.find(id) else {
            return false;
        };
        if *old == envelope {
            return false;
        }
        let rearrange =
            old.thread_id != envelope.thread_id || envelope_sort_keys_changed(old, &envelope);
        self.edit(id, |slot| *slot = envelope);
        if rearrange {
            self.arrange();
        }
        true
    }

    /// Change one listed message with `edit`, moving the counts by its
    /// difference so that many changes in a row stay cheap. Returns false when
    /// not listed.
    pub(super) fn edit(&mut self, id: MessageId, edit: impl FnOnce(&mut Envelope)) -> bool {
        let envelope = match self.positions.get(&id) {
            Some(&row) => self.envelopes.get_mut(row),
            None => self.folded.get_mut(&id),
        };
        let Some(envelope) = envelope else {
            return false;
        };
        let (was_unread, was_starred) = (!envelope.seen, envelope.flagged);
        edit(envelope);
        self.unread = self.unread + u32::from(!envelope.seen) - u32::from(was_unread);
        self.starred = self.starred + u32::from(envelope.flagged) - u32::from(was_starred);
        let thread = envelope.thread_id;
        self.recount(thread);
        self.touch();
        true
    }

    pub(super) fn remove(&mut self, id: MessageId) -> bool {
        let removed = match self.position(id) {
            Some(row) => Some(self.envelopes.remove(row)),
            None => self.folded.remove(&id),
        };
        let Some(removed) = removed else {
            return false;
        };
        self.rows_removed(self.threads.contains_key(&removed.thread_id));
        true
    }

    pub(super) fn retain(&mut self, keep: impl Fn(&Envelope) -> bool) {
        let before = self.message_count();
        let threads = &self.threads;
        let mut from_a_conversation = false;
        let mut keep_noting_threads = |envelope: &Envelope| {
            let is_kept = keep(envelope);
            from_a_conversation |= !is_kept && threads.contains_key(&envelope.thread_id);
            is_kept
        };
        self.envelopes
            .retain(|envelope| keep_noting_threads(envelope));
        self.folded
            .retain(|_, envelope| keep_noting_threads(envelope));
        if self.message_count() != before {
            self.rows_removed(from_a_conversation);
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

    /// Sort the messages into rows again.
    fn arrange(&mut self) {
        let mut messages = std::mem::take(&mut self.envelopes);
        messages.extend(std::mem::take(&mut self.folded).into_values());
        let ListOrder {
            sort,
            labels,
            conversations,
        } = &self.order;
        match conversations {
            Some(expanded) => {
                let grouped = group_rows(messages, expanded, *sort, labels);
                self.envelopes = grouped.rows;
                self.folded = grouped.hidden.into_iter().map(|e| (e.id, e)).collect();
                self.threads = grouped.threads;
            }
            None => {
                sort_envelopes(&mut messages, *sort, labels);
                self.envelopes = messages;
                self.threads.clear();
            }
        }
        self.rows_moved();
    }

    /// Leaving a conversation can change its first row and its date, so the
    /// rows are grouped again. A message alone in its thread just goes, which
    /// keeps the usual delete cheap in a large folder.
    fn rows_removed(&mut self, from_a_conversation: bool) {
        if from_a_conversation {
            self.arrange();
        } else {
            self.rows_moved();
        }
    }

    /// Count a conversation again after one of its messages changed.
    fn recount(&mut self, thread: ThreadId) {
        let Some(mut summary) = self.threads.remove(&thread) else {
            return;
        };
        let members = std::mem::take(&mut summary.members);
        summary.recount(members.iter().filter_map(|id| self.find(*id)));
        summary.members = members;
        self.threads.insert(thread, summary);
    }

    /// Rows were added, removed or reordered: index and count them again.
    fn rows_moved(&mut self) {
        self.positions = self
            .envelopes
            .iter()
            .enumerate()
            .map(|(position, envelope)| (envelope.id, position))
            .collect();
        self.unread = self.messages().filter(|e| !e.seen).count() as u32;
        self.starred = self.messages().filter(|e| e.flagged).count() as u32;
        self.touch();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use chrono::{TimeZone, Utc};

    use super::*;
    use crate::contract::{SortColumn, SortOrder};
    use crate::mock_engine::MockFixture;

    /// Messages in conversations of `size`, each one minute apart.
    fn threaded(count: usize, size: usize) -> Vec<Envelope> {
        let base = Utc.with_ymd_and_hms(2026, 12, 10, 12, 0, 0).unwrap();
        let mut envelopes = MockFixture::large(count, base).envelopes;
        let threads: Vec<ThreadId> = envelopes.iter().map(|e| e.thread_id).collect();
        for (index, envelope) in envelopes.iter_mut().enumerate() {
            envelope.thread_id = threads[index - index % size];
        }
        envelopes
    }

    fn grouped(sort: Sort, expanded: HashSet<ThreadId>) -> ListOrder {
        ListOrder {
            sort,
            labels: SortLabels::default(),
            conversations: Some(expanded),
        }
    }

    fn row_ids(list: &ViewList) -> Vec<MessageId> {
        list.ids().collect()
    }

    fn folded_ids(list: &ViewList) -> HashSet<MessageId> {
        list.folded.keys().copied().collect()
    }

    /// The list as a full regroup with the same order would make it.
    fn regrouped(list: &ViewList) -> ViewList {
        let mut fresh = ViewList::default();
        fresh.replace(list.messages().cloned().collect(), list.order.clone());
        fresh
    }

    fn assert_same_as_regrouped(list: &ViewList) {
        let fresh = regrouped(list);
        assert_eq!(row_ids(list), row_ids(&fresh));
        assert_eq!(folded_ids(list), folded_ids(&fresh));
        let threads: HashSet<&ThreadId> = list.threads.keys().collect();
        assert_eq!(threads, fresh.threads.keys().collect());
        assert_eq!(
            (list.unread(), list.starred()),
            (fresh.unread(), fresh.starred())
        );
        for (index, id) in list.ids().enumerate() {
            assert_eq!(list.position(id), Some(index));
        }
    }

    #[test]
    fn expanding_and_collapsing_in_place_matches_a_full_regroup() {
        for sort in [
            Sort::saved(SortColumn::Date, SortOrder::Descending),
            Sort::saved(SortColumn::Date, SortOrder::Ascending),
            Sort::saved(SortColumn::From, SortOrder::Ascending),
        ] {
            let mut list = ViewList::default();
            list.replace(threaded(60, 4), grouped(sort, HashSet::new()));
            let thread = list.get(5).expect("a row").thread_id;
            let other = list.get(9).expect("a row").thread_id;

            list.set_expanded(thread, true);
            assert_same_as_regrouped(&list);
            list.set_expanded(other, true);
            assert_same_as_regrouped(&list);
            list.set_expanded(thread, false);
            assert_same_as_regrouped(&list);

            assert_eq!(list.order.conversations, Some(HashSet::from([other])));
            assert_eq!(list.message_count(), 60);
        }
    }

    #[test]
    fn an_in_place_toggle_leaves_the_order_matching_the_state() {
        let mut list = ViewList::default();
        list.replace(threaded(20, 4), grouped(Sort::default(), HashSet::new()));
        let thread = list.get(0).expect("a row").thread_id;

        list.set_expanded(thread, true);

        // What `AppState::list_order` gives once `expanded` holds the thread.
        let order = grouped(Sort::default(), HashSet::from([thread]));
        assert!(!list.set_order(order), "no regroup needed");
    }

    /// `cargo test --release -p alcedo-app grouping_50000 -- --nocapture`
    /// gives the numbers for the report.
    #[test]
    fn grouping_50000_messages_and_expanding_one_conversation() {
        let messages = threaded(50_000, 5);
        let mut list = ViewList::default();
        let started = Instant::now();
        list.replace(messages, grouped(Sort::default(), HashSet::new()));
        let group = started.elapsed();
        let thread = list.get(25_000 / 5).expect("a row").thread_id;

        let started = Instant::now();
        list.set_expanded(thread, true);
        let expand = started.elapsed();
        let started = Instant::now();
        list.set_expanded(thread, false);
        let collapse = started.elapsed();
        let reply = list.threads[&thread].members[2];
        let started = Instant::now();
        list.remove(reply);
        let remove = started.elapsed();

        // The `ALCEDO_MOCK=large` inbox: every message alone in its thread.
        let mut alone = ViewList::default();
        let started = Instant::now();
        alone.replace(
            threaded(50_000, 1),
            grouped(Sort::default(), HashSet::new()),
        );
        let group_alone = started.elapsed();

        println!(
            "50,000 messages in conversations of 5: group {group:?}, expand {expand:?}, \
             collapse {collapse:?}, remove a reply {remove:?}; \
             50,000 alone in their thread: group {group_alone:?}"
        );
        assert_eq!(list.len(), 10_000);
        // A full regroup is the slow path this avoids; expand and collapse
        // touch one conversation and reindex the rows below it.
        let budget_ms = if cfg!(debug_assertions) { 200 } else { 20 };
        assert!(expand.as_millis() < budget_ms, "expand took {expand:?}");
        assert!(
            collapse.as_millis() < budget_ms,
            "collapse took {collapse:?}"
        );
    }
}
