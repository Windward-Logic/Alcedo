//! RFC822 parsing of fetched mail: bodies, attachments, list/routing/threading
//! headers, snippets and stored drafts. Pure: no I/O.

use alcedo_core::{
    AccountId, Address, ComposeDraft, ComposeFormat, EmailReaction, Error, IdentityId,
    ListUnsubscribe, Result, RoutingHeaders, clean_display_name, disposition_is_attachment,
    parse_address_token, parse_email_reaction_from_message, parse_list_id, parse_list_post,
    parse_list_unsubscribe, preview_scan,
};
use alcedo_html::sanitize_compose_html;
use mail_parser::{HeaderForm, HeaderValue, Message, MessageParser, MessagePart, MimeHeaders};

/// Attachment bytes extracted during full-message parse.
#[derive(Clone, Debug)]
pub struct FetchedAttachment {
    pub filename: String,
    pub cid: Option<String>,
    pub bytes: Vec<u8>,
    pub content_type: (String, String),
    pub disposition_attachment: bool,
}

/// Full RFC822 body from `OpenMessage`.
#[derive(Clone, Debug)]
pub struct FullMessage {
    pub raw: Vec<u8>,
    pub subject: String,
    pub text: String,
    pub html: String,
    pub list_unsubscribe: Option<ListUnsubscribe>,
    pub attachments: Vec<FetchedAttachment>,
    pub reaction: Option<EmailReaction>,
    /// File parts that could not be decoded completely (cut off before
    /// their closing boundary, or invalid transfer encoding). They are left
    /// out of `attachments` so their raw transfer text is never stored or
    /// saved as the file; callers fetch them again by section.
    pub incomplete_attachments: Vec<String>,
}

pub fn parse_full_message(raw: &[u8]) -> Result<FullMessage> {
    parse_full_message_owned(raw.to_vec())
}

/// [`parse_full_message`] that keeps `raw` instead of copying it: a fetched
/// body can be megabytes, and the caller already owns it.
pub(crate) fn parse_full_message_owned(raw: Vec<u8>) -> Result<FullMessage> {
    let parsed = MessageParser::default()
        .parse(&raw)
        .ok_or_else(|| Error::Imap("failed to parse RFC822 body".to_string()))?;

    let mut attachments = Vec::new();
    let mut incomplete_attachments = Vec::new();
    for attachment in parsed.attachments() {
        let (ty, sub) = part_content_type(attachment);
        let reaction_json = sub.eq_ignore_ascii_case("vnd.google.email-reaction+json");
        let reaction_plain = sub.eq_ignore_ascii_case("plain")
            && attachment
                .content_disposition()
                .is_some_and(|ct| ct.c_type.eq_ignore_ascii_case("reaction"));
        if ty.eq_ignore_ascii_case("text") && (reaction_json || reaction_plain) {
            continue;
        }
        let filename = attachment.attachment_name().unwrap_or_default().to_string();
        // mail-parser keeps the raw transfer text when a part is cut off
        // before its boundary or fails to decode. That text is not the file.
        if attachment_part_is_unusable(attachment, &ty, raw.len()) {
            tracing::warn!(
                filename = %filename,
                "attachment part is truncated or not decodable; not storing it"
            );
            incomplete_attachments.push(filename);
            continue;
        }
        let bytes = attachment.contents().to_vec();
        if bytes.is_empty() {
            continue;
        }
        attachments.push(FetchedAttachment {
            filename,
            cid: attachment.content_id().map(str::to_string),
            bytes,
            content_type: (ty, sub),
            disposition_attachment: disposition_is_attachment(attachment),
        });
    }

    let subject = parsed.subject().unwrap_or_default().to_string();
    let text = parsed.body_text(0).unwrap_or_default().into_owned();
    let html = parsed.body_html(0).unwrap_or_default().into_owned();
    let list_unsubscribe = parse_list_headers_from_message(&parsed);
    let reaction = parse_email_reaction_from_message(&parsed);
    drop(parsed);
    Ok(FullMessage {
        raw,
        subject,
        text,
        html,
        list_unsubscribe,
        attachments,
        reaction,
        incomplete_attachments,
    })
}

/// True when a parsed attachment part holds raw transfer text, not the file.
///
/// mail-parser sets `is_encoding_problem` when the decoder fails, most often
/// because the part has no closing boundary (the input was cut off), and
/// then returns the undecoded text. For binary types that text is never the
/// file. A text part whose only problem is sloppy encoding (it still ends
/// before the input does) keeps the old lenient behaviour.
fn attachment_part_is_unusable(part: &MessagePart<'_>, content_type: &str, raw_len: usize) -> bool {
    if !part.is_encoding_problem {
        return false;
    }
    let runs_to_end = part.offset_end as usize >= raw_len.saturating_sub(2);
    runs_to_end || !content_type.eq_ignore_ascii_case("text")
}

