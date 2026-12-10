//! The message list's columns: which there are, their sizes, what may be shown
//! and in which order, and how a layout is saved. A new column is a new entry
//! in [`COLUMNS`].
//!
//! Ported from the GNOME app (`alcedo-ui/src/settings.rs` and
//! `message_list/{mod,columns,column_picker}.rs`). Saved rows are exactly what
//! GNOME's `message-list-column-*` settings keys hold: shared rows, plus one
//! row per view as `<view>\u{1f}<payload>`. A view with no row of its own uses
//! the shared ones.

use std::collections::{HashMap, HashSet};

use alcedo_core::{AccountId, FolderId};
use alcedo_i18n::trs;

use super::order::SortKey;

/// One column of the message list.
pub struct ColumnSpec {
    pub id: &'static str,
    /// A function, so the label is translated when asked for.
    pub label: fn() -> &'static str,
    pub min_width: i32,
    pub default_width: i32,
    /// The user can drag its width.
    pub is_resizable: bool,
    /// A dragged width is saved (and read back).
    pub saves_width: bool,
    /// Holds words: at least one such column always shows.
    pub is_text: bool,
    /// In the column menu and the saved lists. Only Deleted is not: Trash
    /// shows it by itself.
    pub is_user: bool,
    pub is_shown_by_default: bool,
    /// What a header click sorts by; `None` for a column that does not sort.
    pub sort_key: Option<SortKey>,
    /// In a list too narrow for every column, columns with a rank are left
    /// out, lowest first. The desktop app's own rule: GNOME keeps them all and
    /// scrolls sideways.
    pub drop_rank: Option<u8>,
}

/// In the order of a first run, then the Trash-only column.
pub const COLUMNS: &[ColumnSpec] = &[
    ColumnSpec {
        id: "unread",
        label: || trs!("Unread"),
        min_width: 24,
        default_width: 24,
        is_resizable: false,
        saves_width: false,
        is_text: false,
        is_user: true,
        is_shown_by_default: true,
        sort_key: None,
        drop_rank: None,
    },
    ColumnSpec {
        id: "from",
        label: || trs!("From"),
        min_width: 80,
        default_width: 160,
        is_resizable: true,
        saves_width: true,
        is_text: true,
        is_user: true,
        is_shown_by_default: true,
        sort_key: Some(SortKey::Sender),
        drop_rank: None,
    },
    ColumnSpec {
        id: "folder",
        label: || trs!("Folder"),
        min_width: 80,
        default_width: 120,
        is_resizable: true,
        saves_width: true,
        is_text: true,
        is_user: true,
        is_shown_by_default: false,
        sort_key: Some(SortKey::Folder),
        drop_rank: Some(3),
    },
    ColumnSpec {
        id: "account",
        label: || trs!("Account"),
        min_width: 80,
        default_width: 120,
        is_resizable: true,
        saves_width: true,
        is_text: true,
        is_user: true,
        is_shown_by_default: false,
        sort_key: Some(SortKey::Account),
        drop_rank: Some(2),
    },
    ColumnSpec {
        id: "account-chip",
        label: || trs!("Account chip"),
        min_width: 32,
        default_width: 32,
        is_resizable: false,
        saves_width: false,
        is_text: false,
        is_user: true,
        is_shown_by_default: false,
        sort_key: Some(SortKey::Account),
        drop_rank: Some(1),
    },
    ColumnSpec {
        id: "subject",
        label: || trs!("Subject"),
        min_width: 120,
        default_width: 220,
        is_resizable: false,
        saves_width: true,
        is_text: true,
        is_user: true,
        is_shown_by_default: true,
        sort_key: Some(SortKey::Subject),
        drop_rank: None,
    },
    ColumnSpec {
        id: "attachments",
        label: || trs!("Attachments"),
        min_width: 24,
        default_width: 24,
        is_resizable: false,
        saves_width: true,
        is_text: false,
        is_user: true,
        is_shown_by_default: true,
        sort_key: None,
        drop_rank: Some(5),
    },
    ColumnSpec {
        id: "star",
        label: || trs!("Starred"),
        min_width: 24,
        default_width: 24,
        is_resizable: false,
        saves_width: true,
        is_text: false,
        is_user: true,
        is_shown_by_default: true,
        sort_key: None,
        drop_rank: Some(6),
    },
    ColumnSpec {
        id: "size",
        label: || trs!("Size"),
        min_width: 96,
        default_width: 96,
        is_resizable: true,
        saves_width: true,
        is_text: true,
        is_user: true,
        is_shown_by_default: true,
        sort_key: Some(SortKey::Size),
        drop_rank: Some(4),
    },
    ColumnSpec {
        id: "date",
        label: || trs!("Date"),
        min_width: 96,
        default_width: 120,
        is_resizable: true,
        saves_width: true,
        is_text: true,
        is_user: true,
        is_shown_by_default: true,
        sort_key: Some(SortKey::Date),
        drop_rank: None,
    },
    ColumnSpec {
        id: DELETED,
        label: || trs!("Deleted"),
        min_width: 96,
        default_width: 120,
        is_resizable: true,
        saves_width: true,
        is_text: true,
        is_user: false,
        is_shown_by_default: false,
        sort_key: Some(SortKey::Deleted),
        drop_rank: None,
    },
];

