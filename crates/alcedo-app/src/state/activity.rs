//! The activity log in the app: what gets written to it, and the dialog that
//! shows it. The rules (kinds, limit, filter, text) are
//! `crate::activity_log`; this keeps the session's entries next to the screen
//! and turns them into what the front end draws.
//!
//! Entries are written by [`AppState::record_activity`] only. A delete or a
//! move writes its line through the journal in `removals`, drained once per
//! event or intent by [`flush`], so no path that ends one can forget it.

use std::collections::HashMap;

use alcedo_core::{Account, AccountId};
use alcedo_i18n::tr;
use chrono::{DateTime, FixedOffset, TimeZone};

use super::asking::{self, Ask};
use super::{AppState, Effect, Outcome, notices};
use crate::activity_log::{
    ActivityEntry, ActivityLog, ActivityOutcome, KIND_ACCOUNT, KIND_ALL, KIND_CONTACTS,
    KIND_FAILURE, KIND_MAIL, KIND_SYNC, account_debug, clamp_filter, clamp_limit,
    format_activity_export, format_activity_time, format_row_title, is_settled_status,
    matches_filter, should_log_status, suggested_activity_filename,
};
use crate::contract::{
    ActivityDto, ActivityFilterDto, ActivityPlaceholderDto, LogCategory, LogEntryDto, LogOutcome,
    PatchKind,
};
use crate::extension_rules::{
    ACTIVITY_DETAIL_MAX_BYTES, ACTIVITY_ROWS_PER_OUTCOME_MAX, ACTIVITY_TITLE_MAX_BYTES,
    ExtActivity, ExtActivityKind, cut_to_bytes,
};
use crate::status_text::format_sync_status;

/// How many (extension, account) pairs the log remembers a repeat key for. At
/// the limit the memory is emptied: the worst case is one row written twice.
const REPEAT_KEYS_MAX: usize = 256;

#[derive(Debug, Default)]
pub(super) struct Activity {
    log: ActivityLog,
    /// Whether the dialog is on screen.
    open: bool,
    /// The log or the filter changed since the dialog was last sent.
    changed: bool,
    /// How many entries have ever been added; the newest is number `added`.
    added: u32,
    /// The last status each account sent, so a repeat is not written again.
    last_status: HashMap<AccountId, String>,
    /// The key of the last row each extension wrote for an account name, so a
    /// repeat is not written again ([`ExtActivity::repeat_key`]).
    extension_keys: HashMap<(&'static str, String), String>,
}

impl AppState {
    /// Add a line to the log, stamped with the time of the call being handled.
    pub(super) fn record_activity(
        &mut self,
        category: u32,
        outcome: ActivityOutcome,
        title: impl Into<String>,
        account: &str,
        debug: String,
    ) {
        self.record_activity_detail(category, outcome, title, String::new(), account, debug);
    }

    /// [`Self::record_activity`] with a detail line under the title.
    pub(super) fn record_activity_detail(
        &mut self,
        category: u32,
        outcome: ActivityOutcome,
        title: impl Into<String>,
        detail: String,
        account: &str,
        debug: String,
    ) {
        let mut entry = ActivityEntry::new(self.utc_now(), category, outcome, title, detail);
        entry.account = account.to_string();
        entry.debug = debug;
        let limit = clamp_limit(i32::from(self.settings.activity_log_limit)) as usize;
        self.activity.log.push(entry, limit);
        self.activity.added = self.activity.added.wrapping_add(1);
        self.activity.changed = true;
    }

    /// A line about something that happened to mail, with no account.
    pub(super) fn record_mail(&mut self, title: String) {
        self.record_activity(
            KIND_MAIL,
            ActivityOutcome::Success,
            title,
            "",
            String::new(),
        );
    }

    /// An account's new status, as GNOME's `record_account_status`: each
    /// change once, the sign-in notice never.
    pub(super) fn record_account_status(&mut self, account: AccountId, raw: &str) {
        let previous = self.activity.last_status.insert(account, raw.to_string());
        if !should_log_status(previous.as_deref(), raw) {
            return;
        }
        let known = self.accounts.iter().find(|a| a.id == account);
        let email = known.map_or_else(|| tr!("Account"), |a| a.email.clone());
        let debug = debug_lines(known, raw);
        let outcome = if is_settled_status(raw) {
            ActivityOutcome::Success
        } else {
            ActivityOutcome::Info
        };
        self.record_activity(
            KIND_SYNC,
            outcome,
            format_sync_status(Some(raw)),
            &email,
            debug,
        );
    }

    /// Something the engine said went wrong, or an account lost its sign-in.
    pub(super) fn record_sync_failure(
        &mut self,
        account: Option<AccountId>,
        title: &str,
        raw: &str,
    ) {
        let known = account.and_then(|id| self.accounts.iter().find(|a| a.id == id));
        let email = known.map(|a| a.email.clone()).unwrap_or_default();
        let debug = debug_lines(known, raw);
        self.record_activity(KIND_SYNC, ActivityOutcome::Failure, title, &email, debug);
    }

