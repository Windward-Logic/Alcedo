//! BODYSTRUCTURE analysis: what to fetch to paint the reader, which parts are
//! files, and whether a capped body prefix is the whole message. Pure: no I/O.

use alcedo_core::{AttachmentLists, attachment_is_downloadable, decode_mime_header};
use async_imap::imap_proto::{
    BodyContentCommon, BodyContentSinglePart, BodyStructure, ContentEncoding,
};

/// Messages at or under this size are fetched whole in one round trip.
/// Larger messages show their text parts first; attachments follow later.
pub const DISPLAY_FULL_MAX_BYTES: u32 = 262_144;

const ENCRYPTED_SUBTYPES: [&str; 3] = ["pgp-encrypted", "pkcs7-mime", "x-pkcs7-mime"];
const SIGNATURE_SUBTYPES: [&str; 2] = ["pgp-signature", "pkcs7-signature"];
const REACTION_JSON_SUBTYPE: &str = "vnd.google.email-reaction+json";

/// Extra MIME leaf fetched by section after the text body is on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentSection {
    pub path: Vec<u32>,
    pub filename: String,
    pub mime_type: String,
    pub mime_subtype: String,
    pub cid: Option<String>,
    pub encoding: String,
    pub disposition_attachment: bool,
    /// Encoded size from BODYSTRUCTURE (0 when unknown).
    pub octets: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DisplayPartKind {
    Plain,
    Html,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplaySection {
    pub path: Vec<u32>,
    pub kind: DisplayPartKind,
    pub charset: Option<String>,
    pub encoding: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DisplayPlan {
    /// Encrypted, unknown, or no text part — download the RFC822 before display.
    Whole,
    Parts {
        sections: Vec<DisplaySection>,
        has_extra: bool,
        extras: Vec<AttachmentSection>,
    },
}

pub(crate) fn plan_display_fetch(structure: &BodyStructure<'_>) -> DisplayPlan {
    let mut acc = DisplayAccum::default();
    walk_structure(structure, &[], &mut acc);
    if acc.force_whole || acc.sections.is_empty() {
        DisplayPlan::Whole
    } else {
        DisplayPlan::Parts {
            sections: acc.sections,
            has_extra: !acc.extras.is_empty(),
            extras: acc.extras,
        }
    }
}

#[derive(Default)]
struct DisplayAccum {
    sections: Vec<DisplaySection>,
    extras: Vec<AttachmentSection>,
    force_whole: bool,
}

fn walk_structure(part: &BodyStructure<'_>, path: &[u32], acc: &mut DisplayAccum) {
    if acc.force_whole {
        return;
    }
    match part {
        BodyStructure::Multipart { common, bodies, .. } => {
            if common.ty.subtype.eq_ignore_ascii_case("encrypted") {
                acc.force_whole = true;
                return;
            }
            for (index, body) in bodies.iter().enumerate() {
                let mut child = path.to_vec();
                child.push(index as u32 + 1);
                walk_structure(body, &child, acc);
            }
        }
        BodyStructure::Message { common, other, .. } => {
            if path.is_empty() {
                acc.force_whole = true;
                return;
            }
            // A forwarded or attached message is one attachment, fetched whole
            // as `BODY[path]`. Descending into it would take its text parts as
            // this message's body, or list them as extra attachments, and
            // address them with the outer part's path (an embedded body is
            // `path.1`), so that fetch would return the whole message instead.
            acc.extras.push(attachment_section(common, other, path));
        }
        BodyStructure::Text { common, other, .. } => consider_leaf(common, other, path, true, acc),
        BodyStructure::Basic { common, other, .. } => {
            consider_leaf(common, other, path, false, acc)
        }
    }
}

fn consider_leaf(
    common: &BodyContentCommon<'_>,
    other: &BodyContentSinglePart<'_>,
    path: &[u32],
    is_text: bool,
    acc: &mut DisplayAccum,
) {
    if mime_is(common, "application", &ENCRYPTED_SUBTYPES) {
        acc.force_whole = true;
        return;
    }
    if is_attachment_part(common) {
        acc.extras.push(attachment_section(common, other, path));
        return;
    }
    if leaf_is_reaction_json_part(common) {
        return;
    }
    if is_text {
        let subtype = common.ty.subtype.as_ref();
        let kind = if subtype.eq_ignore_ascii_case("html") {
            Some(DisplayPartKind::Html)
        } else if subtype.eq_ignore_ascii_case("plain") {
            Some(DisplayPartKind::Plain)
        } else {
            None
        };
        if let Some(kind) = kind.filter(|kind| acc.sections.iter().all(|s| s.kind != *kind)) {
            acc.sections.push(DisplaySection {
                path: section_path(path),
                kind,
                charset: content_type_param(common, "charset"),
                encoding: encoding_name(&other.transfer_encoding),
            });
            return;
        }
    }
    acc.extras.push(attachment_section(common, other, path));
}

/// A single-part message is addressed as section `1`.
fn section_path(path: &[u32]) -> Vec<u32> {
    if path.is_empty() {
        vec![1]
    } else {
        path.to_vec()
    }
}

fn mime_is(common: &BodyContentCommon<'_>, ty: &str, subtypes: &[&str]) -> bool {
    common.ty.ty.eq_ignore_ascii_case(ty)
        && subtypes
            .iter()
            .any(|sub| common.ty.subtype.eq_ignore_ascii_case(sub))
}

fn disposition_is(common: &BodyContentCommon<'_>, ty: &str) -> bool {
    common
        .disposition
        .as_ref()
        .is_some_and(|disposition| disposition.ty.eq_ignore_ascii_case(ty))
}

fn is_attachment_part(common: &BodyContentCommon<'_>) -> bool {
    disposition_is(common, "attachment")
}

fn leaf_is_reaction_json_part(common: &BodyContentCommon<'_>) -> bool {
    mime_is(common, "text", &[REACTION_JSON_SUBTYPE]) && !is_attachment_part(common)
}

fn leaf_is_reaction(common: &BodyContentCommon<'_>) -> bool {
    leaf_is_reaction_json_part(common)
        || (mime_is(common, "text", &["plain"]) && disposition_is(common, "reaction"))
}

fn leaf_structure_is_file_attachment(
    common: &BodyContentCommon<'_>,
    other: &BodyContentSinglePart<'_>,
) -> bool {
    let crypto = mime_is(common, "application", &ENCRYPTED_SUBTYPES)
        || mime_is(common, "application", &SIGNATURE_SUBTYPES);
    let inline_cid_image = common.ty.ty.eq_ignore_ascii_case("image")
        && other.id.is_some()
        && common.disposition.is_none();
    let body_text = mime_is(common, "text", &["plain", "html"]) && !is_attachment_part(common);
    if crypto || inline_cid_image || body_text || leaf_is_reaction(common) {
        return false;
    }
    if is_attachment_part(common) {
        return true;
    }
    attachment_is_downloadable(
        &structure_leaf_filename(common),
        &structure_leaf_mime(common),
        structure_leaf_cid(other).as_deref(),
        &AttachmentLists::defaults(),
    )
}

fn structure_leaf_filename(common: &BodyContentCommon<'_>) -> String {
    let disposition_params = common
        .disposition
        .as_ref()
        .and_then(|disposition| disposition.params.as_deref());
    disposition_params
        .and_then(|params| mime_param_value(params, "filename"))
        .or_else(|| {
            let params = common.ty.params.as_deref()?;
            mime_param_value(params, "name")
        })
        .unwrap_or_default()
}

/// Decoded MIME parameter value from BODYSTRUCTURE.
///
/// Servers pass parameters through as sent, so a filename may be an
/// RFC 2231 extended value (`filename*=utf-8''r%C3%A9sum%C3%A9.pdf`), split
/// into continuations (`filename*0*=…; filename*1*=…`), or (non-standard
/// but common) an RFC 2047 encoded word. Extended forms win over the plain
/// ASCII fallback many mailers send alongside them.
pub(crate) fn mime_param_value<K: AsRef<str>, V: AsRef<str>>(
    params: &[(K, V)],
    name: &str,
) -> Option<String> {
    let mut plain = None;
    let mut extended = None;
    let mut segments: Vec<(u32, bool, &str)> = Vec::new();
    for (key, value) in params {
        let key = key.as_ref();
        let value = value.as_ref();
        let Some(rest) = key
            .get(..name.len())
            .filter(|head| head.eq_ignore_ascii_case(name))
            .map(|_| &key[name.len()..])
        else {
            continue;
        };
        if rest.is_empty() {
            plain = Some(value);
        } else if rest == "*" {
            extended = Some(value);
        } else if let Some(index) = rest.strip_prefix('*') {
            let (index, encoded) = match index.strip_suffix('*') {
                Some(index) => (index, true),
                None => (index, false),
            };
            if let Ok(index) = index.parse::<u32>() {
                segments.push((index, encoded, value));
            }
        }
    }
    if let Some(value) = extended {
        return Some(decode_rfc2231_segments(&[(0, true, value)]));
    }
    segments.sort_by_key(|(index, _, _)| *index);
    if segments.first().is_some_and(|(index, _, _)| *index == 0) {
        return Some(decode_rfc2231_segments(&segments));
    }
    plain.map(decode_mime_header)
}

/// Join RFC 2231 continuation segments and decode the charset.
fn decode_rfc2231_segments(segments: &[(u32, bool, &str)]) -> String {
    let mut charset = "";
    let mut bytes = Vec::new();
    for (position, (_, encoded, value)) in segments.iter().enumerate() {
        let mut value = *value;
        if position == 0 && *encoded {
            // `charset'language'data`; both prefixes may be empty.
            let mut parts = value.splitn(3, '\'');
            if let (Some(cs), Some(_lang), Some(data)) = (parts.next(), parts.next(), parts.next())
            {
                charset = cs;
                value = data;
            }
        }
        if *encoded {
            percent_decode_into(value, &mut bytes);
        } else {
            bytes.extend_from_slice(value.as_bytes());
        }
    }
    let is_utf8 = ["", "utf-8", "us-ascii"]
        .iter()
        .any(|name| charset.eq_ignore_ascii_case(name));
    let decoder = mail_parser::decoders::charsets::map::charset_decoder(charset.as_bytes());
    match decoder.filter(|_| !is_utf8) {
        Some(decode) => decode(&bytes),
        None => String::from_utf8_lossy(&bytes).into_owned(),
    }
}

fn percent_decode_into(value: &str, out: &mut Vec<u8>) {
    let bytes = value.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let escaped = (bytes[index] == b'%' && index + 2 < bytes.len())
            .then(|| std::str::from_utf8(&bytes[index + 1..index + 3]).ok())
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match escaped {
            Some(byte) => {
                out.push(byte);
                index += 3;
            }
            None => {
                out.push(bytes[index]);
                index += 1;
            }
        }
    }
}

fn structure_leaf_cid(other: &BodyContentSinglePart<'_>) -> Option<String> {
    let id = other.id.as_ref()?;
    let cid = id.trim().trim_start_matches('<').trim_end_matches('>');
    (!cid.is_empty()).then(|| cid.to_string())
}

fn structure_leaf_mime(common: &BodyContentCommon<'_>) -> String {
    format!("{}/{}", common.ty.ty, common.ty.subtype).to_ascii_lowercase()
}

fn attachment_section(
    common: &BodyContentCommon<'_>,
    other: &BodyContentSinglePart<'_>,
    path: &[u32],
) -> AttachmentSection {
    AttachmentSection {
        path: section_path(path),
        filename: structure_leaf_filename(common),
        mime_type: common.ty.ty.to_string(),
        mime_subtype: common.ty.subtype.to_string(),
        cid: structure_leaf_cid(other),
        encoding: encoding_name(&other.transfer_encoding),
        disposition_attachment: is_attachment_part(common),
        octets: u64::from(other.octets),
    }
}

/// True when a `BODY.PEEK[]<0.{cap}>` literal is the entire RFC822 message.
///
/// A shorter literal means the server stopped because the message ended.
/// A literal that fills the cap is the limit, not the end of the message.
/// Servers can report `RFC822.SIZE` and part octet counts that describe only
/// that window, and parsing it stores a truncated base64 blob as the file.
pub(crate) fn capped_prefix_is_whole_message(
    rfc822_size: Option<u32>,
    prefix_len: usize,
    leaf_octets: Option<u64>,
) -> bool {
    let Ok(len) = u32::try_from(prefix_len) else {
        return false;
    };
    if len == 0 || len >= DISPLAY_FULL_MAX_BYTES {
        return false;
    }
    if leaf_octets.is_some_and(|octets| octets > u64::from(len)) {
        return false;
    }
    rfc822_size.is_none_or(|size| size <= len)
}

pub(crate) fn structure_encoded_octets(part: &BodyStructure<'_>) -> u64 {
    match part {
        BodyStructure::Multipart { bodies, .. } => {
            bodies.iter().map(structure_encoded_octets).sum()
        }
        BodyStructure::Message { other, body, .. } => {
            u64::from(other.octets).max(structure_encoded_octets(body))
        }
        BodyStructure::Text { other, .. } | BodyStructure::Basic { other, .. } => {
            u64::from(other.octets)
        }
    }
}

/// Top-level multipart boundary from the probe BODYSTRUCTURE, if any.
pub(crate) fn structure_boundary(part: &BodyStructure<'_>) -> Option<String> {
    match part {
        BodyStructure::Multipart { common, .. } => content_type_param(common, "boundary"),
        BodyStructure::Message { body, .. } => structure_boundary(body),
        BodyStructure::Text { .. } | BodyStructure::Basic { .. } => None,
    }
}

/// True when the prefix bytes hold the whole message.
///
/// Multipart mail ends with `--boundary--`; `-` is outside the base64
/// alphabet so the delimiter cannot hide inside an encoded part. A prefix
/// cut inside a part never contains it. Without a boundary (single-part
/// mail) only accept when nothing file-like was parsed.
pub(crate) fn prefix_parse_is_complete(
    boundary: Option<&str>,
    raw: &[u8],
    has_attachments: bool,
) -> bool {
    match boundary {
        Some(marker) if !marker.is_empty() => raw_contains_closing_delimiter(marker, raw),
        _ => !has_attachments,
    }
}

fn raw_contains_closing_delimiter(boundary: &str, raw: &[u8]) -> bool {
    let needle = [b"--", boundary.as_bytes(), b"--"].concat();
    // The closing delimiter sits at the end of a complete message, so scan
    // backwards: a whole 256 KiB prefix is then checked in a few hundred bytes.
    // `boundary` is non-empty (checked by the caller), so `windows` cannot panic.
    raw.windows(needle.len())
        .rev()
        .any(|window| window == needle)
}

pub fn structure_has_file_attachment(part: &BodyStructure<'_>) -> bool {
    match part {
        BodyStructure::Multipart { common, bodies, .. } => {
            !common.ty.subtype.eq_ignore_ascii_case("encrypted")
                && bodies.iter().any(structure_has_file_attachment)
        }
        BodyStructure::Message {
            common,
            other,
            body,
            ..
        } => {
            leaf_structure_is_file_attachment(common, other) || structure_has_file_attachment(body)
        }
        BodyStructure::Text { common, other, .. } | BodyStructure::Basic { common, other, .. } => {
            leaf_structure_is_file_attachment(common, other)
        }
    }
}

pub(crate) fn structure_has_reaction_candidate(part: &BodyStructure<'_>) -> bool {
    match part {
        BodyStructure::Multipart { bodies, .. } => {
            bodies.iter().any(structure_has_reaction_candidate)
        }
        BodyStructure::Message {
            common,
            other,
            body,
            ..
        } => {
            leaf_is_reaction(common)
                || (!leaf_structure_is_file_attachment(common, other)
                    && structure_has_reaction_candidate(body))
        }
        BodyStructure::Text { common, .. } | BodyStructure::Basic { common, .. } => {
            leaf_is_reaction(common)
        }
    }
}

fn content_type_param(common: &BodyContentCommon<'_>, name: &str) -> Option<String> {
    let params = common.ty.params.as_ref()?;
    params
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.to_string())
}

