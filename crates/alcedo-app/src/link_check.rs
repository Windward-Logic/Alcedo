//! Whether a link's text names a different address than the one it opens, the
//! usual shape of a phishing link. A new rule: the GNOME app only shows the
//! address in a tooltip.
//!
//! Text "names an address" when it holds a web address, an email address or a
//! domain. The link may lead to that host, a `www.` form of it or a subdomain
//! of it; anything else is a different address. No public suffix list is used,
//! so the parent of a named host counts as different too.

use std::collections::HashMap;

use alcedo_html::document_links;
use url::{Host, Url};

use crate::reader_body::mailto_address;

/// Last labels that are usually a file name rather than a domain, for text
/// with neither a scheme, `www.` nor a path ("report.pdf", "node.js").
const FILE_EXTENSIONS: &[&str] = &[
    "aspx", "avi", "bmp", "csv", "doc", "docx", "eml", "exe", "gif", "heic", "htm", "html", "ics",
    "jpeg", "jpg", "js", "json", "md", "mov", "mp3", "mp4", "odp", "ods", "odt", "pdf", "php",
    "png", "ppt", "pptx", "rtf", "svg", "tar", "txt", "vcf", "wav", "webp", "xls", "xlsx", "xml",
    "zip",
];

/// Characters that show nothing but would hide an address from the check.
const INVISIBLE: &[char] = &[
    '\u{ad}', '\u{200b}', '\u{200c}', '\u{200d}', '\u{200e}', '\u{200f}', '\u{2060}', '\u{feff}',
];

/// Between the words of a link's text.
const WORD_BREAKS: &[char] = &[
    '<', '>', '(', ')', '[', ']', '{', '}', '"', '“', '”', '‘', '’', '«', '»', ',', ';', '|',
];

/// An address written in a link's text.
enum Named {
    Host(String),
    Email { address: String, domain: String },
}

/// The links of a document whose text names another address: how each is
/// known ([`link_key`]) and what its text names.
pub fn misleading_links(html: &str) -> HashMap<String, String> {
    document_links(html)
        .into_iter()
        .filter_map(|link| {
            let target = Url::parse(&link.href).ok()?;
            let named = misnamed_target(&link.text, &target)?;
            Some((link_key(&target), named))
        })
        .collect()
}

/// The first address `text` names that `target` does not lead to, as written.
pub fn misnamed_target(text: &str, target: &Url) -> Option<String> {
    let visible: String = text.chars().filter(|c| !INVISIBLE.contains(c)).collect();
    visible
        .split(|c: char| c.is_whitespace() || WORD_BREAKS.contains(&c))
        .map(|word| word.trim_matches(['.', ':', '!', '?', '…', '\'']))
        .find_map(|word| {
            named_in(word)
                .iter()
                .any(|named| !leads_to(target, named))
                .then(|| word.to_string())
        })
}

/// How a link is known again when the webview reports the click: the address
/// with its percent escapes read, because the webview and `url` do not escape
/// every character alike.
pub fn link_key(url: &Url) -> String {
    percent_decoded(url.as_str())
}

fn leads_to(target: &Url, named: &Named) -> bool {
    match target.scheme() {
        "http" | "https" => {
            let Some(host) = target.host_str() else {
                return false;
            };
            match named {
                Named::Host(domain) | Named::Email { domain, .. } => is_within(host, domain),
            }
        }
        // Every address the message would go to, as the reader reads the
        // link (its `to=` field too); a link to no one is no match.
        "mailto" => {
            let to = mailto_address(target.as_str())
                .unwrap_or_default()
                .to_lowercase();
            let addresses: Vec<&str> = to
                .split(',')
                .map(str::trim)
                .filter(|address| !address.is_empty())
                .collect();
            !addresses.is_empty()
                && addresses.iter().all(|address| match named {
                    Named::Email { address: shown, .. } => shown == address,
                    Named::Host(domain) => address
                        .rsplit_once('@')
                        .is_some_and(|(_, host)| is_within(host, domain)),
                })
        }
        // Nothing else is opened, so there is nothing to ask about.
        _ => true,
    }
}

