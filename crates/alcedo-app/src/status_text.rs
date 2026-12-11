//! Status-bar text: folder title, counts, selection position, sync state and
//! last-sync caption. Shared by every front end; each draws it its own way.

use alcedo_i18n::{ntr, tr, trc, trf};
use chrono::{DateTime, Utc};

/// Title of the unified inbox ("Everything") in the sidebar, status bar and search.
pub fn everything_title() -> String {
    tr!("Everything")
}

/// Which collection the status bar describes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StatusFolder {
    None,
    UnifiedInbox,
    Search {
        scope: String,
    },
    /// An extension view: its title, then optional detail.
    Extension {
        title: String,
        detail: String,
    },
    Folder {
        name: String,
        account: Option<String>,
    },
}

/// Message counts for the current view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FolderStats {
    pub total: u32,
    pub unread: u32,
    pub starred: u32,
}

/// Selection summary for the status bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionInfo {
    Position { index: u32, total: u32 },
    Count(u32),
}

/// Human-readable sync status (IDLE becomes Up to date).
///
/// The raw status is a fixed English token from the sync worker (or the UI's
/// own "Mock data" / "No accounts"), which `sync_is_busy` also compares, so it
/// is translated only here. Progress text the worker writes is already
/// translated where it is made.
pub fn format_sync_status(raw: Option<&str>) -> String {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => tr!("Ready"),
        Some(s) if s.eq_ignore_ascii_case("IDLE") => tr!("Up to date"),
        Some(s) if s.eq_ignore_ascii_case("Polling") => tr!("Polling"),
        Some(s) if s.eq_ignore_ascii_case("Sign-in required") => tr!("Sign-in required"),
        Some(s) if s.eq_ignore_ascii_case("Mock data") => tr!("Mock data"),
        Some(s) if s.eq_ignore_ascii_case("No accounts") => tr!("No accounts"),
        Some(s) => s.to_string(),
    }
}

/// True when the worker is actively connecting or fetching.
pub fn sync_is_busy(raw: Option<&str>) -> bool {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s)
            if s.eq_ignore_ascii_case("IDLE")
                || s.eq_ignore_ascii_case("Polling")
                || s.eq_ignore_ascii_case("Sign-in required")
                || s.eq_ignore_ascii_case("Mock data")
                || s.eq_ignore_ascii_case("No accounts")
                || s.eq_ignore_ascii_case("Ready")
                || s.eq_ignore_ascii_case("Up to date") =>
        {
            false
        }
        Some(_) => true,
        None => false,
    }
}

/// Folder title for the status bar.
pub fn format_folder(folder: &StatusFolder) -> String {
    match folder {
        StatusFolder::None => String::new(),
        StatusFolder::UnifiedInbox => everything_title(),
        // TRANSLATORS: status bar; {scope} is a folder name or "All mail".
        StatusFolder::Search { scope } => trf!("Search · {scope}", scope = scope),
        StatusFolder::Extension { title, detail } if detail.is_empty() => title.clone(),
        StatusFolder::Extension { title, detail } => format!("{title} · {detail}"),
        StatusFolder::Folder {
            name,
            account: Some(account),
        } => format!("{name} · {account}"),
        StatusFolder::Folder {
            name,
            account: None,
        } => name.clone(),
    }
}

/// `n` with a thousands separator, as the language writes it: 50,000 in
/// English, 50.000 in German.
pub fn group_digits(n: u64) -> String {
    let digits = n.to_string();
    if digits.len() <= 3 {
        return digits;
    }
    // TRANSLATORS: the character between thousands in a number, e.g. "," in 5,000.
    let separator = trc!("thousands separator", ",");
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3 * separator.len());
    for (place, digit) in digits.chars().enumerate() {
        if place > 0 && (digits.len() - place).is_multiple_of(3) {
            grouped.push_str(&separator);
        }
        grouped.push(digit);
    }
    grouped
}

/// A sentence `ntr!` made for `count`, with the count written by [`group_digits`].
fn with_grouped_count(text: String, count: u64) -> String {
    text.replacen(&count.to_string(), &group_digits(count), 1)
}

