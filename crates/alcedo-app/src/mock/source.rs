//! Message source for demo mail (`ALCEDO_MOCK=1`), for View Source and Save As.

use alcedo_core::crlf_line_endings;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

/// Inline image for [`mock_raw_message`].
pub struct RawInline<'a> {
    pub cid: &'a str,
    pub mime: &'a str,
    pub bytes: &'a [u8],
}

/// RFC 822 source for a mock message, for View Source and Save As.
///
/// A message with an HTML part becomes `multipart/alternative`, with the
/// inline images wrapped in `multipart/related` around the HTML.
pub fn mock_raw_message(
    headers: &str,
    text: &str,
    html: Option<&str>,
    inlines: &[RawInline<'_>],
) -> Vec<u8> {
    let Some(html) = html else {
        return format!(
            "{headers}Content-Type: text/plain; charset=utf-8\r\n\r\n{}",
            crlf(text)
        )
        .into_bytes();
    };

    let mut out = format!(
        "{headers}Content-Type: multipart/alternative; boundary=\"alt-mock\"\r\n\r\n\
         --alt-mock\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\r\n{}\r\n",
        crlf(text)
    );
    if inlines.is_empty() {
        out.push_str(&format!(
            "--alt-mock\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{}\r\n",
            crlf(html)
        ));
    } else {
        out.push_str(&format!(
            "--alt-mock\r\n\
             Content-Type: multipart/related; boundary=\"rel-mock\"\r\n\r\n\
             --rel-mock\r\n\
             Content-Type: text/html; charset=utf-8\r\n\r\n{}\r\n",
            crlf(html)
        ));
        for inline in inlines {
            let encoded = STANDARD.encode(inline.bytes);
            let wrapped = encoded
                .as_bytes()
                .chunks(76)
                .map(|line| String::from_utf8_lossy(line))
                .collect::<Vec<_>>()
                .join("\r\n");
            out.push_str(&format!(
                "--rel-mock\r\n\
                 Content-Type: {}\r\n\
                 Content-Transfer-Encoding: base64\r\n\
                 Content-ID: <{}>\r\n\
                 Content-Disposition: inline\r\n\r\n{wrapped}\r\n",
                inline.mime, inline.cid
            ));
        }
        out.push_str("--rel-mock--\r\n");
    }
    out.push_str("--alt-mock--\r\n");
    out.into_bytes()
}

fn crlf(text: &str) -> String {
    String::from_utf8_lossy(&crlf_line_endings(text.as_bytes())).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_message_is_multipart_alternative_when_html_present() {
        let headers = "From: a@example.com\r\n";
        let image = RawInline {
            cid: "pic@example.org",
            mime: "image/png",
            bytes: &[1, 2, 3],
        };
        let raw = String::from_utf8(mock_raw_message(
            headers,
            "plain",
            Some("<p>rich</p>"),
            &[image],
        ))
        .unwrap();
        assert!(raw.contains("multipart/alternative"));
        assert!(raw.contains("multipart/related"));
        assert!(raw.contains("Content-ID: <pic@example.org>"));
        assert!(raw.contains("AQID"));
        assert!(raw.trim_end().ends_with("--alt-mock--"));

        let plain = String::from_utf8(mock_raw_message(headers, "plain", None, &[])).unwrap();
        assert!(plain.contains("Content-Type: text/plain"));
        assert!(!plain.contains("multipart"));
    }
}
