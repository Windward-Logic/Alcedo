//! "Search the web": what is looked up for text picked in a mail, and the
//! address that looks it up when the browser cannot be asked to.

use url::Url;

/// The search page for a browser that cannot be told to use its own engine.
const SEARCH_PAGE: &str = "https://duckduckgo.com/";

/// More than anyone searches for, and an address every browser takes even
/// when each character is escaped.
const MAX_CHARS: usize = 500;

/// What to search for, or `None` when `text` has nothing to look up. Line
/// breaks and runs of spaces become one space, control characters go, and a
/// long text is cut.
pub fn search_query(text: &str) -> Option<String> {
    let words: Vec<&str> = text
        .split(|ch: char| ch.is_whitespace() || ch.is_control())
        .filter(|word| !word.is_empty())
        .collect();
    let query: String = words.join(" ").chars().take(MAX_CHARS).collect();
    (!query.is_empty()).then_some(query)
}

/// The address of a web search for `query`.
pub fn web_search_url(query: &str) -> String {
    let mut url = Url::parse(SEARCH_PAGE).expect("a fixed address");
    url.query_pairs_mut().append_pair("q", query);
    url.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn searched(text: &str) -> Option<String> {
        let url = Url::parse(&web_search_url(&search_query(text)?)).unwrap();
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
        assert_eq!(search_query(""), None);
        assert_eq!(search_query(" \n\t\u{a0}\0"), None);
    }

    #[test]
    fn a_long_text_is_cut_between_characters() {
        assert_eq!(
            searched(&"日".repeat(2000)).unwrap(),
            "日".repeat(MAX_CHARS)
        );
    }
}