/// Counts line: messages, unread, optional starred.
pub fn format_stats(stats: FolderStats) -> String {
    if stats.total == 0 {
        return tr!("No messages");
    }
    let messages = with_grouped_count(
        ntr!("{n} message", "{n} messages", stats.total),
        u64::from(stats.total),
    );
    let unread = match stats.unread {
        0 => tr!("no unread"),
        n => with_grouped_count(ntr!("{n} unread", "{n} unread", n), u64::from(n)),
    };
    if stats.starred == 0 {
        format!("{messages} · {unread}")
    } else {
        let starred = with_grouped_count(
            ntr!("{n} starred", "{n} starred", stats.starred),
            u64::from(stats.starred),
        );
        format!("{messages} · {unread} · {starred}")
    }
}

/// 1-based "n of m" when a single message is selected.
pub fn format_selection(index: u32, total: u32) -> Option<String> {
    if total == 0 || index == 0 || index > total {
        None
    } else {
        // TRANSLATORS: position of the selected message, e.g. "3 of 40".
        Some(trf!(
            "{index} of {total}",
            index = group_digits(u64::from(index)),
            total = group_digits(u64::from(total))
        ))
    }
}

/// Human-readable selection summary for the status bar.
pub fn format_selection_info(info: SelectionInfo) -> Option<String> {
    match info {
        SelectionInfo::Position { index, total } => format_selection(index, total),
        SelectionInfo::Count(0) => None,
        SelectionInfo::Count(count) => Some(with_grouped_count(
            ntr!("{n} selected", "{n} selected", count),
            u64::from(count),
        )),
    }
}

/// Reader placeholder title when several messages are selected.
pub fn multi_placeholder_title(count: u32) -> String {
    with_grouped_count(
        ntr!("{n} message selected", "{n} messages selected", count),
        u64::from(count),
    )
}

/// The selection bar's count: "5,000 selected".
pub fn selection_count_label(count: u32) -> String {
    with_grouped_count(
        ntr!("{n} selected", "{n} selected", count),
        u64::from(count),
    )
}

/// The sync button's tooltip: the account's state when one is selected, and
/// always the name of the log the button opens.
pub fn format_sync_activity_tooltip(email: Option<&str>, raw: Option<&str>) -> String {
    let status = format_sync_status(raw);
    if let Some(email) = email.filter(|value| !value.is_empty())
        && !status.is_empty()
    {
        // TRANSLATORS: tooltip; {status} is a sync state such as "Up to date".
        return trf!(
            "{email} — {status}. Activity log",
            email = email,
            status = status
        );
    }
    tr!("Activity log")
}

