//! The activity log's rules, shared by every front end: what an entry is, how
//! the newest-first list is trimmed, which entries a filter shows, and the
//! text of a row, an export and its file name.
//!
//! Pure: no clock and no settings. Callers pass the time, the limit and the
//! filter. Moved from the GNOME window (`alcedo-ui/src/activity_log.rs`), which
//! keeps its dialog and its public names.

use std::collections::VecDeque;

use alcedo_core::{Account, AuthMethod, redact_url_userinfo};
use chrono::{DateTime, TimeZone, Utc};

pub const KIND_MAIL: u32 = 1 << 0;
pub const KIND_SYNC: u32 = 1 << 1;
pub const KIND_ACCOUNT: u32 = 1 << 2;
// Bit 3 is unused; saved filter masks from earlier builds may still set it.
pub const KIND_CONTACTS: u32 = 1 << 4;
pub const KIND_FAILURE: u32 = 1 << 5;
pub const KIND_ALL: u32 = KIND_MAIL | KIND_SYNC | KIND_ACCOUNT | KIND_CONTACTS | KIND_FAILURE;

pub const LIMIT_MIN: i32 = 50;
pub const LIMIT_DEFAULT: i32 = 200;
pub const LIMIT_MAX: i32 = 2000;

/// The most entries the log keeps, from the saved setting.
pub fn clamp_limit(limit: i32) -> i32 {
    limit.clamp(LIMIT_MIN, LIMIT_MAX)
}

/// Every bit a saved filter may hold: the five kinds and the unused bit 3,
/// which GNOME's default (63) has set.
pub const FILTER_MASK_ALL: i32 = 0x3F;

