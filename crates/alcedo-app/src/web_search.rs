//! "Search the web": the address that looks up text picked in a mail.

use url::Url;

/// The search page. No system says which search engine the default browser
/// uses, so the app names one.
const SEARCH_PAGE: &str = "https://duckduckgo.com/";

/// More than anyone searches for, and an address every browser takes even
/// when each character is escaped.
const MAX_CHARS: usize = 500;

/// The address of a web search for `text`, or `None` when there is nothing
/// to look up. Line breaks and runs of spaces become one space, and a long
/// text is cut.
pub fn web_search_url(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let query: String = words.join(" ").chars().take(MAX_CHARS).collect();
    if query.is_empty() {
        return None;
    }
    let url = Url::parse_with_params(SEARCH_PAGE, [("q", query)]).ok()?;
    Some(url.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn searched(text: &str) -> Option<String> {
        let url = Url::parse(&web_search_url(text)?).unwrap();
        assert_eq!(url.host_str(), Some("duckduckgo.com"));
        let pairs: Vec<_> = url.query_pairs().into_owned().collect();
        assert_eq!(pairs.len(), 1, "only the query: {url}");
        assert_eq!(url.fragment(), None);
        Some(pairs[0].1.clone())
    }

    #[test]
    fn the_text_is_the_whole_query_whatever_is_in_it() {
        for text in [
            "tulip bulbs",
            "a&b=c#d?e",
            "50% + 1",
            "Grüße 日本",
            "--help",
        ] {
            assert_eq!(searched(text).as_deref(), Some(text));
        }
    }

    #[test]
    fn text_over_several_lines_is_one_line() {
        assert_eq!(
            searched("  one\r\n two\t\tthree\u{a0}\n").unwrap(),
            "one two three"
        );
    }

    #[test]
    fn blank_text_is_no_search() {
        assert_eq!(web_search_url(""), None);
        assert_eq!(web_search_url(" \n\t\u{a0}"), None);
    }

    #[test]
    fn a_long_text_is_cut_between_characters() {
        assert_eq!(
            searched(&"日".repeat(2000)).unwrap(),
            "日".repeat(MAX_CHARS)
        );
    }
}
