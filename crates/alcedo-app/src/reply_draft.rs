//! The words of a reply or a forward: the subject, the line that says who
//! wrote the mail, the quoted text and the signature. Both front ends use
//! these, so a reply reads the same in each. Who the reply goes to is decided
//! by `alcedo_core::ReplyPlanner`; this only writes the message.
//!
//! The functions are pure. The time zone the quoted date is written in is a
//! parameter: the GNOME app passes the local one, the desktop state passes the
//! offset it was told.

use alcedo_core::{
    AccountSignature, Address, ComposeFormat, ComposeInline, Envelope, reply_subject,
};
use alcedo_html::{
    looks_like_generated_plaintext_html, looks_like_html, sanitize_compose_html,
    signature_inlines_for_body,
};
use chrono::TimeZone;

use crate::signature_rules::signed_body;

/// Inline block style for new HTML compose lines. 1.5 is the HTML-mail body
/// default (Gmail’s reading pane, and the usual 1.4–1.6 template range).
/// CSS `line-height: 1` is the em box with no leading, tighter than Outlook
/// “Single”, and it lets descenders collide with the next line.
pub const COMPOSE_BLOCK_STYLE: &str = "margin:0;line-height:1.5";

/// How the quoted mail's date is written: "Dec 09, 2026, 03:28 AM".
const QUOTE_DATE_FORMAT: &str = "%b %d, %Y, %I:%M %p";

/// What a reply or forward writes into the message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftText {
    pub subject: String,
    pub body_text: String,
    /// The signature's pictures that the body still shows.
    pub inlines: Vec<ComposeInline>,
}

/// The format a reply or forward is written in, and the mail's text made safe
/// for it. Real HTML wins over the text part; HTML a mail program made from
/// plain text does not. HTML is sanitised here (scripts, styles that load,
/// event handlers and every picture that is not a `cid:` are gone), so it can
/// go into the editor.
pub fn quote_source(html: Option<&str>, text: &str) -> (ComposeFormat, String) {
    let html = html.map(str::trim).filter(|value| !value.is_empty());
    let text_is_html = looks_like_html(text);
    let html_is_generated = html.is_some_and(looks_like_generated_plaintext_html);

    if text_is_html && (html.is_none() || html_is_generated) {
        return (ComposeFormat::Html, sanitize_compose_html(text));
    }
    if let Some(html) = html
        && !html_is_generated
    {
        return (ComposeFormat::Html, sanitize_compose_html(html));
    }
    (ComposeFormat::Plain, text.to_string())
}

/// The quoted mail as an HTML fragment: HTML is sanitised, text is escaped.
fn html_quote_fragment(body_text: &str) -> String {
    if looks_like_html(body_text) {
        sanitize_compose_html(body_text)
    } else {
        body_text
            .lines()
            .map(html_escape)
            .collect::<Vec<_>>()
            .join("<br>")
    }
}

pub fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// "Fwd: " in front of the subject, unless it has "Fwd:" or "Fw:" already.
pub fn forward_subject(decoded: &str) -> String {
    let trimmed = decoded.trim_start();
    let has_prefix = ["fwd:", "fw:"].iter().any(|prefix| {
        trimmed
            .chars()
            .take(prefix.len())
            .collect::<String>()
            .eq_ignore_ascii_case(prefix)
    });
    if has_prefix {
        decoded.to_string()
    } else {
        format!("Fwd: {decoded}")
    }
}

fn format_address_list(addresses: &[Address]) -> String {
    addresses
        .iter()
        .map(|address| address.formatted())
        .collect::<Vec<_>>()
        .join(", ")
}

fn sender_label(envelope: &Envelope) -> String {
    envelope
        .from
        .first()
        .map(|address| address.formatted())
        .unwrap_or_else(|| "Unknown".to_string())
}

fn date_label<Tz: TimeZone>(envelope: &Envelope, zone: &Tz) -> String {
    envelope
        .date
        .with_timezone(zone)
        .fixed_offset()
        .format(QUOTE_DATE_FORMAT)
        .to_string()
}