/// The kinds shown, from the saved setting; unknown bits are dropped.
pub fn clamp_filter(mask: i32) -> i32 {
    mask & FILTER_MASK_ALL
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityOutcome {
    Info,
    Success,
    Failure,
}

#[derive(Clone, Debug)]
pub struct ActivityEntry {
    pub at: DateTime<Utc>,
    pub kind: u32,
    pub outcome: ActivityOutcome,
    pub title: String,
    pub detail: String,
    pub account: String,
    pub debug: String,
}

impl ActivityEntry {
    /// A failure also carries [`KIND_FAILURE`], so the Failures filter finds it
    /// whatever its category.
    pub fn new(
        at: DateTime<Utc>,
        category: u32,
        outcome: ActivityOutcome,
        title: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        let failure_bit = if outcome == ActivityOutcome::Failure {
            KIND_FAILURE
        } else {
            0
        };
        Self {
            at,
            kind: category | failure_bit,
            outcome,
            title: title.into(),
            detail: detail.into(),
            account: String::new(),
            debug: String::new(),
        }
    }
}

/// The entries of one session, newest first.
#[derive(Clone, Debug, Default)]
pub struct ActivityLog {
    entries: VecDeque<ActivityEntry>,
}

impl ActivityLog {
    /// Add `entry` in front and drop the oldest beyond `limit`.
    pub fn push(&mut self, entry: ActivityEntry, limit: usize) {
        self.entries.push_front(entry);
        self.trim_to(limit);
    }

    pub fn trim_to(&mut self, limit: usize) {
        self.entries.truncate(limit);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Newest first.
    pub fn iter(&self) -> impl Iterator<Item = &ActivityEntry> {
        self.entries.iter()
    }

    pub fn snapshot(&self) -> Vec<ActivityEntry> {
        self.entries.iter().cloned().collect()
    }

    pub fn last_sync_title(&self) -> Option<String> {
        self.entries
            .iter()
            .find(|entry| entry.kind & KIND_SYNC != 0)
            .map(|entry| entry.title.clone())
    }
}

pub fn matches_filter(kind: u32, mask: u32) -> bool {
    kind & mask != 0
}

/// The row's title: the account first, unless the title already names it.
pub fn format_row_title(account: &str, title: &str) -> String {
    if account.is_empty() || title.contains(account) {
        title.to_string()
    } else {
        format!("{account} · {title}")
    }
}

/// The fixed word for an account's sign-in method, in a log's debug lines.
pub fn auth_label(auth: &AuthMethod) -> &'static str {
    match auth {
        AuthMethod::Password => "password",
        AuthMethod::OAuth2 { .. } => "oauth",
    }
}

/// The lines shown under an expanded row: servers, sign-in method and the
/// status the engine sent, with any password in an address removed.
pub fn format_account_debug(
    imap_host: &str,
    imap_port: u16,
    smtp_host: &str,
    smtp_port: u16,
    auth_label: &str,
    raw: &str,
) -> String {
    let mut lines = Vec::new();
    if !imap_host.is_empty() {
        let host = server_host(imap_host).unwrap_or_else(|| imap_host.to_string());
        lines.push(format!("imap: {host}:{imap_port}"));
    }
    if !smtp_host.is_empty() {
        let host = server_host(smtp_host).unwrap_or_else(|| smtp_host.to_string());
        lines.push(format!("smtp: {host}:{smtp_port}"));
    }
    if !auth_label.is_empty() {
        lines.push(format!("auth: {auth_label}"));
    }
    if !raw.is_empty() {
        lines.push(format!("status: {}", redact_url_userinfo(raw)));
    }
    lines.join("\n")
}

/// [`format_account_debug`] for an account of the engine.
pub fn account_debug(account: &Account, raw: &str) -> String {
    format_account_debug(
        &account.imap_host,
        account.imap_port,
        &account.smtp_host,
        account.smtp_port,
        auth_label(&account.auth),
        raw,
    )
}

pub fn server_host(url: &str) -> Option<String> {
    let after_scheme = url.split("://").nth(1).unwrap_or(url);
    let host_part = after_scheme.rsplit('@').next().unwrap_or(after_scheme);
    let host = host_part.split('/').next().unwrap_or(host_part);
    let host = host.split(':').next().unwrap_or(host);
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

/// Whether an account's new raw status is worth a line: not the sign-in
/// notice (it has its own), and not the same status again.
pub fn should_log_status(previous: Option<&str>, raw: &str) -> bool {
    if raw.eq_ignore_ascii_case("Sign-in required") {
        return false;
    }
    previous != Some(raw)
}

/// Whether a raw status means the account has finished syncing.
pub fn is_settled_status(raw: &str) -> bool {
    let raw = raw.trim();
    raw.eq_ignore_ascii_case("IDLE") || raw.eq_ignore_ascii_case("Polling")
}

pub fn format_send_detail(
    from: Option<&str>,
    to: &[String],
    cc: &[String],
    bcc: &[String],
    subject: &str,
    error: Option<&str>,
) -> String {
    let mut parts = Vec::new();
    if let Some(from) = from.filter(|value| !value.is_empty()) {
        parts.push(format!("From {from}"));
    }
    if !to.is_empty() {
        parts.push(format!("To {}", join_addrs(to)));
    }
    if !cc.is_empty() {
        parts.push(format!("Cc {}", join_addrs(cc)));
    }
    if !bcc.is_empty() {
        parts.push(format!("Bcc {}", join_addrs(bcc)));
    }
    let trimmed = subject.trim();
    let subject_text = if trimmed.is_empty() {
        alcedo_core::NO_SUBJECT
    } else {
        trimmed
    };
    parts.push(subject_text.to_string());
    let mut detail = parts.join(" · ");
    if let Some(error) = error.filter(|value| !value.is_empty()) {
        detail.push_str(&format!(" · {error}"));
    }
    detail
}

/// The time of day an entry happened, in the reader's time zone.
pub fn format_activity_time<Tz: TimeZone>(at: DateTime<Utc>, zone: &Tz) -> String {
    at.with_timezone(zone)
        .naive_local()
        .format("%H:%M:%S")
        .to_string()
}

pub fn outcome_label(outcome: ActivityOutcome) -> &'static str {
    match outcome {
        ActivityOutcome::Info => "info",
        ActivityOutcome::Success => "success",
        ActivityOutcome::Failure => "failure",
    }
}

pub fn category_label(kind: u32) -> &'static str {
    if kind & KIND_MAIL != 0 {
        "mail"
    } else if kind & KIND_SYNC != 0 {
        "sync"
    } else if kind & KIND_ACCOUNT != 0 {
        "account"
    } else if kind & KIND_CONTACTS != 0 {
        "contacts"
    } else {
        "other"
    }
}

