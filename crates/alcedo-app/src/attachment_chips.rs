//! The reader's attachment chips: GNOME's rules and words, shared by the
//! GNOME reader and the desktop's state, which builds the chips from them.

use alcedo_core::attachment_type_badge;
use alcedo_i18n::{ntr, tr, trf};

/// GNOME offers "Save all" for two files or more.
pub fn save_all_visible(attachment_count: usize) -> bool {
    attachment_count >= 2
}

/// Second line of a chip: the file type, when the name shows one, and the size.
pub fn attachment_details(filename: &str, size_text: &str) -> String {
    match attachment_type_badge(filename) {
        Some(badge) => format!("{badge} · {size_text}"),
        None => size_text.to_string(),
    }
}

/// The "Save all" button's tooltip: what it does once every file is here,
/// else that they are still coming.
pub fn save_all_tooltip(all_ready: bool, count: usize) -> String {
    if all_ready {
        ntr!(
            "Save {n} attachment to a folder",
            "Save all {n} attachments to a folder",
            count
        )
    } else {
        tr!("Attachments are still loading")
    }
}

/// The words of the question before a risky file is opened or saved; its
/// buttons are Cancel and "Enable".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RiskyQuestion {
    pub heading: String,
    pub body: String,
}

/// GNOME's question for the risky files `names` (one or more), one name to
/// a line when there are several.
pub fn risky_question(names: &[&str]) -> RiskyQuestion {
    match names {
        [name] => RiskyQuestion {
            heading: tr!("This attachment may be unsafe"),
            body: trf!(
                "{name} can run code or harm this computer. Enable it only if you trust the sender.",
                name = name
            ),
        },
        _ => RiskyQuestion {
            heading: tr!("Some attachments may be unsafe"),
            body: trf!(
                "These files can run code or harm this computer. Enable them only if you trust the sender.\n\n{names}",
                names = names.join("\n")
            ),
        },
    }
}

/// A chip's tooltip once its file is here: its name and details, then what
/// a click does. GNOME words it the same, untranslated; a risky file is
/// enabled by its first click.
pub fn chip_tooltip(name: &str, details: &str, is_risky: bool) -> String {
    if is_risky {
        trf!(
            "{name} ({details})\nMay be unsafe — click to enable, then open or save",
            name = name,
            details = details
        )
    } else {
        trf!(
            "{name} ({details})\nClick to open, right-click to save",
            name = name,
            details = details
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachment_details_lead_with_the_file_type() {
        assert_eq!(
            attachment_details("Agreement - Carter.pdf", "96 KB"),
            "PDF · 96 KB"
        );
    }

    #[test]
    fn attachment_details_are_just_the_size_without_an_extension() {
        assert_eq!(attachment_details("README", "2 KB"), "2 KB");
    }

    #[test]
    fn save_all_visible_with_multiple_attachments() {
        assert!(!save_all_visible(0));
        assert!(!save_all_visible(1));
        assert!(save_all_visible(2));
        assert!(save_all_visible(3));
    }

    #[test]
    fn save_all_says_how_many_once_they_are_all_here() {
        assert_eq!(
            save_all_tooltip(true, 3),
            "Save all 3 attachments to a folder"
        );
        assert_eq!(save_all_tooltip(false, 3), "Attachments are still loading");
    }

    #[test]
    fn the_risky_question_names_one_file_or_lists_several() {
        let one = risky_question(&["setup.exe"]);
        assert_eq!(one.heading, "This attachment may be unsafe");
        assert!(one.body.starts_with("setup.exe can run code"));
        let two = risky_question(&["setup.exe", "page.html"]);
        assert_eq!(two.heading, "Some attachments may be unsafe");
        assert!(
            two.body.ends_with("\n\nsetup.exe\npage.html"),
            "{}",
            two.body
        );
    }

    #[test]
    fn a_risky_chip_says_a_click_enables_it() {
        assert_eq!(
            chip_tooltip("setup.exe", "EXE · 2 KB", true),
            "setup.exe (EXE · 2 KB)\nMay be unsafe — click to enable, then open or save"
        );
        assert_eq!(
            chip_tooltip("a.pdf", "PDF · 2 KB", false),
            "a.pdf (PDF · 2 KB)\nClick to open, right-click to save"
        );
    }
}
