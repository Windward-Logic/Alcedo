//! The help window's page: the bundled `index.html`, served on the mail
//! origin at `/help/?theme=light` or `/help/?theme=dark` (decision 12).
//!
//! Pure, like [`crate::protocol`]: every header is unit-tested. The page is
//! a trusted file of the app, but it still gets a policy that loads nothing:
//! no picture, font, frame, connection or form, and no script but its one
//! inline script, allowed by the hash of its text, worked out here at
//! start-up from the file itself. It never gets IPC: the `help` window is in
//! no capability, and the origin guard refuses the mail origin.

use alcedo_app::contract::ThemeName;
use std::sync::Arc;

use alcedo_app::help_sections::{
    HelpPageSections, HelpSectionSpec, help_guide_text, merge_help_sections,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use tauri::http::{Response, header};

use crate::protocol::{not_found, with_common_headers};

/// The path of the help page on the mail origin.
pub const HELP_PATH: &str = "/help/";

/// The bundled guide.
const HELP_HTML: &str = include_str!("../../../../data/resources/help/index.html");

/// The page's root element, and the same in the dark theme (GNOME adds the
/// class with injected script; here the page is served with it).
const LIGHT_ROOT: &str = r#"<html lang="en">"#;
const DARK_ROOT: &str = r#"<html lang="en" class="dark">"#;

const SCRIPT_OPEN: &str = "<script>";
const SCRIPT_CLOSE: &str = "</script>";

/// The query that names `theme` in the page's address.
pub fn theme_query(theme: ThemeName) -> &'static str {
    match theme {
        ThemeName::Light => "theme=light",
        ThemeName::Dark => "theme=dark",
    }
}

/// The help page in both themes, and its policy. Made once, at start-up.
#[derive(Debug)]
pub struct HelpPage {
    light: String,
    dark: String,
    csp: String,
    /// The page's prose, for an extension that reads the guide.
    guide_text: Arc<str>,
    /// The sections extensions added that this page has: none when it is
    /// the bundled page alone.
    sections: HelpPageSections,
}

impl HelpPage {
    /// The bundled page, or `None` when it is not as this code expects (one
    /// inline script and nothing else that runs, the usual root element).
    pub fn bundled() -> Option<Self> {
        Self::from_html(HELP_HTML)
    }

    /// The bundled page with the extensions' `sections` merged in. A merged
    /// page that is not as this code expects is not served: the bundled page
    /// is, and the warning names the sections.
    pub fn with_sections(sections: &[HelpSectionSpec]) -> Option<Self> {
        let merged = Self::from_html(&merge_help_sections(HELP_HTML, sections)).map(|page| Self {
            sections: HelpPageSections::new(sections),
            ..page
        });
        merged.or_else(|| {
            let ids: Vec<&str> = sections.iter().map(|section| section.id.as_str()).collect();
            tracing::warn!(
                sections = ?ids,
                "the help page with these sections is not as expected; showing it without them"
            );
            Self::bundled()
        })
    }

    fn from_html(html: &str) -> Option<Self> {
        // A checkout on Windows can turn line ends into CR LF. The browser
        // reads CR LF as LF before it hashes a script, so the page is served
        // and hashed with LF alone, the same on every system.
        let light = html.replace("\r\n", "\n");
        let script = only_inline_script(&light)?;
        if light.matches(LIGHT_ROOT).count() != 1 {
            return None;
        }
        let dark = light.replacen(LIGHT_ROOT, DARK_ROOT, 1);
        Some(Self {
            csp: help_csp(&script_hash(script)),
            guide_text: help_guide_text(&light).into(),
            sections: HelpPageSections::default(),
            light,
            dark,
        })
    }

    /// The sections extensions added that this page has, so Help may be
    /// opened at them.
    pub fn sections(&self) -> HelpPageSections {
        self.sections.clone()
    }

    /// The plain text of the page this app serves: the bundled guide and the
    /// sections merged into it, the same text for every call.
    pub fn guide_text(&self) -> Arc<str> {
        self.guide_text.clone()
    }

    /// The answer for a request to `path` with `query`, when the path is
    /// the help page's or under it; `None` for every other path. Only the
    /// page itself, in one of the two themes, is served: anything else under
    /// `/help` is a 404.
    pub fn response(&self, path: &str, query: Option<&str>) -> Option<Response<Vec<u8>>> {
        if path != "/help" && !path.starts_with("/help/") {
            return None;
        }
        let page = match (path, query) {
            (HELP_PATH, Some(query)) if query == theme_query(ThemeName::Light) => &self.light,
            (HELP_PATH, Some(query)) if query == theme_query(ThemeName::Dark) => &self.dark,
            _ => return Some(not_found()),
        };
        Some(
            with_common_headers(Response::builder())
                .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                .header(header::CONTENT_SECURITY_POLICY, &self.csp)
                .body(page.clone().into_bytes())
                .unwrap_or_else(|_| not_found()),
        )
    }
}