/// Relative last-sync caption.
pub fn format_last_sync(at: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let secs = (now - at).num_seconds().max(0);
    if secs < 60 {
        tr!("Last sync just now")
    } else if secs < 3600 {
        // TRANSLATORS: {n} minutes; keep it short, it sits in the status bar.
        ntr!("Last sync {n}m ago", "Last sync {n}m ago", secs / 60)
    } else if secs < 86_400 {
        ntr!("Last sync {n}h ago", "Last sync {n}h ago", secs / 3600)
    } else {
        ntr!("Last sync {n}d ago", "Last sync {n}d ago", secs / 86_400)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn format_sync_status_maps_idle_and_empty() {
        assert_eq!(format_sync_status(None), "Ready");
        assert_eq!(format_sync_status(Some("")), "Ready");
        assert_eq!(format_sync_status(Some("IDLE")), "Up to date");
        assert_eq!(format_sync_status(Some("Polling")), "Polling");
        assert_eq!(format_sync_status(Some("Syncing Inbox…")), "Syncing Inbox…");
        assert!(!sync_is_busy(Some("IDLE")));
        assert!(!sync_is_busy(Some("Sign-in required")));
        assert!(!sync_is_busy(Some("Mock data")));
        assert!(!sync_is_busy(Some("No accounts")));
        assert!(sync_is_busy(Some("Connecting…")));
    }

    #[test]
    fn format_folder_extension_title_and_detail() {
        assert_eq!(
            format_folder(&StatusFolder::Extension {
                title: "Related".into(),
                detail: "Hello".into()
            }),
            "Related · Hello"
        );
        assert_eq!(
            format_folder(&StatusFolder::Extension {
                title: "Related".into(),
                detail: String::new()
            }),
            "Related"
        );
    }

    #[test]
    fn format_folder_includes_account_when_present() {
        assert_eq!(format_folder(&StatusFolder::UnifiedInbox), "Everything");
        assert_eq!(
            format_folder(&StatusFolder::Search {
                scope: "Inbox".into()
            }),
            "Search · Inbox"
        );
        assert_eq!(
            format_folder(&StatusFolder::Folder {
                name: "Inbox".into(),
                account: Some("me@example.com".into()),
            }),
            "Inbox · me@example.com"
        );
        assert_eq!(
            format_folder(&StatusFolder::Folder {
                name: "Sent".into(),
                account: None,
            }),
            "Sent"
        );
    }

    #[test]
    fn format_stats_pluralizes_and_omits_starred_when_zero() {
        assert_eq!(
            format_stats(FolderStats {
                total: 0,
                unread: 0,
                starred: 0
            }),
            "No messages"
        );
        assert_eq!(
            format_stats(FolderStats {
                total: 1,
                unread: 1,
                starred: 0
            }),
            "1 message · 1 unread"
        );
        assert_eq!(
            format_stats(FolderStats {
                total: 12,
                unread: 3,
                starred: 2
            }),
            "12 messages · 3 unread · 2 starred"
        );
    }

    #[test]
    fn format_selection_is_one_based_and_bounded() {
        assert_eq!(format_selection(1, 12), Some("1 of 12".into()));
        assert_eq!(format_selection(0, 12), None);
        assert_eq!(format_selection(13, 12), None);
        assert_eq!(format_selection(1, 0), None);
    }

    #[test]
    fn multi_placeholder_title_pluralizes() {
        assert_eq!(multi_placeholder_title(2), "2 messages selected");
        assert_eq!(multi_placeholder_title(10), "10 messages selected");
    }

    #[test]
    fn selection_count_label_groups_big_counts() {
        assert_eq!(selection_count_label(2), "2 selected");
        assert_eq!(selection_count_label(999), "999 selected");
        assert_eq!(selection_count_label(50_000), "50,000 selected");
    }

    #[test]
    fn format_selection_info_handles_single_and_multi() {
        assert_eq!(
            format_selection_info(SelectionInfo::Position {
                index: 2,
                total: 10
            }),
            Some("2 of 10".into())
        );
        assert_eq!(
            format_selection_info(SelectionInfo::Count(3)),
            Some("3 selected".into())
        );
        assert_eq!(
            format_selection_info(SelectionInfo::Count(1)),
            Some("1 selected".into())
        );
        assert_eq!(format_selection_info(SelectionInfo::Count(0)), None);
    }

    #[test]
    fn big_counts_are_written_with_a_thousands_separator() {
        assert_eq!(group_digits(999), "999");
        assert_eq!(group_digits(5_000), "5,000");
        assert_eq!(group_digits(1_234_567), "1,234,567");
        assert_eq!(
            format_selection_info(SelectionInfo::Count(50_000)),
            Some("50,000 selected".into())
        );
        assert_eq!(multi_placeholder_title(5_000), "5,000 messages selected");
        assert_eq!(
            format_selection(5_000, 50_000),
            Some("5,000 of 50,000".into())
        );
        let stats = FolderStats {
            total: 50_000,
            unread: 1_200,
            starred: 3,
        };
        assert_eq!(
            format_stats(stats),
            "50,000 messages · 1,200 unread · 3 starred"
        );
    }

    #[test]
    fn format_sync_activity_tooltip_includes_email_and_status() {
        assert_eq!(
            format_sync_activity_tooltip(Some("ada@example.com"), Some("IDLE")),
            "ada@example.com — Up to date. Activity log"
        );
        assert_eq!(
            format_sync_activity_tooltip(None, Some("IDLE")),
            "Activity log"
        );
        assert_eq!(
            format_sync_activity_tooltip(Some(""), Some("IDLE")),
            "Activity log"
        );
    }

    #[test]
    fn format_last_sync_uses_relative_buckets() {
        let now = Utc.with_ymd_and_hms(2026, 8, 15, 12, 0, 0).unwrap();
        assert_eq!(
            format_last_sync(now - chrono::Duration::seconds(10), now),
            "Last sync just now"
        );
        assert_eq!(
            format_last_sync(now - chrono::Duration::minutes(12), now),
            "Last sync 12m ago"
        );
        assert_eq!(
            format_last_sync(now - chrono::Duration::hours(3), now),
            "Last sync 3h ago"
        );
        assert_eq!(
            format_last_sync(now - chrono::Duration::days(2), now),
            "Last sync 2d ago"
        );
    }
}