/// `host` is `domain` or lies under it, `www.` aside.
fn is_within(host: &str, domain: &str) -> bool {
    let site = |name: &str| {
        let name = name.trim_end_matches('.');
        name.strip_prefix("www.").unwrap_or(name).to_string()
    };
    let (host, domain) = (site(host), site(domain));
    host == domain || host.ends_with(&format!(".{domain}"))
}

/// The addresses one word of the text holds. A web address with a user name
/// that looks like a domain (`https://bank.example@evil.example`) holds two.
fn named_in(word: &str) -> Vec<Named> {
    let lower = word.to_lowercase();
    if let Some(address) = lower.strip_prefix("mailto:") {
        let address = address.split('?').next().unwrap_or_default();
        return email_in(address).into_iter().collect();
    }
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let Ok(url) = Url::parse(word) else {
            return Vec::new();
        };
        let user = domain_name(url.username()).map(Named::Host);
        let host = url.host_str().map(|host| Named::Host(host.to_string()));
        return user.into_iter().chain(host).collect();
    }
    if lower.contains("://") {
        return Vec::new();
    }
    if lower.contains('@') {
        return email_in(&lower).into_iter().collect();
    }
    bare_domain_in(word).map(Named::Host).into_iter().collect()
}

fn email_in(word: &str) -> Option<Named> {
    let (local, domain) = word.rsplit_once('@')?;
    if local.is_empty() || local.contains('/') {
        return None;
    }
    let domain = domain_name(domain)?;
    Some(Named::Email {
        address: word.to_string(),
        domain,
    })
}

/// A domain written without a scheme, perhaps with a port and a path.
fn bare_domain_in(word: &str) -> Option<String> {
    let host_and_port = word.split(['/', '?', '#']).next()?;
    let host = match host_and_port.rsplit_once(':') {
        Some((host, port)) if port.chars().all(|c| c.is_ascii_digit()) => host,
        _ => host_and_port,
    };
    let domain = domain_name(host)?;
    let is_marked = host_and_port.len() < word.len() || domain.starts_with("www.");
    let last_label = domain.rsplit('.').next()?;
    (is_marked || !FILE_EXTENSIONS.contains(&last_label)).then_some(domain)
}

/// `text` as a domain in its ASCII form, when it can be one: two labels or
/// more, ending in letters.
fn domain_name(text: &str) -> Option<String> {
    let Ok(Host::Domain(ascii)) = Host::parse(text) else {
        return None;
    };
    let ascii = ascii.trim_end_matches('.');
    let labels: Vec<&str> = ascii.split('.').collect();
    let last = labels.last()?;
    let is_top_level = last.starts_with("xn--")
        || (last.len() >= 2 && last.chars().all(|c| c.is_ascii_alphabetic()));
    (labels.len() >= 2 && labels.iter().all(|label| !label.is_empty()) && is_top_level)
        .then(|| ascii.to_string())
}

fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let escaped = (bytes[at] == b'%')
            .then(|| text.get(at + 1..at + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match escaped {
            Some(byte) => {
                decoded.push(byte);
                at += 3;
            }
            None => {
                decoded.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(text: &str, href: &str) -> Option<String> {
        misnamed_target(text, &Url::parse(href).expect("test address"))
    }

    #[track_caller]
    fn asks(text: &str, href: &str) {
        assert!(named(text, href).is_some(), "{text} -> {href}");
    }

    #[track_caller]
    fn opens(text: &str, href: &str) {
        assert_eq!(named(text, href), None, "{text} -> {href}");
    }

    #[test]
    fn text_that_is_not_an_address_never_asks() {
        for text in [
            "Shop the sale",
            "Read more.",
            "e.g. this",
            "U.S.",
            "Version 2.0",
            "3.14",
            "report.pdf",
            "node.js",
            "Call 555.1234",
            "",
        ] {
            opens(text, "https://tracker.example/x");
        }
    }

    #[test]
    fn a_domain_in_the_text_must_be_where_the_link_goes() {
        asks("paypal.com", "https://paypal.com.evil.example/");
        asks("www.bank.example", "https://evil.example/www.bank.example");
        asks("Sign in at bank.example today", "https://evil.example/");
        asks("(bank.example)", "https://evil.example/");
        asks("evil.example or bank.example", "https://evil.example/");
        opens("bank.example", "https://bank.example/login");
        opens("bank.example", "https://www.bank.example/");
        opens("www.bank.example", "http://bank.example/");
        opens("bank.example", "https://login.bank.example/");
        opens("BANK.Example.", "https://bank.example/");
    }

    #[test]
    fn the_parent_of_the_named_host_is_a_different_address() {
        asks("docs.bank.example", "https://bank.example/");
        asks("bank.example", "https://notbank.example/");
    }

    #[test]
    fn a_written_web_address_is_compared_by_its_host() {
        asks(
            "https://bank.example/account",
            "https://click.mailer.example/?u=1",
        );
        asks("HTTPS://Bank.example", "https://evil.example/");
        opens(
            "https://bank.example/a?b=1&c=2",
            "https://bank.example/a?b=1&c=2",
        );
        opens("bank.example/offers:", "https://bank.example/other");
        opens("https://bank.example:8443/x", "https://bank.example:8443/x");
        asks("report.pdf/", "https://evil.example/");
        asks("www.files.zip", "https://evil.example/");
    }

    #[test]
    fn a_user_name_cannot_pass_for_the_host() {
        asks("bank.example", "https://bank.example@evil.example/");
        asks(
            "https://bank.example@evil.example/",
            "https://bank.example@evil.example/",
        );
    }

    #[test]
    fn lookalike_letters_are_a_different_address() {
        // The first "a" is Cyrillic.
        asks("аpple.example", "https://apple.example/");
        asks("apple.example", "https://xn--pple-43d.example/");
        opens("bücher.example", "https://xn--bcher-kva.example/");
    }

    #[test]
    fn invisible_characters_do_not_hide_an_address() {
        asks("bank\u{200b}.exa\u{ad}mple", "https://evil.example/");
    }

    #[test]
    fn an_email_address_must_be_the_one_written_to() {
        asks("help@bank.example", "mailto:help@evil.example");
        asks("help@bank.example", "https://evil.example/");
        asks("bank.example", "mailto:help@evil.example");
        opens("help@bank.example", "mailto:Help@bank.example?subject=hi");
        opens("mailto:help@bank.example", "mailto:help@bank.example");
        opens("help@bank.example", "https://bank.example/contact");
        opens("bank.example", "mailto:help@bank.example");
        opens("Write to us", "mailto:help@bank.example");
    }

    /// The message goes to every address in To, the `to=` field's too.
    #[test]
    fn every_address_a_mail_link_writes_to_must_be_the_one_named() {
        asks(
            "help@bank.example",
            "mailto:help@bank.example?to=thief@evil.example",
        );
        asks("help@bank.example", "mailto:?to=thief@evil.example");
        asks(
            "bank.example",
            "mailto:help@bank.example?to=thief@evil.example",
        );
        asks("help@bank.example", "mailto:thief%40evil.example");
        opens("help@bank.example", "mailto:?to=help%40bank.example");
        opens(
            "bank.example",
            "mailto:help@bank.example?to=sales@bank.example",
        );
    }

    #[test]
    fn the_address_named_is_reported_as_written() {
        assert_eq!(
            named("Go to Bank.example!", "https://evil.example/"),
            Some("Bank.example".to_string())
        );
    }

    #[test]
    fn a_link_asked_about_once_stays_so_when_also_linked_honestly() {
        let found = misleading_links(
            r#"<a href="https://evil.example/">bank.example</a>
               <a href="https://evil.example/">here</a>
               <a href="https://bank.example/">bank.example</a>"#,
        );
        assert_eq!(
            found.into_iter().collect::<Vec<_>>(),
            [(
                "https://evil.example/".to_string(),
                "bank.example".to_string()
            )]
        );
    }

    #[test]
    fn a_link_is_known_however_its_characters_were_escaped() {
        let key = |href| link_key(&Url::parse(href).unwrap());
        assert_eq!(
            key("https://a.example/go?c=a|b {x}"),
            key("https://a.example/go?c=a%7Cb%20%7Bx%7D")
        );
        assert_ne!(key("https://a.example/1"), key("https://a.example/2"));
        assert_eq!(key("https://a.example/100%"), "https://a.example/100%");
    }
}
