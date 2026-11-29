//! Content-Transfer-Encoding decoding and completeness checks for MIME parts
//! fetched by IMAP section (`BODY.PEEK[n.m]`).
//!
//! Strict about completeness, lenient about noise: RFC 2045 §6.8 says to
//! ignore line breaks and stray characters inside base64, but a part that
//! ends mid-quantum, or arrives far shorter than BODYSTRUCTURE promised, is
//! an error, never "the file".

use std::fmt;

use mail_parser::MessageParser;
use mail_parser::decoders::quoted_printable::quoted_printable_decode;

use crate::structure::{AttachmentSection, DisplayPartKind, DisplaySection};

/// Why a fetched MIME part could not be turned into the exact file bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartIntegrityError {
    /// Base64 ended with a dangling sextet: the part was cut off.
    TruncatedBase64,
    /// Fewer encoded octets arrived than BODYSTRUCTURE announced.
    ShortSection { expected: u64, received: u64 },
}

impl fmt::Display for PartIntegrityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TruncatedBase64 => write!(f, "base64 data ends mid-quantum (truncated)"),
            Self::ShortSection { expected, received } => write!(
                f,
                "received {received} of {expected} encoded octets announced by BODYSTRUCTURE"
            ),
        }
    }
}

impl std::error::Error for PartIntegrityError {}

/// Accept small differences between BODYSTRUCTURE octets and the literal
/// (servers disagree on CRLF accounting and some, notably Exchange, only
/// estimate sizes). A cut at a fetch/window cap loses far more than this.
const SECTION_LENGTH_TOLERANCE_PERCENT: u64 = 10;

/// Error when `received` is clearly shorter than BODYSTRUCTURE's `expected`.
/// `expected == 0` means the server did not report a size.
pub fn check_section_length(expected: u64, received: u64) -> Result<(), PartIntegrityError> {
    if expected == 0 {
        return Ok(());
    }
    let floor = expected - expected * SECTION_LENGTH_TOLERANCE_PERCENT / 100;
    if received < floor {
        return Err(PartIntegrityError::ShortSection { expected, received });
    }
    Ok(())
}

