//! Rules for what a new-mail notification may do, shared by the GNOME and
//! desktop apps: whether a message notifies at all, what the banner and its
//! buttons do, how a click finds the message, and what follows a copied
//! verification code. Pure: the apps bring the facts and carry out the answer.
//! Moved from `alcedo-ui/src/notifications.rs` and `mail/notify.rs`.

use alcedo_core::{Contact, Envelope, sender_is_blocked};

use crate::notifications::{
    notification_copy_label, notification_delete_label, notification_mark_read_label,
};

/// Whether a new message may show a notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotifyVerdict {
    /// A verification code: it always shows, and nothing may hold it back.
    Always,
    /// A blocked sender's mail never shows.
    Never,
    /// It shows unless something of the app's own holds it back (GNOME's
    /// extensions; the desktop has none).
    UnlessHeldBack,
}

pub fn notify_verdict(
    envelope: &Envelope,
    otp: Option<&str>,
    contacts: &[Contact],
) -> NotifyVerdict {
    if otp.is_some() {
        return NotifyVerdict::Always;
    }
    let from = envelope
        .from
        .first()
        .map(|addr| addr.email.as_str())
        .unwrap_or("");
    if sender_is_blocked(from, contacts) {
        NotifyVerdict::Never
    } else {
        NotifyVerdict::UnlessHeldBack
    }
}

/// [`notify_verdict`] for an app with nothing that holds a notification back.
pub fn notify_allowed(envelope: &Envelope, otp: Option<&str>, contacts: &[Contact]) -> bool {
    notify_verdict(envelope, otp, contacts) != NotifyVerdict::Never
}

/// What a click on a new-mail notification does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailNotificationAction {
    Open,
    CopyCode,
    MarkRead,
    Delete,
}

impl MailNotificationAction {
    /// The banner itself. GNOME Shell draws the banner as one button whose
    /// click runs the default action; the other buttons only show once it is
    /// expanded. Copy or Delete there would copy a code, or delete the mail,
    /// on a click meant to read it.
    pub const BANNER: Self = Self::Open;

    /// The buttons after the banner, in order: Copy only with a code.
    pub fn buttons(has_code: bool) -> &'static [Self] {
        if has_code {
            &[Self::CopyCode, Self::MarkRead, Self::Delete]
        } else {
            &[Self::MarkRead, Self::Delete]
        }
    }

    /// A button's text; the banner has none.
    pub fn button_label(self) -> Option<&'static str> {
        match self {
            Self::Open => None,
            Self::CopyCode => Some(notification_copy_label()),
            Self::MarkRead => Some(notification_mark_read_label()),
            Self::Delete => Some(notification_delete_label()),
        }
    }
}

/// What the screen holds while a notified message is being opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenFacts {
    /// The message is in the list on screen.
    pub is_listed: bool,
    /// The view is the unified inbox (Everything).
    pub shows_everything: bool,
    /// The list on screen is the engine's real answer: not waiting for a
    /// sync, and not empty.
    pub is_list_settled: bool,
    /// Its folder was shown once already for this click.
    pub tried_folder: bool,
}

/// The next step to open a notified message (GNOME's
/// `try_open_notification_message` and `finish_pending_notification`), taken
/// at the click and again whenever a list arrives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenStep {
    Open,
    /// Show Everything and look again when its list arrives.
    ShowEverything,
    /// Show the message's own folder, once, and look again.
    ShowFolder,
    /// The list is not there yet.
    Wait,
    /// It is nowhere to be found: stop quietly.
    GiveUp,
}

pub fn open_step(facts: OpenFacts) -> OpenStep {
    if facts.is_listed {
        OpenStep::Open
    } else if !facts.shows_everything {
        OpenStep::ShowEverything
    } else if !facts.is_list_settled {
        OpenStep::Wait
    } else if !facts.tried_folder {
        OpenStep::ShowFolder
    } else {
        OpenStep::GiveUp
    }
}

/// Where the message of a copied code is, when the app knows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodePlace {
    pub is_in_trash: bool,
    pub account_has_trash: bool,
}

/// What follows a verification code copied to the clipboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterCodeCopied {
    /// The message is already on its way out: say nothing more.
    Nothing,
    /// "Code copied".
    SayCopied,
    /// Move the message to Trash, with Undo ("Code copied. Moved to Trash.").
    MoveToTrash,
}

/// GNOME's `cleanup_verification_message` behind the "Delete verification
/// codes after copying" setting (`cleanup_on`). `place` is `None` when the
/// app no longer knows the message. Phase 7's code box in the reader reuses it.
pub fn after_code_copied(
    cleanup_on: bool,
    is_being_deleted: bool,
    place: Option<CodePlace>,
) -> AfterCodeCopied {
    if !cleanup_on {
        return AfterCodeCopied::SayCopied;
    }
    if is_being_deleted {
        return AfterCodeCopied::Nothing;
    }
    match place {
        Some(place) if !place.is_in_trash && place.account_has_trash => {
            AfterCodeCopied::MoveToTrash
        }
        _ => AfterCodeCopied::SayCopied,
    }
}

#[cfg(test)]
mod tests {
    use alcedo_core::{
        AccountId, Address, ContactId, ContactStatus, FolderId, MessageId, ThreadId,
    };
    use chrono::Utc;
    use uuid::Uuid;

    use super::*;

