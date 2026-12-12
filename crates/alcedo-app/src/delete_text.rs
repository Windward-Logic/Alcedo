//! What a delete says: the permanent-delete question and the toasts for a
//! delete that is running, done or failed. Ported with their tests from the
//! GNOME window (`alcedo-ui/src/mail/delete.rs`), so both apps use the same
//! words and translations; a change here belongs there too.

use alcedo_core::looks_like_network_failure;
use alcedo_i18n::{ntr, tr};

/// Which kind of delete a toast speaks about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeleteToast {
    #[default]
    Default,
    Permanent,
    /// The message holding a one-time code, deleted once the code was copied.
    AfterVerificationCopy,
}

/// Heading, body and confirm button of the permanent-delete question.
pub fn permanent_delete_dialog_copy(count: usize) -> (String, String, String) {
    let (heading, body) = if count == 1 {
        (
            tr!("Delete this message permanently?"),
            tr!("This cannot be undone. The message is erased from the mail server."),
        )
    } else {
        (
            ntr!(
                "Delete {n} message permanently?",
                "Delete {n} messages permanently?",
                count
            ),
            tr!("This cannot be undone. These messages are erased from the mail server."),
        )
    };
    (heading, body, tr!("Delete Permanently"))
}

/// Heading, body and confirm button of the question before a delete that
/// sends some mail to Trash and erases the rest (mail already in Trash, or in
/// an account with no Trash folder). It is about the whole selection.
pub fn mixed_delete_dialog_copy(count: usize) -> (String, String, String) {
    (
        ntr!("Delete {n} message?", "Delete {n} messages?", count),
        tr!(
            "Some of these messages are already in Trash, or their account has no Trash folder. Those are erased from the mail server, and this cannot be undone. The others move to Trash."
        ),
        tr!("Delete"),
    )
}

pub fn delete_pending_title(toast_kind: DeleteToast, moved: usize, permanent: usize) -> String {
    if toast_kind == DeleteToast::Permanent {
        return if permanent == 1 {
            tr!("Deleting permanently…")
        } else {
            ntr!(
                "Deleting {n} message permanently…",
                "Deleting {n} messages permanently…",
                permanent
            )
        };
    }
    if toast_kind == DeleteToast::AfterVerificationCopy && moved >= 1 && permanent == 0 {
        return tr!("Moving to Trash…");
    }
    if moved > 0 && permanent == 0 {
        return if moved == 1 {
            tr!("Moving to Trash…")
        } else {
            ntr!(
                "Moving {n} message to Trash…",
                "Moving {n} messages to Trash…",
                moved
            )
        };
    }
    if permanent > 0 && moved == 0 {
        return if permanent == 1 {
            tr!("Deleting permanently…")
        } else {
            ntr!(
                "Deleting {n} message permanently…",
                "Deleting {n} messages permanently…",
                permanent
            )
        };
    }
    ntr!(
        "Deleting {n} message…",
        "Deleting {n} messages…",
        moved + permanent
    )
}

pub fn delete_success_title(toast_kind: DeleteToast, moved: usize, permanent: usize) -> String {
    if toast_kind == DeleteToast::AfterVerificationCopy && moved >= 1 && permanent == 0 {
        tr!("Code copied. Moved to Trash.")
    } else if moved > 0 && permanent == 0 {
        if moved == 1 {
            tr!("Moved to Trash.")
        } else {
            ntr!(
                "Moved {n} message to Trash.",
                "Moved {n} messages to Trash.",
                moved
            )
        }
    } else if permanent > 0 && moved == 0 {
        if permanent == 1 {
            tr!("Permanently deleted.")
        } else {
            ntr!(
                "Permanently deleted {n} message.",
                "Permanently deleted {n} messages.",
                permanent
            )
        }
    } else {
        ntr!(
            "Deleted {n} message.",
            "Deleted {n} messages.",
            moved + permanent
        )
    }
}

