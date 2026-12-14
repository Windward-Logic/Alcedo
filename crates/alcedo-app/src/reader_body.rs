//! Preparing a mail body for display: choose the source, sanitise it, adapt it
//! to the theme and wrap it in a full document. Showing it stays in the front end.

use std::hash::{Hash, Hasher};

use alcedo_html::{
    SANITIZER_VERSION, SanitizeOptions, adapt_html_for_dark_mode, autolink_html_fragment,
    looks_like_generated_plaintext_html, looks_like_html, plaintext_to_fragment, sanitize_html,
};

use crate::list_density::ListDensity;
use crate::mailto::{is_mailto, parse_mailto_uri};

/// Plain colours for the mail canvas, as CSS hex strings. Front ends build one
/// from their own theme (the GTK side reads the widget's CSS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanvasPaint {
    /// `"light"` or `"dark"`.
    pub scheme: &'static str,
    pub canvas: String,
    pub text: String,
    pub link: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ReaderBodyCacheKey {
    raw_hash: u64,
    raw_len: usize,
    allow_remote: bool,
    scheme: String,
    canvas: String,
    text: String,
    link: String,
    sanitizer_version: u32,
    density: ListDensity,
    font_size: i32,
}

pub fn reader_body_cache_key(
    raw: &str,
    allow_remote: bool,
    paint: &CanvasPaint,
    density: ListDensity,
    font_px: i32,
) -> ReaderBodyCacheKey {
    use std::collections::hash_map::DefaultHasher;
    let mut hasher = DefaultHasher::new();
    raw.hash(&mut hasher);
    ReaderBodyCacheKey {
        raw_hash: hasher.finish(),
        raw_len: raw.len(),
        allow_remote,
        scheme: paint.scheme.to_string(),
        canvas: paint.canvas.clone(),
        text: paint.text.clone(),
        link: paint.link.clone(),
        sanitizer_version: SANITIZER_VERSION,
        density,
        font_size: font_px,
    }
}

pub fn allow_internal_mail_navigation(uri: &str) -> bool {
    uri == "about:blank" || uri.starts_with("about:blank#") || uri.starts_with("alcedo-cid:")
}

/// Who a `mailto:` link in a mail writes to, read by the shared parser (its
/// escapes decoded, its `to=` field included); the address only, as GNOME
/// starts such a message. `None` for any other link; an empty address for a
/// mail link that names no one, which still starts a message.
pub fn mailto_address(uri: &str) -> Option<String> {
    if !is_mailto(uri) {
        return None;
    }
    Some(
        parse_mailto_uri(uri)
            .map(|link| link.to)
            .unwrap_or_default(),
    )
}

/// Remote images follow `allow_remote`. Inline `alcedo-cid:` images load even
/// when remote images stay blocked.
pub fn reader_should_load_images(allow_remote: bool, source: &str) -> bool {
    allow_remote || source.to_ascii_lowercase().contains("alcedo-cid:")
}

pub fn build_reader_wrapped_document(
    raw: &str,
    allow_remote: bool,
    paint: &CanvasPaint,
    density: ListDensity,
    font_px: i32,
) -> String {
    let is_html = looks_like_html(raw);
    let body = if is_html {
        let sanitized = autolink_html_fragment(&sanitize_html(
            raw,
            SanitizeOptions {
                allow_remote_images: allow_remote,
            },
        ));
        if paint.scheme == "dark" {
            adapt_html_for_dark_mode(&sanitized, &paint.canvas, &paint.text, &paint.link)
        } else {
            sanitized
        }
    } else {
        format!(
            r#"<div class="alcedo-plain">{}</div>"#,
            plaintext_to_fragment(raw)
        )
    };
    wrap_mail_document(&body, paint, density, font_px)
}

pub struct PreparedBody {
    pub source: String,
    pub is_html: bool,
}

