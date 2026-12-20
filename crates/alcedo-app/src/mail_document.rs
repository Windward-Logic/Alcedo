//! The mail document a web front end shows in its sandboxed frame: the body
//! chosen, inline images pointed at `/cid/<sha256>` on the mail origin,
//! sanitised, themed, and every link showing its address and asking for a new
//! window.

use std::collections::HashMap;

use alcedo_html::{
    cid_map_key, html_has_remote_images, rewrite_cid_urls_with_prefix, title_links_with_address,
};

use crate::list_density::ListDensity;
use crate::reader_body::{CanvasPaint, build_reader_wrapped_document, prepare_body};

/// Path prefix the protocol handler serves inline images from.
pub const CID_PATH_PREFIX: &str = "/cid/";

/// Path prefix the protocol handler serves a composer's Markdown preview from.
pub const PREVIEW_PATH_PREFIX: &str = "/preview/";

/// Makes every link ask for a new window, which the app catches and opens in
/// the system browser. The sanitiser drops `target` from links, so none can
/// override it.
const BASE_TARGET: &str = r#"<base target="_blank">"#;

/// A message body as the engine sent it, minus attachment bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MailBody {
    pub html: String,
    pub text: String,
    /// Content-ID (without angle brackets) → SHA-256 of the inline part.
    pub cid_to_sha: HashMap<String, String>,
}

impl MailBody {
    pub fn new(html: String, text: String, cids: &[(Option<String>, String)]) -> Self {
        let cid_to_sha = cids
            .iter()
            .filter_map(|(cid, sha)| {
                let key = cid_map_key(cid.as_deref()?);
                (!key.is_empty()).then(|| (key, sha.clone()))
            })
            .collect();
        Self {
            html,
            text,
            cid_to_sha,
        }
    }

    /// True when the HTML body asks for images from the network.
    pub fn has_remote_images(&self) -> bool {
        let prepared = prepare_body(Some(&self.html), &self.text);
        prepared.is_html && html_has_remote_images(&prepared.source)
    }
}

/// A finished document and whether it was made with remote images allowed
/// (the protocol handler's CSP follows it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedDocument {
    pub html: String,
    pub allows_remote_images: bool,
}

/// How the document should look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentLook {
    pub paint: CanvasPaint,
    pub density: ListDensity,
    pub font_px: i32,
}

pub fn prepare_mail_document(
    body: &MailBody,
    allow_remote: bool,
    look: &DocumentLook,
) -> PreparedDocument {
    let prepared = prepare_body(Some(&body.html), &body.text);
    let source = if prepared.is_html {
        rewrite_cid_urls_with_prefix(&prepared.source, &body.cid_to_sha, CID_PATH_PREFIX)
    } else {
        prepared.source
    };
    let wrapped = title_links_with_address(&build_reader_wrapped_document(
        &source,
        allow_remote,
        &look.paint,
        look.density,
        look.font_px,
    ));
    PreparedDocument {
        html: wrapped.replacen("<head>", &format!("<head>\n{BASE_TARGET}"), 1),
        allows_remote_images: allow_remote,
    }
}

