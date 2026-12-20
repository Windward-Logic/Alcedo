//! The links of a mail document: where each goes and what it says.
//!
//! Reads only HTML that [`crate::sanitize_html`] wrote (and what is made from
//! it), where attribute values are quoted, comments and scripts are gone and a
//! `<` in text is written `&lt;`.

use url::Url;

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

/// `html` with the address of every link as its `title`, which a web view shows
/// as the tooltip. A `title` the sender wrote is dropped, as it could name
/// another address. All but the `<a>` tags is copied as it is. The result may
/// be longer than `html`, by a few times its addresses at most.
pub fn title_links_with_address(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        let Some(length) = find_tag_end(&rest[start..]) else {
            break;
        };
        out.push_str(&rest[..start]);
        let tag = &rest[start..start + length];
        rest = &rest[start + length..];
        if tag_name(tag) == ("a".to_string(), false) {
            push_titled_anchor(&mut out, tag);
        } else {
            out.push_str(tag);
        }
    }
    out.push_str(rest);
    out
}

fn push_titled_anchor(out: &mut String, tag: &str) {
    out.push_str("<a");
    for (name, source) in attribute_sources(tag) {
        if !name.eq_ignore_ascii_case("title") {
            out.push(' ');
            out.push_str(source);
        }
    }
    if let Some(href) = parse_tag_attributes(tag).get("href") {
        out.push_str(" title=\"");
        out.push_str(&escape_attribute(&opened_address(&decode_entities(href))));
        out.push('"');
    }
    out.push('>');
}

/// The address `href` opens, as a browser writes it: a host with letters that
/// only look like another's shows as `xn--…`, and characters that would turn
/// the text around are escaped.
fn opened_address(href: &str) -> String {
    Url::parse(href).map_or_else(|_| href.to_string(), String::from)
}

/// The attributes of a whole opening tag, in order: each one's name, and all of
/// it as written.
fn attribute_sources(tag: &str) -> Vec<(&str, &str)> {
    let is_gap = |ch: char| ch.is_ascii_whitespace() || ch == '/';
    let inner = tag.trim_start_matches('<').trim_end_matches('>');
    let mut rest = inner.trim_start_matches(|ch| !is_gap(ch));
    let mut sources = Vec::new();
    loop {
        rest = rest.trim_start_matches(is_gap);
        if rest.is_empty() {
            return sources;
        }
        let mut quote = None;
        let end = rest
            .find(|ch: char| {
                match quote {
                    Some(open) if ch == open => quote = None,
                    None if ch == '"' || ch == '\'' => quote = Some(ch),
                    _ => {}
                }
                quote.is_none() && ch.is_ascii_whitespace()
            })
            .unwrap_or(rest.len());
        let source = &rest[..end];
        rest = &rest[end..];
        let name = source.split('=').next().unwrap_or_default();
        sources.push((name, source));
    }
}

fn escape_attribute(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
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

    fn titled(html: &str) -> String {
        title_links_with_address(&sanitize_html(html, SanitizeOptions::default()))
    }

    /// The `title` and the `href` of the first link, read as a browser would.
    fn title_and_href(html: &str) -> (Option<String>, Option<String>) {
        let start = html.find("<a").expect("a link");
        let tag = &html[start..start + find_tag_end(&html[start..]).expect("a whole tag")];
        let attributes = parse_tag_attributes(tag);
        let read = |name: &str| attributes.get(name).map(|value| decode_entities(value));
        (read("title"), read("href"))
    }

    #[test]
    fn replaces_the_senders_title_with_the_address() {
        let address = "https://evil.example/?title=1";
        for anchor in [
            r#"<a title="https://bank.example" href="https://evil.example/?title=1">x</a>"#,
            r#"<a href="https://evil.example/?title=1" TITLE='https://bank.example'>x</a>"#,
            r#"<a class="a title=&quot;https://kept.example&quot;" title="https://bank.example" href="https://evil.example/?title=1">x</a>"#,
            r#"<a title="a > b https://bank.example" href="https://evil.example/?title=1">x</a>"#,
        ] {
            let html = titled(anchor);
            let expected = Some(address.to_string());
            assert_eq!(
                title_and_href(&html),
                (expected.clone(), expected),
                "{html}"
            );
            assert!(!html.contains("bank.example"), "{html}");
        }
        assert!(!titled(r#"<a title="https://bank.example">x</a>"#).contains("title"));
    }

    #[test]
    fn gives_a_link_without_a_title_its_address() {
        for address in ["https://a.example/b", "mailto:jo@a.example"] {
            let html = titled(&format!(r#"<p><a href="{address}">x</a></p>"#));
            assert_eq!(title_and_href(&html).0.as_deref(), Some(address), "{html}");
        }
    }

    #[test]
    fn an_address_that_only_looks_like_another_shows_as_what_it_opens() {
        for (href, shown) in [
            // The first "а" is Cyrillic.
            ("https://pаypal.example/", "https://xn--pypal-4ve.example/"),
            (
                "https://a.example/\u{202e}moc.knab",
                "https://a.example/%E2%80%AEmoc.knab",
            ),
        ] {
            let html = titled(&format!(r#"<a href="{href}">x</a>"#));
            assert_eq!(title_and_href(&html).0.as_deref(), Some(shown), "{html}");
        }
    }

    #[test]
    fn escapes_the_address() {
        // No whole address, so it is shown as written: the escaping is all ours.
        let html = title_links_with_address(
            r#"<a href="x?b=1&amp;c=&quot; y=&quot;&lt;i&gt;&amp;lt;">x</a>"#,
        );
        let address = Some(r#"x?b=1&c=" y="<i>&lt;"#.to_string());
        assert_eq!(title_and_href(&html), (address.clone(), address), "{html}");
    }

    #[test]
    fn leaves_everything_else_alone() {
        for html in [
            r#"a &lt;b&gt; title="x" é"#,
            r#"<abbr title="HyperText">HTML</abbr><img alt="a > b" src="cid:x">"#,
            r#"<style>a { color: red }</style><area title="x"></a>"#,
            r#"<p>cut <a title="x" href="https://a.example/"#,
        ] {
            assert_eq!(title_links_with_address(html), html);
        }
    }
}