/// The Trash-only column, which sits after Date.
pub const DELETED: &str = "deleted";

/// Separates a view from its payload in a saved row.
const VIEW_SEPARATOR: char = '\u{1f}';

pub fn column(id: &str) -> Option<&'static ColumnSpec> {
    COLUMNS.iter().find(|column| column.id == id)
}

/// The ids of the columns the user arranges, in first-run order.
pub fn user_column_ids() -> impl Iterator<Item = &'static str> {
    COLUMNS.iter().filter(|c| c.is_user).map(|c| c.id)
}

fn is_text(id: &str) -> bool {
    column(id).is_some_and(|c| c.is_text)
}

fn default_visible() -> HashSet<String> {
    COLUMNS
        .iter()
        .filter(|c| c.is_shown_by_default)
        .map(|c| c.id.to_string())
        .collect()
}

pub fn encode_widths(map: &HashMap<String, i32>) -> Vec<String> {
    let mut entries: Vec<String> = map
        .iter()
        .map(|(id, width)| format!("{id}:{width}"))
        .collect();
    entries.sort();
    entries
}

/// `id:width` entries; unknown ids and widths under a column's minimum are
/// left out.
pub fn decode_widths(entries: impl IntoIterator<Item = impl AsRef<str>>) -> HashMap<String, i32> {
    let mut map = HashMap::new();
    for entry in entries {
        let Some((id, width)) = entry.as_ref().split_once(':') else {
            continue;
        };
        let Ok(width) = width.parse::<i32>() else {
            continue;
        };
        let Some(spec) = column(id).filter(|c| c.saves_width) else {
            continue;
        };
        if width < spec.min_width {
            continue;
        }
        map.insert(id.to_string(), width);
    }
    map
}

/// Every user column exactly once. Columns added after a layout was saved go
/// where GNOME puts them.
pub fn decode_order(entries: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<String> {
    let known: HashSet<&str> = user_column_ids().collect();
    let mut result: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for entry in entries {
        let id = entry.as_ref();
        if known.contains(id) && seen.insert(id.to_string()) {
            result.push(id.to_string());
        }
    }
    let missing: Vec<&str> = user_column_ids().filter(|id| !seen.contains(*id)).collect();
    result.extend(missing.iter().map(|id| id.to_string()));
    let was_missing = |id| missing.contains(&id);
    if was_missing("folder") {
        move_after(&mut result, "folder", "from");
    }
    if was_missing("account") {
        move_after(&mut result, "account", "folder");
    }
    if was_missing("account-chip") {
        move_after(&mut result, "account-chip", "account");
    }
    if was_missing("size") {
        result.retain(|id| id != "size");
        let date = result.iter().position(|id| id == "date");
        result.insert(date.unwrap_or(result.len()), "size".to_string());
    }
    result
}

fn move_after(order: &mut Vec<String>, id: &str, anchor: &str) {
    order.retain(|existing| existing != id);
    let at = order.iter().position(|existing| existing == anchor);
    order.insert(at.map_or(order.len(), |at| at + 1), id.to_string());
}

/// The shown columns. A saved set with no text column gives the defaults.
pub fn decode_visible(entries: impl IntoIterator<Item = impl AsRef<str>>) -> HashSet<String> {
    let known: HashSet<&str> = user_column_ids().collect();
    let visible: HashSet<String> = entries
        .into_iter()
        .map(|entry| entry.as_ref().to_string())
        .filter(|id| known.contains(id.as_str()))
        .collect();
    if !visible.iter().any(|id| is_text(id)) {
        return default_visible();
    }
    visible
}

/// The sort column as it is saved. Only Trash's Deleted sort is not kept;
/// anything unknown is read as Date.
pub fn decode_sort_column(value: &str) -> &'static str {
    match value {
        "from" => "from",
        "folder" => "folder",
        "account" => "account",
        "account-chip" => "account-chip",
        "subject" => "subject",
        "size" => "size",
        _ => "date",
    }
}

pub fn decode_sort_order(value: &str) -> &'static str {
    match value {
        "ascending" => "ascending",
        _ => "descending",
    }
}