/// The server's `reason` only picks the wording; it is never shown.
pub fn delete_failure_title(toast_kind: DeleteToast, moved: usize, reason: &str) -> String {
    let network = looks_like_network_failure(reason);
    if toast_kind == DeleteToast::Permanent {
        return if network {
            tr!("Couldn't permanently delete — connection lost")
        } else {
            tr!("Couldn't permanently delete.")
        };
    }
    if toast_kind == DeleteToast::AfterVerificationCopy {
        return if network {
            tr!("Code copied. Couldn't move to Trash — connection lost")
        } else {
            tr!("Code copied. Couldn't move to Trash.")
        };
    }
    if moved > 0 {
        return if network {
            tr!("Couldn't move to Trash — connection lost")
        } else {
            tr!("Couldn't move to Trash.")
        };
    }
    if network {
        tr!("Couldn't delete message — connection lost")
    } else {
        tr!("Couldn't delete message.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permanent_only_default_delete_says_deleting_permanently() {
        assert_eq!(
            delete_pending_title(DeleteToast::Default, 0, 1),
            "Deleting permanently…"
        );
        assert_eq!(
            delete_pending_title(DeleteToast::Default, 0, 3),
            "Deleting 3 messages permanently…"
        );
    }

    #[test]
    fn the_mixed_delete_question_is_about_the_whole_selection() {
        let (heading, body, confirm) = mixed_delete_dialog_copy(3);
        assert_eq!(heading, "Delete 3 messages?");
        assert!(body.contains("erased from the mail server"), "{body}");
        assert!(body.contains("cannot be undone"), "{body}");
        assert_eq!(confirm, "Delete");
        assert_eq!(mixed_delete_dialog_copy(1).0, "Delete 1 message?");
    }

    #[test]
    fn pending_delete_pending_title_single_move() {
        assert_eq!(
            delete_pending_title(DeleteToast::default(), 1, 0),
            "Moving to Trash…"
        );
    }

    #[test]
    fn permanent_delete_pending_and_failure_titles() {
        assert_eq!(
            delete_pending_title(DeleteToast::Permanent, 0, 1),
            "Deleting permanently…"
        );
        assert_eq!(
            delete_pending_title(DeleteToast::Permanent, 0, 2),
            "Deleting 2 messages permanently…"
        );
        assert_eq!(
            delete_failure_title(DeleteToast::Permanent, 0, "no"),
            "Couldn't permanently delete."
        );
        assert_eq!(
            delete_failure_title(DeleteToast::Permanent, 0, "broken pipe"),
            "Couldn't permanently delete — connection lost"
        );
        let (heading, body, confirm) = permanent_delete_dialog_copy(1);
        assert_eq!(heading, "Delete this message permanently?");
        assert_eq!(
            body,
            "This cannot be undone. The message is erased from the mail server."
        );
        assert_eq!(confirm, "Delete Permanently");
        let (heading, body, confirm) = permanent_delete_dialog_copy(2);
        assert_eq!(heading, "Delete 2 messages permanently?");
        assert_eq!(
            body,
            "This cannot be undone. These messages are erased from the mail server."
        );
        assert_eq!(confirm, "Delete Permanently");
    }

    #[test]
    fn pending_delete_success_title_matches_trash_copy() {
        assert_eq!(
            delete_success_title(DeleteToast::default(), 1, 0),
            "Moved to Trash."
        );
        assert_eq!(
            delete_success_title(DeleteToast::AfterVerificationCopy, 1, 0),
            "Code copied. Moved to Trash."
        );
    }

    #[test]
    fn pending_delete_failure_title_broken_pipe() {
        assert_eq!(
            delete_failure_title(
                DeleteToast::default(),
                1,
                "imap: UID SEARCH UID 483: io: Broken pipe (os error 32)"
            ),
            "Couldn't move to Trash — connection lost"
        );
    }

    #[test]
    fn pending_delete_failure_title_other() {
        assert_eq!(
            delete_failure_title(DeleteToast::default(), 1, "folder not found for message"),
            "Couldn't move to Trash."
        );
    }

    #[test]
    fn pending_delete_failure_title_permanent_network() {
        assert_eq!(
            delete_failure_title(DeleteToast::default(), 0, "broken pipe"),
            "Couldn't delete message — connection lost"
        );
    }
}
