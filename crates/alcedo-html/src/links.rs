//! The links of a mail document: where each goes and what it says.
//!
//! Reads only HTML that [`crate::sanitize_html`] wrote (and what is made from
//! it), where attribute values are quoted, comments and scripts are gone and a
//! `<` in text is written `&lt;`.

use crate::trackers::{find_tag_end, parse_tag_attributes};

/// One `<a href>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentLink {
    pub href: String,
    /// The text the link shows, with the `alt` of its images.
    pub text: String,
}

/// Elements that put a gap between the words on either side.
const BREAKING_TAGS: &[&str] = &[
    "article",
    "blockquote",
    "br",
    "center",
    "div",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
    "li",
    "ol",
    "p",
    "pre",
    "section",
    "table",
    "tbody",
    "td",
    "th",
    "thead",
    "tr",
    "ul",
];

pub fn document_links(html: &str) -> Vec<DocumentLink> {
    let mut links = Vec::new();
    let mut open: Option<DocumentLink> = None;
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        append(&mut open, &rest[..start]);
        let Some(length) = find_tag_end(&rest[start..]) else {
            rest = "";
            break;
        };
        let tag = &rest[start..start + length];
        rest = &rest[start + length..];
        let (name, closes) = tag_name(tag);
        if name == "a" {
            links.extend(open.take());
            if !closes {
                open = parse_tag_attributes(tag)
                    .get("href")
                    .map(|href| DocumentLink {
                        href: decode_entities(href),
                        text: String::new(),
                    });
            }
        } else if name == "img" {
            if let Some(alt) = parse_tag_attributes(tag).get("alt") {
                append(&mut open, &format!(" {alt} "));
            }
        } else if BREAKING_TAGS.contains(&name.as_str()) {
            append(&mut open, " ");
        }
    }
    append(&mut open, rest);
    links.extend(open);
    links
}

fn append(open: &mut Option<DocumentLink>, text: &str) {
    if let Some(link) = open {
        link.text.push_str(&decode_entities(text));
    }
}

/// The element's name in lower case, and whether the tag closes it.
fn tag_name(tag: &str) -> (String, bool) {
    let inner = tag.trim_start_matches('<');
    let closes = inner.starts_with('/');
    let name = inner
        .trim_start_matches('/')
        .split(|ch: char| ch.is_ascii_whitespace() || ch == '/' || ch == '>')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    (name, closes)
}

/// The entities the sanitiser writes. `&amp;` goes last, so that an escaped
/// entity stays as the text it was.
fn decode_entities(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", "\u{a0}")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SanitizeOptions, sanitize_html};

    fn links(html: &str) -> Vec<(String, String)> {
        let clean = sanitize_html(html, SanitizeOptions::default());
        document_links(&clean)
            .into_iter()
            .map(|link| (link.href, link.text))
            .collect()
    }

    fn one(href: &str, text: &str) -> Vec<(String, String)> {
        vec![(href.to_string(), text.to_string())]
    }

    #[test]
    fn text_is_gathered_from_the_markup_inside_a_link() {
        assert_eq!(
            links(
                r#"<p><a href="https://a.example/x"><b>pay</b><span>pal.com</span></a> after</p>"#
            ),
            one("https://a.example/x", "paypal.com")
        );
    }

    #[test]
    fn blocks_and_line_breaks_separate_the_words_of_a_link() {
        assert_eq!(
            links(
                r#"<a href="https://a.example/"><div>Acme</div><div>acme.com</div>one<br>two</a>"#
            ),
            one("https://a.example/", " Acme  acme.com one two")
        );
    }

    #[test]
    fn entities_in_the_address_and_the_text_are_read_back() {
        assert_eq!(
            links(r#"<a href="https://a.example/?b=1&amp;c=2">R&amp;D &lt;news&gt;</a>"#),
            one("https://a.example/?b=1&c=2", "R&D <news>")
        );
    }

    #[test]
    fn a_greater_than_sign_in_an_attribute_does_not_end_the_tag() {
        assert_eq!(
            links(r#"<a title="a > b" href="https://a.example/">here</a>"#),
            one("https://a.example/", "here")
        );
    }

    #[test]
    fn images_count_by_their_alt_text() {
        assert_eq!(
            links(r#"<a href="https://a.example/"><img src="cid:logo" alt="acme.com"></a>"#),
            one("https://a.example/", " acme.com ")
        );
    }

    #[test]
    fn letters_of_several_bytes_beside_tags_are_kept_whole() {
        assert_eq!(
            links(r#"<p>é<a href="https://a.example/é"><b>ü</b>日本</a>é</p>"#),
            one("https://a.example/é", "ü日本")
        );
    }

    #[test]
    fn a_document_cut_off_in_a_link_or_a_tag_still_reads() {
        let found = |html| {
            document_links(html)
                .into_iter()
                .map(|link| link.text)
                .collect::<Vec<_>>()
        };

        assert_eq!(
            found(r#"<a href="https://a.example/">never closed é"#),
            ["never closed é"]
        );
        assert_eq!(
            found(r#"<a href="https://a.example/">cut <img alt="é"#),
            ["cut "]
        );
        assert_eq!(found("<a href=\"é"), Vec::<String>::new());
        assert_eq!(found("<"), Vec::<String>::new());
    }

    #[test]
    fn anchors_without_an_address_are_not_links() {
        assert_eq!(links(r#"<a name="top">top</a> text"#), Vec::new());
    }
}
