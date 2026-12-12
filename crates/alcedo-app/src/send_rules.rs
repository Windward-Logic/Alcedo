//! Rules about sending a message that both apps follow: whether it has anyone
//! to go to, when to ask before sending from another account, what the
//! question about an unfinished message says, and what the "sent" toast says.
//! Pure: no I/O, no clock.

use alcedo_core::compose_checks::pre_send_warnings;
use alcedo_core::{AccountId, ComposeDraft, QueuedSendId};
use alcedo_i18n::{tr, trf};

/// Whether the message has at least one recipient in To, Cc or Bcc.
pub fn compose_draft_has_recipients(draft: &ComposeDraft) -> bool {
    !draft.to.is_empty() || !draft.cc.is_empty() || !draft.bcc.is_empty()
}

/// Whether the message goes out from another account than the one on screen,
/// which is asked about first. No account on screen asks nothing.
pub fn send_from_mismatches_selected_account(
    draft_account: AccountId,
    selected_account: Option<AccountId>,
) -> bool {
    selected_account.is_some_and(|id| id != draft_account)
}

/// The question before a message that looks unfinished (no subject, an
/// attachment mentioned but none attached): its heading is the most
/// important warning's, its body every warning's text. `None` asks nothing.
pub fn pre_send_question(
    subject: &str,
    body: &str,
    attachment_count: usize,
) -> Option<(&'static str, String)> {
    let warnings = pre_send_warnings(subject, body, attachment_count);
    let first = warnings.first().copied()?;
    let text = warnings
        .iter()
        .map(|warning| warning.body())
        .collect::<Vec<_>>()
        .join("\n\n");
    Some((first.heading(), text))
}

/// A new name for a message in the engine's send queue. Random, as it must
/// not clash with one an earlier run left there.
pub fn new_queued_send_id() -> QueuedSendId {
    QueuedSendId(uuid::Uuid::new_v4())
}

/// The toast once the server has the message.
pub fn sent_toast_title(from_email: Option<&str>) -> String {
    match from_email {
        Some(email) if !email.is_empty() => trf!("Message sent from {email}", email = email),
        _ => tr!("Message sent"),
    }
}

/// Where a message goes back when Send is undone or the server refuses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsentDraftRestore {
    /// The window it was sent from is still on screen.
    ExistingWindow,
    /// A window of its own: it was sent from one, or the composer in the
    /// main window holds another message.
    NewWindow,
    /// The composer in the main window is free.
    Inline,
}

pub fn unsent_draft_restore(
    window_still_open: bool,
    sent_from_window: bool,
    inline_busy: bool,
) -> UnsentDraftRestore {
    if window_still_open {
        UnsentDraftRestore::ExistingWindow
    } else if sent_from_window || inline_busy {
        UnsentDraftRestore::NewWindow
    } else {
        UnsentDraftRestore::Inline
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn unsent_draft_stays_in_open_window() {
        assert_eq!(
            unsent_draft_restore(true, true, true),
            UnsentDraftRestore::ExistingWindow
        );
        assert_eq!(
            unsent_draft_restore(true, true, false),
            UnsentDraftRestore::ExistingWindow
        );
    }

    #[test]
    fn unsent_draft_opens_beside_a_new_compose() {
        assert_eq!(
            unsent_draft_restore(false, false, true),
            UnsentDraftRestore::NewWindow
        );
    }

    #[test]
    fn unsent_window_draft_reopens_a_window() {
        assert_eq!(
            unsent_draft_restore(false, true, false),
            UnsentDraftRestore::NewWindow
        );
    }

    #[test]
    fn unsent_draft_returns_to_inline_composer_when_it_is_free() {
        assert_eq!(
            unsent_draft_restore(false, false, false),
            UnsentDraftRestore::Inline
        );
    }

    #[test]
    fn send_from_mismatch_when_viewing_other_account() {
        let sending = AccountId(Uuid::from_u128(1));
        let viewing = AccountId(Uuid::from_u128(2));
        assert!(send_from_mismatches_selected_account(
            sending,
            Some(viewing)
        ));
        assert!(!send_from_mismatches_selected_account(
            sending,
            Some(sending)
        ));
        assert!(!send_from_mismatches_selected_account(sending, None));
    }

    #[test]
    fn sent_toast_names_from_account() {
        assert_eq!(
            sent_toast_title(Some("admin@alcedo.email")),
            "Message sent from admin@alcedo.email"
        );
        assert_eq!(sent_toast_title(None), "Message sent");
        assert_eq!(sent_toast_title(Some("")), "Message sent");
    }

    #[test]
    fn pre_send_question_leads_with_the_first_warning_and_lists_all() {
        let (heading, body) = pre_send_question("", "I've attached it", 0).expect("a question");
        assert_eq!(heading, "Send Without an Attachment?");
        assert_eq!(
            body,
            "The message mentions an attachment, but nothing is attached.\n\n\
             This message has no subject. Recipients may overlook it."
        );
        assert!(pre_send_question("Hi", "Hello", 0).is_none());
    }

    #[test]
    fn recipients_in_any_field_count() {
        let mut draft: ComposeDraft = serde_json::from_value(serde_json::json!({
            "account_id": "00000000-0000-0000-0000-000000000001", "to": [], "cc": [], "bcc": [],
            "subject": "Hi", "body_text": "", "format": "plain",
            "request_mdn": false, "tracking_pixel_url": null
        }))
        .unwrap();
        assert!(!compose_draft_has_recipients(&draft));
        draft.bcc.push("pat@example.com".into());
        assert!(compose_draft_has_recipients(&draft));
    }
}