    /// A row an extension wrote. Every text is redacted first and cut after:
    /// cut first, a cut inside an address could leave a password with no `@`
    /// after it for the redaction to find.
    fn record_extension_row(&mut self, extension: &'static str, row: ExtActivity) {
        let ExtActivity {
            kind,
            outcome,
            account,
            title,
            detail,
            debug,
            repeat_key,
        } = row;
        let shown =
            |text: &str, max: usize| cut_to_bytes(&alcedo_core::redact_url_userinfo(text), max);
        let account = shown(&account, ACTIVITY_TITLE_MAX_BYTES);
        if let Some(key) = repeat_key {
            let key = cut_to_bytes(&key, ACTIVITY_TITLE_MAX_BYTES);
            let keys = &mut self.activity.extension_keys;
            if keys.len() >= REPEAT_KEYS_MAX && !keys.contains_key(&(extension, account.clone())) {
                keys.clear();
            }
            let previous = keys.insert((extension, account.clone()), key.clone());
            if previous.as_deref() == Some(key.as_str()) {
                return;
            }
        }
        let category = match kind {
            ExtActivityKind::Sync => KIND_SYNC,
            ExtActivityKind::Account => KIND_ACCOUNT,
        };
        self.record_activity_detail(
            category,
            outcome,
            shown(&title, ACTIVITY_TITLE_MAX_BYTES),
            shown(&detail, ACTIVITY_DETAIL_MAX_BYTES),
            &account,
            shown(&debug, ACTIVITY_DETAIL_MAX_BYTES),
        );
    }

    fn activity_filter(&self) -> u32 {
        clamp_filter(self.settings.activity_log_filter) as u32
    }

    /// The dialog as it is now; `None` while it is closed.
    pub(super) fn activity_dto(&self) -> Option<ActivityDto> {
        if !self.activity.open {
            return None;
        }
        let mask = self.activity_filter();
        let zone = self.zone;
        let shown: Vec<_> = self
            .activity
            .log
            .iter()
            .enumerate()
            .filter(|(_, entry)| matches_filter(entry.kind, mask))
            .map(|(index, entry)| log_entry_dto(self.activity.added, index, entry, &zone))
            .collect();
        let has_entries = !self.activity.log.is_empty();
        let placeholder = match (shown.is_empty(), has_entries) {
            (false, _) => None,
            (true, false) => Some(ActivityPlaceholderDto {
                title: tr!("No activity yet"),
                text: tr!("Actions you take in Alcedo show up here."),
            }),
            (true, true) => Some(ActivityPlaceholderDto {
                title: tr!("No matching activity"),
                text: tr!("Turn on a filter to see those entries."),
            }),
        };
        Some(ActivityDto {
            title: tr!("Activity"),
            close_label: tr!("Close"),
            clear_label: tr!("Clear"),
            clear_tip: tr!("Clear activity log"),
            copy_label: tr!("Copy"),
            copy_tip: tr!("Copy activity log"),
            save_label: tr!("Save…"),
            save_tip: tr!("Save activity log to a file"),
            filters_label: tr!("Activity filters"),
            list_label: tr!("Activity entries"),
            filters: filter_dtos(mask),
            entries: shown,
            placeholder,
            has_entries,
        })
    }

    /// The whole log as the plain text Copy and Save give, whatever the
    /// filter shows, as GNOME does.
    fn export_text(&self) -> String {
        let exported_at = self.exported_at();
        format_activity_export(self.activity.log.iter(), exported_at)
    }

