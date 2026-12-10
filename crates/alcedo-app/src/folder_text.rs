//! What the folder actions say: the three destructive questions and the toasts
//! of "Delete All From Date…". Ported from the GNOME window
//! (`alcedo-ui/src/mail/folder_ops.rs`), so both apps use the same words and
//! translations; a change here belongs there too.

use std::fmt::Write as _;

use alcedo_core::{Folder, SpecialUse, effective_mailbox_delimiter, folder_display_name};
use alcedo_i18n::{ntr, tr, trc, trf};
use chrono::NaiveDate;

/// The words of one confirmation; the second button is always Cancel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestionText {
    pub title: String,
    pub body: String,
    pub accept_label: String,
}

/// The Trash folder of `folders`, which are one account's.
fn trash_name(folders: &[Folder]) -> Option<String> {
    folders
        .iter()
        .find(|folder| folder.selectable && folder.special == SpecialUse::Trash)
        .map(folder_display_name)
}

/// "Empty {folder}?". `folders` are the account's folders.
pub fn empty_folder_question(folder: &Folder, folders: &[Folder]) -> QuestionText {
    let display = folder_display_name(folder);
    let body = if matches!(folder.special, SpecialUse::Trash | SpecialUse::Junk) {
        trf!(
            "All messages and folders in {folder} will be permanently deleted.",
            folder = display
        )
    } else if let Some(trash) = trash_name(folders) {
        trf!(
            "All messages in {folder} will be moved to {trash}, the same as deleting them in the list.",
            folder = display,
            trash = trash
        )
    } else {
        trf!(
            "All messages in {folder} will be permanently deleted.",
            folder = display
        )
    };
    QuestionText {
        title: trf!("Empty {folder}?", folder = display),
        body,
        // TRANSLATORS: button; {folder} is a folder name such as "Trash".
        accept_label: trf!("Empty {folder}", folder = display),
    }
}

/// "Delete “{folder}”?". `folders` are the account's folders.
pub fn delete_folder_question(folder: &Folder, folders: &[Folder]) -> QuestionText {
    let delimiter = effective_mailbox_delimiter(&folder.delimiter);
    let prefix = format!("{}{delimiter}", folder.imap_name);
    let has_children = folders
        .iter()
        .any(|child| child.imap_name != folder.imap_name && child.imap_name.starts_with(&prefix));
    let body = if has_children {
        tr!(
            "This folder and its subfolders, including all messages, will be permanently deleted from the server."
        )
    } else {
        tr!("All messages in this folder will be permanently deleted from the server.")
    };
    QuestionText {
        title: trf!("Delete “{folder}”?", folder = folder_display_name(folder)),
        body,
        accept_label: tr!("Delete"),
    }
}

/// "Delete messages through this date?". `folders` are the account's folders.
pub fn delete_before_question(folder: &Folder, folders: &[Folder]) -> QuestionText {
    let trash = trash_name(folders).filter(|_| folder.special != SpecialUse::Trash);
    let body = match trash {
        Some(trash) => trf!(
            "Messages on or before the selected date will be moved to {trash}, the same as deleting them in the list.",
            trash = trash
        ),
        None => tr!("Messages on or before the selected date will be permanently deleted."),
    };
    QuestionText {
        title: tr!("Delete messages through this date?"),
        body,
        accept_label: tr!("Delete"),
    }
}

/// The label of the date field in that question.
pub fn delete_before_date_label() -> String {
    tr!("Delete through date")
}

/// A date such as "Monday 7 September 2026". Month and day names are English:
/// this crate has no locale-aware formatter.
fn long_date(date: NaiveDate) -> String {
    // TRANSLATORS: strftime pattern for a date like "Monday 7 September 2026".
    let pattern = trc!(
        "strftime pattern: weekday, day, month, year",
        "%A %-d %B %Y"
    );
    let mut text = String::new();
    // A translated pattern the formatter cannot read must not stop the app.
    if write!(text, "{}", date.format(&pattern)).is_err() {
        return date.to_string();
    }
    text
}

/// The toast shown while a date delete runs.
pub fn delete_before_running(through: NaiveDate) -> String {
    trf!(
        "Deleting messages on or before {date}…",
        date = long_date(through)
    )
}