fn part_content_type(part: &MessagePart) -> (String, String) {
    let Some(ct) = part.content_type() else {
        return ("application".to_string(), "octet-stream".to_string());
    };
    let subtype = ct.c_subtype.as_deref().unwrap_or("octet-stream");
    (ct.c_type.to_string(), subtype.to_string())
}

pub(crate) fn parse_list_headers(header_bytes: &[u8]) -> Option<ListUnsubscribe> {
    let msg = MessageParser::default().parse_headers(header_bytes)?;
    parse_list_headers_from_message(&msg)
}

pub(crate) fn parse_list_headers_from_message(msg: &Message<'_>) -> Option<ListUnsubscribe> {
    let list = list_header_raw(msg, "List-Unsubscribe");
    let post = list_header_raw(msg, "List-Unsubscribe-Post");
    parse_list_unsubscribe(list.as_deref(), post.as_deref())
}

/// mail-parser treats `List-Unsubscribe` as an address header, so `header()` is
/// `Address` rather than `Text` and drops the RFC 2369 URIs. Read the raw field.
fn list_header_raw(msg: &Message<'_>, name: &str) -> Option<String> {
    let raw = msg.header_raw(name)?.trim();
    (!raw.is_empty()).then(|| raw.to_string())
}

pub(crate) fn subject_from_header(header: &[u8]) -> String {
    MessageParser::default()
        .parse_headers(header)
        .and_then(|message| message.subject().map(str::to_string))
        .unwrap_or_default()
}

/// `(Message-ID, In-Reply-To, References)` from parsed headers.
pub(crate) fn threading_from_message(
    msg: &Message<'_>,
) -> (Option<String>, Option<String>, Option<String>) {
    let message_id = msg.message_id().map(str::to_string);
    let in_reply_to = header_value_to_string(msg.in_reply_to());
    let references = header_value_to_string(msg.references());
    (message_id, in_reply_to, references)
}

fn header_value_to_string(value: &HeaderValue<'_>) -> Option<String> {
    match value {
        HeaderValue::Text(text) if !text.is_empty() => Some(text.to_string()),
        HeaderValue::TextList(list) if !list.is_empty() => Some(list.join(" ")),
        _ => None,
    }
}

/// Mail-Reply-To, Mail-Followup-To, List-Post, List-Id, X-Original-To and
/// Delivered-To from a header peek. Missing headers stay empty.
pub fn parse_routing_headers(header_bytes: &[u8]) -> RoutingHeaders {
    MessageParser::default()
        .parse_headers(header_bytes)
        .map(|msg| routing_from_message(&msg))
        .unwrap_or_default()
}

pub(crate) fn routing_from_message(msg: &Message<'_>) -> RoutingHeaders {
    let mut delivered_to: Vec<String> = Vec::new();
    for name in ["X-Original-To", "Delivered-To"] {
        for addr in header_addresses(msg, name) {
            if !delivered_to
                .iter()
                .any(|seen| seen.eq_ignore_ascii_case(&addr.email))
            {
                delivered_to.push(addr.email);
            }
        }
    }
    RoutingHeaders {
        mail_reply_to: header_addresses(msg, "Mail-Reply-To"),
        mail_followup_to: header_addresses(msg, "Mail-Followup-To"),
        list_post: list_header_raw(msg, "List-Post")
            .as_deref()
            .and_then(parse_list_post),
        list_id: list_header_raw(msg, "List-Id")
            .as_deref()
            .and_then(parse_list_id),
        delivered_to,
    }
}

/// Every mailbox in an address-list header value, groups flattened.
fn mailboxes<'a, 'b>(list: &'b mail_parser::Address<'a>) -> Vec<&'b mail_parser::Addr<'a>> {
    match list {
        mail_parser::Address::List(list) => list.iter().collect(),
        mail_parser::Address::Group(groups) => groups
            .iter()
            .flat_map(|group| group.addresses.iter())
            .collect(),
    }
}

/// Every address in every instance of a header mail-parser does not know.
fn header_addresses(msg: &Message<'_>, name: &str) -> Vec<Address> {
    let mut out = Vec::new();
    for value in msg.header_as(name, HeaderForm::Addresses) {
        let HeaderValue::Address(list) = value else {
            continue;
        };
        for addr in mailboxes(&list) {
            let Some(email) = addr.address.as_deref().map(str::trim) else {
                continue;
            };
            if !email.contains('@') {
                continue;
            }
            let name = addr
                .name
                .as_deref()
                .map(clean_display_name)
                .filter(|name| !name.is_empty());
            out.push(Address {
                name,
                email: email.to_string(),
            });
        }
    }
    out
}

pub(crate) fn snippet_from_peek(text_peek: &[u8]) -> String {
    // Prefer a parsed text/plain part when the peek includes MIME headers.
    // HTML-only TEXT peeks have no Content-Type, so use the raw bytes and let
    // preview_scan strip markup from the full peek (not a 140-char cut).
    let from_parser = MessageParser::default()
        .parse(text_peek)
        .and_then(|msg| msg.body_preview(text_peek.len()).map(|p| p.into_owned()));
    let source = match from_parser {
        Some(preview) if !peek_starts_with_html(&preview) => preview,
        _ => String::from_utf8_lossy(text_peek).into_owned(),
    };
    preview_scan(&source)
}

