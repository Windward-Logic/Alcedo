//! Rules for new-mail notifications: when to demand attention, which messages
//! are new, and the text a notification shows. Showing them stays in `alcedo-ui`.

use std::collections::HashSet;

use alcedo_core::{Envelope, FolderId, MessageId};
use alcedo_i18n::{trf, trs};

/// How unread count changes should affect shell indicators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnreadAttention {
    SilentUpdate,
    DemandAttention,
    Clear,
}

pub fn classify_unread_attention(
    previous: Option<u32>,
    current: u32,
    attending: bool,
) -> UnreadAttention {
    match previous {
        None => UnreadAttention::SilentUpdate,
        Some(prev) if current == 0 && prev > 0 => UnreadAttention::Clear,
        Some(prev) if current > prev && !attending => UnreadAttention::DemandAttention,
        _ => UnreadAttention::SilentUpdate,
    }
}

pub fn newest_new_unseen<'a>(
    known: &HashSet<MessageId>,
    incoming: &'a [Envelope],
) -> Option<&'a Envelope> {
    incoming
        .iter()
        .filter(|env| !known.contains(&env.id) && !env.seen)
        .max_by(|a, b| a.date.cmp(&b.date).then_with(|| a.id.0.cmp(&b.id.0)))
}

/// Record inbox envelope ids and return newly seen-unseen messages to notify for.
///
/// While a folder is not yet ready, ids are baselined without notifying. The
/// folder is marked ready only when `complete_folder` is true (a full folder
/// sync). Unified-inbox subsets may omit older messages and must not mark ready.
pub fn observe_inbox_batch<'a>(
    known: &mut HashSet<MessageId>,
    ready_folders: &mut HashSet<FolderId>,
    folder: FolderId,
    incoming: &'a [Envelope],
    complete_folder: bool,
) -> Vec<&'a Envelope> {
    if !ready_folders.contains(&folder) {
        for env in incoming {
            known.insert(env.id);
        }
        if complete_folder {
            ready_folders.insert(folder);
        }
        return Vec::new();
    }
    let mut new_unseen: Vec<&Envelope> = incoming
        .iter()
        .filter(|env| !known.contains(&env.id) && !env.seen)
        .collect();
    new_unseen.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.id.0.cmp(&b.id.0)));
    for env in incoming {
        known.insert(env.id);
    }
    new_unseen
}

pub fn mail_notification_id(id: MessageId) -> String {
    format!("new-mail-{}", id.0)
}

pub fn notification_title(envelope: &Envelope) -> String {
    envelope
        .from
        .first()
        .map(|addr| addr.display_name())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "New mail".to_string())
}

pub fn notification_subject_body(envelope: &Envelope) -> String {
    let subject = envelope.display_subject();
    let trimmed = subject.trim();
    if trimmed.is_empty() {
        alcedo_core::NO_SUBJECT.to_string()
    } else {
        subject
    }
}

pub fn notification_otp_code(subject: &str, snippet: &str) -> Option<String> {
    alcedo_html::extract_verification_code(subject, snippet, None).map(|v| v.code)
}

pub fn notification_body(envelope: &Envelope, otp: Option<&str>) -> String {
    match otp {
        Some(code) => trf!(
            "Verification code\n{code}",
            code = alcedo_html::format_code_display(code)
        ),
        None => notification_subject_body(envelope),
    }
}

pub fn notification_copy_label() -> &'static str {
    trs!("Copy")
}

pub fn notification_mark_read_label() -> &'static str {
    trs!("Mark as read")
}

pub fn notification_delete_label() -> &'static str {
    trs!("Delete")
}

#[cfg(test)]
mod tests {
    use alcedo_core::{AccountId, Address, ThreadId};
    use chrono::{TimeZone, Utc};
    use uuid::Uuid;

    use super::*;

    fn sample_envelope(
        id: i64,
        seen: bool,
        date: chrono::DateTime<Utc>,
        from: Vec<Address>,
        subject: &str,
    ) -> Envelope {
        Envelope {
            id: MessageId(id),
            account_id: AccountId(Uuid::from_u128(1)),
            folder_id: FolderId(1),
            uid: 1,
            thread_id: ThreadId(Uuid::from_u128(2)),
            date,
            subject: subject.to_string(),
            from,
            to: vec![],
            cc: vec![],
            reply_to: Vec::new(),
            sender: Vec::new(),
            routing: None,
            snippet: String::new(),
            seen,
            flagged: false,
            answered: false,
            draft: false,
            has_attachments: false,
            deleted_at: None,
            account_accent: String::new(),
            account_avatar: String::new(),
            size_bytes: 0,
        }
    }