fn base64_value(byte: u8) -> Option<u32> {
    match byte {
        b'A'..=b'Z' => Some(u32::from(byte - b'A')),
        b'a'..=b'z' => Some(u32::from(byte - b'a') + 26),
        b'0'..=b'9' => Some(u32::from(byte - b'0') + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Decode a base64 body (RFC 2045 §6.8).
///
/// Whitespace and other non-alphabet bytes are skipped. `=` padding closes
/// the current quantum; data after it is decoded as a new run (some mailers
/// concatenate padded chunks). Missing trailing padding is accepted. A final
/// quantum holding a single sextet cannot encode a byte, so it can only
/// come from truncation and is an error.
pub fn decode_base64_body(bytes: &[u8]) -> Result<Vec<u8>, PartIntegrityError> {
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3 + 3);
    let mut acc: u32 = 0;
    let mut count = 0u8;
    let flush = |out: &mut Vec<u8>, acc: u32, count: u8| -> Result<(), PartIntegrityError> {
        match count {
            0 => Ok(()),
            1 => Err(PartIntegrityError::TruncatedBase64),
            2 => {
                out.push((acc >> 4) as u8);
                Ok(())
            }
            3 => {
                out.push((acc >> 10) as u8);
                out.push((acc >> 2) as u8);
                Ok(())
            }
            _ => unreachable!("quantum is flushed at four sextets"),
        }
    };
    for &byte in bytes {
        if byte == b'=' {
            flush(&mut out, acc, count)?;
            acc = 0;
            count = 0;
            continue;
        }
        let Some(value) = base64_value(byte) else {
            continue;
        };
        acc = (acc << 6) | value;
        count += 1;
        if count == 4 {
            out.push((acc >> 16) as u8);
            out.push((acc >> 8) as u8);
            out.push(acc as u8);
            acc = 0;
            count = 0;
        }
    }
    flush(&mut out, acc, count)?;
    Ok(out)
}

/// Decode one fetched attachment section to the exact file bytes.
///
/// Errors instead of returning the raw transfer text: a truncated part must
/// not reach the attachment store.
pub(crate) fn decode_attachment_section_bytes(
    bytes: &[u8],
    section: &AttachmentSection,
) -> Result<Vec<u8>, PartIntegrityError> {
    check_section_length(section.octets, bytes.len() as u64)?;
    let encoding = sanitize_header_token(&section.encoding).to_ascii_lowercase();
    match encoding.as_str() {
        "7bit" | "8bit" | "binary" => return Ok(bytes.to_vec()),
        _ if encoding_looks_already_decoded(&encoding, bytes) => return Ok(bytes.to_vec()),
        "base64" => return decode_base64_body(bytes),
        "quoted-printable" => {
            if let Some(decoded) = quoted_printable_decode(bytes) {
                return Ok(decoded);
            }
        }
        _ => {}
    }
    // Malformed quoted-printable or an unknown encoding: let mail-parser
    // apply its lenient rules (unknown encodings pass through unchanged).
    Ok(decode_attachment_via_reparse(bytes, section, &encoding))
}

fn decode_attachment_via_reparse(
    bytes: &[u8],
    section: &AttachmentSection,
    encoding: &str,
) -> Vec<u8> {
    let content_type =
        format!("{}/{}", section.mime_type, section.mime_subtype).to_ascii_lowercase();
    let part = synthetic_part(&content_type, ("name", &section.filename), encoding, bytes);
    let decoded = MessageParser::default().parse(&part).and_then(|parsed| {
        let attachment = parsed.attachments().next()?;
        Some(attachment.contents().to_vec())
    });
    decoded.unwrap_or_default()
}

/// Decode a fetched text section (charset and transfer encoding) for display.
pub(crate) fn decode_display_section(bytes: &[u8], section: &DisplaySection) -> String {
    let content_type = match section.kind {
        DisplayPartKind::Plain => "text/plain",
        DisplayPartKind::Html => "text/html",
    };
    let charset = section.charset.as_deref().unwrap_or_default();
    let encoding = sanitize_header_token(&section.encoding);
    let part = synthetic_part(content_type, ("charset", charset), &encoding, bytes);
    let Some(parsed) = MessageParser::default().parse(&part) else {
        return String::new();
    };
    let body = match section.kind {
        DisplayPartKind::Html => parsed.body_html(0),
        DisplayPartKind::Plain => parsed.body_text(0),
    };
    body.unwrap_or_default().into_owned()
}

/// A one-part MIME message around section bytes, so mail-parser applies its
/// charset and transfer-encoding rules to them. Header values are sanitized so
/// a crafted filename or charset cannot add headers.
fn synthetic_part(
    content_type: &str,
    param: (&str, &str),
    encoding: &str,
    bytes: &[u8],
) -> Vec<u8> {
    let (name, value) = param;
    let value = sanitize_header_token(value);
    let param = if value.is_empty() {
        String::new()
    } else {
        format!("; {name}=\"{value}\"")
    };
    let mut part = format!(
        "Content-Type: {content_type}{param}\r\nContent-Transfer-Encoding: {encoding}\r\n\r\n"
    )
    .into_bytes();
    part.extend_from_slice(bytes);
    part
}

fn sanitize_header_token(value: &str) -> String {
    value
        .chars()
        .filter(|ch| !matches!(ch, '"' | '\\' | '\r' | '\n'))
        .collect()
}

/// Some servers hand back a "base64" or "quoted-printable" section already
/// decoded. `encoding` is lowercase.
fn encoding_looks_already_decoded(encoding: &str, bytes: &[u8]) -> bool {
    let is_encoded_byte: fn(&u8) -> bool = match encoding {
        "base64" => |byte| byte.is_ascii_alphanumeric() || b"+/= \t\r\n".contains(byte),
        // Quoted-printable that still carries `=XX` escapes or soft line breaks is
        // encoded even when a sloppy mailer left raw 8-bit bytes in it, and must be
        // decoded. Returning it as-is would keep the escapes in the file.
        "quoted-printable" if has_quoted_printable_escape(bytes) => return false,
        "quoted-printable" => |byte| byte.is_ascii_graphic() || b" \t\r\n".contains(byte),
        _ => return false,
    };
    !bytes.iter().take(64).all(is_encoded_byte)
}

/// True when `bytes` hold an `=XX` escape or an `=` soft line break.
///
/// An `=` right after another `=` is never an encoder's escape (a literal `=`
/// is written `=3D`), so a decoded `=====` rule line or `a ==` does not count.
fn has_quoted_printable_escape(bytes: &[u8]) -> bool {
    bytes.windows(3).enumerate().any(|(i, w)| {
        w[0] == b'='
            && (i == 0 || bytes[i - 1] != b'=')
            && ((w[1].is_ascii_hexdigit() && w[2].is_ascii_hexdigit())
                || w[1] == b'\r'
                || w[1] == b'\n')
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{base64_76, synthetic_docx};

    #[test]
    fn decodes_padded_and_wrapped_base64() {
        assert_eq!(decode_base64_body(b"SGVs\r\nbG8=").unwrap(), b"Hello");
        assert_eq!(decode_base64_body(b"SGVsbG8h").unwrap(), b"Hello!");
        assert_eq!(decode_base64_body(b"SGk=").unwrap(), b"Hi");
    }

    #[test]
    fn accepts_missing_padding() {
        assert_eq!(decode_base64_body(b"SGVsbG8").unwrap(), b"Hello");
        assert_eq!(decode_base64_body(b"SGk").unwrap(), b"Hi");
    }

    #[test]
    fn ignores_noise_bytes() {
        assert_eq!(decode_base64_body(b" SG\tVs !bG8=\r\n").unwrap(), b"Hello");
    }

    #[test]
    fn decodes_concatenated_padded_runs() {
        assert_eq!(decode_base64_body(b"SGk=SGk=").unwrap(), b"HiHi");
    }

    #[test]
    fn dangling_sextet_is_truncation() {
        assert_eq!(
            decode_base64_body(b"SGVsbG8hS"),
            Err(PartIntegrityError::TruncatedBase64)
        );
    }

    #[test]
    fn empty_input_decodes_empty() {
        assert_eq!(decode_base64_body(b"").unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn round_trips_all_byte_values() {
        let payload: Vec<u8> = (0..=255u8).cycle().take(4099).collect();
        let encoded = wrap76(&b64(&payload));
        assert_eq!(decode_base64_body(encoded.as_bytes()).unwrap(), payload);
    }

    #[test]
    fn section_length_check() {
        assert!(check_section_length(0, 5).is_ok());
        assert!(check_section_length(1000, 1000).is_ok());
        assert!(check_section_length(1000, 950).is_ok());
        assert!(check_section_length(1000, 1100).is_ok());
        assert_eq!(
            check_section_length(571_000, 262_144),
            Err(PartIntegrityError::ShortSection {
                expected: 571_000,
                received: 262_144
            })
        );
    }

    fn b64(bytes: &[u8]) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let n = chunk.len();
            let v = (u32::from(chunk[0]) << 16)
                | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
                | u32::from(*chunk.get(2).unwrap_or(&0));
            for i in 0..4 {
                if i <= n {
                    out.push(ALPHABET[((v >> (18 - 6 * i)) & 63) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    fn wrap76(text: &str) -> String {
        text.as_bytes()
            .chunks(76)
            .map(|line| std::str::from_utf8(line).unwrap())
            .collect::<Vec<_>>()
            .join("\r\n")
    }

    fn text_section(octets: u64) -> AttachmentSection {
        AttachmentSection {
            path: vec![2],
            filename: "note.txt".to_string(),
            mime_type: "text".to_string(),
            mime_subtype: "plain".to_string(),
            cid: None,
            encoding: "quoted-printable".to_string(),
            disposition_attachment: true,
            octets,
        }
    }

    #[test]
    fn quoted_printable_with_raw_8bit_bytes_is_still_decoded() {
        // A sloppy mailer left the UTF-8 é raw but still escaped the `=`.
        let encoded = "caf\u{e9} =3D ok".as_bytes();
        let decoded = decode_attachment_section_bytes(encoded, &text_section(0)).unwrap();
        assert_eq!(decoded, "caf\u{e9} = ok".as_bytes());
    }

    #[test]
    fn already_decoded_text_with_a_rule_line_is_left_alone() {
        // Server-decoded text: raw UTF-8 and a "=====" underline, which a QP
        // encoder could never have written. Decoding it again would join the
        // rule line to the next line.
        let decoded_already = "caf\u{e9}\r\nTitle\r\n=====\r\nBody".as_bytes();
        let out = decode_attachment_section_bytes(decoded_already, &text_section(0)).unwrap();
        assert_eq!(out, decoded_already);
    }

    #[test]
    fn already_decoded_quoted_printable_text_is_left_alone() {
        // The server decoded it for us: raw UTF-8, no escapes left.
        let decoded_already = "caf\u{e9} ok".as_bytes();
        let out = decode_attachment_section_bytes(decoded_already, &text_section(0)).unwrap();
        assert_eq!(out, decoded_already);
    }

    #[test]
    fn decode_display_section_quoted_printable_html() {
        let section = DisplaySection {
            path: vec![1],
            kind: DisplayPartKind::Html,
            charset: Some("utf-8".to_string()),
            encoding: "quoted-printable".to_string(),
        };
        let decoded = decode_display_section(b"<p>caf=C3=A9</p>", &section);
        assert_eq!(decoded, "<p>café</p>");
    }

    #[test]
    fn decode_attachment_section_base64_pdf() {
        let section = AttachmentSection {
            path: vec![2],
            filename: "notes.pdf".to_string(),
            mime_type: "application".to_string(),
            mime_subtype: "pdf".to_string(),
            cid: None,
            encoding: "base64".to_string(),
            disposition_attachment: true,
            octets: 0,
        };
        let decoded = decode_attachment_section_bytes(b"JVBERi0x", &section).unwrap();
        assert_eq!(decoded, b"%PDF-1");
    }

    #[test]
    fn decode_attachment_section_already_decoded_ftyp() {
        let section = AttachmentSection {
            path: vec![2],
            filename: "clip.mov".to_string(),
            mime_type: "video".to_string(),
            mime_subtype: "quicktime".to_string(),
            cid: None,
            encoding: "base64".to_string(),
            disposition_attachment: false,
            octets: 0,
        };
        let raw = [0x00, 0x00, 0x00, 0x18, b'f', b't', b'y', b'p'];
        let decoded = decode_attachment_section_bytes(&raw, &section).unwrap();
        assert_eq!(decoded, raw);
    }

    #[test]
    fn decode_attachment_section_matches_reparse_for_base64_jpeg() {
        let section = AttachmentSection {
            path: vec![2],
            filename: "photo.jpg".to_string(),
            mime_type: "image".to_string(),
            mime_subtype: "jpeg".to_string(),
            cid: None,
            encoding: "base64".to_string(),
            disposition_attachment: true,
            octets: 0,
        };
        let bytes = b"/9j/4AAQSkZJRg==";
        let encoding = sanitize_header_token(&section.encoding);
        let direct = decode_attachment_section_bytes(bytes, &section).unwrap();
        let via_reparse = decode_attachment_via_reparse(bytes, &section, &encoding);
        assert_eq!(direct, via_reparse);
    }

    #[test]
    fn decode_attachment_section_quoted_printable_direct() {
        let section = AttachmentSection {
            path: vec![2],
            filename: "note.txt".to_string(),
            mime_type: "text".to_string(),
            mime_subtype: "plain".to_string(),
            cid: None,
            encoding: "quoted-printable".to_string(),
            disposition_attachment: true,
            octets: 0,
        };
        let decoded = decode_attachment_section_bytes(b"Hello=20World=3D", &section).unwrap();
        assert_eq!(decoded, b"Hello World=");
    }

    fn docx_section(octets: u64) -> AttachmentSection {
        AttachmentSection {
            path: vec![3],
            filename: "job.docx".to_string(),
            mime_type: "application".to_string(),
            mime_subtype: "vnd.openxmlformats-officedocument.wordprocessingml.document".to_string(),
            cid: None,
            encoding: "base64".to_string(),
            disposition_attachment: true,
            octets,
        }
    }

    #[test]
    fn decode_attachment_section_rejects_dangling_base64() {
        // Old behaviour: fell back to mail-parser, which returned the raw
        // base64 text as the "file".
        let err = decode_attachment_section_bytes(b"UEsDBBQACAgIA", &docx_section(0))
            .expect_err("dangling sextet is truncation");
        assert_eq!(err, PartIntegrityError::TruncatedBase64);
    }

    #[test]
    fn decode_attachment_section_rejects_section_shorter_than_bodystructure() {
        let encoded = base64_76(&synthetic_docx(4_000));
        let cut = &encoded.as_bytes()[..encoded.len() / 2];
        let err = decode_attachment_section_bytes(cut, &docx_section(encoded.len() as u64))
            .expect_err("half a section is not the file");
        assert!(matches!(err, PartIntegrityError::ShortSection { .. }));
    }

    #[test]
    fn decode_attachment_section_returns_exact_bytes_for_complete_docx() {
        let payload = synthetic_docx(10_001);
        let encoded = base64_76(&payload);
        let decoded = decode_attachment_section_bytes(
            encoded.as_bytes(),
            &docx_section(encoded.len() as u64),
        )
        .unwrap();
        assert_eq!(decoded, payload);
    }

    #[test]
    fn decode_attachment_section_passes_binary_and_8bit_through() {
        let payload = synthetic_docx(300);
        for encoding in ["binary", "8bit", "7bit"] {
            let mut section = docx_section(payload.len() as u64);
            section.encoding = encoding.to_string();
            assert_eq!(
                decode_attachment_section_bytes(&payload, &section).unwrap(),
                payload
            );
        }
    }
}
