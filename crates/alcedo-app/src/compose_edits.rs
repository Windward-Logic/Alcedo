//! What the composer's formatting toolbar writes: Markdown marks around a
//! selection or in front of its lines, a Markdown link, and the empty tables
//! it inserts. Both front ends apply the text these return to the selection.

use serde::{Deserialize, Serialize};

/// One toolbar edit of selected Markdown text, or a table to insert.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ComposeEdit {
    Bold,
    Italic,
    Strikethrough,
    Code,
    Quote,
    BulletList,
    NumberedList,
    Link {
        url: String,
    },
    MarkdownTable {
        rows: u32,
        columns: u32,
        header: bool,
    },
    /// An HTML table, for the HTML editor's `insertHTML`.
    HtmlTable {
        rows: u32,
        columns: u32,
        header: bool,
    },
}

/// The Insert table dialog's limits (GNOME's spin buttons).
pub const MAX_TABLE_ROWS: u32 = 10;
pub const MAX_TABLE_COLUMNS: u32 = 8;
/// The longest selection or link address a web front end may send, in bytes.
pub const MAX_EDIT_TEXT_BYTES: usize = 1024 * 1024;

/// [`apply_edit`] for an edit that came over IPC: `None` when it asks for
/// more than the toolbar offers (a bigger table, an outsize selection).
pub fn apply_checked_edit(edit: &ComposeEdit, selection: &str) -> Option<String> {
    let table_fits = |rows: u32, columns: u32| {
        (1..=MAX_TABLE_ROWS).contains(&rows) && (1..=MAX_TABLE_COLUMNS).contains(&columns)
    };
    let fits = selection.len() <= MAX_EDIT_TEXT_BYTES
        && match edit {
            ComposeEdit::Link { url } => url.len() <= MAX_EDIT_TEXT_BYTES,
            ComposeEdit::MarkdownTable { rows, columns, .. }
            | ComposeEdit::HtmlTable { rows, columns, .. } => table_fits(*rows, *columns),
            _ => true,
        };
    fits.then(|| apply_edit(edit, selection))
}

/// The text that takes the place of `selection` (or that goes in at the
/// caret, for a table).
pub fn apply_edit(edit: &ComposeEdit, selection: &str) -> String {
    match edit {
        ComposeEdit::Bold => wrap_with(selection, "**", "**"),
        ComposeEdit::Italic => wrap_with(selection, "*", "*"),
        ComposeEdit::Strikethrough => wrap_with(selection, "~~", "~~"),
        ComposeEdit::Code => wrap_with(selection, "`", "`"),
        ComposeEdit::Quote => prefix_lines(selection, "> ", false),
        ComposeEdit::BulletList => prefix_lines(selection, "- ", false),
        ComposeEdit::NumberedList => prefix_lines(selection, "", true),
        ComposeEdit::Link { url } => markdown_link(selection, url.trim()),
        ComposeEdit::MarkdownTable {
            rows,
            columns,
            header,
        } => markdown_table(*rows, *columns, *header),
        ComposeEdit::HtmlTable {
            rows,
            columns,
            header,
        } => html_table(*rows, *columns, *header),
    }
}

pub fn wrap_with(selection: &str, before: &str, after: &str) -> String {
    format!("{before}{selection}{after}")
}