/// The Markdown `source` of a message being written, rendered by
/// `alcedo-html` and made into a document like a received mail's: sanitised
/// twice, no remote images, and links that ask for a new window.
pub fn prepare_preview_document(source: &str, look: &DocumentLook) -> PreparedDocument {
    let body = MailBody {
        html: alcedo_html::markdown_to_html(source),
        text: source.to_string(),
        cid_to_sha: HashMap::new(),
    };
    prepare_mail_document(&body, false, look)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock_rich::{
        HOSTILE_CASES, HOSTILE_TRACKER_URL, INLINE_IMAGE_CID, NEWSLETTER_IMAGE_URL,
        rich_standard_mails,
    };

    fn look() -> DocumentLook {
        DocumentLook {
            paint: CanvasPaint {
                scheme: "light",
                canvas: "#ffffff".into(),
                text: "#1e1e1e".into(),
                link: "#1c71d8".into(),
            },
            density: ListDensity::Comfortable,
            font_px: 14,
        }
    }

    fn html_body(html: &str) -> MailBody {
        MailBody::new(html.to_string(), String::new(), &[])
    }

    #[test]
    fn every_link_opens_a_new_window() {
        let doc = prepare_mail_document(
            &html_body(r#"<a href="https://example.com" target="_self">x</a>"#),
            false,
            &look(),
        );
        assert!(doc.html.contains(BASE_TARGET));
        assert!(!doc.html.contains("_self"), "link targets are dropped");
    }

    #[test]
    fn a_plain_text_link_shows_its_address() {
        let body = MailBody::new(
            String::new(),
            "see https://example.com/a?b=1&c=2".into(),
            &[],
        );
        let doc = prepare_mail_document(&body, false, &look());
        assert!(
            doc.html
                .contains(r#"title="https://example.com/a?b=1&amp;c=2""#),
            "{}",
            doc.html
        );
    }

    #[test]
    fn hostile_mails_lose_scripts_handlers_and_tracker_requests() {
        let tracker_host = HOSTILE_TRACKER_URL
            .trim_start_matches("https://")
            .split('/')
            .next()
            .unwrap();
        for case in HOSTILE_CASES {
            let doc = prepare_mail_document(&html_body(case.html), false, &look()).html;
            let lower = doc.to_ascii_lowercase();
            assert!(!lower.contains("<script"), "{}: script kept", case.name);
            assert!(!lower.contains("onerror"), "{}: handler kept", case.name);
            assert!(!lower.contains("javascript:"), "{}: js url kept", case.name);
            assert!(!lower.contains("<iframe"), "{}: iframe kept", case.name);
            assert!(!lower.contains("<form"), "{}: form kept", case.name);
            assert!(!lower.contains("http-equiv"), "{}: meta kept", case.name);
            assert!(!lower.contains(tracker_host), "{}: tracker kept", case.name);
        }
    }

    #[test]
    fn inline_images_point_at_the_mail_origin() {
        let mail = &rich_standard_mails()[1];
        let cids: Vec<_> = mail
            .body
            .cids
            .iter()
            .map(|c| (c.cid.clone(), c.sha256.clone()))
            .collect();
        let body = MailBody::new(mail.body.html.clone(), mail.body.text.clone(), &cids);
        let doc = prepare_mail_document(&body, false, &look()).html;
        let sha = &mail.body.cids[0].sha256;
        assert!(doc.contains(&format!("src=\"/cid/{sha}\"")), "{doc}");
        assert!(!doc.contains(&format!("cid:{INLINE_IMAGE_CID}")));
    }

    #[test]
    fn control_mail_image_is_kept_only_when_allowed() {
        let mail = crate::mock_rich::remote_image_control_mail("https://127.0.0.1:18443");
        let body = MailBody::new(mail.body.html.clone(), mail.body.text.clone(), &[]);
        let url = "https://127.0.0.1:18443/control.png";
        assert!(
            !prepare_mail_document(&body, false, &look())
                .html
                .contains(url)
        );
        assert!(
            prepare_mail_document(&body, true, &look())
                .html
                .contains(url)
        );
    }

    #[test]
    fn remote_images_stay_out_until_allowed() {
        let mail = &rich_standard_mails()[0];
        let body = MailBody::new(mail.body.html.clone(), mail.body.text.clone(), &[]);
        assert!(body.has_remote_images());
        let blocked = prepare_mail_document(&body, false, &look());
        assert!(!blocked.html.contains(NEWSLETTER_IMAGE_URL));
        assert!(!blocked.allows_remote_images);
        let allowed = prepare_mail_document(&body, true, &look());
        assert!(allowed.html.contains(NEWSLETTER_IMAGE_URL));
        assert!(allowed.allows_remote_images);
    }

    #[test]
    fn plain_text_mail_has_no_remote_images() {
        let body = MailBody::new(String::new(), "see https://example.com/a.png".into(), &[]);
        assert!(!body.has_remote_images());
    }

    #[test]
    fn a_markdown_preview_is_rendered_and_runs_nothing() {
        let doc = prepare_preview_document(
            "**bold** [site](https://example.com)\n\n![](https://tracker.example/p.gif)\n\n<script>x()</script>",
            &look(),
        );
        assert!(doc.html.contains("<strong>bold</strong>"), "{}", doc.html);
        assert!(doc.html.contains(BASE_TARGET), "links ask for a new window");
        assert!(!doc.html.contains("<script"), "{}", doc.html);
        assert!(!doc.html.contains("<img"), "no remote image: {}", doc.html);
        assert!(!doc.allows_remote_images);
    }
}
