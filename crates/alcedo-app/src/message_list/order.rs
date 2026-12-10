//! The order of the list's rows: newest first as the engine sends them, or by
//! a column as the GNOME list sorts it. Ties stay newest first whichever way a
//! column is sorted (GTK keeps the model's order).

use std::cmp::{Ordering, Reverse};
use std::collections::HashMap;

use alcedo_core::{AccountId, Envelope, FolderId};

use super::columns::{DELETED, column, decode_sort_column, decode_sort_order};
use super::sort::{sender_sort_key, subject_sort_key};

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

    /// From the two settings, whatever they hold.
    pub fn saved(column: &str, order: &str) -> Self {
        Self {
            column: decode_sort_column(column),
            is_ascending: decode_sort_order(order) == "ascending",
        }
    }

    /// The value of the order setting.
    pub fn order_name(self) -> &'static str {
        if self.is_ascending {
            "ascending"
        } else {
            "descending"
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

/// Sort in place, O(n log n). Each row's key is worked out once.
pub fn sort_envelopes(envelopes: &mut [Envelope], sort: Sort, labels: &SortLabels) {
    envelopes.sort_by(newest_first);
    let Some(key) = sort.key() else {
        return;
    };
    let up = sort.is_ascending;
    // Every sort below is stable, so ties keep the order just made.
    match key {
        // Descending by date is that order already.
        SortKey::Date if !up => {}
        SortKey::Date => by_key(envelopes, up, |e| e.date),
        SortKey::Deleted => by_key(envelopes, up, |e| e.deleted_at),
        SortKey::Size => by_key(envelopes, up, |e| e.size_bytes),
        SortKey::Sender => by_key(envelopes, up, sender_sort_key),
        SortKey::Subject => by_key(envelopes, up, subject_sort_key),
        SortKey::Folder => by_key(envelopes, up, |e| label_key(&labels.folders, &e.folder_id)),
        SortKey::Account => by_key(envelopes, up, |e| {
            label_key(&labels.accounts, &e.account_id)
        }),
    }
}

fn by_key<K: Ord>(envelopes: &mut [Envelope], is_ascending: bool, key: impl Fn(&Envelope) -> K) {
    if is_ascending {
        envelopes.sort_by_cached_key(key);
    } else {
        envelopes.sort_by_cached_key(|envelope| Reverse(key(envelope)));
    }
}

#[cfg(test)]
mod tests;