/// `prefix` in front of each line, or taken away where it is already there.
/// Numbered: `1. `, `2. ` and so on; a `- ` list becomes numbered.
pub fn prefix_lines(selection: &str, prefix: &str, numbered: bool) -> String {
    selection
        .lines()
        .enumerate()
        .map(|(index, line)| {
            if numbered {
                let num_prefix = format!("{}. ", index + 1);
                if let Some(rest) = line.strip_prefix(&num_prefix) {
                    return rest.to_string();
                }
                if let Some(rest) = line.strip_prefix("- ") {
                    return format!("{num_prefix}{rest}");
                }
                format!("{num_prefix}{line}")
            } else if let Some(rest) = line.strip_prefix(prefix) {
                rest.to_string()
            } else {
                format!("{prefix}{line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn markdown_link(selection: &str, url: &str) -> String {
    format!("[{selection}]({url})")
}

pub fn html_table(rows: u32, cols: u32, header: bool) -> String {
    let mut out = String::from("<table border=\"1\" cellpadding=\"4\" cellspacing=\"0\">");
    let body_rows = if header {
        rows.saturating_sub(1).max(1)
    } else {
        rows
    };
    if header {
        out.push_str("<thead><tr>");
        for _ in 0..cols {
            out.push_str("<th><br></th>");
        }
        out.push_str("</tr></thead>");
    }
    out.push_str("<tbody>");
    for _ in 0..body_rows {
        out.push_str("<tr>");
        for _ in 0..cols {
            out.push_str("<td><br></td>");
        }
        out.push_str("</tr>");
    }
    out.push_str("</tbody></table>");
    out
}

pub fn markdown_table(rows: u32, cols: u32, header_row: bool) -> String {
    let cols = cols.max(1);
    let rows = rows.max(1);
    let cell = "|   ";
    let mut out = String::new();
    for row in 0..rows {
        // Each cell brings its own opening bar; a row starting with a second
        // one has a cell more than the header rule and is no table at all.
        for _ in 0..cols {
            out.push_str(cell);
        }
        out.push_str("|\n");
        if header_row && row == 0 {
            out.push('|');
            for _ in 0..cols {
                out.push_str(" --- |");
            }
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_with_adds_delimiters() {
        assert_eq!(wrap_with("text", "**", "**"), "**text**");
    }

    #[test]
    fn prefix_lines_quote_unwrap() {
        let input = "> line\n> other";
        let out = prefix_lines(input, "> ", false);
        assert_eq!(out, "line\nother");
    }

    #[test]
    fn prefix_lines_numbered_wrap() {
        let out = prefix_lines("one\ntwo", "", true);
        assert_eq!(out, "1. one\n2. two");
    }

    #[test]
    fn a_bulleted_list_becomes_numbered_and_numbering_twice_takes_it_away() {
        assert_eq!(prefix_lines("- one\n- two", "", true), "1. one\n2. two");
        assert_eq!(prefix_lines("1. one\n2. two", "", true), "one\ntwo");
    }

    #[test]
    fn each_mark_wraps_the_selection_or_its_lines() {
        let cases = [
            (ComposeEdit::Bold, "**hi**"),
            (ComposeEdit::Italic, "*hi*"),
            (ComposeEdit::Strikethrough, "~~hi~~"),
            (ComposeEdit::Code, "`hi`"),
            (ComposeEdit::Quote, "> hi"),
            (ComposeEdit::BulletList, "- hi"),
            (ComposeEdit::NumberedList, "1. hi"),
        ];
        for (edit, wanted) in cases {
            assert_eq!(apply_edit(&edit, "hi"), wanted, "{edit:?}");
        }
    }

    #[test]
    fn a_link_wraps_the_selection_with_the_trimmed_address() {
        let edit = ComposeEdit::Link {
            url: "  https://example.com ".into(),
        };
        assert_eq!(apply_edit(&edit, "site"), "[site](https://example.com)");
    }

    #[test]
    fn an_html_table_with_a_header_counts_it_among_the_rows() {
        let table = html_table(3, 2, true);
        assert_eq!(table.matches("<th>").count(), 2);
        assert_eq!(table.matches("<tr>").count(), 3);
        let plain = html_table(2, 3, false);
        assert_eq!(plain.matches("<th>").count(), 0);
        assert_eq!(plain.matches("<td>").count(), 6);
    }

    #[test]
    fn an_inserted_markdown_table_renders_as_a_table() {
        let table = markdown_table(2, 2, true);
        assert_eq!(table, "|   |   |\n| --- | --- |\n|   |   |\n");
        let html = alcedo_html::markdown_to_html(&table);
        assert!(html.contains("<table>"), "{html}");
        assert_eq!(markdown_table(1, 1, false), "|   |\n");
    }

    #[test]
    fn an_edit_from_outside_may_not_ask_for_more_than_the_dialog_offers() {
        let table = |rows, columns| ComposeEdit::HtmlTable {
            rows,
            columns,
            header: false,
        };
        assert!(apply_checked_edit(&table(10, 8), "").is_some());
        for (rows, columns) in [(0, 1), (11, 1), (1, 9), (u32::MAX, u32::MAX)] {
            assert!(apply_checked_edit(&table(rows, columns), "").is_none());
        }
        let huge = "x".repeat(MAX_EDIT_TEXT_BYTES + 1);
        assert!(apply_checked_edit(&ComposeEdit::Bold, &huge).is_none());
        assert_eq!(
            apply_checked_edit(&ComposeEdit::Bold, "hi").as_deref(),
            Some("**hi**")
        );
    }
}