/// The reply to `envelope`. `quoted` is the mail's text in `format` (see
/// [`quote_source`]); the signature goes above the quote.
pub fn reply_text<Tz: TimeZone>(
    envelope: &Envelope,
    quoted: &str,
    format: ComposeFormat,
    signature: Option<&AccountSignature>,
    zone: &Tz,
) -> DraftText {
    let subject = reply_subject(&envelope.display_subject());
    let intro = format!(
        "On {}, {} wrote:",
        date_label(envelope, zone),
        sender_label(envelope)
    );
    let body = if format == ComposeFormat::Html {
        let quoted_html = html_quote_fragment(quoted);
        let intro = html_escape(&intro);
        let blank = format!("<p style=\"{COMPOSE_BLOCK_STYLE}\"><br></p>");
        format!(
            "{blank}{blank}{blank}<p>────────────────────────</p><p style=\"{COMPOSE_BLOCK_STYLE}\">{intro}</p><blockquote>{quoted_html}</blockquote>\n"
        )
    } else {
        let quoted = quoted
            .lines()
            .map(|line| format!("> {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        format!("\n---\n\n{intro}\n\n{quoted}\n")
    };
    finish(subject, &body, format, signature)
}

/// The forward of `envelope`, inline: a header block, then the mail. GNOME
/// forwards no attachments, so neither does this.
pub fn forward_text<Tz: TimeZone>(
    envelope: &Envelope,
    quoted: &str,
    format: ComposeFormat,
    signature: Option<&AccountSignature>,
    zone: &Tz,
) -> DraftText {
    let decoded_subject = envelope.display_subject();
    let subject = forward_subject(&decoded_subject);
    let date = date_label(envelope, zone);
    let from = sender_label(envelope);
    let to_list = format_address_list(&envelope.to);
    let cc_list = format_address_list(&envelope.cc);
    let body = if format == ComposeFormat::Html {
        let line = |text: String| format!("<p style=\"{COMPOSE_BLOCK_STYLE}\">{text}</p>");
        let mut header_lines = vec![
            "<p>---------- Forwarded message ---------</p>".to_string(),
            line(format!("From: {}", html_escape(&from))),
            line(format!("Date: {date}")),
            line(format!("Subject: {}", html_escape(&decoded_subject))),
            line(format!("To: {}", html_escape(&to_list))),
        ];
        if !envelope.cc.is_empty() {
            header_lines.push(line(format!("Cc: {}", html_escape(&cc_list))));
        }
        let header_html = header_lines.join("");
        let body_html = html_quote_fragment(quoted);
        format!("<p style=\"{COMPOSE_BLOCK_STYLE}\"><br></p>{header_html}{body_html}\n")
    } else {
        let mut header = format!(
            "\n\n---------- Forwarded message ---------\nFrom: {from}\nDate: {date}\nSubject: {decoded_subject}\nTo: {to_list}"
        );
        if !envelope.cc.is_empty() {
            header.push_str(&format!("\nCc: {cc_list}"));
        }
        format!("{header}\n\n{quoted}\n")
    };
    finish(subject, &body, format, signature)
}

fn finish(
    subject: String,
    body: &str,
    format: ComposeFormat,
    signature: Option<&AccountSignature>,
) -> DraftText {
    // The signature comes from settings: it is cleaned for the format it goes
    // into, as for a new message.
    let body_text = signed_body(body, format, signature, true);
    let inlines = signature_inlines_for_body(signature, &body_text);
    DraftText {
        subject,
        body_text,
        inlines,
    }
}

#[cfg(test)]
mod tests {
    use alcedo_core::{AccountId, FolderId, MessageId, ThreadId};
    use chrono::{FixedOffset, Utc};
    use uuid::Uuid;

    use super::*;
    use crate::mock_rich::hostile_mails;

    fn address(email: &str) -> Address {
        Address {
            name: None,
            email: email.to_string(),
        }
    }

    fn envelope(from: &str, to: &[&str], cc: &[&str]) -> Envelope {
        Envelope {
            id: MessageId(1),
            account_id: AccountId(Uuid::from_u128(1)),
            folder_id: FolderId(1),
            uid: 1,
            thread_id: ThreadId(Uuid::from_u128(2)),
            date: Utc::now(),
            subject: "Hello".to_string(),
            from: vec![address(from)],
            to: to.iter().map(|email| address(email)).collect(),
            cc: cc.iter().map(|email| address(email)).collect(),
            reply_to: Vec::new(),
            sender: Vec::new(),
            routing: None,
            snippet: String::new(),
            seen: true,
            flagged: false,
            answered: false,
            draft: false,
            has_attachments: false,
            deleted_at: None,
            account_accent: String::new(),
            account_avatar: String::new(),
            size_bytes: 0,
        }
    }

    fn reply(env: &Envelope, quoted: &str, format: ComposeFormat) -> DraftText {
        reply_text(env, quoted, format, None, &Utc)
    }

    fn forward(env: &Envelope, quoted: &str, format: ComposeFormat) -> DraftText {
        forward_text(env, quoted, format, None, &Utc)
    }

    fn signature(body: &str) -> AccountSignature {
        AccountSignature {
            account_id: AccountId(Uuid::from_u128(1)),
            format: ComposeFormat::Plain,
            body: body.to_string(),
            inlines: Vec::new(),
        }
    }

    #[test]
    fn a_quoted_link_loses_the_title_its_sender_wrote() {
        for mail in [
            r#"<p><a href="https://evil.example/" title="https://bank.example/">Pay</a></p>"#,
            r#"<p><a href="https://evil.example/"><b title="https://bank.example/">Pay</b></a></p>"#,
        ] {
            let (_, quoted) = quote_source(Some(mail), "");
            assert!(quoted.contains("https://evil.example/"), "{quoted}");
            assert!(!quoted.contains("bank.example"), "{quoted}");
        }
    }

    #[test]
    fn forward_subject_prefixes_when_missing() {
        assert_eq!(forward_subject("Hello"), "Fwd: Hello");
    }

    #[test]
    fn forward_subject_keeps_fwd_prefix() {
        assert_eq!(forward_subject("Fwd: Hello"), "Fwd: Hello");
        assert_eq!(forward_subject("  FWD: Hello"), "  FWD: Hello");
    }

    #[test]
    fn forward_subject_keeps_fw_prefix() {
        assert_eq!(forward_subject("fw: Hello"), "fw: Hello");
        assert_eq!(forward_subject("  FW: Hello"), "  FW: Hello");
    }

    #[test]
    fn forward_subject_keeps_re_prefix() {
        assert_eq!(forward_subject("Re: Hello"), "Fwd: Re: Hello");
    }

    #[test]
    fn forward_subject_prefixes_multibyte_without_panic() {
        assert_eq!(forward_subject("你好"), "Fwd: 你好");
        assert_eq!(forward_subject("🎉 Party"), "Fwd: 🎉 Party");
    }

    #[test]
    fn forward_subject_is_prefixed_hello() {
        let env = envelope("alice@example.com", &["bob@example.com"], &[]);
        assert_eq!(
            forward(&env, "", ComposeFormat::Plain).subject,
            "Fwd: Hello"
        );
    }

    #[test]
    fn plain_forward_has_the_forward_block() {
        let env = envelope("alice@example.com", &["bob@example.com"], &[]);
        let text = forward(&env, "Original text", ComposeFormat::Plain).body_text;
        assert!(text.contains("---------- Forwarded message ---------"));
        assert!(text.contains("From: alice@example.com"));
        assert!(text.contains("Date:"));
        assert!(text.contains("Subject: Hello"));
        assert!(text.contains("To: bob@example.com"));
        assert!(text.contains("Original text"));
    }

    #[test]
    fn plain_forward_does_not_prefix_the_quote() {
        let env = envelope("alice@example.com", &["bob@example.com"], &[]);
        let text = forward(&env, "Line one\nLine two", ComposeFormat::Plain).body_text;
        assert!(!text.contains("> Line one"));
        assert!(text.contains("Line one\nLine two"));
    }

    #[test]
    fn html_forward_starts_with_a_blank_line_and_escapes_text() {
        let env = envelope("alice@example.com", &["bob@example.com"], &[]);
        let text = forward(&env, "see <not-a-tag> & amp", ComposeFormat::Html).body_text;
        assert!(text.starts_with(&format!("<p style=\"{COMPOSE_BLOCK_STYLE}\"><br></p>")));
        assert!(text.contains("<p>---------- Forwarded message ---------</p>"));
        assert!(text.contains("&lt;not-a-tag&gt;"));
        assert!(text.contains("&amp; amp"));
    }

    #[test]
    fn html_forward_keeps_safe_markup_and_drops_scripts() {
        let env = envelope("alice@example.com", &["bob@example.com"], &[]);
        let text = forward(
            &env,
            "<p>Hello <b>world</b></p><script>alert(1)</script>",
            ComposeFormat::Html,
        )
        .body_text;
        assert!(text.contains("Hello <b>world</b>"));
        assert!(!text.contains("<script>"));
    }

    #[test]
    fn forward_has_a_cc_line_only_when_the_mail_had_cc() {
        let with = envelope("a@example.com", &["b@example.com"], &["cc@example.com"]);
        assert!(
            forward(&with, "Body", ComposeFormat::Plain)
                .body_text
                .contains("Cc: cc@example.com")
        );
        let without = envelope("a@example.com", &["b@example.com"], &[]);
        assert!(
            !forward(&without, "Body", ComposeFormat::Plain)
                .body_text
                .contains("Cc:")
        );
    }

    #[test]
    fn forward_carries_no_attachments_only_the_signatures_pictures() {
        // GNOME's `build_forward_draft` makes a draft with no attachments; the
        // text it writes has nothing but the signature's inlines.
        let env = envelope("a@example.com", &["b@example.com"], &[]);
        assert!(
            forward(&env, "Body", ComposeFormat::Plain)
                .inlines
                .is_empty()
        );
    }

    #[test]
    fn quote_source_prefers_real_html() {
        let (format, body) = quote_source(Some("<p>Hi</p>"), "Hi");
        assert_eq!(format, ComposeFormat::Html);
        assert!(body.contains("Hi"));
        assert!(!body.contains("<script>"));
    }

    #[test]
    fn quote_source_keeps_html_with_escaped_addresses() {
        let html = "<html><body><p>Thanks</p><p>On Jan 1, Alice &lt;alice@example.com&gt; wrote:</p><blockquote>Hi</blockquote></body></html>";
        let text = "Thanks\n\nOn Jan 1, Alice <alice@example.com> wrote:\n\nHi";
        let (format, body) = quote_source(Some(html), text);
        assert_eq!(format, ComposeFormat::Html);
        assert!(body.contains("blockquote") || body.contains("Thanks"));
        assert!(!body.starts_with("Thanks\n"));
    }

    #[test]
    fn quote_source_is_plain_when_there_is_no_html() {
        let (format, body) = quote_source(None, "Hello\nWorld");
        assert_eq!(format, ComposeFormat::Plain);
        assert_eq!(body, "Hello\nWorld");
    }

    #[test]
    fn quote_source_ignores_html_made_from_plain_text() {
        let (format, body) =
            quote_source(Some("<html><body>Hi<br>there</body></html>"), "Hi\nthere");
        assert_eq!(format, ComposeFormat::Plain);
        assert_eq!(body, "Hi\nthere");
    }

    #[test]
    fn html_reply_quotes_in_a_blockquote_below_a_rule() {
        let env = envelope("alice@example.com", &["me@example.com"], &[]);
        let text = reply(&env, "<p>Original</p>", ComposeFormat::Html).body_text;
        assert!(text.contains("<blockquote>"));
        assert!(text.contains("Original"));
        assert!(text.contains(&format!(
            "<p style=\"{COMPOSE_BLOCK_STYLE}\"><br></p><p style=\"{COMPOSE_BLOCK_STYLE}\"><br></p><p style=\"{COMPOSE_BLOCK_STYLE}\"><br></p><p>────────────────────────</p>"
        )));
        assert!(!text.contains("&lt;p&gt;"));
    }

    #[test]
    fn plain_reply_prefixes_each_quoted_line() {
        let env = envelope("alice@example.com", &["me@example.com"], &[]);
        let text = reply(&env, "Line one\nLine two", ComposeFormat::Plain).body_text;
        assert!(text.contains("> Line one"));
        assert!(text.contains("> Line two"));
    }

    #[test]
    fn reply_subject_gets_one_re() {
        let env = envelope("alice@example.com", &["me@example.com"], &[]);
        assert_eq!(reply(&env, "", ComposeFormat::Plain).subject, "Re: Hello");
    }

    #[test]
    fn the_quoted_date_is_written_in_the_given_zone() {
        let mut env = envelope("alice@example.com", &["me@example.com"], &[]);
        env.date = "2026-12-09T08:28:00Z".parse().unwrap();
        let utc = reply_text(&env, "x", ComposeFormat::Plain, None, &Utc).body_text;
        let tokyo = FixedOffset::east_opt(9 * 3600).unwrap();
        let there = reply_text(&env, "x", ComposeFormat::Plain, None, &tokyo).body_text;
        assert!(utc.contains("On Dec 09, 2026, 08:28 AM, alice@example.com wrote:"));
        assert!(there.contains("On Dec 09, 2026, 05:28 PM, alice@example.com wrote:"));
    }

    #[test]
    fn the_signature_goes_above_the_quote() {
        let env = envelope("alice@example.com", &["me@example.com"], &[]);
        let signed = reply_text(
            &env,
            "Original",
            ComposeFormat::Plain,
            Some(&signature("Me\nSent from Alcedo")),
            &Utc,
        )
        .body_text;
        let at_signature = signed.find("Sent from Alcedo").expect("the signature");
        let at_quote = signed.find("> Original").expect("the quote");
        assert!(at_signature < at_quote, "{signed}");
    }

    /// The signature comes from settings and is cleaned as for a new message:
    /// here a picture the signature does not own, which the editor's own
    /// cleaning would keep.
    #[test]
    fn a_reply_and_a_forward_clean_the_signature() {
        let env = envelope("alice@example.com", &["me@example.com"], &[]);
        let mut hostile = signature(
            "<p onclick=\"steal()\">Me</p><img src=\"cid:somebody-elses@x\"><script>x()</script>",
        );
        hostile.format = ComposeFormat::Html;
        for text in [
            reply_text(&env, "<p>Hi</p>", ComposeFormat::Html, Some(&hostile), &Utc),
            forward_text(&env, "<p>Hi</p>", ComposeFormat::Html, Some(&hostile), &Utc),
        ] {
            let lower = text.body_text.to_ascii_lowercase();
            for bad in ["somebody-elses", "onclick", "<script"] {
                assert!(!lower.contains(bad), "kept {bad}: {lower}");
            }
            assert!(lower.contains("<p>me</p>"), "{lower}");
        }
    }

    #[test]
    fn hostile_mail_is_made_safe_for_the_editor_in_a_reply_and_a_forward() {
        // The editor frame runs scripts, unlike the reader, so nothing that
        // loads or runs may reach it.
        let env = envelope("mallory@hostile.invalid", &["me@example.com"], &[]);
        let mails = hostile_mails();
        assert!(!mails.is_empty());
        for mail in mails {
            let (format, quoted) = quote_source(Some(&mail.body.html), &mail.body.text);
            for text in [
                reply(&env, &quoted, format).body_text,
                forward(&env, &quoted, format).body_text,
            ] {
                let lower = text.to_ascii_lowercase();
                for danger in [
                    "<script",
                    "<iframe",
                    "<object",
                    "<embed",
                    "<link",
                    "<style",
                    "<form",
                    "<svg",
                    "<meta",
                    "<base",
                    "javascript:",
                    "srcset",
                    "url(",
                    "@import",
                    "expression(",
                    "data:text/html",
                ] {
                    assert!(
                        !lower.contains(danger),
                        "{}: {danger} in {text}",
                        mail.subject
                    );
                }
                assert!(
                    !has_event_handler(&lower),
                    "{}: an event handler in {text}",
                    mail.subject
                );
                for tag in lower.split("<img").skip(1) {
                    let tag = tag.split('>').next().unwrap_or("");
                    assert!(
                        tag.contains("src=\"cid:"),
                        "{}: a picture that is not a cid: in {text}",
                        mail.subject
                    );
                }
            }
        }
    }

    /// Whether a tag in `lower` carries an `on…=` attribute.
    fn has_event_handler(lower: &str) -> bool {
        lower.split('<').skip(1).any(|tag| {
            let tag = tag.split('>').next().unwrap_or("");
            tag.split_whitespace().any(|word| {
                word.strip_prefix("on").is_some_and(|rest| {
                    rest.contains('=') && rest.chars().next().is_some_and(char::is_alphabetic)
                })
            })
        })
    }
}