fn peek_starts_with_html(input: &str) -> bool {
    const HTML_STARTS: [&str; 8] = [
        "<!doctype",
        "<!--",
        "<?xml",
        "<html",
        "<head",
        "<body",
        "<div",
        "<table",
    ];
    let trimmed = input.trim_start().trim_start_matches('\u{feff}');
    let lower = trimmed.to_ascii_lowercase();
    HTML_STARTS.iter().any(|start| lower.starts_with(start))
}

/// Parse a stored IMAP draft RFC822 message into a [`ComposeDraft`] (headers + body only).
pub fn compose_draft_from_full_message(raw: &[u8], account_id: AccountId) -> Result<ComposeDraft> {
    let parsed = MessageParser::default()
        .parse(raw)
        .ok_or_else(|| Error::Imap("failed to parse draft RFC822".to_string()))?;

    let format = compose_format_from_message(&parsed);
    let body_text = match format {
        ComposeFormat::Html => sanitize_compose_html(&parsed.body_html(0).unwrap_or_default()),
        ComposeFormat::Markdown | ComposeFormat::Plain => {
            parsed.body_text(0).unwrap_or_default().into_owned()
        }
    };
    let identity_id = parsed
        .header_raw("X-Alcedo-Identity")
        .and_then(|raw| uuid::Uuid::parse_str(raw.trim()).ok())
        .map(IdentityId);
    let custom_from = parsed
        .header_raw("X-Alcedo-From")
        .filter(|_| identity_id.is_none())
        .and_then(|raw| parse_address_token(raw.trim()))
        .map(|addr| addr.formatted());
    let recipients = |list: &mut dyn Iterator<Item = &mail_parser::Address<'_>>| -> Vec<String> {
        list.flat_map(mailboxes)
            .filter_map(format_mail_addr)
            .collect()
    };

    Ok(ComposeDraft {
        account_id,
        to: recipients(&mut parsed.all_to()),
        cc: recipients(&mut parsed.all_cc()),
        bcc: recipients(&mut parsed.all_bcc()),
        subject: parsed.subject().unwrap_or_default().to_string(),
        body_text,
        format,
        request_mdn: false,
        tracking_pixel_url: None,
        attachments: Vec::new(),
        inlines: Vec::new(),
        collect_outgoing_contacts: true,
        in_reply_to: header_value_to_string(parsed.in_reply_to()),
        references: header_value_to_string(parsed.references()),
        thread_id: None,
        approve_contact_email: None,
        sign: false,
        encrypt: false,
        autocrypt_header: None,
        identity_id,
        custom_from,
        imap_draft: None,
        reaction_emoji: None,
    })
}

fn compose_format_from_message(parsed: &Message<'_>) -> ComposeFormat {
    if let Some(raw) = parsed.header_raw("X-Alcedo-Compose-Format") {
        return match raw.trim().to_ascii_lowercase().as_str() {
            "html" => ComposeFormat::Html,
            "markdown" => ComposeFormat::Markdown,
            _ => ComposeFormat::Plain,
        };
    }
    let has_html = parsed
        .body_html(0)
        .is_some_and(|html| !html.trim().is_empty());
    if has_html {
        ComposeFormat::Html
    } else {
        ComposeFormat::Plain
    }
}