/// The toast that reports a finished date delete.
pub fn delete_before_done(through: NaiveDate, removed: usize, moved_to_trash: bool) -> String {
    if removed == 0 {
        trf!(
            "No messages on or before {date}.",
            date = long_date(through)
        )
    } else if moved_to_trash {
        ntr!(
            "Moved {n} message to Trash.",
            "Moved {n} messages to Trash.",
            removed
        )
    } else {
        ntr!(
            "Permanently deleted {n} message.",
            "Permanently deleted {n} messages.",
            removed
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcedo_core::{AccountId, FolderId};
    use uuid::Uuid;

    fn folder(id: i64, special: SpecialUse, imap_name: &str) -> Folder {
        Folder {
            id: FolderId(id),
            account_id: AccountId(Uuid::nil()),
            imap_name: imap_name.to_string(),
            delimiter: "/".to_string(),
            special,
            selectable: true,
            uidvalidity: None,
            uidnext: None,
            highest_modseq: None,
            unread: 0,
            total: 0,
        }
    }

    fn mailbox() -> Vec<Folder> {
        vec![
            folder(1, SpecialUse::Inbox, "INBOX"),
            folder(2, SpecialUse::Trash, "Trash"),
            folder(3, SpecialUse::Junk, "Junk"),
            folder(4, SpecialUse::Other, "Projects"),
            folder(5, SpecialUse::Other, "Projects/Work"),
        ]
    }

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 9, 7).expect("date")
    }

    #[test]
    fn emptying_the_inbox_says_mail_goes_to_the_trash() {
        let text = empty_folder_question(&mailbox()[0], &mailbox());
        assert_eq!(text.title, "Empty Inbox?");
        assert_eq!(text.accept_label, "Empty Inbox");
        assert_eq!(
            text.body,
            "All messages in Inbox will be moved to Trash, the same as deleting them in the list."
        );
    }

    #[test]
    fn emptying_trash_or_junk_says_it_is_permanent() {
        for (index, name) in [(1, "Trash"), (2, "Junk")] {
            let text = empty_folder_question(&mailbox()[index], &mailbox());
            assert_eq!(
                text.body,
                format!("All messages and folders in {name} will be permanently deleted.")
            );
        }
    }

    #[test]
    fn emptying_without_a_trash_folder_says_it_is_permanent() {
        let folders = vec![folder(1, SpecialUse::Inbox, "INBOX")];
        let text = empty_folder_question(&folders[0], &folders);
        assert_eq!(
            text.body,
            "All messages in Inbox will be permanently deleted."
        );
    }

    #[test]
    fn deleting_a_folder_with_subfolders_names_them() {
        let text = delete_folder_question(&mailbox()[3], &mailbox());
        assert_eq!(text.title, "Delete “Projects”?");
        assert!(text.body.starts_with("This folder and its subfolders"));
        let leaf = delete_folder_question(&mailbox()[4], &mailbox());
        assert!(leaf.body.starts_with("All messages in this folder"));
    }

    #[test]
    fn a_date_delete_in_the_trash_is_permanent_and_elsewhere_goes_to_the_trash() {
        let trash = delete_before_question(&mailbox()[1], &mailbox());
        assert_eq!(
            trash.body,
            "Messages on or before the selected date will be permanently deleted."
        );
        let inbox = delete_before_question(&mailbox()[0], &mailbox());
        assert!(inbox.body.contains("will be moved to Trash"));
        assert_eq!(inbox.title, "Delete messages through this date?");
    }

    #[test]
    fn date_delete_toasts_count_what_happened() {
        assert_eq!(
            delete_before_running(day()),
            "Deleting messages on or before Monday 7 September 2026…"
        );
        assert_eq!(
            delete_before_done(day(), 0, true),
            "No messages on or before Monday 7 September 2026."
        );
        assert_eq!(
            delete_before_done(day(), 1, true),
            "Moved 1 message to Trash."
        );
        assert_eq!(
            delete_before_done(day(), 3, false),
            "Permanently deleted 3 messages."
        );
    }
}
