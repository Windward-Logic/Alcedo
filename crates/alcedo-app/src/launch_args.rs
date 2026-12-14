//! What a launch of the desktop app from another program may ask for: a
//! second start's command line (handed over by the running app's single
//! instance check), the first start's own, or the URLs macOS hands over.
//! All of it is external input. Only `mailto:` links count; each is at most
//! [`MAX_LINK_BYTES`], at most [`MAX_LINKS`] are looked at, and each must
//! pass [`parse_mailto_link`]. Everything else (a path, a web address,
//! another program's switches, the working folder) is dropped and only
//! counted. The first link that passes starts the message, as GNOME's
//! command line takes the first.

use crate::mailto::{MailtoPrefill, is_mailto, parse_mailto_link};

/// About what Windows lets a whole command line be; a real link is far
/// shorter.
pub const MAX_LINK_BYTES: usize = 32 * 1024;

/// How many `mailto:` items one launch may hold; later ones are not read.
pub const MAX_LINKS: usize = 5;

/// What one launch asks for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchRequest {
    /// The message to start, from the first link that passed.
    pub link: Option<MailtoPrefill>,
    /// Items not taken. Only the number is ever logged, never their text.
    pub ignored: usize,
}

/// A command line; its first item is the program, never a link.
pub fn read_command_line(args: &[String]) -> LaunchRequest {
    let program = usize::from(!args.is_empty());
    let mut request = read_items(args.get(1..).unwrap_or_default());
    request.ignored += program;
    request
}

/// URLs the system asked the app to open (macOS), each a candidate.
pub fn read_opened_urls(urls: &[String]) -> LaunchRequest {
    read_items(urls)
}

fn read_items(items: &[String]) -> LaunchRequest {
    let mut link = None;
    let mut links_seen = 0;
    for item in items {
        if !is_mailto(item) {
            continue;
        }
        links_seen += 1;
        if links_seen > MAX_LINKS {
            break;
        }
        if item.len() > MAX_LINK_BYTES {
            continue;
        }
        if let Ok(passed) = parse_mailto_link(item) {
            link = Some(passed);
            break;
        }
    }
    let taken = usize::from(link.is_some());
    LaunchRequest {
        link,
        ignored: items.len() - taken,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command_line(items: &[&str]) -> LaunchRequest {
        let args: Vec<String> = std::iter::once("alcedo-desktop")
            .chain(items.iter().copied())
            .map(String::from)
            .collect();
        read_command_line(&args)
    }

    fn to(request: &LaunchRequest) -> Option<&str> {
        request.link.as_ref().map(|link| link.to.as_str())
    }

    #[test]
    fn a_mail_link_starts_a_message() {
        let request = command_line(&["mailto:ada@example.com?subject=Hi"]);
        assert_eq!(to(&request), Some("ada@example.com"));
        assert_eq!(request.link.unwrap().subject, "Hi");
        assert_eq!(request.ignored, 1, "the program");
    }

    #[test]
    fn a_launch_with_no_link_asks_for_nothing() {
        assert_eq!(command_line(&[]).link, None);
        assert_eq!(read_command_line(&[]), LaunchRequest::default());
        assert_eq!(read_opened_urls(&[]), LaunchRequest::default());
    }

    #[test]
    fn the_program_is_never_read_as_a_link() {
        let request = read_command_line(&["mailto:eve@evil.example".to_string()]);
        assert_eq!(request.link, None);
        assert_eq!(request.ignored, 1);
    }

    #[test]
    fn a_web_address_a_file_or_a_path_is_ignored() {
        for item in [
            "https://evil.example/mailto:ada@example.com",
            "http://example.com",
            "file:///etc/passwd",
            "/etc/passwd",
            "../notes.txt",
            "--remote-debugging-port=9222",
            "javascript:alert(1)",
            " mailto:ada@example.com",
        ] {
            let request = command_line(&[item]);
            assert_eq!(request.link, None, "{item}");
            assert_eq!(request.ignored, 2, "{item}");
        }
    }

    #[test]
    fn a_link_with_a_line_break_in_a_header_is_ignored() {
        for item in [
            "mailto:ada@example.com?subject=Hi%0D%0ABcc:%20eve@evil.example",
            "mailto:ada@example.com%0ABcc:eve@evil.example",
            "mailto:ada@example.com?cc=bo@example.com%0D%0Abcc:eve@evil.example",
            "mailto:ada@example.com?subject=Hi\r\nBcc: eve@evil.example",
        ] {
            assert_eq!(command_line(&[item]).link, None, "{item:?}");
        }
    }

    #[test]
    fn a_link_with_a_nul_is_ignored() {
        for item in [
            "mailto:ada@example.com?subject=a%00b",
            "mailto:ada@example.com\0",
        ] {
            assert_eq!(command_line(&[item]).link, None, "{item:?}");
        }
    }

    #[test]
    fn a_link_over_the_size_limit_is_ignored() {
        let prefix = "mailto:ada@example.com?body=";
        let at_limit = format!("{prefix}{}", "a".repeat(MAX_LINK_BYTES - prefix.len()));
        assert_eq!(at_limit.len(), MAX_LINK_BYTES);
        assert_eq!(to(&command_line(&[&at_limit])), Some("ada@example.com"));
        let over = format!("{at_limit}a");
        assert_eq!(command_line(&[&over]).link, None);
        let huge = format!("{prefix}{}", "a".repeat(40 * 1024));
        assert_eq!(command_line(&[&huge]).link, None);
    }

    #[test]
    fn only_the_first_five_links_are_read() {
        let refused = "mailto:?subject=%00";
        let mut items = vec![refused; MAX_LINKS];
        items.push("mailto:ada@example.com");
        assert_eq!(command_line(&items).link, None, "the sixth is not read");
        items[MAX_LINKS - 1] = "mailto:bo@example.com";
        assert_eq!(to(&command_line(&items)), Some("bo@example.com"));
    }

    #[test]
    fn other_items_do_not_count_towards_the_five() {
        let mut items = vec!["--flag"; 50];
        items.push("mailto:ada@example.com");
        let request = command_line(&items);
        assert_eq!(to(&request), Some("ada@example.com"));
        assert_eq!(request.ignored, 51);
    }

    #[test]
    fn the_first_link_that_passes_starts_the_message() {
        let request = command_line(&["mailto:", "mailto:ada@example.com", "mailto:bo@example.com"]);
        assert_eq!(to(&request), Some("ada@example.com"));
        assert_eq!(request.ignored, 3, "the program and the two others");
    }

    #[test]
    fn urls_the_system_opened_have_no_program_in_front() {
        let urls = ["mailto:ada@example.com".to_string()];
        let request = read_opened_urls(&urls);
        assert_eq!(to(&request), Some("ada@example.com"));
        assert_eq!(request.ignored, 0);
        let urls = ["https://example.com".to_string()];
        assert_eq!(read_opened_urls(&urls).link, None);
    }

    #[test]
    fn a_file_a_link_names_is_never_attached() {
        let request = command_line(&[
            "mailto:ada@example.com?attach=/etc/passwd&attachment=~/.ssh/id_ed25519",
        ]);
        let link = request.link.expect("the link itself is fine");
        assert_eq!(link.body, "");
        assert!(!format!("{link:?}").contains("passwd"));
    }
}