fn format_mail_addr(addr: &mail_parser::Addr<'_>) -> Option<String> {
    let email = addr.address.as_deref()?.trim();
    if email.is_empty() {
        return None;
    }
    match addr
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        Some(name) => Some(format!("{name} <{email}>")),
        None => Some(email.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::{DISPLAY_FULL_MAX_BYTES, prefix_parse_is_complete};
    use crate::test_support::{base64_76, synthetic_docx};
    use alcedo_core::{attachment_bytes_are_undecoded_base64, preview_snippet};
    use uuid::Uuid;

    #[test]
    fn undecoded_png_base64_is_not_the_file() {
        let encoded = b"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFC";
        assert!(attachment_bytes_are_undecoded_base64("image/png", encoded));
        assert!(!attachment_bytes_are_undecoded_base64(
            "image/png",
            b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR",
        ));
    }

    #[test]
    fn undecoded_magics_cover_common_binary_formats() {
        let cases: &[(&str, &[u8], &[u8])] = &[
            (
                "image/webp",
                b"UklGRhoAAABXRUJQ",
                b"RIFF\x1a\x00\x00\x00WEBP\x00\x00\x00\x00",
            ),
            (
                "image/bmp",
                b"Qk0AAAAAAAAAAAAA",
                b"BM\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00",
            ),
            (
                "image/tiff",
                b"SUkqAAAAAAAAAAAA",
                b"II*\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00",
            ),
            (
                "image/svg+xml",
                b"PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciPg==",
                b"<svg xmlns=\"http://www.w3.org/2000/svg\">",
            ),
            (
                "video/mp4",
                b"AAAAGGZ0eXBtcDQy",
                b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00",
            ),
            (
                "video/quicktime",
                b"AAAAGGZ0eXBtcDQy",
                b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00",
            ),
            (
                "application/msword",
                b"0M8R4KGxGuEAAAAA",
                b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1\x00\x00\x00\x00\x00\x00\x00\x00",
            ),
        ];
        for (mime, encoded, raw_magic) in cases {
            assert!(
                attachment_bytes_are_undecoded_base64(mime, encoded),
                "expected undecoded base64 for {mime}"
            );
            assert!(
                !attachment_bytes_are_undecoded_base64(mime, raw_magic),
                "raw magic must not look like undecoded base64 for {mime}"
            );
        }
    }

    #[test]
    fn truncated_png_part_without_boundary_is_not_an_attachment() {
        let raw = concat!(
            "From: a@b.c\r\n",
            "Subject: x\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/mixed; boundary=b\r\n",
            "\r\n",
            "--b\r\n",
            "Content-Type: text/html; charset=us-ascii\r\n",
            "Content-Transfer-Encoding: quoted-printable\r\n",
            "\r\n",
            "<html></html>\r\n",
            "--b\r\n",
            "Content-Disposition: attachment; filename=\"shot.png\"\r\n",
            "Content-Type: image/png; name=\"shot.png\"\r\n",
            "Content-Transfer-Encoding: base64\r\n",
            "\r\n",
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFC",
        );
        let full = parse_full_message(raw.as_bytes()).expect("parse truncated png");
        // mail-parser hands back the raw base64 text for the cut-off part;
        // it must be reported as incomplete, not returned as the file.
        assert!(full.attachments.is_empty());
        assert_eq!(full.incomplete_attachments, vec!["shot.png"]);
    }

    #[test]
    fn snippet_truncates_long_text() {
        let long = "a".repeat(200);
        let snippet = preview_snippet(&long);
        assert!(snippet.chars().count() <= 140);
        assert!(snippet.ends_with("..."));
    }

    #[test]
    fn compose_draft_from_full_message_threading_headers() {
        let account_id = AccountId(Uuid::new_v4());
        let raw = concat!(
            "From: Alice <alice@example.com>\r\n",
            "To: Bob <bob@example.com>\r\n",
            "Subject: Re: test\r\n",
            "In-Reply-To: <parent@example.com>\r\n",
            "References: <root@example.com> <parent@example.com>\r\n",
            "Content-Type: text/plain; charset=utf-8\r\n",
            "\r\n",
            "Body text\r\n",
        );
        let draft =
            compose_draft_from_full_message(raw.as_bytes(), account_id).expect("parse draft");
        assert_eq!(draft.in_reply_to.as_deref(), Some("parent@example.com"));
        assert!(draft.references.as_deref().is_some_and(
            |refs| refs.contains("root@example.com") && refs.contains("parent@example.com")
        ));
    }

    #[test]
    fn compose_draft_from_full_message_custom_from_header() {
        let account_id = AccountId(Uuid::new_v4());
        let raw = concat!(
            "From: Alice <alice@example.com>\r\n",
            "To: Bob <bob@example.com>\r\n",
            "Subject: Draft\r\n",
            "X-Alcedo-From: Pat <pat@other.com>\r\n",
            "Content-Type: text/plain; charset=utf-8\r\n",
            "\r\n",
            "Body text\r\n",
        );
        let draft =
            compose_draft_from_full_message(raw.as_bytes(), account_id).expect("parse draft");
        assert!(draft.identity_id.is_none());
        assert_eq!(draft.custom_from.as_deref(), Some("Pat <pat@other.com>"));
    }

    #[test]
    fn compose_draft_from_full_message_identity_wins_over_custom_from() {
        let account_id = AccountId(Uuid::new_v4());
        let identity_id = IdentityId(Uuid::new_v4());
        let raw = format!(
            concat!(
                "From: Alice <alice@example.com>\r\n",
                "To: Bob <bob@example.com>\r\n",
                "Subject: Draft\r\n",
                "X-Alcedo-Identity: {}\r\n",
                "X-Alcedo-From: Pat <pat@other.com>\r\n",
                "Content-Type: text/plain; charset=utf-8\r\n",
                "\r\n",
                "Body text\r\n",
            ),
            identity_id.0
        );
        let draft =
            compose_draft_from_full_message(raw.as_bytes(), account_id).expect("parse draft");
        assert_eq!(draft.identity_id, Some(identity_id));
        assert!(draft.custom_from.is_none());
    }

    #[test]
    fn parse_routing_headers_reads_reply_list_and_delivery_headers() {
        let raw = b"Mail-Reply-To: Poster <poster@example.com>\r\n\
Mail-Followup-To: dev@lists.example.org, Poster <poster@example.com>\r\n\
List-Post: <mailto:dev@lists.example.org?subject=hi>\r\n\
List-Id: Dev List <Dev.Lists.Example.Org>\r\n\
Delivered-To: carter@codeinfusion.com\r\n\
X-Original-To: vendor-x@codeinfusion.com\r\n\
Delivered-To: Carter@CodeInfusion.com\r\n\r\n";
        let routing = parse_routing_headers(raw);
        assert_eq!(routing.mail_reply_to.len(), 1);
        assert_eq!(routing.mail_reply_to[0].email, "poster@example.com");
        assert_eq!(routing.mail_reply_to[0].name.as_deref(), Some("Poster"));
        let followup: Vec<&str> = routing
            .mail_followup_to
            .iter()
            .map(|addr| addr.email.as_str())
            .collect();
        assert_eq!(
            followup,
            vec!["dev@lists.example.org", "poster@example.com"]
        );
        assert_eq!(routing.list_post.as_deref(), Some("dev@lists.example.org"));
        assert_eq!(routing.list_id.as_deref(), Some("dev.lists.example.org"));
        assert_eq!(
            routing.delivered_to,
            vec!["vendor-x@codeinfusion.com", "carter@codeinfusion.com"]
        );
    }

    #[test]
    fn parse_routing_headers_empty_when_absent() {
        let routing = parse_routing_headers(b"Subject: hi\r\n\r\n");
        assert_eq!(routing, RoutingHeaders::default());
        assert_eq!(parse_routing_headers(b""), RoutingHeaders::default());
        let no_post = parse_routing_headers(b"List-Post: NO (posting not allowed)\r\n\r\n");
        assert_eq!(no_post.list_post, None);
    }

    #[test]
    fn parse_list_headers_from_rfc8058_folded_insider() {
        let raw = concat!(
            "List-Unsubscribe: <https://mail.useinsider.com/user/v1/scu/casetifyhk/email/1054/fe827218-5df5-4f85-919f-71b9fc47b67e>,\r\n",
            " <mailto:unsubscribe@useinsider.com?subject=unsubscribe_from||aHR0cHM6Ly9tYWlsLnVzZWluc2lkZXIuY29tL3VzZXIvdjEvc2N1L2Nhc2V0aWZ5aGsvZW1haWwvMTA1NC9mZTgyNzIxOC01ZGY1LTRmODUtOTE5Zi03MWI5ZmM0N2I2N2U=>\r\n",
            "List-Unsubscribe-Post: List-Unsubscribe=One-Click\r\n",
            "\r\n",
        );
        let parsed = parse_list_headers(raw.as_bytes()).expect("parse");
        assert!(parsed.one_click);
        assert_eq!(
            parsed.https.as_deref(),
            Some(
                "https://mail.useinsider.com/user/v1/scu/casetifyhk/email/1054/fe827218-5df5-4f85-919f-71b9fc47b67e"
            )
        );
        let mailto = parsed.mailto.expect("mailto");
        assert_eq!(mailto.address, "unsubscribe@useinsider.com");
        assert_eq!(
            mailto.subject.as_deref(),
            Some(
                "unsubscribe_from||aHR0cHM6Ly9tYWlsLnVzZWluc2lkZXIuY29tL3VzZXIvdjEvc2N1L2Nhc2V0aWZ5aGsvZW1haWwvMTA1NC9mZTgyNzIxOC01ZGY1LTRmODUtOTE5Zi03MWI5ZmM0N2I2N2U="
            )
        );
    }

    const REGRESSION_BOUNDARY: &str = "regression-boundary";

    /// Two DOCX attachments: a small one that fits in the 256 KiB display
    /// window, and one the size of the file Carter received (423,417 bytes)
    /// that does not.
    fn two_docx_message() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        let small = synthetic_docx(14_000);
        let large = synthetic_docx(423_417);
        let mut raw = String::new();
        raw.push_str("From: hr@example.com\r\nTo: carter@example.com\r\n");
        raw.push_str("Subject: Job description\r\nMIME-Version: 1.0\r\n");
        raw.push_str(&format!(
            "Content-Type: multipart/mixed; boundary=\"{REGRESSION_BOUNDARY}\"\r\n\r\n"
        ));
        raw.push_str(&format!(
            "--{REGRESSION_BOUNDARY}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nSee attached.\r\n"
        ));
        for (name, bytes) in [("small.docx", &small), ("OPTIVATIONS_job.docx", &large)] {
            raw.push_str(&format!(
                concat!(
                    "--{b}\r\n",
                    "Content-Type: application/vnd.openxmlformats-officedocument.wordprocessingml.document; name=\"{n}\"\r\n",
                    "Content-Disposition: attachment; filename=\"{n}\"\r\n",
                    "Content-Transfer-Encoding: base64\r\n\r\n",
                    "{body}\r\n"
                ),
                b = REGRESSION_BOUNDARY,
                n = name,
                body = base64_76(bytes)
            ));
        }
        raw.push_str(&format!("--{REGRESSION_BOUNDARY}--\r\n"));
        (raw.into_bytes(), small, large)
    }

    #[test]
    fn regression_full_message_yields_exact_docx_bytes() {
        let (raw, small, large) = two_docx_message();
        let message = parse_full_message(&raw).unwrap();
        assert!(message.incomplete_attachments.is_empty());
        assert_eq!(message.attachments.len(), 2);
        assert_eq!(message.attachments[0].bytes, small);
        assert_eq!(message.attachments[1].filename, "OPTIVATIONS_job.docx");
        assert_eq!(message.attachments[1].bytes.len(), 423_417);
        assert_eq!(message.attachments[1].bytes, large);
    }

    /// Regression: the 256 KiB display probe prefix (or a stale probe
    /// response taken for the full fetch) was parsed as the message, and
    /// the cut-off DOCX part was stored as its raw base64 text (a file
    /// starting `UEsDBBQACAgI`). It must never come out as an attachment.
    #[test]
    fn regression_truncated_prefix_never_yields_base64_text_as_file() {
        let (raw, small, _) = two_docx_message();
        assert!(raw.len() > DISPLAY_FULL_MAX_BYTES as usize);
        let prefix = &raw[..DISPLAY_FULL_MAX_BYTES as usize];
        let message = parse_full_message(prefix).unwrap();
        assert_eq!(message.incomplete_attachments, vec!["OPTIVATIONS_job.docx"]);
        assert_eq!(message.attachments.len(), 1, "only the complete part");
        assert_eq!(message.attachments[0].bytes, small);
        for attachment in &message.attachments {
            assert!(!attachment.bytes.starts_with(b"UEsDB"));
            assert!(!attachment_bytes_are_undecoded_base64(
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                &attachment.bytes
            ));
        }
        // The display path also refuses the prefix as "whole message".
        assert!(!prefix_parse_is_complete(
            Some(REGRESSION_BOUNDARY),
            prefix,
            !message.attachments.is_empty()
        ));
    }

    #[test]
    fn truncated_single_text_attachment_is_flagged() {
        let raw = concat!(
            "Content-Type: multipart/mixed; boundary=\"b\"\r\n\r\n",
            "--b\r\nContent-Type: text/plain\r\n\r\nhello\r\n",
            "--b\r\nContent-Type: text/csv; name=\"data.csv\"\r\n",
            "Content-Disposition: attachment; filename=\"data.csv\"\r\n",
            "Content-Transfer-Encoding: base64\r\n\r\n",
            "YSxiLGMKMSwyLDMK\r\nYSxi"
        );
        let message = parse_full_message(raw.as_bytes()).unwrap();
        assert!(message.attachments.iter().all(|a| a.filename != "data.csv"));
        assert_eq!(message.incomplete_attachments, vec!["data.csv"]);
    }

    #[test]
    fn nested_rfc822_and_quoted_printable_parts_decode() {
        let raw = concat!(
            "Content-Type: multipart/mixed; boundary=\"outer\"\r\n\r\n",
            "--outer\r\nContent-Type: text/plain\r\n\r\nbody\r\n",
            "--outer\r\nContent-Type: multipart/mixed; boundary=\"inner\"\r\n\r\n",
            "--inner\r\nContent-Type: text/plain; name=\"note.txt\"\r\n",
            "Content-Disposition: attachment; filename=\"note.txt\"\r\n",
            "Content-Transfer-Encoding: quoted-printable\r\n\r\n",
            "caf=C3=A9 =3D ok\r\n",
            "--inner--\r\n",
            "--outer\r\nContent-Type: message/rfc822; name=\"fwd.eml\"\r\n",
            "Content-Disposition: attachment; filename=\"fwd.eml\"\r\n\r\n",
            "Subject: inner\r\nContent-Type: text/plain\r\n\r\nforwarded\r\n",
            "--outer--\r\n"
        );
        let message = parse_full_message(raw.as_bytes()).unwrap();
        assert!(message.incomplete_attachments.is_empty());
        let note = message
            .attachments
            .iter()
            .find(|a| a.filename == "note.txt")
            .expect("nested QP attachment");
        assert_eq!(note.bytes, "café = ok".as_bytes());
        assert!(message.attachments.iter().any(|a| a.filename == "fwd.eml"));
    }

    fn parse_quicktime_fixture(disposition: &str) -> FullMessage {
        let raw = format!(
            concat!(
                "From: sender@example.com\r\n",
                "To: recipient@example.com\r\n",
                "Subject: footage\r\n",
                "MIME-Version: 1.0\r\n",
                "Content-Type: multipart/mixed; boundary=bnd\r\n",
                "\r\n",
                "--bnd\r\n",
                "Content-Type: text/plain; charset=utf-8\r\n",
                "\r\n",
                "Attached is the security camera footage.\r\n",
                "--bnd\r\n",
                "Content-Type: video/quicktime; name=\"clip.mov\"\r\n",
                "{disposition}\r\n",
                "Content-Transfer-Encoding: base64\r\n",
                "\r\n",
                "AAAAEGZ0eXA=\r\n",
                "--bnd--\r\n",
            ),
            disposition = disposition
        );
        parse_full_message(raw.as_bytes()).expect("parse quicktime fixture")
    }

    #[test]
    fn parse_full_message_quicktime_attachment_disposition() {
        let full =
            parse_quicktime_fixture("Content-Disposition: attachment; filename=\"clip.mov\"");
        assert_eq!(full.attachments.len(), 1);
        assert_eq!(full.attachments[0].filename, "clip.mov");
        assert!(!full.attachments[0].bytes.is_empty());
        assert!(full.attachments[0].disposition_attachment);
    }

    #[test]
    fn parse_full_message_quicktime_inline_disposition() {
        let full = parse_quicktime_fixture("Content-Disposition: inline; filename=\"clip.mov\"");
        assert_eq!(full.attachments.len(), 1);
        assert_eq!(full.attachments[0].filename, "clip.mov");
        assert!(!full.attachments[0].bytes.is_empty());
        assert!(!full.attachments[0].disposition_attachment);
    }

    #[test]
    fn parse_full_message_quicktime_without_disposition() {
        let full = parse_quicktime_fixture("");
        assert_eq!(full.attachments.len(), 1);
        assert_eq!(full.attachments[0].filename, "clip.mov");
        assert!(!full.attachments[0].bytes.is_empty());
        assert!(!full.attachments[0].disposition_attachment);
    }

    #[test]
    fn parse_multipart_mixed_jpegs() {
        let raw = include_str!("../tests/fixtures/multipart-mixed-jpegs.eml");
        let full = parse_full_message(raw.as_bytes()).expect("parse");
        assert_eq!(full.attachments.len(), 2);
        assert_eq!(full.attachments[0].filename, "A01_sample.jpg");
        assert_eq!(full.attachments[1].filename, "D01_sample.jpg");
        assert_eq!(
            full.attachments[0].content_type,
            ("image".to_string(), "jpeg".to_string())
        );
        assert_eq!(
            full.attachments[1].content_type,
            ("image".to_string(), "jpeg".to_string())
        );
        assert!(full.attachments[0].disposition_attachment);
        assert!(full.attachments[1].disposition_attachment);
        assert_eq!(
            full.attachments[1].cid.as_deref(),
            Some("photo-d@codeinfusion.com")
        );
    }

    #[test]
    fn snippet_collapses_crlf_from_mime_text_part() {
        let peek = concat!(
            "Content-Type: text/plain; charset=utf-8\r\n",
            "\r\n",
            "\r\nHello Guys,\r\n",
            "\r\n",
            "Nice talking to you this afternoon"
        );
        let snippet = snippet_from_peek(peek.as_bytes());
        assert!(!snippet.contains('\r'), "{snippet:?}");
        assert!(!snippet.contains('\n'), "{snippet:?}");
        assert_eq!(snippet, "Hello Guys, Nice talking to you this afternoon");
    }

    #[test]
    fn snippet_collapses_crlf_from_raw_body() {
        let snippet = snippet_from_peek(b"\r\nHello Guys,\r\n\r\nNice talking");
        assert_eq!(snippet, "Hello Guys, Nice talking");
    }

    #[test]
    fn snippet_strips_html_only_peek() {
        let peek = concat!(
            r#"<!--=E2=84=A2--><!DOCTYPE html PUBLIC "-//W3C//DTD HTML 4.01 Transitional//EN">"#,
            "<html><head><style>body{margin:0}</style></head>",
            "<body><p>August Artist Drop is here</p></body></html>",
        );
        let snippet = snippet_from_peek(peek.as_bytes());
        assert_eq!(snippet, "August Artist Drop is here");
        assert!(!snippet.contains('<'), "{snippet}");
    }

    #[test]
    fn parse_full_message_decodes_declared_multibyte_charset() {
        // mail-parser only applies encoding_rs (Big5, Shift-JIS, GBK, …) when
        // built with `full_encoding`. Without it, high bytes become U+FFFD.
        let mut raw = concat!(
            "From: sender@example.com\r\n",
            "To: recipient@example.com\r\n",
            "Subject: =?big5?B?UmVxdWVzdCChWCBiYW5r?=\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: text/plain; charset=big5\r\n",
            "\r\n",
            "Sep 2025",
        )
        .as_bytes()
        .to_vec();
        raw.extend_from_slice(&[0xa1, b'V']);
        raw.extend_from_slice(b"Feb 2026 ");
        raw.extend_from_slice(&[0xa1, b'X']);
        raw.extend_from_slice(b" notes\r\n");

        let full = parse_full_message(&raw).expect("parse");
        assert_eq!(full.subject, "Request — bank");
        assert!(
            full.text.contains("Sep 2025–Feb 2026 — notes"),
            "expected declared-charset dashes, got {:?}",
            full.text
        );
        assert!(
            !full.text.contains('\u{FFFD}'),
            "replacement char leaked: {:?}",
            full.text
        );
    }

    #[test]
    fn parse_full_message_extracts_named_attachment() {
        let raw = concat!(
            "From: sender@example.com\r\n",
            "To: recipient@example.com\r\n",
            "Subject: attachment test\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/mixed; boundary=bnd\r\n",
            "\r\n",
            "--bnd\r\n",
            "Content-Type: text/plain; charset=utf-8\r\n",
            "\r\n",
            "Hello\r\n",
            "--bnd\r\n",
            "Content-Type: application/pdf; name=report.pdf\r\n",
            "Content-Disposition: attachment; filename=report.pdf\r\n",
            "Content-Transfer-Encoding: base64\r\n",
            "\r\n",
            "JVBERi0xLjQ=\r\n",
            "--bnd--\r\n",
        );
        let full = parse_full_message(raw.as_bytes()).expect("parse");
        assert_eq!(full.attachments.len(), 1);
        assert_eq!(full.attachments[0].filename, "report.pdf");
        assert!(!full.attachments[0].bytes.is_empty());
    }

    #[test]
    fn parse_full_message_extracts_gmail_sql_attachment() {
        let raw = concat!(
            "From: sender@example.com\r\n",
            "To: recipient@example.com\r\n",
            "Subject: script to update fields to match live\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/mixed; boundary=\"0000000000006e42d2065b86aa1f\"\r\n",
            "\r\n",
            "--0000000000006e42d2065b86aa1f\r\n",
            "Content-Type: text/plain; charset=UTF-8\r\n",
            "\r\n",
            "see attached\r\n",
            "--0000000000006e42d2065b86aa1f\r\n",
            "Content-Type: application/sql; name=\"live fields 2026-09-15.sql\"\r\n",
            "Content-Disposition: attachment; filename=\"live fields 2026-09-15.sql\"\r\n",
            "Content-Transfer-Encoding: base64\r\n",
            "Content-ID: <f_mu2rugzc0>\r\n",
            "\r\n",
            "VVNFIFtHaXNCZW5lZml0c1NpdGVdDQpHTw0K\r\n",
            "--0000000000006e42d2065b86aa1f--\r\n",
        );
        let full = parse_full_message(raw.as_bytes()).expect("parse");
        assert_eq!(full.attachments.len(), 1);
        assert_eq!(full.attachments[0].filename, "live fields 2026-09-15.sql");
        assert_eq!(full.attachments[0].cid.as_deref(), Some("f_mu2rugzc0"));
        assert!(!full.attachments[0].bytes.is_empty());
    }

    #[test]
    fn parse_full_message_gmail_reaction_sets_reaction_and_skips_attachment() {
        let raw = "From: Sender <sender@example.com>\r\n\
To: Reader <reader@example.com>\r\n\
Subject: Hello\r\n\
In-Reply-To: <parent@example.com>\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/alternative; boundary=\"b\"\r\n\
\r\n\
--b\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
👍 Sender reacted via Gmail\r\n\
--b\r\n\
Content-Type: text/vnd.google.email-reaction+json; charset=utf-8\r\n\
\r\n\
{\"version\":1,\"emoji\":\"👍\"}\r\n\
--b\r\n\
Content-Type: text/html; charset=utf-8\r\n\
\r\n\
<p>👍 Sender reacted via Gmail</p>\r\n\
--b--\r\n"
            .to_string();
        let full = parse_full_message(raw.as_bytes()).expect("parse");
        let reaction = full.reaction.expect("reaction");
        assert_eq!(reaction.emoji, "👍");
        assert_eq!(reaction.target_message_id, "parent@example.com");
        assert!(
            full.attachments
                .iter()
                .all(|att| att.content_type.1 != "vnd.google.email-reaction+json")
        );
    }

    #[test]
    fn parse_full_message_plain_leaves_reaction_none() {
        let raw = "From: Sender <sender@example.com>\r\n\
To: Reader <reader@example.com>\r\n\
Subject: Hello\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
Hello there\r\n";
        let full = parse_full_message(raw.as_bytes()).expect("parse");
        assert!(full.reaction.is_none());
    }

    #[test]
    fn snippet_keeps_otp_past_list_preview() {
        let branding = "Microsoft account privacy and security notice. ".repeat(8);
        assert!(branding.chars().count() > 140);
        let peek = format!(
            "<html><body><p>{branding}</p><p>Your verification code is 482193</p></body></html>"
        );
        let snippet = snippet_from_peek(peek.as_bytes());
        assert!(
            snippet.contains("482193"),
            "stored scan must keep the code for notify extract, got {snippet:?}"
        );
        assert!(
            snippet.chars().count() > 140,
            "scan is longer than the list preview"
        );
    }
}
