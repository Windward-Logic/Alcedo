//! Rules about a message being written and its copy in the Drafts folder that
//! both apps follow: the Message-ID a composer saves under, when a save is
//! worth making, and when a server copy may exist to delete. Pure: no I/O, no
//! clock; the Message-ID's random part is the one thing that differs per call.

use alcedo_core::{AccountId, ComposeDraft, FolderId, ImapDraftRef, UiCommand};

/// Stable Message-ID for one compose session (IMAP APPEND identity).
pub fn compose_message_id_for_email(account_email: &str) -> String {
    let domain = account_email
        .split('@')
        .nth(1)
        .filter(|d| !d.is_empty())
        .unwrap_or("localhost");
    format!("<{}@{}>", uuid::Uuid::new_v4(), domain)
}

pub fn imap_draft_needs_identity(imap: Option<&ImapDraftRef>) -> bool {
    imap.is_none_or(|draft| draft.message_id.trim().is_empty())
}

pub fn imap_draft_has_server_uid(imap: &ImapDraftRef) -> bool {
    imap.uid != 0
}

/// A compose that holds only the signature and has never been saved. It is
/// kept off Drafts; once a server copy exists, saves continue as normal so
/// that copy does not go stale.
pub fn is_untouched_new_compose(draft: &ComposeDraft, saved_to: Option<AccountId>) -> bool {
    saved_to.is_none() && alcedo_html::draft_is_only_signature(draft)
}

/// Whether a server copy may exist for this ref. A composer whose first save
/// is still in flight, or whose APPEND never reported a UID, has only its
/// Message-ID; the worker finds the copy by that.
pub fn imap_draft_may_be_on_server(imap: &ImapDraftRef) -> bool {
    imap_draft_has_server_uid(imap) || !imap.message_id.trim().is_empty()
}

pub fn placeholder_imap_draft(message_id: String) -> ImapDraftRef {
    ImapDraftRef {
        folder_id: FolderId(0),
        uid: 0,
        uidvalidity: 0,
        message_id,
        last_internaldate: None,
    }
}

/// A Message-ID without brackets, spaces or case.
pub fn normalize_message_id(id: &str) -> String {
    let id = id.trim();
    let id = id.strip_prefix('<').unwrap_or(id);
    let id = id.strip_suffix('>').unwrap_or(id);
    id.trim().to_ascii_lowercase()
}

/// Whether two Message-IDs name the same message. An empty one names none.
pub fn imap_draft_message_id_eq(left: &str, right: &str) -> bool {
    let left = normalize_message_id(left);
    let right = normalize_message_id(right);
    !left.is_empty() && left == right
}

/// The account a draft's server copy was left in, when From now names another.
pub fn account_left_by_draft(saved_to: Option<AccountId>, current: AccountId) -> Option<AccountId> {
    saved_to.filter(|account| *account != current)
}

/// Delete this composer's server copy in `account`, if it may have one.
pub fn delete_imap_draft_command(account: AccountId, imap: &ImapDraftRef) -> Option<UiCommand> {
    imap_draft_may_be_on_server(imap).then(|| UiCommand::DeleteImapDraft {
        account,
        folder: imap.folder_id,
        uid: imap.uid,
        message_id: imap.message_id.clone(),
    })
}

/// True when this composer's saved copy is in `folder_id`. A ref that has not
/// heard back from its first save names no folder (`0`) and matches none.
pub fn composer_draft_is_in_folder(imap: &ImapDraftRef, folder_id: FolderId) -> bool {
    imap.folder_id == folder_id
}

/// The answer to "Restore unsent message?" and "Finish sending this
/// message?".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryChoice {
    Restore,
    Discard,
    /// The dialog was dismissed. Unsent mail is only deleted on an explicit
    /// Discard, so it is kept and offered again on the next launch.
    DecideLater,
}

/// The response id GNOME's recovery dialog gives when closed without a
/// choice (Escape).
pub const RECOVERY_DECIDE_LATER: &str = "later";