/// Choose the best display source: HTML part, HTML-looking text, else plaintext.
///
/// Prefer the text part when it is real HTML and the "HTML" part is mail-parser's
/// `text_to_html` conversion (`<html><body>…<br/>…` or escaped `&lt;br&gt;`).
pub fn prepare_body(html: Option<&str>, text: &str) -> PreparedBody {
    let html = html.map(str::trim).filter(|value| !value.is_empty());
    let text = text.trim();
    let text_is_html = looks_like_html(text);
    let html_is_generated = html.is_some_and(looks_like_generated_plaintext_html);

    if text_is_html && (html.is_none() || html_is_generated) {
        return PreparedBody {
            source: text.to_string(),
            is_html: true,
        };
    }

    if let Some(html) = html
        && !html_is_generated
    {
        return PreparedBody {
            source: html.to_string(),
            is_html: true,
        };
    }

    if text.is_empty() {
        return PreparedBody {
            source: String::new(),
            is_html: false,
        };
    }

    PreparedBody {
        source: text.to_string(),
        is_html: text_is_html,
    }
}

pub fn mail_wrapper_css(
    density: ListDensity,
    scheme: &str,
    canvas: &str,
    text: &str,
    link: &str,
    font_px: i32,
) -> String {
    let (body_pad, plain_line_height, body_line_height) = match density {
        ListDensity::Compact => ("4px 8px", "1.25", "1.25"),
        ListDensity::Comfortable => ("6px 10px", "1.3", "1.3"),
        ListDensity::Relaxed => ("12px 16px", "1.45", "1.45"),
    };
    let color_scheme = scheme;
    format!(
        r#"  html {{
    color-scheme: {color_scheme};
  }}
  html, body {{
    margin: 0;
    padding: 0;
    background: {canvas};
    color: {text};
    font: {font_px}px/{body_line_height} system-ui, "Segoe UI", sans-serif;
    overflow-wrap: break-word;
  }}
  body {{ padding: {body_pad}; }}
  p {{
    margin: 1em 0;
  }}
  p.MsoNormal, p.MsoPlainText, p.x_MsoNormal {{
    margin: 0;
  }}
  pre, h1, h2, h3, h4, h5, h6 {{
    margin: 0;
    padding: 0;
  }}
  ul, ol {{
    margin: 0.4em 0;
    padding: 0 0 0 1.6em;
  }}
  li {{
    margin: 0.2em 0;
  }}
  img {{ max-width: 100%; height: auto; }}
  table {{ max-width: 100%; }}
  a {{
    color: {link};
    text-decoration: underline;
    cursor: pointer;
  }}
  .alcedo-plain {{
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-size: {font_px}px;
    line-height: {plain_line_height};
  }}
  blockquote, blockquote.alcedo-quote {{
    margin: 0.35em 0;
    padding-left: 0.75em;
    border-left: 3px solid rgba(127,127,127,0.45);
  }}"#
    )
}