fn encoding_name(encoding: &ContentEncoding<'_>) -> String {
    match encoding {
        ContentEncoding::SevenBit => "7bit",
        ContentEncoding::EightBit => "8bit",
        ContentEncoding::Binary => "binary",
        ContentEncoding::Base64 => "base64",
        ContentEncoding::QuotedPrintable => "quoted-printable",
        ContentEncoding::Other(value) => value,
    }
    .to_string()
}

/// `(BODY.PEEK[1] BODY.PEEK[2.1])` for the given section paths.
pub(crate) fn section_paths_query<'a>(paths: impl IntoIterator<Item = &'a [u32]>) -> String {
    let peeks: Vec<String> = paths
        .into_iter()
        .map(|path| {
            let spec: Vec<String> = path.iter().map(u32::to_string).collect();
            format!("BODY.PEEK[{}]", spec.join("."))
        })
        .collect();
    format!("({})", peeks.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_imap::imap_proto::{AttributeValue, Response};

    fn structure_from(bodystructure: &str) -> async_imap::imap_proto::BodyStructure<'static> {
        let line = format!("* 1 FETCH (BODYSTRUCTURE {bodystructure})\r\n");
        let (_, response) =
            async_imap::imap_proto::parser::parse_response(line.as_bytes()).expect("parse");
        match response {
            Response::Fetch(_, mut attrs) => match attrs.remove(0) {
                AttributeValue::BodyStructure(structure) => structure.into_owned(),
                other => panic!("expected BODYSTRUCTURE, got {other:?}"),
            },
            other => panic!("expected FETCH, got {other:?}"),
        }
    }

    /// Outer text plus a forwarded message that is attached as `fwd.eml`.
    const FORWARDED_PLAIN: &str = r#"(("TEXT" "PLAIN" ("CHARSET" "UTF-8") NIL NIL "7BIT" 4 1)("MESSAGE" "RFC822" ("NAME" "fwd.eml") NIL NIL "7BIT" 200 (NIL "inner" NIL NIL NIL NIL NIL NIL NIL NIL) ("TEXT" "PLAIN" ("CHARSET" "UTF-8") NIL NIL "7BIT" 9 1) 5 NIL ("ATTACHMENT" ("FILENAME" "fwd.eml")) NIL) "MIXED")"#;

    #[test]
    fn forwarded_message_is_one_attachment_not_extra_parts() {
        let structure = structure_from(FORWARDED_PLAIN);
        match plan_display_fetch(&structure) {
            DisplayPlan::Parts {
                sections, extras, ..
            } => {
                assert_eq!(
                    sections.iter().map(|s| s.path.clone()).collect::<Vec<_>>(),
                    vec![vec![1]],
                    "only the outer text is the displayed body"
                );
                assert_eq!(
                    extras
                        .iter()
                        .map(|e| (e.path.clone(), e.filename.clone()))
                        .collect::<Vec<_>>(),
                    vec![(vec![2], "fwd.eml".to_string())],
                    "the forwarded message is fetched once, whole, as fwd.eml"
                );
            }
            other => panic!("expected parts, got {other:?}"),
        }
    }

    #[test]
    fn message_with_only_a_forward_does_not_display_its_inner_text() {
        // No outer text: the forwarded message's text must not become the body.
        let structure = structure_from(
            r#"(("MESSAGE" "RFC822" ("NAME" "fwd.eml") NIL NIL "7BIT" 200 (NIL "inner" NIL NIL NIL NIL NIL NIL NIL NIL) ("TEXT" "PLAIN" ("CHARSET" "UTF-8") NIL NIL "7BIT" 9 1) 5 NIL ("ATTACHMENT" ("FILENAME" "fwd.eml")) NIL)("APPLICATION" "PDF" ("NAME" "a.pdf") NIL NIL "BASE64" 100 NIL ("ATTACHMENT" ("FILENAME" "a.pdf")) NIL) "MIXED")"#,
        );
        assert_eq!(plan_display_fetch(&structure), DisplayPlan::Whole);
    }

    #[test]
    fn display_plan_alternative_is_text_only() {
        let structure = structure_from(
            r#"(("TEXT" "PLAIN" ("CHARSET" "UTF-8") NIL NIL "7BIT" 4 1)("TEXT" "HTML" ("CHARSET" "UTF-8") NIL NIL "QUOTED-PRINTABLE" 9 1) "ALTERNATIVE")"#,
        );
        match plan_display_fetch(&structure) {
            DisplayPlan::Parts {
                sections,
                has_extra,
                extras,
            } => {
                assert!(!has_extra);
                assert!(extras.is_empty());
                assert_eq!(sections.len(), 2);
                assert_eq!(sections[0].path, vec![1]);
                assert_eq!(sections[0].kind, DisplayPartKind::Plain);
                assert_eq!(sections[1].path, vec![2]);
                assert_eq!(sections[1].kind, DisplayPartKind::Html);
                assert_eq!(sections[1].encoding, "quoted-printable");
            }
            DisplayPlan::Whole => panic!("alternative text should not force a full download"),
        }
    }

    #[test]
    fn display_plan_pdf_attachment_defers_the_file() {
        let structure = structure_from(
            r#"(("TEXT" "HTML" ("CHARSET" "UTF-8") NIL NIL "7BIT" 5 1)("APPLICATION" "PDF" ("NAME" "notes.pdf") NIL NIL "BASE64" 900000 NIL ("ATTACHMENT" ("FILENAME" "notes.pdf"))) "MIXED")"#,
        );
        match plan_display_fetch(&structure) {
            DisplayPlan::Parts {
                sections,
                has_extra,
                extras,
            } => {
                assert!(has_extra);
                assert_eq!(extras.len(), 1);
                assert_eq!(extras[0].path, vec![2]);
                assert_eq!(sections.len(), 1);
                assert_eq!(sections[0].kind, DisplayPartKind::Html);
            }
            DisplayPlan::Whole => panic!("html plus pdf should still show the html first"),
        }
    }

    #[test]
    fn capped_prefix_rejects_full_window_when_a_part_is_larger() {
        assert!(!capped_prefix_is_whole_message(
            Some(DISPLAY_FULL_MAX_BYTES),
            DISPLAY_FULL_MAX_BYTES as usize,
            Some(3_500_000),
        ));
    }

    #[test]
    fn capped_prefix_rejects_full_window_without_structure() {
        assert!(!capped_prefix_is_whole_message(
            Some(DISPLAY_FULL_MAX_BYTES),
            DISPLAY_FULL_MAX_BYTES as usize,
            None,
        ));
    }

    #[test]
    fn capped_prefix_rejects_full_window_even_when_reported_size_matches() {
        // A server can echo the partial literal length as RFC822.SIZE and
        // report part octets that fit in that window. The image is still cut.
        assert!(!capped_prefix_is_whole_message(
            Some(DISPLAY_FULL_MAX_BYTES),
            DISPLAY_FULL_MAX_BYTES as usize,
            Some(200_000),
        ));
    }

    #[test]
    fn capped_prefix_accepts_short_message() {
        assert!(capped_prefix_is_whole_message(Some(1200), 1200, Some(800)));
    }

    #[test]
    fn capped_prefix_rejects_when_declared_size_exceeds_the_literal() {
        assert!(!capped_prefix_is_whole_message(Some(5000), 1000, Some(800)));
    }

    #[test]
    fn prefix_rejects_truncated_part_without_closing_delimiter() {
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
        assert!(!prefix_parse_is_complete(Some("b"), raw.as_bytes(), true));
    }

    #[test]
    fn prefix_accepts_complete_part_with_closing_delimiter() {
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
        let with_close = format!("{raw}--b--\r\n");
        assert!(prefix_parse_is_complete(
            Some("b"),
            with_close.as_bytes(),
            true
        ));
        let with_epilogue = format!("{raw}--b--\r\nEpilogue text\r\n");
        assert!(prefix_parse_is_complete(
            Some("b"),
            with_epilogue.as_bytes(),
            true
        ));
    }

    #[test]
    fn prefix_rule_without_boundary_needs_empty_attachments() {
        assert!(!prefix_parse_is_complete(None, b"anything", true));
        assert!(prefix_parse_is_complete(None, b"anything", false));
        let raw = b"anything";
        assert!(!prefix_parse_is_complete(Some(""), raw, true));
    }

    #[test]
    fn prefix_open_delimiter_alone_is_not_complete() {
        let raw = concat!(
            "From: a@b.c\r\n",
            "Subject: x\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/mixed; boundary=b\r\n",
            "\r\n",
            "--b\r\n",
            "Content-Type: text/html; charset=us-ascii\r\n",
            "\r\n",
            "<html></html>\r\n",
            "--b\r\n",
            "Content-Disposition: attachment; filename=\"shot.png\"\r\n",
            "Content-Type: image/png\r\n",
            "Content-Transfer-Encoding: base64\r\n",
            "\r\n",
            "iVBORw0KGgo",
        );
        assert!(!prefix_parse_is_complete(Some("b"), raw.as_bytes(), true));
    }

    #[test]
    fn display_plan_encrypted_is_whole_message() {
        let structure = structure_from(
            r#"(("APPLICATION" "PGP-ENCRYPTED" NIL NIL NIL "7BIT" 11)("APPLICATION" "OCTET-STREAM" NIL NIL NIL "7BIT" 40) "ENCRYPTED")"#,
        );
        assert_eq!(plan_display_fetch(&structure), DisplayPlan::Whole);
    }

    #[test]
    fn section_peek_query_is_parenthesized() {
        assert_eq!(section_paths_query([[1, 2].as_slice()]), "(BODY.PEEK[1.2])");
        assert_eq!(
            section_paths_query([[1].as_slice(), [2, 1].as_slice()]),
            "(BODY.PEEK[1] BODY.PEEK[2.1])"
        );
    }

    #[test]
    fn structure_flags_jpeg_attachment_with_cid() {
        let structure = structure_from(
            r#"(("TEXT" "PLAIN" ("CHARSET" "UTF-8") NIL NIL "7BIT" 4 1)("IMAGE" "JPEG" ("NAME" "D01_sample.jpg") "<photo-d@codeinfusion.com>" NIL "BASE64" 6 NIL ("ATTACHMENT" ("FILENAME" "D01_sample.jpg"))) "MIXED")"#,
        );
        assert!(structure_has_file_attachment(&structure));
    }

    #[test]
    fn structure_flags_mixed_jpeg_attachment() {
        let structure = structure_from(
            r#"((("TEXT" "PLAIN" ("CHARSET" "UTF-8") NIL NIL "7BIT" 4 1)("TEXT" "HTML" ("CHARSET" "UTF-8") NIL NIL "QUOTED-PRINTABLE" 9 1) "ALTERNATIVE")("IMAGE" "JPEG" ("NAME" "A01_sample.jpg") NIL NIL "BASE64" 6 NIL ("ATTACHMENT" ("FILENAME" "A01_sample.jpg")))("IMAGE" "JPEG" ("NAME" "D01_sample.jpg") "<photo-d@codeinfusion.com>" NIL "BASE64" 6 NIL ("ATTACHMENT" ("FILENAME" "D01_sample.jpg"))) "MIXED")"#,
        );
        assert!(structure_has_file_attachment(&structure));
    }

    #[test]
    fn structure_ignores_alternative_only() {
        let structure = structure_from(
            r#"(("TEXT" "PLAIN" ("CHARSET" "UTF-8") NIL NIL "7BIT" 4 1)("TEXT" "HTML" ("CHARSET" "UTF-8") NIL NIL "QUOTED-PRINTABLE" 9 1) "ALTERNATIVE")"#,
        );
        assert!(!structure_has_file_attachment(&structure));
        match plan_display_fetch(&structure) {
            DisplayPlan::Parts {
                has_extra, extras, ..
            } => {
                assert!(!has_extra);
                assert!(extras.is_empty());
            }
            DisplayPlan::Whole => panic!("plain+html alternative should not force whole"),
        }
    }

    #[test]
    fn structure_ignores_inline_jpeg() {
        let structure = structure_from(
            r#"(("TEXT" "HTML" ("CHARSET" "UTF-8") NIL NIL "7BIT" 5 1)("IMAGE" "JPEG" ("NAME" "logo.jpg") "<logo@example.com>" NIL "BASE64" 100 NIL ("INLINE" ("FILENAME" "logo.jpg"))) "RELATED")"#,
        );
        assert!(!structure_has_file_attachment(&structure));
        match plan_display_fetch(&structure) {
            DisplayPlan::Parts {
                has_extra, extras, ..
            } => {
                assert!(has_extra);
                assert_eq!(extras.len(), 1);
            }
            DisplayPlan::Whole => panic!("html plus inline cid image should defer the image"),
        }
    }

    #[test]
    fn structure_ignores_pgp_encrypted() {
        let structure = structure_from(
            r#"(("APPLICATION" "PGP-ENCRYPTED" NIL NIL NIL "7BIT" 11)("APPLICATION" "OCTET-STREAM" NIL NIL NIL "7BIT" 40) "ENCRYPTED")"#,
        );
        assert!(!structure_has_file_attachment(&structure));
    }

    #[test]
    fn structure_ignores_pgp_signature() {
        let structure = structure_from(
            r#"(("TEXT" "PLAIN" ("CHARSET" "UTF-8") NIL NIL "7BIT" 4 1)("APPLICATION" "PGP-SIGNATURE" NIL NIL NIL "7BIT" 200 NIL ("ATTACHMENT" ("FILENAME" "signature.asc"))) "SIGNED")"#,
        );
        assert!(!structure_has_file_attachment(&structure));
    }

    #[test]
    fn structure_flags_calendar_leaf() {
        let structure = structure_from(
            r#"(("TEXT" "CALENDAR" ("CHARSET" "UTF-8") NIL NIL "7BIT" 500 1) "MIXED")"#,
        );
        assert!(structure_has_file_attachment(&structure));
    }

    #[test]
    fn structure_flags_inline_quicktime_video() {
        let structure = structure_from(
            r#"(("TEXT" "PLAIN" ("CHARSET" "UTF-8") NIL NIL "7BIT" 40 1)("VIDEO" "QUICKTIME" ("NAME" "clip.mov") NIL NIL "BASE64" 900000 NIL ("INLINE" ("FILENAME" "clip.mov"))) "MIXED")"#,
        );
        assert!(structure_has_file_attachment(&structure));
        match plan_display_fetch(&structure) {
            DisplayPlan::Parts {
                has_extra, extras, ..
            } => {
                assert!(has_extra);
                assert_eq!(extras.len(), 1);
                assert_eq!(extras[0].mime_subtype.to_ascii_uppercase(), "QUICKTIME");
            }
            DisplayPlan::Whole => panic!("text plus inline video should defer the file"),
        }
    }

    #[test]
    fn structure_flags_quicktime_without_disposition() {
        let structure = structure_from(
            r#"(("TEXT" "PLAIN" ("CHARSET" "UTF-8") NIL NIL "7BIT" 40 1)("VIDEO" "QUICKTIME" ("NAME" "clip.mov") NIL NIL "BASE64" 900000 1) "MIXED")"#,
        );
        assert!(structure_has_file_attachment(&structure));
        match plan_display_fetch(&structure) {
            DisplayPlan::Parts { has_extra, .. } => assert!(has_extra),
            DisplayPlan::Whole => panic!("text plus video without disposition should defer"),
        }
    }

    #[test]
    fn structure_flags_attachment_quicktime_video() {
        let structure = structure_from(
            r#"(("TEXT" "PLAIN" ("CHARSET" "UTF-8") NIL NIL "7BIT" 40 1)("VIDEO" "QUICKTIME" ("NAME" "clip.mov") NIL NIL "BASE64" 900000 NIL ("ATTACHMENT" ("FILENAME" "clip.mov"))) "MIXED")"#,
        );
        assert!(structure_has_file_attachment(&structure));
    }

    #[test]
    fn rfc2231_and_rfc2047_filenames_decode() {
        let ext = [("filename*", "utf-8''r%C3%A9sum%C3%A9.pdf")];
        assert_eq!(
            mime_param_value(&ext, "filename").as_deref(),
            Some("résumé.pdf")
        );
        let cont = [
            ("filename*1*", "%C3%A9.pdf"),
            ("filename*0*", "UTF-8'en'r%C3%A9sum"),
            ("filename", "resume.pdf"),
        ];
        assert_eq!(
            mime_param_value(&cont, "filename").as_deref(),
            Some("résumé.pdf")
        );
        let plain_cont = [("NAME*0", "long-"), ("NAME*1", "name.docx")];
        assert_eq!(
            mime_param_value(&plain_cont, "name").as_deref(),
            Some("long-name.docx")
        );
        let latin1 = [("filename*", "iso-8859-1''caf%E9.txt")];
        assert_eq!(
            mime_param_value(&latin1, "filename").as_deref(),
            Some("café.txt")
        );
        let encoded_word = [("name", "=?UTF-8?B?w6l0w6kuZG9jeA==?=")];
        assert_eq!(
            mime_param_value(&encoded_word, "name").as_deref(),
            Some("été.docx")
        );
        let plain = [("filename", "report.pdf")];
        assert_eq!(
            mime_param_value(&plain, "filename").as_deref(),
            Some("report.pdf")
        );
        assert_eq!(mime_param_value(&plain, "name"), None);
    }

    #[test]
    fn structure_filename_uses_rfc2231_disposition_param() {
        let structure = structure_from(
            r#"(("TEXT" "PLAIN" ("CHARSET" "UTF-8") NIL NIL "7BIT" 4 1)("APPLICATION" "PDF" NIL NIL NIL "BASE64" 900 NIL ("ATTACHMENT" ("FILENAME*" "utf-8''r%C3%A9sum%C3%A9.pdf"))) "MIXED")"#,
        );
        let async_imap::imap_proto::BodyStructure::Multipart { bodies, .. } = &structure else {
            panic!("multipart");
        };
        let async_imap::imap_proto::BodyStructure::Basic { common, other, .. } = &bodies[1] else {
            panic!("basic leaf");
        };
        let section = attachment_section(common, other, &[2]);
        assert_eq!(section.filename, "résumé.pdf");
        assert_eq!(section.octets, 900);
    }
}