    fn exported_at(&self) -> DateTime<FixedOffset> {
        self.zone.from_utc_datetime(&self.utc_now().naive_utc())
    }
}

/// Write the rows an extension asked for, as the app's own rows are written.
/// Rows past [`ACTIVITY_ROWS_PER_OUTCOME_MAX`] are dropped, with a log line
/// that holds no text of theirs.
pub(super) fn record_extension_rows(
    state: &mut AppState,
    extension: &'static str,
    rows: Vec<ExtActivity>,
) {
    if rows.len() > ACTIVITY_ROWS_PER_OUTCOME_MAX {
        tracing::warn!(
            extension,
            rows = rows.len(),
            "extension activity rows dropped"
        );
    }
    for row in rows.into_iter().take(ACTIVITY_ROWS_PER_OUTCOME_MAX) {
        state.record_extension_row(extension, row);
    }
}

fn debug_lines(account: Option<&Account>, raw: &str) -> String {
    match account {
        Some(account) => account_debug(account, raw),
        None => format!("status: {}", alcedo_core::redact_url_userinfo(raw)),
    }
}

fn filter_dtos(mask: u32) -> Vec<ActivityFilterDto> {
    [
        (KIND_MAIL, tr!("Mail")),
        (KIND_SYNC, tr!("Sync")),
        (KIND_ACCOUNT, tr!("Accounts")),
        (KIND_CONTACTS, tr!("Contacts")),
        (KIND_FAILURE, tr!("Failures")),
    ]
    .into_iter()
    .map(|(kind, label)| ActivityFilterDto {
        kind,
        label,
        on: mask & kind != 0,
    })
    .collect()
}

fn log_entry_dto(
    added: u32,
    index: usize,
    entry: &ActivityEntry,
    zone: &FixedOffset,
) -> LogEntryDto {
    LogEntryDto {
        id: added.wrapping_sub(index as u32),
        title: format_row_title(&entry.account, &entry.title),
        detail: entry.detail.clone(),
        debug: entry.debug.clone(),
        time: format_activity_time(entry.at, zone),
        outcome: match entry.outcome {
            ActivityOutcome::Info => LogOutcome::Info,
            ActivityOutcome::Success => LogOutcome::Success,
            ActivityOutcome::Failure => LogOutcome::Failure,
        },
        category: category_of(entry.kind),
    }
}

fn category_of(kind: u32) -> LogCategory {
    match crate::activity_log::category_label(kind) {
        "mail" => LogCategory::Mail,
        "sync" => LogCategory::Sync,
        "account" => LogCategory::Account,
        "contacts" => LogCategory::Contacts,
        _ => LogCategory::Other,
    }
}

fn dialog_patch(state: &AppState) -> PatchKind {
    PatchKind::Activity {
        activity: state.activity_dto(),
    }
}

/// End of every event and intent: write what the journal holds, and redraw the
/// dialog if it is open and the log or the filter changed.
pub(super) fn flush(state: &mut AppState, out: &mut Outcome) {
    for title in state.removals.take_journal() {
        state.record_mail(title);
    }
    if std::mem::take(&mut state.activity.changed) && state.activity.open {
        out.patch(dialog_patch(state));
    }
}

pub(super) fn open(state: &mut AppState, out: &mut Outcome) {
    state.activity.open = true;
    out.patch(dialog_patch(state));
}

pub(super) fn close(state: &mut AppState, out: &mut Outcome) {
    if std::mem::take(&mut state.activity.open) {
        out.patch(dialog_patch(state));
    }
}

/// The most entries the log keeps changed: a lower limit drops the oldest at
/// once, as in GNOME.
pub(super) fn limit_changed(state: &mut AppState) {
    let limit = clamp_limit(i32::from(state.settings.activity_log_limit)) as usize;
    state.activity.log.trim_to(limit);
    state.activity.changed = true;
}

/// Show or hide one kind. A kind that is not one of the filter's bits does
/// nothing.
pub(super) fn set_filter(state: &mut AppState, kind: u32, on: bool, out: &mut Outcome) {
    if kind & KIND_ALL != kind || kind.count_ones() != 1 {
        return;
    }
    let mask = clamp_filter(state.settings.activity_log_filter);
    let bit = kind as i32;
    let new_mask = if on { mask | bit } else { mask & !bit };
    if new_mask == mask {
        return;
    }
    state.settings.activity_log_filter = new_mask;
    state.activity.changed = true;
    super::settings::save(state, out);
}

/// The Clear button: asks first, as GNOME does.
pub(super) fn ask_to_clear(state: &mut AppState, out: &mut Outcome) {
    if !state.activity.log.is_empty() {
        asking::ask(state, Ask::ClearActivity, out);
    }
}

pub(super) fn clear(state: &mut AppState) {
    state.activity.log.clear();
    state.activity.last_status.clear();
    state.activity.extension_keys.clear();
    state.activity.changed = true;
}

pub(super) fn copy(state: &mut AppState, out: &mut Outcome) {
    if state.activity.log.is_empty() {
        return;
    }
    out.effects.push(Effect::CopyText {
        text: state.export_text(),
    });
    notices::say(state, tr!("Activity log copied"), out);
}

pub(super) fn save(state: &AppState, out: &mut Outcome) {
    if state.activity.log.is_empty() {
        return;
    }
    out.effects.push(Effect::SaveTextFile {
        file_name: suggested_activity_filename(state.exported_at()),
        text: state.export_text(),
    });
}

/// How the save dialog ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    Saved,
    Failed,
    /// The person closed the dialog without choosing a file.
    Cancelled,
}

impl AppState {
    /// The answer to [`Effect::SaveTextFile`].
    pub fn text_file_saved(&mut self, outcome: SaveOutcome) -> Outcome {
        let mut out = Outcome::default();
        match outcome {
            SaveOutcome::Saved => notices::say(self, tr!("Activity log saved"), &mut out),
            SaveOutcome::Failed => notices::say(self, tr!("Could not save activity log"), &mut out),
            SaveOutcome::Cancelled => {}
        }
        out
    }
}