/// Decision 12's policy: nothing loads, the one script runs by its hash.
fn help_csp(script_hash: &str) -> String {
    format!(
        "default-src 'none'; style-src 'unsafe-inline'; script-src 'sha256-{script_hash}'; \
         img-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
    )
}

/// The text of the page's one script, if it has exactly one, written as a
/// bare `<script>` (no `src`, no other attribute), and no `on…=` handler.
fn only_inline_script(html: &str) -> Option<&str> {
    let lower = html.to_ascii_lowercase();
    if lower.matches("<script").count() != 1 || has_event_handler(&lower) {
        return None;
    }
    let start = html.find(SCRIPT_OPEN)? + SCRIPT_OPEN.len();
    let length = html[start..].find(SCRIPT_CLOSE)?;
    Some(&html[start..start + length])
}

/// Whether a tag in `lower` carries an `on…=` attribute.
fn has_event_handler(lower: &str) -> bool {
    lower.split('<').skip(1).any(|tag| {
        let tag = tag.split('>').next().unwrap_or("");
        tag.split_whitespace().skip(1).any(|word| {
            word.strip_prefix("on")
                .is_some_and(|rest| rest.contains('=') && rest.starts_with(char::is_alphabetic))
        })
    })
}

/// SHA-256 of the script's text, base64, as a CSP hash source wants it.
fn script_hash(script: &str) -> String {
    let digest = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, script.as_bytes());
    STANDARD.encode(digest.as_ref())
}

#[cfg(test)]
mod tests {
    use alcedo_app::contract::{HelpPlace, HelpTopic};
    use tauri::http::StatusCode;

    use super::*;

    fn page() -> HelpPage {
        HelpPage::bundled().expect("the bundled help page is as expected")
    }

    fn header_of(response: &Response<Vec<u8>>, name: header::HeaderName) -> String {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string()
    }

    fn served(path: &str, query: Option<&str>) -> Response<Vec<u8>> {
        page().response(path, query).expect("a help path")
    }

    fn directives(csp: &str) -> Vec<(String, Vec<String>)> {
        csp.split(';')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .map(|part| {
                let mut words = part.split_whitespace().map(str::to_string);
                (words.next().unwrap(), words.collect())
            })
            .collect()
    }

    #[test]
    fn the_help_csp_allows_only_its_own_script() {
        let response = served(HELP_PATH, Some("theme=light"));
        let csp = header_of(&response, header::CONTENT_SECURITY_POLICY);

        // The hash is the script's own, worked out apart from the code above.
        let html = String::from_utf8(response.body().clone()).unwrap();
        let script = html
            .split("<script>")
            .nth(1)
            .and_then(|rest| rest.split("</script>").next())
            .unwrap();
        let expected = STANDARD.encode(
            aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, script.as_bytes()).as_ref(),
        );