    fn mail_from(email: &str) -> Envelope {
        Envelope {
            id: MessageId(1),
            account_id: AccountId(Uuid::from_u128(1)),
            folder_id: FolderId(1),
            uid: 1,
            thread_id: ThreadId(Uuid::from_u128(2)),
            date: Utc::now(),
            subject: "Hello".into(),
            from: vec![Address {
                name: Some("Sam".into()),
                email: email.into(),
            }],
            to: vec![],
            cc: vec![],
            reply_to: Vec::new(),
            sender: Vec::new(),
            routing: None,
            snippet: String::new(),
            seen: false,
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

    fn contact(email: &str, status: ContactStatus) -> Contact {
        Contact {
            id: ContactId(9),
            email: email.into(),
            display_name: String::new(),
            nickname: String::new(),
            organization: String::new(),
            notes: String::new(),
            status,
            group_ids: Vec::new(),
            created_at: Utc::now(),
            updated_at: Utc::now(),
            last_used_at: None,
        }
    }

    #[test]
    fn ordinary_mail_notifies_unless_held_back() {
        let mail = mail_from("sam@example.com");
        assert_eq!(
            notify_verdict(&mail, None, &[]),
            NotifyVerdict::UnlessHeldBack
        );
        assert!(notify_allowed(&mail, None, &[]));
    }

    #[test]
    fn a_blocked_sender_never_notifies() {
        let mail = mail_from("Spam@Example.com");
        let blocked = [contact("spam@example.com", ContactStatus::Blocked)];
        assert_eq!(notify_verdict(&mail, None, &blocked), NotifyVerdict::Never);
        assert!(!notify_allowed(&mail, None, &blocked));
    }

    #[test]
    fn a_code_always_notifies_even_from_a_blocked_sender() {
        let mail = mail_from("spam@example.com");
        let blocked = [contact("spam@example.com", ContactStatus::Blocked)];
        assert_eq!(
            notify_verdict(&mail, Some("482193"), &blocked),
            NotifyVerdict::Always,
            "nothing may hold a code back"
        );
        assert!(notify_allowed(&mail, Some("482193"), &blocked));
    }

    #[test]
    fn a_known_contact_is_not_blocked() {
        let mail = mail_from("ada@example.com");
        let known = [contact("ada@example.com", ContactStatus::Approved)];
        assert!(notify_allowed(&mail, None, &known));
    }

    #[test]
    fn mail_with_no_sender_notifies() {
        let mut mail = mail_from("x@example.com");
        mail.from.clear();
        let blocked = [contact("x@example.com", ContactStatus::Blocked)];
        assert!(notify_allowed(&mail, None, &blocked));
    }

    #[test]
    fn the_banner_opens_and_is_never_a_button() {
        assert_eq!(MailNotificationAction::BANNER, MailNotificationAction::Open);
        for has_code in [false, true] {
            assert!(
                !MailNotificationAction::buttons(has_code)
                    .contains(&MailNotificationAction::BANNER)
            );
        }
        assert_eq!(MailNotificationAction::BANNER.button_label(), None);
    }

    #[test]
    fn copy_is_offered_only_with_a_code_and_comes_first() {
        use MailNotificationAction::*;
        assert_eq!(
            MailNotificationAction::buttons(true),
            &[CopyCode, MarkRead, Delete]
        );
        assert_eq!(MailNotificationAction::buttons(false), &[MarkRead, Delete]);
        let labels: Vec<_> = MailNotificationAction::buttons(true)
            .iter()
            .map(|button| button.button_label())
            .collect();
        assert_eq!(labels, [Some("Copy"), Some("Mark as read"), Some("Delete")]);
    }

    fn facts(listed: bool, everything: bool, settled: bool, tried: bool) -> OpenFacts {
        OpenFacts {
            is_listed: listed,
            shows_everything: everything,
            is_list_settled: settled,
            tried_folder: tried,
        }
    }

    #[test]
    fn a_listed_message_opens_wherever_the_view_is() {
        for (everything, settled, tried) in [(false, false, false), (true, true, true)] {
            assert_eq!(
                open_step(facts(true, everything, settled, tried)),
                OpenStep::Open
            );
        }
    }

    #[test]
    fn an_unlisted_message_is_looked_for_in_everything_then_its_folder_once() {
        assert_eq!(
            open_step(facts(false, false, true, false)),
            OpenStep::ShowEverything
        );
        assert_eq!(open_step(facts(false, true, false, false)), OpenStep::Wait);
        assert_eq!(
            open_step(facts(false, true, true, false)),
            OpenStep::ShowFolder
        );
        // GNOME goes back to Everything after the folder and gives up there.
        assert_eq!(
            open_step(facts(false, false, true, true)),
            OpenStep::ShowEverything
        );
        assert_eq!(open_step(facts(false, true, true, true)), OpenStep::GiveUp);
    }

    const IN_INBOX: CodePlace = CodePlace {
        is_in_trash: false,
        account_has_trash: true,
    };

    #[test]
    fn a_copied_code_only_says_so_with_cleanup_off() {
        assert_eq!(
            after_code_copied(false, false, Some(IN_INBOX)),
            AfterCodeCopied::SayCopied
        );
    }

    #[test]
    fn cleanup_moves_the_code_mail_to_trash() {
        assert_eq!(
            after_code_copied(true, false, Some(IN_INBOX)),
            AfterCodeCopied::MoveToTrash
        );
    }

    #[test]
    fn cleanup_says_copied_where_it_cannot_move() {
        let in_trash = CodePlace {
            is_in_trash: true,
            ..IN_INBOX
        };
        let no_trash = CodePlace {
            account_has_trash: false,
            ..IN_INBOX
        };
        for place in [Some(in_trash), Some(no_trash), None] {
            assert_eq!(
                after_code_copied(true, false, place),
                AfterCodeCopied::SayCopied,
                "{place:?}"
            );
        }
    }

    #[test]
    fn cleanup_of_a_mail_already_being_deleted_says_nothing() {
        assert_eq!(
            after_code_copied(true, true, Some(IN_INBOX)),
            AfterCodeCopied::Nothing
        );
    }
}