/// The choice behind a GNOME dialog response id. Anything but "restore" or
/// "discard" (Escape, the close button, an id the toolkit makes up) decides
/// later, so unsent mail is never lost by closing the dialog.
pub fn recovery_choice(response: &str) -> RecoveryChoice {
    match response {
        "restore" => RecoveryChoice::Restore,
        "discard" => RecoveryChoice::Discard,
        _ => RecoveryChoice::DecideLater,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn dismissing_a_recovery_dialog_never_discards_unsent_mail() {
        assert_eq!(recovery_choice("restore"), RecoveryChoice::Restore);
        assert_eq!(recovery_choice("discard"), RecoveryChoice::Discard);
        // Escape, the window close button, or any id the toolkit reports.
        assert_eq!(
            recovery_choice(RECOVERY_DECIDE_LATER),
            RecoveryChoice::DecideLater
        );
        assert_eq!(recovery_choice("close"), RecoveryChoice::DecideLater);
        assert_eq!(recovery_choice(""), RecoveryChoice::DecideLater);
    }

    fn draft_ref(folder: i64, uid: u32, message_id: &str) -> ImapDraftRef {
        ImapDraftRef {
            folder_id: FolderId(folder),
            uid,
            uidvalidity: 1,
            message_id: message_id.to_string(),
            last_internaldate: None,
        }
    }

    #[test]
    fn signature_only_compose_stays_off_drafts_until_it_has_a_server_copy() {
        let draft: ComposeDraft = serde_json::from_value(serde_json::json!({
            "account_id": "00000000-0000-0000-0000-000000000001", "to": [], "cc": [], "bcc": [],
            "subject": "", "body_text": "-- \nCarol", "format": "plain",
            "request_mdn": false, "tracking_pixel_url": null
        }))
        .unwrap();
        assert!(is_untouched_new_compose(&draft, None));
        // A copy already on the server keeps receiving saves, or it would go stale.
        assert!(!is_untouched_new_compose(
            &draft,
            Some(AccountId(Uuid::from_u128(1)))
        ));
        let typed = ComposeDraft {
            body_text: "Hi\n-- \nCarol".to_string(),
            ..draft
        };
        assert!(!is_untouched_new_compose(&typed, None));
    }

    #[test]
    fn imap_draft_message_id_eq_normalizes_brackets() {
        assert!(imap_draft_message_id_eq(
            "<draft@example.com>",
            "draft@example.com"
        ));
        assert!(imap_draft_message_id_eq(
            " <Draft@Example.com> ",
            "<draft@example.com>"
        ));
        assert!(!imap_draft_message_id_eq(
            "<draft@example.com>",
            "<other@example.com>"
        ));
        assert!(!imap_draft_message_id_eq("", ""));
    }

    #[test]
    fn placeholder_imap_draft_is_not_server_saved() {
        let placeholder = placeholder_imap_draft("<session@example.com>".to_string());
        assert!(!imap_draft_has_server_uid(&placeholder));
        assert!(imap_draft_has_server_uid(&draft_ref(
            9,
            42,
            "<draft@example.com>"
        )));
    }

    #[test]
    fn a_composer_names_its_message_id_after_the_account_domain() {
        let id = compose_message_id_for_email("me@example.org");
        assert!(id.starts_with('<') && id.ends_with("@example.org>"));
        assert!(compose_message_id_for_email("nobody").ends_with("@localhost>"));
        assert_ne!(id, compose_message_id_for_email("me@example.org"));
        assert!(imap_draft_needs_identity(None));
        assert!(imap_draft_needs_identity(Some(&draft_ref(0, 0, " "))));
        assert!(!imap_draft_needs_identity(Some(&draft_ref(0, 0, &id))));
    }

    #[test]
    fn discarding_before_the_first_save_answers_still_deletes_by_message_id() {
        let account = AccountId(Uuid::from_u128(1));
        let in_flight = draft_ref(0, 0, "<session@example.com>");
        let Some(UiCommand::DeleteImapDraft {
            account: target,
            folder,
            uid,
            message_id,
        }) = delete_imap_draft_command(account, &in_flight)
        else {
            panic!("a draft with a Message-ID may already be on the server");
        };
        assert_eq!(target, account);
        assert_eq!((folder, uid), (FolderId(0), 0));
        assert_eq!(message_id, "<session@example.com>");

        assert!(delete_imap_draft_command(account, &draft_ref(9, 42, "")).is_some());
        assert!(delete_imap_draft_command(account, &draft_ref(0, 0, "  ")).is_none());
    }

    #[test]
    fn composer_draft_is_in_the_folder_it_was_saved_to() {
        let drafts = FolderId(72);
        assert!(composer_draft_is_in_folder(
            &draft_ref(72, 869, "<a@b>"),
            drafts
        ));
        assert!(!composer_draft_is_in_folder(
            &draft_ref(73, 869, "<a@b>"),
            drafts
        ));
        assert!(!composer_draft_is_in_folder(
            &draft_ref(0, 0, "<a@b>"),
            drafts
        ));
    }

    #[test]
    fn switching_from_account_retires_the_copy_in_the_old_account() {
        let first = AccountId(Uuid::from_u128(1));
        let second = AccountId(Uuid::from_u128(2));
        assert_eq!(account_left_by_draft(Some(first), second), Some(first));
        assert_eq!(account_left_by_draft(Some(second), second), None);
        assert_eq!(account_left_by_draft(None, second), None);
    }
}