        let want = [
            ("default-src", vec!["'none'".to_string()]),
            ("style-src", vec!["'unsafe-inline'".to_string()]),
            ("script-src", vec![format!("'sha256-{expected}'")]),
            ("img-src", vec!["'none'".to_string()]),
            ("base-uri", vec!["'none'".to_string()]),
            ("form-action", vec!["'none'".to_string()]),
            ("frame-ancestors", vec!["'none'".to_string()]),
        ]
        .map(|(name, values)| (name.to_string(), values));
        assert_eq!(directives(&csp), want, "{csp}");
        // No source names a place to load from: everything else falls back
        // to default-src 'none' (connect, font, frame, media, object, worker).
        for word in [
            "http",
            "https:",
            "data:",
            "blob:",
            "'self'",
            "*",
            "unsafe-eval",
        ] {
            assert!(!csp.contains(word), "{word} in {csp}");
        }
        assert_eq!(
            header_of(&response, header::X_CONTENT_TYPE_OPTIONS),
            "nosniff"
        );
        assert_eq!(header_of(&response, header::REFERRER_POLICY), "no-referrer");
        assert_eq!(
            header_of(&response, header::CONTENT_TYPE),
            "text/html; charset=utf-8"
        );
    }

    #[test]
    fn the_bundled_page_has_one_inline_script_and_names_nothing_to_load() {
        let lower = HELP_HTML.to_ascii_lowercase();
        assert_eq!(lower.matches("<script").count(), 1);
        assert!(HELP_HTML.contains("<script>\n"), "a bare <script>, no src");
        assert!(!has_event_handler(&lower));
        for remote in [
            "src=", "url(", "@import", "<link", "<iframe", "<img", "<form",
        ] {
            assert!(!lower.contains(remote), "{remote} in the help page");
        }
        // Every link is to a section of the page itself.
        for href in lower.split("href=\"").skip(1) {
            assert!(href.starts_with('#'), "a link off the page: {href:.40}");
        }
    }

    #[test]
    fn every_topic_has_its_section_and_contents_link() {
        for topic in HelpTopic::ALL {
            let anchor = HelpPlace::Topic(topic).anchor().to_string();
            assert!(HELP_HTML.contains(&format!("id=\"{anchor}\"")), "{anchor}");
            assert!(
                HELP_HTML.contains(&format!("href=\"#{anchor}\"")),
                "{anchor}"
            );
        }
    }

    #[test]
    fn a_page_that_is_not_as_expected_is_not_served() {
        let two = HELP_HTML.replacen("</body>", "<script>x()</script></body>", 1);
        let external = HELP_HTML.replacen("<script>", "<script src=\"x.js\"></script><script>", 1);
        let handler = HELP_HTML.replacen("<body>", "<body onload=\"x()\">", 1);
        let no_root = HELP_HTML.replacen(LIGHT_ROOT, "<html>", 1);
        for html in [two, external, handler, no_root] {
            assert!(HelpPage::from_html(&html).is_none());
        }
    }

    fn section(html: &str) -> HelpSectionSpec {
        HelpSectionSpec {
            id: "added".into(),
            nav_label: "Added".into(),
            html: html.into(),
            after: "search".into(),
        }
    }

    #[test]
    fn help_page_with_sections_keeps_its_one_script() {
        let merged = HelpPage::with_sections(&[section("<h2>Added section</h2>")]).unwrap();

        assert_eq!(merged.csp, page().csp, "the same script hash");
        for served in [&merged.light, &merged.dark] {
            assert!(served.contains("<h2>Added section</h2>"));
            assert!(served.contains("<a href=\"#added\">Added</a>"));
            assert_eq!(served.matches("<script").count(), 1);
        }
    }

    #[test]
    fn the_guide_text_includes_extension_sections() {
        let bundled = page().guide_text();
        let merged =
            HelpPage::with_sections(&[section("<h2>Added section</h2><p>Added prose.</p>")])
                .unwrap()
                .guide_text();

        assert!(!bundled.contains("Added prose."));
        assert!(merged.contains("Added prose."));
        assert!(merged.contains("Added section"));
        assert!(merged.len() > bundled.len());
        assert!(
            !merged.contains("<h2") && !merged.contains("function mark"),
            "prose only: no markup, no script"
        );
        // A section the page cannot take falls back to the bundled guide.
        let refused = HelpPage::with_sections(&[section("<script>x()</script>")]).unwrap();
        assert_eq!(refused.guide_text(), bundled);
    }

    #[test]
    fn a_section_with_a_script_or_handler_falls_back_to_the_bundled_page() {
        for html in ["<script>x()</script>", "<p onclick=\"x()\">Added</p>"] {
            let served = HelpPage::with_sections(&[section(html)]).unwrap();

            assert_eq!(served.light, page().light, "{html}");
            assert_eq!(served.csp, page().csp, "{html}");
        }
    }

    #[test]
    fn windows_line_ends_give_the_same_page_and_hash() {
        let crlf = HELP_HTML.replace('\n', "\r\n");
        let from_crlf = HelpPage::from_html(&crlf).unwrap();
        assert_eq!(from_crlf.csp, page().csp);
        assert_eq!(from_crlf.light, page().light);
    }

    #[test]
    fn the_help_route_serves_only_index() {
        let light = served(HELP_PATH, Some("theme=light"));
        assert_eq!(light.status(), StatusCode::OK);
        assert_eq!(
            light.body(),
            HELP_HTML.replace("\r\n", "\n").as_bytes(),
            "the bundled file as it is"
        );
        let dark = served(HELP_PATH, Some("theme=dark"));
        assert_eq!(dark.status(), StatusCode::OK);
        let dark = String::from_utf8(dark.body().clone()).unwrap();
        assert!(dark.starts_with("<!DOCTYPE html>\n<html lang=\"en\" class=\"dark\">"));
        assert_eq!(dark.replacen(DARK_ROOT, LIGHT_ROOT, 1), HELP_HTML);

        for (path, query) in [
            (HELP_PATH, None),
            (HELP_PATH, Some("")),
            (HELP_PATH, Some("theme=blue")),
            (HELP_PATH, Some("theme=dark&x=1")),
            (HELP_PATH, Some("x=1&theme=dark")),
            (HELP_PATH, Some("theme=Dark")),
            ("/help", Some("theme=light")),
            ("/help/index.html", Some("theme=light")),
            ("/help/../msg/1", Some("theme=light")),
            ("/help//", Some("theme=light")),
            ("/help/editor.js", None),
        ] {
            let response = served(path, query);
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path} {query:?}");
            assert!(response.body().is_empty(), "{path}");
        }
        for path in ["/", "/helpx", "/msg/1", "/compose/1", "/avatar/x"] {
            assert!(page().response(path, None).is_none(), "{path}");
        }
    }
}