pub fn wrap_mail_document(
    body: &str,
    paint: &CanvasPaint,
    density: ListDensity,
    font_px: i32,
) -> String {
    let css = mail_wrapper_css(
        density,
        paint.scheme,
        &paint.canvas,
        &paint.text,
        &paint.link,
        font_px,
    );
    let color_scheme = paint.scheme;
    format!(
        r#"<!DOCTYPE html>
<html>
<head>
<meta charset="utf-8">
<meta name="color-scheme" content="{color_scheme}">
<style>
{css}
</style>
</head>
<body>{body}</body>
</html>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mail_wrapper_css_compact() {
        let css = mail_wrapper_css(
            ListDensity::Compact,
            "light",
            "transparent",
            "inherit",
            "#1c71d8",
            14,
        );
        assert!(css.contains("4px 8px"));
        assert!(css.contains("1.25"));
        assert!(css.contains("font: 14px/1.25"));
        assert!(!css.contains("br:last-child"));
        assert!(css.contains("padding: 0 0 0 1.6em"));
        assert!(css.contains("margin: 1em 0"));
        assert!(css.contains("p.MsoNormal"));
        assert!(css.contains("table { max-width: 100%; }"));
        assert!(!css.contains("p, ul, ol"));
        assert!(!css.contains("p + p"));
        assert!(!css.contains("p { line-height"));
        assert!(!css.contains("div { line-height"));
    }

    #[test]
    fn mail_wrapper_css_comfortable() {
        let css = mail_wrapper_css(
            ListDensity::Comfortable,
            "light",
            "transparent",
            "inherit",
            "#1c71d8",
            14,
        );
        assert!(css.contains("6px 10px"));
        assert!(css.contains("1.3"));
        assert!(css.contains("font: 14px/1.3"));
        assert!(!css.contains("br:last-child"));
        assert!(css.contains("padding: 0 0 0 1.6em"));
        assert!(css.contains("margin: 1em 0"));
        assert!(css.contains("p.MsoNormal"));
        assert!(!css.contains("p, ul, ol"));
        assert!(!css.contains("p + p"));
        assert!(!css.contains("p { line-height"));
        assert!(!css.contains("div { line-height"));
    }

    #[test]
    fn mail_wrapper_css_relaxed() {
        let css = mail_wrapper_css(
            ListDensity::Relaxed,
            "light",
            "transparent",
            "inherit",
            "#1c71d8",
            14,
        );
        assert!(css.contains("1.45"));
        assert!(css.contains("font: 14px/1.45"));
        assert!(!css.contains("br:last-child"));
        assert!(css.contains("padding: 0 0 0 1.6em"));
        assert!(css.contains("margin: 1em 0"));
        assert!(css.contains("p.MsoNormal"));
        assert!(!css.contains("p, ul, ol"));
        assert!(!css.contains("p + p"));
        assert!(!css.contains("p { line-height"));
        assert!(!css.contains("div { line-height"));
    }

    #[test]
    fn mail_wrapper_css_dark_uses_supplied_canvas() {
        let css = mail_wrapper_css(
            ListDensity::Comfortable,
            "dark",
            "#303030",
            "#f6f5f4",
            "#3584e4",
            14,
        );
        assert!(css.contains("color-scheme: dark"));
        assert!(css.contains("background: #303030"));
        assert!(css.contains("color: #f6f5f4"));
        assert!(css.contains("color: #3584e4"));
        assert!(!css.contains("#242424"));
        assert!(!css.contains("#eeeeee"));
        assert!(!css.contains("prefers-color-scheme"));
    }

    #[test]
    fn mail_wrapper_css_light_keeps_transparent_canvas() {
        let css = mail_wrapper_css(
            ListDensity::Comfortable,
            "light",
            "transparent",
            "inherit",
            "#1c71d8",
            14,
        );
        assert!(css.contains("color-scheme: light"));
        assert!(css.contains("background: transparent"));
        assert!(css.contains("color: inherit"));
        assert!(css.contains("color: #1c71d8"));
        assert!(!css.contains("background: #242424"));
    }

    #[test]
    fn mail_wrapper_css_uses_reader_font_px() {
        let css = mail_wrapper_css(
            ListDensity::Comfortable,
            "light",
            "transparent",
            "inherit",
            "#1c71d8",
            18,
        );
        assert!(css.contains("font: 18px/1.3"));
        assert!(css.contains("font-size: 18px"));
    }

    #[test]
    fn prepare_body_renders_html_fragment_in_plaintext() {
        let text = "Hi&nbsp;Carter,<br><span>Hope you are doing well.</span>";
        let prepared = prepare_body(None, text);
        assert!(prepared.is_html);
        assert_eq!(prepared.source, text);
    }

    #[test]
    fn prepare_body_prefers_text_over_escaped_mailparser_html() {
        let text = "Hi&nbsp;Carter,<br><span>Hope you are doing well.</span>";
        let html = "<html><body>Hi&nbsp;Carter,&lt;br&gt;&lt;span&gt;Hope you are doing well.&lt;/span&gt;</body></html>";
        let prepared = prepare_body(Some(html), text);
        assert!(prepared.is_html);
        assert_eq!(prepared.source, text);
    }

    #[test]
    fn prepare_body_keeps_real_html_part() {
        let html = "<html><body><p>Hello from HTML</p></body></html>";
        let prepared = prepare_body(Some(html), "Hello from HTML");
        assert!(prepared.is_html);
        assert_eq!(prepared.source, html);
    }

    #[test]
    fn prepare_body_keeps_html_with_escaped_addresses() {
        let html = "<html><body><p>Thanks</p><p>On Jan 1, Alice &lt;alice@example.com&gt; wrote:</p><blockquote>Hello</blockquote></body></html>";
        let text = "Thanks\n\nOn Jan 1, Alice <alice@example.com> wrote:\n\nHello";
        let prepared = prepare_body(Some(html), text);
        assert!(prepared.is_html);
        assert_eq!(prepared.source, html);
    }

    #[test]
    fn prepare_body_keeps_sent_html_list() {
        let html = "<html><body><p>Thanks for the reply. Three follow-ups:</p><ol><li>In gVault I see Financials Monthly, but <strong>March 2026 is missing</strong>.</li><li>You listed me as a <strong>signer and bank user</strong>.</li></ol><p>On Sep 11, Darcel Dookwah, LCAM wrote:</p><blockquote>Good afternoon</blockquote></body></html>";
        let text = "Thanks for the reply. Three follow-ups:\nIn gVault I see Financials Monthly, but March 2026 is missing.\nYou listed me as a signer and bank user.\nOn Sep 11, Darcel Dookwah, LCAM wrote:\nGood afternoon";
        let prepared = prepare_body(Some(html), text);
        assert!(prepared.is_html);
        assert_eq!(prepared.source, html);
        let sanitized = sanitize_html(&prepared.source, SanitizeOptions::default());
        assert!(sanitized.contains("<ol>"), "{sanitized}");
        assert!(sanitized.contains("<li>"), "{sanitized}");
        assert!(
            sanitized.contains("<strong>") || sanitized.contains("<b>"),
            "{sanitized}"
        );
    }

    #[test]
    fn prepare_body_uses_plaintext_instead_of_mailparser_br_wrapper() {
        let html = "<html><body>Hello Guys,<br/><br/>Nice talking</body></html>";
        let text = "Hello Guys,\n\nNice talking";
        let prepared = prepare_body(Some(html), text);
        assert!(!prepared.is_html);
        assert_eq!(prepared.source, text);
    }

    #[test]
    fn mailto_address_extracts_path() {
        assert_eq!(
            mailto_address("mailto:alice@example.com"),
            Some("alice@example.com".to_string())
        );
    }

    #[test]
    fn mailto_address_rejects_http() {
        assert_eq!(mailto_address("https://example.com"), None);
    }

    /// Phase 3 item 42: the address was taken from the link as written.
    #[test]
    fn mailto_address_reads_escapes_and_the_to_field() {
        let address = |uri| mailto_address(uri).expect("a mail link");
        assert_eq!(address("mailto:alice%40example.com"), "alice@example.com");
        assert_eq!(address("mailto:?to=bob@example.com"), "bob@example.com");
        assert_eq!(
            address("MAILTO:?to=bob%40example.com&subject=Hi"),
            "bob@example.com"
        );
        assert_eq!(
            address("mailto:alice@example.com?to=bob@example.com"),
            "alice@example.com, bob@example.com"
        );
    }

    /// Every mail link still starts a message (GNOME's reader keeps it from
    /// going anywhere else), with no address when it names none.
    #[test]
    fn mailto_address_answers_every_mail_link() {
        assert_eq!(mailto_address("mailto:").as_deref(), Some(""));
        assert_eq!(mailto_address("mailto:?subject=Hi").as_deref(), Some(""));
        assert_eq!(
            mailto_address("mailto:?cc=c@example.com").as_deref(),
            Some("")
        );
    }

    #[test]
    fn allow_internal_mail_navigation_accepts_blank_anchors() {
        assert!(allow_internal_mail_navigation("about:blank"));
        assert!(allow_internal_mail_navigation("about:blank#section"));
        assert!(allow_internal_mail_navigation("alcedo-cid:abc"));
        assert!(!allow_internal_mail_navigation("https://example.com"));
        assert!(!allow_internal_mail_navigation("about:blank/phishing"));
    }

    #[test]
    fn reader_loads_inline_images_while_remote_stays_blocked() {
        let inline = r#"<img src="alcedo-cid://abc">"#;
        assert!(reader_should_load_images(false, inline));
        assert!(!reader_should_load_images(
            false,
            r#"<img src="cid:image002.png@01DD652A.A3420E70">"#
        ));
        assert!(!reader_should_load_images(
            false,
            r#"<p>Hello</p><img src="https://tracker.example/pixel.gif">"#
        ));
        assert!(reader_should_load_images(true, "<p>Hello</p>"));
    }
}
