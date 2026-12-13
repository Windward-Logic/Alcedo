//! The order of the list's rows: newest first as the engine sends them, or by
//! a column as the GNOME list sorts it. Ties stay newest first whichever way a
//! column is sorted (GTK keeps the model's order).

use std::cmp::{Ordering, Reverse};
use std::collections::HashMap;

use alcedo_core::{AccountId, Conversation, Envelope, FolderId};
use chrono::{DateTime, Utc};

use super::columns::{DELETED, column};
use super::row::conversation_members_ordered;
use super::sort::{sender_sort_key, subject_sort_key};
use crate::contract::{SortColumn, SortOrder};

/// What a sortable column compares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Sender,
    Folder,
    Account,
    Subject,
    Size,
    Date,
    Deleted,
}

/// A column and a direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sort {
    /// A column id of the column table.
    pub column: &'static str,
    pub is_ascending: bool,
}

impl Sort {
    pub const NEWEST_FIRST: Self = Self {
        column: "date",
        is_ascending: false,
    };

    /// How Trash opens, as in GNOME.
    pub const LAST_DELETED_FIRST: Self = Self {
        column: DELETED,
        is_ascending: false,
    };

    /// From the two settings. Trash's Deleted sort is never kept, so it
    /// reads as Date.
    pub fn saved(column: SortColumn, order: SortOrder) -> Self {
        Self {
            column: column.saved().id(),
            is_ascending: order == SortOrder::Ascending,
        }
    }

    /// The value of the order setting.
    pub fn order(self) -> SortOrder {
        if self.is_ascending {
            SortOrder::Ascending
        } else {
            SortOrder::Descending
        }
    }

    /// A click on a column's header, as GTK does it: the column starts
    /// ascending and a second click turns it round. `None` for a column that
    /// does not sort.
    pub fn clicked(self, id: &str) -> Option<Self> {
        let spec = column(id).filter(|spec| spec.sort_key.is_some())?;
        Some(Self {
            column: spec.id,
            is_ascending: self.column != spec.id || !self.is_ascending,
        })
    }

    pub fn key(self) -> Option<SortKey> {
        column(self.column)?.sort_key
    }
}

impl Default for Sort {
    fn default() -> Self {
        Self::NEWEST_FIRST
    }
}

/// The names the Folder and Account columns sort by. Empty for other sorts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SortLabels {
    pub folders: HashMap<FolderId, String>,
    pub accounts: HashMap<AccountId, String>,
}

/// As GNOME compares a name that is not known.
const UNKNOWN_LABEL: &str = "unknown";

fn label_key<K: std::hash::Hash + Eq>(labels: &HashMap<K, String>, id: &K) -> String {
    labels
        .get(id)
        .map_or_else(|| UNKNOWN_LABEL.to_string(), |l| l.to_ascii_lowercase())
}

/// Newest first; equal dates by id, newest id first (the engine's order).
pub fn newest_first(a: &Envelope, b: &Envelope) -> Ordering {
    b.date.cmp(&a.date).then_with(|| b.id.0.cmp(&a.id.0))
}

/// What the column sorts compare of one list entry: a message, or a whole
/// conversation.
trait SortEntry {
    /// The envelope the entry's first row draws.
    fn first_row(&self) -> &Envelope;
    fn date(&self) -> DateTime<Utc>;
    fn size(&self) -> i64;
    fn sender(&self) -> String;
}

impl SortEntry for Envelope {
    fn first_row(&self) -> &Envelope {
        self
    }

    fn date(&self) -> DateTime<Utc> {
        self.date
    }

    fn size(&self) -> i64 {
        self.size_bytes
    }

    fn sender(&self) -> String {
        sender_sort_key(self)
    }
}

/// As GNOME's grouped rows compare: date and size are the newest reply's, the
/// rest the first message's, but a thread's sender is whoever started it.
impl SortEntry for Conversation {
    fn first_row(&self) -> &Envelope {
        &conversation_members_ordered(self)[0]
    }

    fn date(&self) -> DateTime<Utc> {
        self.latest.date
    }

    fn size(&self) -> i64 {
        self.latest.size_bytes
    }

    fn sender(&self) -> String {
        match self.participants.first() {
            Some(first) if self.message_count > 1 => first.display_name().to_lowercase(),
            _ => sender_sort_key(self.first_row()),
        }
    }
}

/// Sort in place, O(n log n). Each row's key is worked out once.
pub fn sort_envelopes(envelopes: &mut [Envelope], sort: Sort, labels: &SortLabels) {
    envelopes.sort_by(newest_first);
    sort_entries(envelopes, sort, labels);
}

/// Sort whole conversations, given newest first as `group_envelopes` makes
/// them. O(n log n).
pub fn sort_conversations(conversations: &mut [Conversation], sort: Sort, labels: &SortLabels) {
    sort_entries(conversations, sort, labels);
}

/// Sort entries that are newest first by the column.
fn sort_entries<T: SortEntry>(entries: &mut [T], sort: Sort, labels: &SortLabels) {
    let Some(key) = sort.key() else {
        return;
    };
    let up = sort.is_ascending;
    // Every sort below is stable, so ties keep the newest-first order.
    match key {
        // Descending by date is that order already.
        SortKey::Date if !up => {}
        SortKey::Date => by_key(entries, up, T::date),
        SortKey::Deleted => by_key(entries, up, |e| e.first_row().deleted_at),
        SortKey::Size => by_key(entries, up, T::size),
        SortKey::Sender => by_key(entries, up, T::sender),
        SortKey::Subject => by_key(entries, up, |e| subject_sort_key(e.first_row())),
        SortKey::Folder => by_key(entries, up, |e| {
            label_key(&labels.folders, &e.first_row().folder_id)
        }),
        SortKey::Account => by_key(entries, up, |e| {
            label_key(&labels.accounts, &e.first_row().account_id)
        }),
    }
}

fn by_key<T, K: Ord>(entries: &mut [T], is_ascending: bool, key: impl Fn(&T) -> K) {
    if is_ascending {
        entries.sort_by_cached_key(key);
    } else {
        entries.sort_by_cached_key(|entry| Reverse(key(entry)));
    }
}

#[cfg(test)]
mod tests;
