//! Snippets in the composer: the order they are listed in, when the list can
//! be searched, and the text that goes into a message. Both apps use it.

use alcedo_core::{ComposeFormat, Contact, Snippet, expand_snippet_placeholders};
use alcedo_html::{convert_compose_format, sanitize_compose_html};
use alcedo_i18n::tr;

use crate::compose_attachments::strip_cid_images;

/// The list shows a search box once it holds more snippets than this.
const SEARCH_AFTER: usize = 5;

/// `snippets` in the order the menu lists them: by their position.
pub fn in_menu_order(snippets: &[Snippet]) -> Vec<&Snippet> {
    let mut listed: Vec<&Snippet> = snippets.iter().collect();
    listed.sort_by_key(|snippet| snippet.position);
    listed
}

/// Whether the menu offers a search box for this many snippets.
pub fn offers_search(count: usize) -> bool {
    count > SEARCH_AFTER
}

/// Why `snippet` may not be kept, or `None`: the name is 1 to 80 characters
/// and the text not too long (core's rule), and no other snippet has the
/// same name, ignoring surrounding spaces and ASCII case (the store's rule).
pub fn refusal(snippet: &Snippet, others: &[Snippet]) -> Option<String> {
    if let Err(text) = snippet.validate() {
        return Some(text.to_string());
    }
    let name = snippet.name.trim();
    others
        .iter()
        .any(|other| other.id != snippet.id && other.name.trim().eq_ignore_ascii_case(name))
        .then(|| tr!("A snippet with this name already exists"))
}

/// The text to put into a message written in `format`: the placeholders
/// (`{{first_name}}`, `{{full_name}}`, `{{email}}`) are filled from the first
/// recipient, and the text is turned into the message's format. HTML is made
/// safe, as everything that goes into the editor is.
pub fn text_to_insert(
    snippet: &Snippet,
    format: ComposeFormat,
    first_recipient: Option<&str>,
    contact: Option<&Contact>,
) -> String {
    let filled = expand_snippet_placeholders(&snippet.body, first_recipient, contact);
    let converted = convert_compose_format(snippet.format, format, &filled);
    if format == ComposeFormat::Html {
        sanitize_compose_html(&strip_cid_images(&converted))
    } else {
        converted
    }
}

#[cfg(test)]
mod tests {
    use alcedo_core::{ContactId, ContactStatus, SnippetId};
    use chrono::Utc;
    use uuid::Uuid;

    use super::*;

    fn snippet(position: i32, name: &str, format: ComposeFormat, body: &str) -> Snippet {
        Snippet {
            id: SnippetId(Uuid::new_v4()),
            name: name.into(),
            format,
            body: body.into(),
            position,
        }
    }

    fn contact(email: &str, name: &str) -> Contact {
        let now = Utc::now();
        Contact {
            id: ContactId(1),
            email: email.into(),
            display_name: name.into(),
            nickname: String::new(),
            organization: String::new(),
            notes: String::new(),
            status: ContactStatus::Approved,
            group_ids: Vec::new(),
            created_at: now,
            updated_at: now,
            last_used_at: None,
        }
    }

    #[test]
    fn the_menu_lists_snippets_by_position_not_by_arrival() {
        let all = [
            snippet(2, "C", ComposeFormat::Plain, ""),
            snippet(0, "A", ComposeFormat::Plain, ""),
            snippet(1, "B", ComposeFormat::Plain, ""),
        ];
        let names: Vec<_> = in_menu_order(&all)
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(names, ["A", "B", "C"]);
    }

    #[test]
    fn search_is_offered_from_the_sixth_snippet() {
        assert!(!offers_search(5));
        assert!(offers_search(6));
    }

    #[test]
    fn placeholders_take_the_first_recipients_name() {
        let hello = snippet(
            0,
            "Hello",
            ComposeFormat::Plain,
            "Hi {{first_name}} ({{email}})",
        );
        let sam = contact("sam@example.com", "Sam Rivera");
        let text = text_to_insert(
            &hello,
            ComposeFormat::Plain,
            Some("sam@example.com"),
            Some(&sam),
        );
        assert_eq!(text, "Hi Sam (sam@example.com)");
    }

    #[test]
    fn without_a_recipient_the_placeholders_stay_as_written() {
        let hello = snippet(0, "Hello", ComposeFormat::Plain, "Hi {{first_name}}");
        assert_eq!(
            text_to_insert(&hello, ComposeFormat::Plain, None, None),
            "Hi {{first_name}}"
        );
    }

    #[test]
    fn a_plain_snippet_in_an_html_message_is_text_not_markup() {
        let tricky = snippet(0, "T", ComposeFormat::Plain, "1 < 2 <b>bold</b>");
        let text = text_to_insert(&tricky, ComposeFormat::Html, None, None);
        assert!(!text.contains("<b>"), "{text}");
        assert!(text.contains("&lt;"), "{text}");
    }

    #[test]
    fn an_html_snippet_in_a_plain_message_loses_its_tags() {
        let rich = snippet(0, "R", ComposeFormat::Html, "<p>Hello <b>there</b></p>");
        let text = text_to_insert(&rich, ComposeFormat::Plain, None, None);
        assert!(!text.contains('<'), "{text}");
        assert!(text.contains("Hello") && text.contains("there"), "{text}");
    }

    #[test]
    fn a_hostile_html_snippet_or_contact_name_is_made_safe() {
        let rich = snippet(
            0,
            "R",
            ComposeFormat::Html,
            "<p onclick=\"x()\">Hi {{full_name}}</p><script>x()</script>\
             <img src=\"https://tracker.example/p.png\"><img src=\"cid:somebody@x\">",
        );
        let evil = contact("e@example.com", "<img src=x onerror=x()>");
        let text = text_to_insert(
            &rich,
            ComposeFormat::Html,
            Some("e@example.com"),
            Some(&evil),
        )
        .to_ascii_lowercase();
        for bad in [
            "onclick",
            "onerror",
            "<script",
            "tracker.example",
            "somebody",
        ] {
            assert!(!text.contains(bad), "kept {bad}: {text}");
        }
        assert!(text.contains("hi"));
    }
}