/// The plain-text copy of the log, in the time zone of `exported_at`.
pub fn format_activity_export<'a, Tz: TimeZone>(
    entries: impl IntoIterator<Item = &'a ActivityEntry>,
    exported_at: DateTime<Tz>,
) -> String {
    let entries: Vec<&ActivityEntry> = entries.into_iter().collect();
    let zone = exported_at.timezone();
    let mut out = String::new();
    out.push_str("Alcedo activity log\n");
    out.push_str(&format!(
        "Exported: {}\n",
        exported_at.naive_local().format("%Y-%m-%d %H:%M:%S")
    ));
    out.push_str(&format!("Entries: {} (newest first)", entries.len()));

    if entries.is_empty() {
        return out;
    }

    out.push('\n');

    for (index, entry) in entries.iter().enumerate() {
        let local_time = entry
            .at
            .with_timezone(&zone)
            .naive_local()
            .format("%Y-%m-%d %H:%M:%S");
        let account_one_line = entry.account.replace(['\t', '\n', '\r'], " ");
        let title_one_line = entry.title.replace(['\t', '\n', '\r'], " ");
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\n",
            local_time,
            outcome_label(entry.outcome),
            category_label(entry.kind),
            account_one_line,
            title_one_line
        ));
        if !entry.detail.is_empty() {
            out.push_str(&entry.detail);
            out.push('\n');
        }
        if !entry.debug.is_empty() {
            out.push_str(&entry.debug);
            out.push('\n');
        }
        if index + 1 < entries.len() {
            out.push('\n');
        }
    }

    out
}

pub fn suggested_activity_filename<Tz: TimeZone>(exported_at: DateTime<Tz>) -> String {
    exported_at
        .naive_local()
        .format("alcedo-activity-%Y%m%d-%H%M%S.txt")
        .to_string()
}

