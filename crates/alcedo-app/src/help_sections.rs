//! Sections an extension adds to the in-app help guide, merged into the
//! bundled HTML. Shared by the GNOME help window and the desktop's help page.
//! Pure. Moved from `alcedo-ui/src/extension.rs`.

/// The plain text of a guide page, as the model in an extension's help
/// reads it. Lives in `alcedo-html` (GTK-free); re-exported so an app crate
/// needs no dependency of its own for it.
pub use alcedo_html::help_guide_text;

use std::sync::Arc;

use crate::contract::{HelpPlace, HelpTopic};

/// The longest id of an added section that can be opened by name.
const MAX_SECTION_ID_LEN: usize = 64;

/// A section added to the help guide.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelpSectionSpec {
    /// Anchor id of the section.
    pub id: String,
    pub nav_label: String,
    /// The section body, without the enclosing `<section>` tag.
    pub html: String,
    /// The section is inserted after this existing section id.
    pub after: String,
}

/// The sections extensions added to the help page the app serves, by id.
/// Help opens only at one of these or at a bundled [`HelpTopic`], never at
/// other text. Made once at start-up, from the page actually served.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HelpPageSections {
    added: Arc<[String]>,
}

impl HelpPageSections {
    /// The ids of `sections` that can be named: 1 to 64 lower-case ASCII
    /// letters, digits, `-` or `_` (so the id is the same in an address's
    /// fragment), and not a bundled topic's (the topic is the one opened).
    pub fn new(sections: &[HelpSectionSpec]) -> Self {
        let mut added: Vec<String> = Vec::new();
        for section in sections {
            let id = section.id.as_str();
            if is_nameable(id)
                && HelpTopic::from_anchor(id).is_none()
                && !added.iter().any(|known| known == id)
            {
                added.push(id.to_owned());
            }
        }
        Self {
            added: added.into(),
        }
    }

    /// The place `anchor` names: a bundled topic first, then an added
    /// section; `None` for any other text.
    pub fn place(&self, anchor: &str) -> Option<HelpPlace> {
        if let Some(topic) = HelpTopic::from_anchor(anchor) {
            return Some(HelpPlace::Topic(topic));
        }
        self.added
            .iter()
            .any(|id| id == anchor)
            .then(|| HelpPlace::Added(anchor.to_owned()))
    }
}

fn is_nameable(id: &str) -> bool {
    (1..=MAX_SECTION_ID_LEN).contains(&id.len())
        && id.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
}

/// Insert extension sections into the help HTML, after the sections they name.
/// A section whose anchor is missing is appended at the end of `<main>`.
pub fn merge_help_sections(html: &str, sections: &[HelpSectionSpec]) -> String {
    let mut html = html.to_string();
    for section in sections {
        let body = format!(
            "\n\n      <section id=\"{}\">\n{}\n      </section>",
            section.id, section.html
        );
        let section_at = html
            .find(&format!("<section id=\"{}\">", section.after))
            .and_then(|start| html[start..].find("</section>").map(|end| start + end));
        match section_at {
            Some(end) => html.insert_str(end + "</section>".len(), &body),
            None => {
                if let Some(main_end) = html.find("</main>") {
                    html.insert_str(main_end, &format!("{body}\n    "));
                }
            }
        }
        let link = format!(
            "\n      <a href=\"#{}\">{}</a>",
            section.id, section.nav_label
        );
        let nav_anchor = format!("<a href=\"#{}\">", section.after);
        let nav_at = html
            .find(&nav_anchor)
            .and_then(|start| html[start..].find("</a>").map(|end| start + end));
        match nav_at {
            Some(end) => html.insert_str(end + "</a>".len(), &link),
            None => {
                if let Some(nav_end) = html.find("</nav>") {
                    html.insert_str(nav_end, &format!("{link}\n    "));
                }
            }
        }
    }
    html
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "<nav>\n      <a href=\"#a\">A</a>\n      <a href=\"#c\">C</a>\n    </nav>\n    <main>\n      <section id=\"a\">\n        <h2>A</h2>\n      </section>\n\n      <section id=\"c\">\n        <h2>C</h2>\n      </section>\n    </main>";

    fn section(id: &str, after: &str) -> HelpSectionSpec {
        HelpSectionSpec {
            id: id.into(),
            nav_label: "Added".into(),
            html: format!("<h2>{id}</h2>"),
            after: after.into(),
        }
    }

    #[test]
    fn help_section_lands_after_the_named_section_and_nav_link() {
        let html = merge_help_sections(PAGE, &[section("b", "a")]);
        let a = html.find("<section id=\"a\">").unwrap();
        let b = html.find("<section id=\"b\">").unwrap();
        let c = html.find("<section id=\"c\">").unwrap();
        assert!(a < b && b < c);
        let nav_a = html.find("href=\"#a\"").unwrap();
        let nav_b = html.find("href=\"#b\"").unwrap();
        let nav_c = html.find("href=\"#c\"").unwrap();
        assert!(nav_a < nav_b && nav_b < nav_c);
    }

    #[test]
    fn help_section_with_unknown_anchor_is_appended() {
        let html = merge_help_sections(PAGE, &[section("z", "missing")]);
        let z = html.find("<section id=\"z\">").unwrap();
        assert!(z > html.find("<section id=\"c\">").unwrap());
        assert!(z < html.find("</main>").unwrap());
        assert!(html.find("href=\"#z\"").unwrap() < html.find("</nav>").unwrap());
    }

    #[test]
    fn no_sections_leaves_html_unchanged() {
        assert_eq!(merge_help_sections(PAGE, &[]), PAGE);
    }

    #[test]
    fn help_opens_only_at_a_topic_or_a_section_the_page_has() {
        let sections = HelpPageSections::new(&[
            section("echo-guide", "overview"),
            section("own_part2", "rules"),
            // A topic's id names the topic, not the added section.
            section("rules", "overview"),
            // Ids an address would change, or too long: never named.
            section("Echo", "overview"),
            section("a b", "overview"),
            section("x#y", "overview"),
            section(&"a".repeat(65), "overview"),
            section("", "overview"),
        ]);
        let table: [(&str, Option<HelpPlace>); 12] = [
            ("echo-guide", Some(HelpPlace::Added("echo-guide".into()))),
            ("own_part2", Some(HelpPlace::Added("own_part2".into()))),
            ("rules", Some(HelpPlace::Topic(HelpTopic::Rules))),
            ("overview", Some(HelpPlace::Topic(HelpTopic::Overview))),
            ("Echo", None),
            ("a b", None),
            ("x#y", None),
            (&"a".repeat(65), None),
            ("", None),
            ("javascript:alert(1)", None),
            ("echo-guide ", None),
            ("elsewhere", None),
        ];
        for (anchor, expected) in table {
            assert_eq!(sections.place(anchor), expected, "{anchor:?}");
        }
        let longest = "a".repeat(64);
        assert_eq!(
            HelpPageSections::new(&[section(&longest, "x")]).place(&longest),
            Some(HelpPlace::Added(longest.clone()))
        );
        assert_eq!(HelpPageSections::default().place("echo-guide"), None);
    }

    #[test]
    fn a_place_is_found_by_its_own_anchor() {
        let sections = HelpPageSections::new(&[section("echo-guide", "overview")]);
        for topic in HelpTopic::ALL {
            let place = HelpPlace::Topic(topic);
            assert_eq!(sections.place(place.anchor()), Some(place));
        }
        let added = HelpPlace::Added("echo-guide".into());
        assert_eq!(sections.place(added.anchor()), Some(added));
    }
}
