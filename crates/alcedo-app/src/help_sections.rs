//! Sections an extension adds to the in-app help guide, merged into the
//! bundled HTML. Shared by the GNOME help window and the desktop's help page.
//! Pure. Moved from `alcedo-ui/src/extension.rs`.

/// The plain text of a guide page, as the model in an extension's help
/// reads it. Lives in `alcedo-html` (GTK-free); re-exported so an app crate
/// needs no dependency of its own for it.
pub use alcedo_html::help_guide_text;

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
}