/// A view whose columns are saved on their own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColumnScope {
    UnifiedInbox,
    Mailbox {
        account: AccountId,
        imap_name: String,
    },
    /// A folder whose account and path are not known yet.
    Folder(FolderId),
}

fn encode_scope(scope: &ColumnScope) -> String {
    match scope {
        ColumnScope::UnifiedInbox => "unified".to_string(),
        ColumnScope::Mailbox { account, imap_name } => {
            format!("mbox:{}:{}", account.0, percent_encode(imap_name))
        }
        ColumnScope::Folder(id) => format!("fid:{}", id.0),
    }
}

fn percent_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn scope_prefix(scope: &ColumnScope) -> String {
    format!("{}{VIEW_SEPARATOR}", encode_scope(scope))
}

/// Replace one view's row; an empty payload drops it.
fn upsert_view_row(rows: &mut Vec<String>, scope: &ColumnScope, payload: &str) {
    let prefix = scope_prefix(scope);
    rows.retain(|row| !row.starts_with(&prefix));
    if !payload.is_empty() {
        rows.push(format!("{prefix}{payload}"));
    }
}

fn view_payload<'a>(rows: &'a [String], scope: &ColumnScope) -> Option<&'a str> {
    let prefix = scope_prefix(scope);
    rows.iter()
        .find_map(|row| row.strip_prefix(&prefix).filter(|p| !p.is_empty()))
}

/// The view's own entries, else the shared ones.
fn entries_for<'a>(rows: &'a [String], scope: &ColumnScope) -> Vec<&'a str> {
    match view_payload(rows, scope) {
        Some(payload) => payload.split(',').collect(),
        None => rows
            .iter()
            .map(String::as_str)
            .filter(|row| !row.contains(VIEW_SEPARATOR))
            .collect(),
    }
}

pub fn order_for(rows: &[String], scope: &ColumnScope) -> Vec<String> {
    decode_order(entries_for(rows, scope))
}

pub fn visible_for(rows: &[String], scope: &ColumnScope) -> HashSet<String> {
    decode_visible(entries_for(rows, scope))
}

pub fn widths_for(rows: &[String], scope: &ColumnScope) -> HashMap<String, i32> {
    decode_widths(entries_for(rows, scope))
}

pub fn set_order_for(rows: &mut Vec<String>, scope: &ColumnScope, order: &[String]) {
    let order = decode_order(order);
    upsert_view_row(rows, scope, &order.join(","));
}

pub fn set_visible_for(rows: &mut Vec<String>, scope: &ColumnScope, visible: &HashSet<String>) {
    let payload: Vec<&str> = user_column_ids()
        .filter(|id| visible.contains(*id))
        .collect();
    upsert_view_row(rows, scope, &payload.join(","));
}

pub fn set_widths_for(rows: &mut Vec<String>, scope: &ColumnScope, widths: &HashMap<String, i32>) {
    upsert_view_row(rows, scope, &encode_widths(widths).join(","));
}

/// `order` with `id` moved in front of `before`, or to the end with `None`: a
/// header dropped on another one.
pub fn place_column(order: &[String], id: &str, before: Option<&str>) -> Vec<String> {
    let mut order = decode_order(order);
    if before == Some(id) || !order.iter().any(|existing| existing == id) {
        return order;
    }
    order.retain(|existing| existing != id);
    let at = before.and_then(|before| order.iter().position(|existing| existing == before));
    order.insert(at.unwrap_or(order.len()), id.to_string());
    order
}

/// The columns on screen, left to right. `Deleted` shows in Trash only, after
/// Date even when Date itself is hidden.
pub fn shown_columns(
    order: &[String],
    visible: &HashSet<String>,
    is_trash: bool,
) -> Vec<&'static ColumnSpec> {
    let mut shown = Vec::new();
    for id in order {
        if visible.contains(id) {
            shown.extend(column(id));
        }
        if is_trash && id == "date" {
            shown.extend(column(DELETED));
        }
    }
    shown
}

/// Subject takes the width left over when it shows, so none sits after Date.
/// Else From does; Date only as a last resort.
pub fn preferred_expand_column(shown: &[impl AsRef<str>]) -> Option<&str> {
    let shown: Vec<&str> = shown.iter().map(AsRef::as_ref).collect();
    ["subject", "from"]
        .iter()
        .find_map(|id| shown.iter().copied().find(|shown| shown == id))
        .or_else(|| shown.iter().copied().rev().find(|id| is_text(id)))
}

/// Hiding `id` would leave no column with words in it.
pub fn would_hide_last_text_column(visible: &HashSet<String>, id: &str) -> bool {
    is_text(id)
        && visible.contains(id)
        && visible.iter().filter(|shown| is_text(shown)).count() == 1
}

#[cfg(test)]
mod tests;
