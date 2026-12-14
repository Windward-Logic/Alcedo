//! `mailto:` links (RFC 6068): the parser both apps use, moved from the GNOME
//! composer in Phase 6 (6.6). GNOME's `alcedo_ui::composer` re-exports it.

use std::collections::HashSet;

/// Parsed `mailto:` launch parameters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MailtoPrefill {
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub body: String,
}

const SCHEME: &str = "mailto:";

/// Whether `uri` is a `mailto:` link, in any case.
pub fn is_mailto(uri: &str) -> bool {
    uri.get(..SCHEME.len())
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case(SCHEME))
}

/// Parse a `mailto:` URI (RFC 6068) into compose fields.
///
/// Values are percent-decoded as UTF-8; `+` is a literal plus (RFC 6068
/// does not use form encoding). Addresses from the path and any `to=`
/// (and repeated `cc=` / `bcc=`) parameters are merged. Header-ish fields
/// lose CR/LF so a link cannot inject extra headers.
pub fn parse_mailto_uri(uri: &str) -> Option<MailtoPrefill> {
    let (address_part, query_part) = split_link(uri)?;
    let mut to = Addresses::default();
    let mut cc = Addresses::default();
    let mut bcc = Addresses::default();
    to.push_from(address_part);
    let mut prefill = MailtoPrefill::default();

    if let Some(query) = query_part {
        for (key, value) in fields(query) {
            match decode_mailto_component(key).to_ascii_lowercase().as_str() {
                "to" => to.push_from(value),
                "cc" => cc.push_from(value),
                "bcc" => bcc.push_from(value),
                "subject" if prefill.subject.is_empty() => {
                    prefill.subject = single_line(&decode_mailto_component(value));
                }
                "body" if prefill.body.is_empty() => {
                    prefill.body = decode_mailto_component(value).replace("\r\n", "\n");
                }
                _ => {}
            }
        }
    }

    prefill.to = to.list.join(", ");
    prefill.cc = cc.list.join(", ");
    prefill.bcc = bcc.list.join(", ");
    if prefill.to.is_empty()
        && prefill.cc.is_empty()
        && prefill.bcc.is_empty()
        && prefill.subject.is_empty()
        && prefill.body.is_empty()
    {
        return None;
    }
    Some(prefill)
}

/// Why a link handed over by another program is not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkRefusal {
    NotMailto,
    /// A control character as written anywhere, or once decoded in an
    /// address or a header field: a line break there could smuggle in a
    /// header, so the link is refused whole instead of mended.
    ControlCharacter,
    /// It names no one and holds no subject or text.
    Empty,
}

/// A `mailto:` link another program handed over (a second launch, or the
/// system on macOS): read as [`parse_mailto_uri`] reads it, but refused
/// whole when a field other than the text holds a control character, or the
/// text holds one other than a line break or a tab, decoded or not. Fields
/// it does not know (`attach=`, `from=`, ...) add nothing.
pub fn parse_mailto_link(uri: &str) -> Result<MailtoPrefill, LinkRefusal> {
    if !is_mailto(uri) {
        return Err(LinkRefusal::NotMailto);
    }
    if uri.chars().any(char::is_control) {
        return Err(LinkRefusal::ControlCharacter);
    }
    let (address_part, query_part) = split_link(uri).ok_or(LinkRefusal::Empty)?;
    let is_clean =
        is_clean_header(address_part) && fields(query_part.unwrap_or_default()).all(is_clean_field);
    if !is_clean {
        return Err(LinkRefusal::ControlCharacter);
    }
    parse_mailto_uri(uri).ok_or(LinkRefusal::Empty)
}

/// No control character once decoded.
fn is_clean_header(raw: &str) -> bool {
    !decode_mailto_component(raw).chars().any(char::is_control)
}

/// The text (`body=`) may hold line breaks and tabs; no other field may.
fn is_clean_field((key, value): (&str, &str)) -> bool {
    if !is_clean_header(key) {
        return false;
    }
    if !decode_mailto_component(key).eq_ignore_ascii_case("body") {
        return is_clean_header(value);
    }
    !decode_mailto_component(value)
        .chars()
        .any(|ch| ch.is_control() && !matches!(ch, '\r' | '\n' | '\t'))
}

/// A `mailto:` link's addresses and its query, the `#` part dropped; `None`
/// for another scheme or a link with nothing after the scheme.
fn split_link(uri: &str) -> Option<(&str, Option<&str>)> {
    if !is_mailto(uri) {
        return None;
    }
    let rest = &uri[SCHEME.len()..];
    let rest = rest.split_once('#').map_or(rest, |(before, _)| before);
    if rest.is_empty() {
        return None;
    }
    Some(match rest.split_once('?') {
        Some((addresses, query)) => (addresses, Some(query)),
        None => (rest, None),
    })
}