    #[test]
    fn classify_baseline_is_silent_update() {
        assert_eq!(
            classify_unread_attention(None, 7, false),
            UnreadAttention::SilentUpdate
        );
        assert_eq!(
            classify_unread_attention(None, 0, false),
            UnreadAttention::SilentUpdate
        );
    }

    #[test]
    fn classify_increase_while_not_attending_demands_attention() {
        assert_eq!(
            classify_unread_attention(Some(0), 1, false),
            UnreadAttention::DemandAttention
        );
    }

    #[test]
    fn classify_increase_while_attending_is_silent() {
        assert_eq!(
            classify_unread_attention(Some(2), 5, true),
            UnreadAttention::SilentUpdate
        );
    }

    #[test]
    fn classify_decrease_with_remaining_unread_is_silent() {
        assert_eq!(
            classify_unread_attention(Some(5), 3, false),
            UnreadAttention::SilentUpdate
        );
    }

    #[test]
    fn classify_unread_cleared() {
        assert_eq!(
            classify_unread_attention(Some(3), 0, false),
            UnreadAttention::Clear
        );
    }

    #[test]
    fn classify_zero_to_zero_is_silent() {
        assert_eq!(
            classify_unread_attention(Some(0), 0, false),
            UnreadAttention::SilentUpdate
        );
    }

    #[test]
    fn additional_account_baseline_must_pass_none_previous() {
        // Per-account UnreadCounts can raise unified unread from 5 to 8 at
        // startup. Callers must pass previous=None for a first-seen account.
        assert_eq!(
            classify_unread_attention(Some(5), 8, false),
            UnreadAttention::DemandAttention
        );
        assert_eq!(
            classify_unread_attention(None, 8, false),
            UnreadAttention::SilentUpdate
        );
    }

    #[test]
    fn observe_inbox_batch_partial_unified_does_not_mark_ready() {
        let folder = FolderId(1);
        let mut known = HashSet::new();
        let mut ready = HashSet::new();
        let early = Utc.with_ymd_and_hms(2026, 1, 1, 10, 0, 0).unwrap();
        let partial = [sample_envelope(1, false, early, vec![], "partial")];

        assert!(observe_inbox_batch(&mut known, &mut ready, folder, &partial, false).is_empty());
        assert!(ready.is_empty());
        assert!(known.contains(&MessageId(1)));

        let older = sample_envelope(2, false, early, vec![], "older unseen");
        assert!(
            observe_inbox_batch(&mut known, &mut ready, folder, &[older], false).is_empty(),
            "still not ready without full folder sync"
        );
    }

    #[test]
    fn observe_inbox_batch_full_folder_sync_baselines_without_notify() {
        let folder = FolderId(1);
        let mut known = HashSet::from([MessageId(1)]);
        let mut ready = HashSet::new();
        let early = Utc.with_ymd_and_hms(2026, 1, 1, 10, 0, 0).unwrap();
        let late = Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap();
        let full = [
            sample_envelope(1, false, early, vec![], "known from unified"),
            sample_envelope(2, false, early, vec![], "older unseen"),
            sample_envelope(3, false, late, vec![], "another unseen"),
        ];

        assert!(observe_inbox_batch(&mut known, &mut ready, folder, &full, true).is_empty());
        assert!(ready.contains(&folder));
        assert!(known.contains(&MessageId(2)));
        assert!(known.contains(&MessageId(3)));
    }

    #[test]
    fn observe_inbox_batch_notifies_after_ready() {
        let folder = FolderId(1);
        let mut known = HashSet::from([MessageId(1), MessageId(2)]);
        let mut ready = HashSet::from([folder]);
        let late = Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap();
        let incoming = [
            sample_envelope(3, false, late, vec![], "arrived first"),
            sample_envelope(
                4,
                false,
                late + chrono::Duration::seconds(1),
                vec![],
                "arrived second",
            ),
            sample_envelope(
                5,
                false,
                late + chrono::Duration::seconds(2),
                vec![],
                "arrived third",
            ),
            sample_envelope(
                6,
                false,
                late + chrono::Duration::seconds(3),
                vec![],
                "arrived fourth",
            ),
        ];

        let notified = observe_inbox_batch(&mut known, &mut ready, folder, &incoming, true);
        assert_eq!(notified.len(), 4);
        assert_eq!(notified.last().unwrap().id, MessageId(6));
    }