fn join_addrs(addrs: &[String]) -> String {
    match addrs.len() {
        0 => String::new(),
        n if n <= 4 => addrs.join(", "),
        n => {
            let more = n - 3;
            format!("{}, and {more} more", addrs[..3].join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{FixedOffset, TimeZone};

    fn entry(kind: u32, outcome: ActivityOutcome, title: &str) -> ActivityEntry {
        ActivityEntry::new(
            Utc.with_ymd_and_hms(2026, 9, 23, 15, 0, 0).unwrap(),
            kind,
            outcome,
            title,
            "",
        )
    }

    #[test]
    fn kind_all_is_every_known_bit_but_the_unused_one() {
        assert_eq!(KIND_ALL, 55);
    }

    #[test]
    fn matches_filter_bits() {
        let kind = KIND_MAIL | KIND_FAILURE;
        assert!(matches_filter(kind, KIND_MAIL));
        assert!(matches_filter(kind, KIND_FAILURE));
        assert!(!matches_filter(kind, KIND_CONTACTS));
    }

    #[test]
    fn entry_failure_sets_failure_bit() {
        let failure = entry(KIND_MAIL, ActivityOutcome::Failure, "Send failed");
        assert_eq!(failure.kind, KIND_MAIL | KIND_FAILURE);
        let success = entry(KIND_MAIL, ActivityOutcome::Success, "Message sent");
        assert_eq!(success.kind, KIND_MAIL);
    }

    #[test]
    fn the_log_keeps_the_newest_entries_when_full() {
        let mut log = ActivityLog::default();
        for title in ["one", "two", "three"] {
            log.push(entry(KIND_MAIL, ActivityOutcome::Info, title), 2);
        }
        let titles: Vec<_> = log.iter().map(|entry| entry.title.as_str()).collect();
        assert_eq!(titles, ["three", "two"]);
    }

    #[test]
    fn lowering_the_limit_drops_the_oldest_at_once() {
        let mut log = ActivityLog::default();
        for title in ["one", "two", "three"] {
            log.push(entry(KIND_MAIL, ActivityOutcome::Info, title), 10);
        }
        log.trim_to(1);
        assert_eq!(log.snapshot().len(), 1);
        assert_eq!(log.snapshot()[0].title, "three");
    }

    #[test]
    fn clearing_leaves_an_empty_log() {
        let mut log = ActivityLog::default();
        log.push(entry(KIND_MAIL, ActivityOutcome::Info, "one"), 10);
        log.clear();
        assert!(log.is_empty());
    }

    #[test]
    fn the_saved_limit_and_filter_are_kept_in_range() {
        assert_eq!(clamp_limit(49), 50);
        assert_eq!(clamp_limit(2000), 2000);
        assert_eq!(clamp_limit(2001), 2000);
        assert_eq!(clamp_filter(63), 63);
        assert_eq!(clamp_filter(0), 0);
        assert_eq!(clamp_filter(64), 0);
        assert_eq!(clamp_filter(64 | 1), 1);
    }

    #[test]
    fn last_sync_title_is_the_newest_sync_entry() {
        let mut log = ActivityLog::default();
        log.push(entry(KIND_SYNC, ActivityOutcome::Info, "Connecting…"), 10);
        log.push(entry(KIND_SYNC, ActivityOutcome::Success, "Up to date"), 10);
        log.push(entry(KIND_MAIL, ActivityOutcome::Success, "Moved"), 10);
        assert_eq!(log.last_sync_title().as_deref(), Some("Up to date"));
    }

    #[test]
    fn format_send_detail_recipients_and_subject() {
        let detail = format_send_detail(
            Some("me@example.com"),
            &["a@x.com".into(), "b@x.com".into()],
            &[],
            &[],
            "Hello",
            None,
        );
        assert!(detail.contains("From me@example.com"));
        assert!(detail.contains("To a@x.com, b@x.com"));
        assert!(detail.contains("Hello"));
    }

    #[test]
    fn format_send_detail_many_to() {
        let to: Vec<_> = (0..5).map(|i| format!("u{i}@x.com")).collect();
        let detail = format_send_detail(None, &to, &[], &[], "Subj", None);
        assert!(detail.contains("and 2 more"));
    }

    #[test]
    fn format_send_detail_empty_subject() {
        let detail = format_send_detail(None, &["a@x.com".into()], &[], &[], "  ", None);
        assert!(detail.contains(alcedo_core::NO_SUBJECT));
    }

    #[test]
    fn format_send_detail_error_suffix() {
        let detail = format_send_detail(None, &[], &[], &[], "Hi", Some("timeout"));
        assert!(detail.ends_with("timeout"));
    }

    #[test]
    fn format_send_detail_omits_empty_cc_bcc() {
        let detail = format_send_detail(None, &["a@x.com".into()], &[], &[], "Hi", None);
        assert!(!detail.contains("Cc"));
        assert!(!detail.contains("Bcc"));
    }

    #[test]
    fn the_time_of_an_entry_is_hours_minutes_seconds_in_the_given_zone() {
        let at = Utc.with_ymd_and_hms(2024, 6, 1, 12, 30, 45).unwrap();
        let zone = FixedOffset::east_opt(2 * 3600).unwrap();
        assert_eq!(format_activity_time(at, &zone), "14:30:45");
    }

    #[test]
    fn should_log_status_skips_sign_in_and_duplicates() {
        assert!(!should_log_status(None, "Sign-in required"));
        assert!(!should_log_status(Some("IDLE"), "IDLE"));
        assert!(should_log_status(Some("IDLE"), "Connecting…"));
        assert!(should_log_status(None, "IDLE"));
    }

    #[test]
    fn idle_and_polling_both_mean_settled() {
        assert!(is_settled_status("IDLE"));
        assert!(is_settled_status(" polling "));
        assert!(!is_settled_status("Connecting…"));
    }

    #[test]
    fn format_row_title_prefixes_and_avoids_double_prefix() {
        assert_eq!(
            format_row_title("ada@example.com", "Up to date"),
            "ada@example.com · Up to date"
        );
        assert_eq!(
            format_row_title("ada@example.com", "Could not sync ada@example.com: timeout"),
            "Could not sync ada@example.com: timeout"
        );
        assert_eq!(format_row_title("", "Up to date"), "Up to date");
    }

    #[test]
    fn format_account_debug_omits_empty_hosts_and_secrets() {
        let debug = format_account_debug(
            "user:secret@imap.example.com",
            993,
            "https://user:secret@smtp.example.com",
            587,
            "oauth",
            "IDLE",
        );
        assert!(debug.contains("imap: imap.example.com:993"));
        assert!(debug.contains("smtp: smtp.example.com:587"));
        assert!(debug.contains("auth: oauth"));
        assert!(debug.contains("status: IDLE"));
        assert!(!debug.contains("password"));
        assert!(!debug.contains("secret"));
        let sparse = format_account_debug("", 0, "", 0, "", "Connecting…");
        assert_eq!(sparse, "status: Connecting…");
    }

    #[test]
    fn a_password_inside_a_status_is_removed_from_the_debug_lines() {
        let debug = format_account_debug(
            "",
            0,
            "",
            0,
            "",
            "failed at imap://ada:hunter2@mail.example",
        );
        assert!(!debug.contains("hunter2"));
    }

    #[test]
    fn server_host_strips_userinfo_and_path() {
        assert_eq!(
            server_host("https://user:secret@cal.example/dav").as_deref(),
            Some("cal.example")
        );
        assert_eq!(
            server_host("cal.example:8443/path").as_deref(),
            Some("cal.example")
        );
    }

    #[test]
    fn format_activity_export_header_and_rows() {
        let zone = FixedOffset::west_opt(4 * 3600).unwrap();
        let exported_at = zone.with_ymd_and_hms(2026, 9, 23, 11, 27, 5).unwrap();
        let mut failure = entry(KIND_MAIL, ActivityOutcome::Failure, "Send failed");
        failure.detail = "From me@example.com · To a@x.com · timeout".into();
        failure.at = Utc.with_ymd_and_hms(2026, 9, 23, 15, 26, 41).unwrap();
        failure.account = "me@example.com".to_string();
        assert_eq!(category_label(failure.kind), "mail");

        let mut success = entry(KIND_SYNC, ActivityOutcome::Success, "Up to date");
        success.at = Utc.with_ymd_and_hms(2026, 9, 23, 15, 25, 2).unwrap();
        success.account = "ada@example.com".to_string();
        success.debug = format_account_debug(
            "imap.example.com",
            993,
            "smtp.example.com",
            587,
            "oauth",
            "IDLE",
        );

        let text = format_activity_export([&failure, &success], exported_at);
        assert!(text.starts_with(
            "Alcedo activity log\nExported: 2026-09-23 11:27:05\nEntries: 2 (newest first)\n"
        ));
        assert!(text.contains(
            "2026-09-23 11:26:41\tfailure\tmail\tme@example.com\tSend failed\nFrom me@example.com · To a@x.com · timeout\n\n"
        ));
        assert!(text.contains(
            "2026-09-23 11:25:02\tsuccess\tsync\tada@example.com\tUp to date\nimap: imap.example.com:993\nsmtp: smtp.example.com:587\nauth: oauth\nstatus: IDLE\n"
        ));
        assert!(!text.contains("status: IDLE\n\n"));
    }

    #[test]
    fn format_activity_export_empty() {
        let exported_at = Utc.with_ymd_and_hms(2026, 9, 23, 11, 27, 5).unwrap();
        let text = format_activity_export([], exported_at);
        assert_eq!(
            text,
            "Alcedo activity log\nExported: 2026-09-23 11:27:05\nEntries: 0 (newest first)"
        );
    }

    #[test]
    fn format_activity_export_title_one_line() {
        let exported_at = Utc.with_ymd_and_hms(2026, 9, 23, 11, 27, 5).unwrap();
        let entry = entry(KIND_MAIL, ActivityOutcome::Info, "a\tb\nc");
        let text = format_activity_export([&entry], exported_at);
        assert!(text.contains("\t\ta b c\n"));
    }

    #[test]
    fn suggested_activity_filename_shape() {
        let exported_at = Utc.with_ymd_and_hms(2026, 9, 23, 11, 27, 5).unwrap();
        assert_eq!(
            suggested_activity_filename(exported_at),
            "alcedo-activity-20260923-112705.txt"
        );
    }
}