/// The query's `key=value` pairs as written (a key alone has an empty value).
fn fields(query: &str) -> impl Iterator<Item = (&str, &str)> {
    query
        .split('&')
        .map(|pair| pair.split_once('=').unwrap_or((pair, "")))
}

/// One field's addresses, in the order first written, each once whatever
/// its case. A link in a mail is read as the mail is shown, so a repeat is
/// found in a set, not by a scan of the list.
#[derive(Default)]
struct Addresses {
    list: Vec<String>,
    seen: HashSet<String>,
}

impl Addresses {
    fn push_from(&mut self, raw: &str) {
        let decoded = single_line(&decode_mailto_component(raw));
        for address in decoded.split(',') {
            let address = address.trim();
            if !address.is_empty() && self.seen.insert(address.to_ascii_lowercase()) {
                self.list.push(address.to_string());
            }
        }
    }
}

fn single_line(value: &str) -> String {
    value
        .chars()
        .map(|ch| if ch == '\r' || ch == '\n' { ' ' } else { ch })
        .collect::<String>()
        .trim()
        .to_string()
}

/// Percent-decode as UTF-8 bytes (invalid sequences are kept literally).
fn decode_mailto_component(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(byte) = input
                .get(i + 1..i + 3)
                .filter(|hex| hex.bytes().all(|b| b.is_ascii_hexdigit()))
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_simple_mailto() {
        let prefill = parse_mailto_uri("mailto:user@example.com").expect("mailto");
        assert_eq!(prefill.to, "user@example.com");
        assert!(prefill.subject.is_empty());
    }

    #[test]
    fn parse_mailto_with_subject() {
        let prefill =
            parse_mailto_uri("mailto:user@example.com?subject=Hello%20World").expect("mailto");
        assert_eq!(prefill.to, "user@example.com");
        assert_eq!(prefill.subject, "Hello World");
    }

    #[test]
    fn parse_mailto_decodes_utf8_and_keeps_plus() {
        let prefill = parse_mailto_uri(
            "mailto:a+tag@example.com?subject=Caf%C3%A9%20%E2%9C%93+1&body=line1%0D%0Aline2",
        )
        .expect("mailto");
        assert_eq!(prefill.to, "a+tag@example.com");
        assert_eq!(prefill.subject, "Café ✓+1");
        assert_eq!(prefill.body, "line1\nline2");
    }

    #[test]
    fn parse_mailto_merges_to_params_and_repeated_cc() {
        let prefill = parse_mailto_uri(
            "MAILTO:one@example.com?to=two@example.com,%20three@example.com&TO=one@example.com&cc=c1@example.com&cc=c2@example.com",
        )
        .expect("mailto");
        assert_eq!(
            prefill.to,
            "one@example.com, two@example.com, three@example.com"
        );
        assert_eq!(prefill.cc, "c1@example.com, c2@example.com");
    }

    #[test]
    fn parse_mailto_query_only_and_header_injection() {
        let prefill =
            parse_mailto_uri("mailto:?to=x@example.com&subject=Hi%0D%0ABcc:%20evil@example.com")
                .expect("mailto");
        assert_eq!(prefill.to, "x@example.com");
        assert!(!prefill.subject.contains('\n') && !prefill.subject.contains('\r'));
        assert!(parse_mailto_uri("mailto:").is_none());
        assert!(parse_mailto_uri("mailto:?").is_none());
        assert!(parse_mailto_uri("https://example.com").is_none());
        let bad = parse_mailto_uri("mailto:x@example.com?subject=100%").expect("mailto");
        assert_eq!(bad.subject, "100%");
    }

    #[test]
    fn mailto_decoding_rejects_signed_or_short_escapes() {
        assert_eq!(decode_mailto_component("a%+1b"), "a%+1b");
        assert_eq!(decode_mailto_component("50%"), "50%");
        assert_eq!(decode_mailto_component("%4"), "%4");
        assert_eq!(decode_mailto_component("%41%c3%a9"), "Aé");
    }

    #[test]
    fn parse_mailto_with_bcc() {
        let prefill =
            parse_mailto_uri("mailto:to@example.com?cc=cc@example.com&bcc=secret@example.com")
                .expect("mailto");
        assert_eq!(prefill.to, "to@example.com");
        assert_eq!(prefill.cc, "cc@example.com");
        assert_eq!(prefill.bcc, "secret@example.com");
    }

    #[test]
    fn a_handed_over_link_is_read_as_the_parser_reads_it() {
        let link = parse_mailto_link(
            "MAILTO:ada%40example.com?cc=bo@example.com&subject=Caf%C3%A9&body=Hi%0D%0Athere%09!",
        )
        .expect("a clean link");
        assert_eq!(link.to, "ada@example.com");
        assert_eq!(link.cc, "bo@example.com");
        assert_eq!(link.subject, "Café");
        assert_eq!(link.body, "Hi\nthere\t!");
    }

    #[test]
    fn a_handed_over_link_with_a_line_break_in_a_header_is_refused_whole() {
        for uri in [
            "mailto:ada@example.com%0D%0ABcc:%20eve@evil.example",
            "mailto:?to=ada@example.com%0ABcc:eve@evil.example",
            "mailto:ada@example.com?cc=bo@example.com%0D%0Abcc:eve@evil.example",
            "mailto:ada@example.com?bcc=x%0D",
            "mailto:ada@example.com?subject=Hi%0D%0ABcc:%20eve@evil.example",
            "mailto:ada@example.com?x-header%0A=1",
        ] {
            assert_eq!(
                parse_mailto_link(uri),
                Err(LinkRefusal::ControlCharacter),
                "{uri}"
            );
            // GNOME's own reading mends it instead.
            assert!(parse_mailto_uri(uri).is_some_and(|link| !link.subject.contains('\n')));
        }
    }

    #[test]
    fn a_handed_over_link_with_a_raw_control_character_is_refused() {
        for uri in [
            "mailto:ada@example.com\r\nBcc: eve@evil.example",
            "mailto:ada@example.com?subject=Hi\nBcc:eve@evil.example",
            "mailto:ada@example.com?body=line\nline",
            "mailto:ada@example.com\u{0}",
            "mailto:ada@example.com?subject=\u{1b}[31m",
            "mailto:ada@example.com?subject=\u{85}",
        ] {
            assert_eq!(
                parse_mailto_link(uri),
                Err(LinkRefusal::ControlCharacter),
                "{uri:?}"
            );
        }
    }

    #[test]
    fn a_handed_over_link_with_a_decoded_nul_or_escape_is_refused() {
        for uri in [
            "mailto:ada@example.com%00",
            "mailto:ada@example.com?subject=a%00b",
            "mailto:ada@example.com?body=a%00b",
            "mailto:ada@example.com?body=%1B[2J",
            "mailto:ada@example.com?subject=%C2%85",
        ] {
            assert_eq!(
                parse_mailto_link(uri),
                Err(LinkRefusal::ControlCharacter),
                "{uri}"
            );
        }
    }

    #[test]
    fn a_handed_over_link_must_be_a_mail_link_that_says_something() {
        for uri in [
            "https://example.com/",
            "file:///etc/passwd",
            "/home/ada/notes.txt",
            "mailto",
            "",
        ] {
            assert_eq!(parse_mailto_link(uri), Err(LinkRefusal::NotMailto), "{uri}");
        }
        for uri in [
            "mailto:",
            "mailto:?",
            "mailto:#x",
            "mailto:?attach=/etc/passwd",
        ] {
            assert_eq!(parse_mailto_link(uri), Err(LinkRefusal::Empty), "{uri}");
        }
    }

    /// Some mail programs attach a file a link names; a link must never
    /// reach a file or say who the message is from.
    #[test]
    fn fields_a_link_may_not_set_add_nothing() {
        let link = parse_mailto_link(
            "mailto:ada@example.com?attach=/etc/passwd&attachment=%2Fetc%2Fshadow&from=boss@example.com&in-reply-to=%3Cx%3E",
        )
        .expect("a clean link");
        assert_eq!(
            link,
            MailtoPrefill {
                to: "ada@example.com".into(),
                ..MailtoPrefill::default()
            }
        );
    }

    /// A link in a mail is read when the mail is shown: a long list of
    /// addresses must not cost a scan of the list for each one.
    #[test]
    fn a_long_list_of_addresses_is_kept_once_each_in_order() {
        let addresses: Vec<String> = (0..40_000).map(|n| format!("a{n}@example.com")).collect();
        let again = addresses
            .iter()
            .map(|a| a.to_uppercase())
            .collect::<Vec<_>>();
        let uri = format!("mailto:{}?to={}", addresses.join(","), again.join(","));
        let link = parse_mailto_uri(&uri).expect("a link");
        assert_eq!(link.to, addresses.join(", "));
    }
}