    #[test]
    fn newest_new_unseen_ignores_known_and_seen() {
        let known = HashSet::from([MessageId(1)]);
        let early = Utc.with_ymd_and_hms(2026, 1, 1, 10, 0, 0).unwrap();
        let late = Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap();
        let incoming = [
            sample_envelope(1, false, early, vec![], "old known"),
            sample_envelope(2, true, late, vec![], "seen"),
            sample_envelope(3, false, early, vec![], "new early"),
            sample_envelope(4, false, late, vec![], "new late"),
        ];
        let newest = newest_new_unseen(&known, &incoming).expect("new unseen");
        assert_eq!(newest.id, MessageId(4));
    }

    #[test]
    fn newest_new_unseen_empty_when_none() {
        let known = HashSet::from([MessageId(1)]);
        let incoming = [sample_envelope(1, false, Utc::now(), vec![], "known")];
        assert!(newest_new_unseen(&known, &incoming).is_none());
        assert!(newest_new_unseen(&HashSet::new(), &[]).is_none());
    }

    #[test]
    fn notification_title_uses_display_name() {
        let envelope = sample_envelope(
            1,
            false,
            Utc::now(),
            vec![Address {
                name: Some("Alice".to_string()),
                email: "alice@example.com".to_string(),
            }],
            "Hi",
        );
        assert_eq!(notification_title(&envelope), "Alice");
    }

    #[test]
    fn notification_title_empty_from_is_new_mail() {
        let envelope = sample_envelope(1, false, Utc::now(), vec![], "Hi");
        assert_eq!(notification_title(&envelope), "New mail");
    }

    #[test]
    fn notification_subject_body_empty_is_no_subject() {
        let envelope = sample_envelope(1, false, Utc::now(), vec![], "   ");
        assert_eq!(
            notification_subject_body(&envelope),
            alcedo_core::NO_SUBJECT
        );
    }

    #[test]
    fn notification_subject_body_uses_subject() {
        let envelope = sample_envelope(1, false, Utc::now(), vec![], "Hello");
        assert_eq!(notification_subject_body(&envelope), "Hello");
    }

    #[test]
    fn notification_otp_code_extracts_from_subject_and_snippet() {
        let code = notification_otp_code("GitHub verification code", "Your code is 482193");
        assert_eq!(code.as_deref(), Some("482193"));
        let mut envelope =
            sample_envelope(1, false, Utc::now(), vec![], "GitHub verification code");
        envelope.snippet = "Your code is 482193".to_string();
        assert_eq!(
            notification_body(&envelope, code.as_deref()),
            "Verification code\n482 193"
        );
        assert_eq!(notification_copy_label(), "Copy");
        assert_eq!(notification_mark_read_label(), "Mark as read");
        assert_eq!(notification_delete_label(), "Delete");
    }

    #[test]
    fn notification_otp_code_none_for_ordinary_mail() {
        let subject = "Invoice attached";
        let snippet = "Hello from accounting, invoice 2024";
        assert!(notification_otp_code(subject, snippet).is_none());
        let envelope = sample_envelope(1, false, Utc::now(), vec![], subject);
        assert_eq!(
            notification_body(&envelope, None),
            notification_subject_body(&envelope)
        );
    }

    #[test]
    fn notification_otp_code_finds_code_past_list_preview() {
        let branding = "Microsoft account privacy and security notice. ".repeat(8);
        assert!(branding.chars().count() > 140);
        let snippet = format!("{branding} Your code is 482193");
        let code = notification_otp_code(
            "Your AJM Software Group LLC account verification code",
            &snippet,
        );
        assert_eq!(code.as_deref(), Some("482193"));
        let mut envelope = sample_envelope(
            1,
            false,
            Utc::now(),
            vec![],
            "Your AJM Software Group LLC account verification code",
        );
        envelope.snippet = snippet;
        assert_eq!(
            notification_body(&envelope, code.as_deref()),
            "Verification code\n482 193"
        );
    }
}
