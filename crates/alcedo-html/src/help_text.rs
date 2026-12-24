//! The plain text of the help guide, for a model to read: the page's prose
//! without its markup or script. GTK-free, so the GNOME app and the desktop
//! app serve the same text.

/// The prose of the guide page `html`: its `<main>` part, scripts dropped,
/// block ends as line breaks, tags removed, common entities decoded and
/// blank runs collapsed.
#[expect(clippy::too_many_lines)]
pub fn help_guide_text(html: &str) -> String {
    let mut s = html.to_string();
    if let Some(start) = s.find("<main>")
        && let Some(end) = s.find("</main>")
    {
        let end = end + "</main>".len();
        s = s[start..end].to_string();
    }

    loop {
        let lower = s.to_lowercase();
        let Some(start) = lower.find("<script") else {
            break;
        };
        let Some(rel) = lower[start..].find("</script>") else {
            break;
        };
        let end = start + rel + "</script>".len();
        s.replace_range(start..end, "");
    }

    for tag in ["</h2>", "</h3>", "</p>", "</li>", "</tr>", "</section>"] {
        s = s.replace(tag, "\n");
    }
    s = s.replace("</td>", " | ");
    s = s.replace("</th>", " | ");
    for br in ["<br />", "<br/>", "<br>", "<BR />", "<BR/>", "<BR>"] {
        s = s.replace(br, "\n");
    }

    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '<' {
            while chars.next().is_some_and(|c| c != '>') {}
            continue;
        }
        out.push(ch);
    }

    let mut decoded = out;
    for (entity, replacement) in [
        ("&amp;", "&"),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&nbsp;", " "),
    ] {
        decoded = decoded.replace(entity, replacement);
    }

    let mut lines: Vec<String> = Vec::new();
    for line in decoded.lines() {
        let collapsed: String = line.split_whitespace().collect::<Vec<_>>().join(" ");
        lines.push(collapsed);
    }

    let mut trimmed_lines: Vec<String> = Vec::new();
    let mut blank_run = false;
    for line in lines {
        if line.is_empty() {
            if !blank_run {
                trimmed_lines.push(String::new());
                blank_run = true;
            }
        } else {
            trimmed_lines.push(line);
            blank_run = false;
        }
    }
    while trimmed_lines.first().is_some_and(String::is_empty) {
        trimmed_lines.remove(0);
    }
    while trimmed_lines.last().is_some_and(String::is_empty) {
        trimmed_lines.pop();
    }
    trimmed_lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELP_HTML: &str = include_str!("../../../data/resources/help/index.html");

    #[test]
    fn help_guide_text_extracts_prose() {
        let text = help_guide_text(HELP_HTML);
        assert!(text.contains("One is the From address that people see."));
        assert!(text.contains("Sender"));
        assert!(text.contains("Catch-all domains"));
        assert!(!text.contains("<p"));
        assert!(!text.contains("function mark"));
    }
}
