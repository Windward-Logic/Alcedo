//! What the search field offers while a word is typed: the operators, then
//! the values an operator takes. Pure; the GNOME app and the desktop app both
//! ask here. The operators themselves are parsed by `alcedo_core::search_query`.

use std::collections::HashSet;

use alcedo_core::{
    Address, Contact, ContactStatus, Folder, SpecialUse, apply_is_token, folder_display_name,
};
use alcedo_i18n::{n_, tr, trf, trm, trs};

/// Most suggestions offered at once.
pub const MAX_SUGGESTIONS: usize = 8;

/// (command id, text) of every operator, in the order they are offered.
pub const SEARCH_OPERATORS: &[(&str, &str)] = &[
    ("search.op.from", "from:"),
    ("search.op.to", "to:"),
    ("search.op.subject", "subject:"),
    ("search.op.folder", "folder:"),
    ("search.op.in", "in:"),
    ("search.op.after", "after:"),
    ("search.op.before", "before:"),
    ("search.op.larger", "larger:"),
    ("search.op.smaller", "smaller:"),
    ("search.op.is-unread", "is:unread"),
    ("search.op.is-read", "is:read"),
    ("search.op.is-starred", "is:starred"),
    ("search.op.is-unstarred", "is:unstarred"),
    ("search.op.has-attachment", "has:attachment"),
    ("search.op.in-anywhere", "in:anywhere"),
];

/// What a suggestion is about; each app draws its own icon for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SuggestionIcon {
    Operator,
    Person,
    Folder(SpecialUse),
    Size,
    Date,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    /// The text that takes the typed word's place.
    pub insert: String,
    pub label: String,
    pub subtitle: Option<String>,
    pub icon: SuggestionIcon,
}

/// One word of the query, as character positions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TokenSpan {
    pub start: usize,
    pub end: usize,
}

/// What values can be offered from.
pub struct SuggestionContext<'a> {
    pub contacts: &'a [Contact],
    pub sent: &'a [Address],
    /// Each account's address and folders.
    pub folders: &'a [(&'a str, &'a [Folder])],
    /// Today as `YYYY-MM-DD`.
    pub today: &'a str,
}

/// The word around the character position `cursor`. A quoted value counts as
/// one word, spaces and all.
pub fn token_span(text: &str, cursor: usize) -> TokenSpan {
    let chars: Vec<char> = text.chars().collect();
    let breaks = word_breaks(&chars);
    let cursor = cursor.min(chars.len());
    let start = breaks[..cursor]
        .iter()
        .rposition(|&is_break| is_break)
        .map_or(0, |at| at + 1);
    let end = breaks[cursor..]
        .iter()
        .position(|&is_break| is_break)
        .map_or(chars.len(), |at| cursor + at);
    TokenSpan { start, end }
}

/// Which characters separate words: whitespace outside quotes.
fn word_breaks(chars: &[char]) -> Vec<bool> {
    let mut in_quotes = false;
    let mut previous = None;
    chars
        .iter()
        .map(|&ch| {
            let is_break = ch.is_whitespace() && !in_quotes;
            if ch == '"' && previous != Some('\\') {
                in_quotes = !in_quotes;
            }
            previous = Some(ch);
            is_break
        })
        .collect()
}

/// The characters of `text` in `span`.
pub fn token_text(text: &str, span: TokenSpan) -> String {
    text.chars()
        .skip(span.start)
        .take(span.end.saturating_sub(span.start))
        .collect()
}

/// Put `insert` in place of `span`, with a space after it unless it is an
/// operator still waiting for its value. Returns the text and the character
/// position of the cursor.
pub fn apply_insert(text: &str, span: TokenSpan, insert: &str) -> (String, usize) {
    let chars: Vec<char> = text.chars().collect();
    let start = span.start.min(chars.len());
    let end = span.end.min(chars.len()).max(start);
    let mut out: String = chars[..start].iter().collect();
    out.push_str(insert);
    let rest: String = chars[end..].iter().collect();
    if !insert.ends_with(':') && !rest.starts_with(' ') {
        out.push(' ');
    }
    let cursor = out.chars().count();
    out.push_str(&rest);
    (out, cursor)
}

/// What to offer for the word `token`.
pub fn suggestions_for_token(token: &str, ctx: &SuggestionContext<'_>) -> Vec<Suggestion> {
    if token.is_empty() {
        return Vec::new();
    }
    if let Some((key, value)) = split_operator(token) {
        return value_suggestions(&key, value, ctx);
    }
    operator_suggestions(token)
}

/// The part of `token` the suggestions matched, to mark in their labels.
/// `query` with `operator` added, as picking it from the command palette
/// does: a filter that contradicts one already there replaces it.
pub fn with_operator(query: &str, operator: &str) -> String {
    let append = |query: String| {
        if query.trim().is_empty() {
            operator.to_string()
        } else {
            format!("{query} {operator}")
        }
    };
    match operator {
        "is:unread" | "is:starred" | "has:attachment" => apply_is_token(query, operator, true),
        "is:read" => append(apply_is_token(query, "is:unread", false)),
        "is:unstarred" => append(apply_is_token(query, "is:starred", false)),
        _ => append(query.to_string()),
    }
}

pub fn highlight_needle(token: &str) -> String {
    match split_operator(token) {
        Some((_, value)) => strip_quotes(value),
        None => token.to_string(),
    }
}

/// `text` cut where `query` occurs in it (ignoring ASCII case); the flag is
/// true on the matching parts.
pub fn split_matches<'a>(text: &'a str, query: &str) -> Vec<(&'a str, bool)> {
    let needle = query.trim().to_ascii_lowercase();
    let mut parts = Vec::new();
    let mut from = 0;
    if !needle.is_empty() {
        // ASCII lowering keeps every byte position.
        let lower = text.to_ascii_lowercase();
        for (at, found) in lower.match_indices(&needle) {
            if at > from {
                parts.push((&text[from..at], false));
            }
            from = at + found.len();
            parts.push((&text[at..from], true));
        }
    }
    if from < text.len() {
        parts.push((&text[from..], false));
    }
    parts
}

fn operator_suggestions(prefix: &str) -> Vec<Suggestion> {
    let needle = prefix.to_ascii_lowercase();
    SEARCH_OPERATORS
        .iter()
        .map(|(_, operator)| *operator)
        .filter(|operator| operator.starts_with(&needle))
        .take(MAX_SUGGESTIONS)
        .map(|operator| Suggestion {
            insert: operator.to_string(),
            label: operator.to_string(),
            subtitle: operator_meaning(operator).map(str::to_string),
            icon: SuggestionIcon::Operator,
        })
        .collect()
}

fn value_suggestions(key: &str, value: &str, ctx: &SuggestionContext<'_>) -> Vec<Suggestion> {
    match key {
        "from" | "to" => person_suggestions(key, value, ctx),
        "folder" | "in" => folder_suggestions(key, value, ctx),
        "is" => flag_suggestions("is", value, IS_VALUES),
        "has" => flag_suggestions("has", value, HAS_VALUES),
        "after" | "before" => date_suggestions(key, value, ctx.today),
        "larger" | "smaller" | "bigger" => size_suggestions(key, value),
        _ => Vec::new(),
    }
}

/// Approved contacts first, then people written to; a name or address that
/// starts with what was typed comes before one that only contains it.
fn person_suggestions(key: &str, value: &str, ctx: &SuggestionContext<'_>) -> Vec<Suggestion> {
    let needle = strip_quotes(value).to_ascii_lowercase();
    let contacts = ctx
        .contacts
        .iter()
        .filter(|contact| contact.status == ContactStatus::Approved)
        .map(|contact| {
            (
                contact.email.as_str(),
                contact.display_name.as_str(),
                contact.nickname.as_str(),
            )
        });
    let written_to = ctx.sent.iter().map(|address| {
        (
            address.email.as_str(),
            address.name.as_deref().unwrap_or(""),
            "",
        )
    });
    let mut seen = HashSet::new();
    let mut items: Vec<Suggestion> = contacts
        .chain(written_to)
        .filter(|(email, name, nick)| person_matches(email, name, nick, &needle))
        .filter(|(email, _, _)| seen.insert(email.to_ascii_lowercase()))
        .map(|(email, name, _)| person_item(key, email, name))
        .collect();
    items.sort_by_cached_key(|item| {
        (
            std::cmp::Reverse(starts_with_needle(item, &needle)),
            item.label.clone(),
        )
    });
    items.truncate(MAX_SUGGESTIONS);
    items
}

fn person_item(key: &str, email: &str, name: &str) -> Suggestion {
    let label = if name.is_empty() || name.eq_ignore_ascii_case(email) {
        email.to_string()
    } else {
        format!("{name} <{email}>")
    };
    Suggestion {
        insert: format!("{key}:{}", quote_value(email)),
        label,
        subtitle: None,
        icon: SuggestionIcon::Person,
    }
}

fn starts_with_needle(item: &Suggestion, needle: &str) -> bool {
    item.label.to_ascii_lowercase().starts_with(needle)
        || item
            .insert
            .to_ascii_lowercase()
            .split_once(':')
            .is_some_and(|(_, value)| value.starts_with(needle))
}

fn person_matches(email: &str, name: &str, nick: &str, needle: &str) -> bool {
    needle.is_empty()
        || [email, name, nick]
            .iter()
            .any(|field| field.to_ascii_lowercase().contains(needle))
}

fn folder_suggestions(key: &str, value: &str, ctx: &SuggestionContext<'_>) -> Vec<Suggestion> {
    let needle = strip_quotes(value).to_ascii_lowercase();
    let mut items: Vec<Suggestion> = FOLDER_KEYWORDS
        .iter()
        .filter(|(keyword, _)| keyword.starts_with(&needle))
        .map(|(keyword, meaning)| Suggestion {
            insert: format!("{key}:{keyword}"),
            label: format!("{key}:{keyword}"),
            subtitle: Some(trm!(meaning).to_string()),
            icon: SuggestionIcon::Folder(SpecialUse::Other),
        })
        .collect();
    let multi_account = ctx.folders.len() > 1;
    for (email, folders) in ctx.folders {
        for folder in folders.iter().filter(|folder| folder.selectable) {
            let display = folder_display_name(folder);
            if !folder_matches(&display, &folder.imap_name, &needle) {
                continue;
            }
            let label = if multi_account {
                format!("{display} ({email})")
            } else {
                display.clone()
            };
            items.push(Suggestion {
                insert: format!("{key}:{}", quote_value(&folder.imap_name)),
                label,
                subtitle: (display != folder.imap_name).then(|| folder.imap_name.clone()),
                icon: SuggestionIcon::Folder(folder.special.clone()),
            });
        }
    }
    items.sort_by(|a, b| a.label.cmp(&b.label));
    items.truncate(MAX_SUGGESTIONS);
    items
}

fn folder_matches(display: &str, imap: &str, needle: &str) -> bool {
    needle.is_empty()
        || display.to_ascii_lowercase().contains(needle)
        || imap.to_ascii_lowercase().contains(needle)
}

// (operator value, meaning shown under it); meanings are translated on display.
const IS_VALUES: &[(&str, &str)] = &[
    ("unread", n_!("Unread")),
    ("read", n_!("Read")),
    ("starred", n_!("Starred")),
    ("unstarred", n_!("Not starred")),
];

const HAS_VALUES: &[(&str, &str)] = &[("attachment", n_!("Has a file attached"))];

const FOLDER_KEYWORDS: &[(&str, &str)] = &[
    ("anywhere", n_!("All folders")),
    ("all", n_!("All folders")),
];

fn flag_suggestions(key: &str, value: &str, values: &[(&str, &'static str)]) -> Vec<Suggestion> {
    let needle = value.to_ascii_lowercase();
    values
        .iter()
        .filter(|(flag, _)| flag.starts_with(&needle))
        .take(MAX_SUGGESTIONS)
        .map(|(flag, meaning)| Suggestion {
            insert: format!("{key}:{flag}"),
            label: format!("{key}:{flag}"),
            subtitle: Some(trm!(meaning).to_string()),
            icon: SuggestionIcon::Operator,
        })
        .collect()
}

// (operator value, size shown to the person); sizes are translated on display.
const SIZE_PRESETS: &[(&str, &str)] = &[
    ("1M", n_!("1 MB")),
    ("5M", n_!("5 MB")),
    ("10M", n_!("10 MB")),
    ("25M", n_!("25 MB")),
    ("50M", n_!("50 MB")),
    ("100M", n_!("100 MB")),
];

fn size_suggestions(key: &str, value: &str) -> Vec<Suggestion> {
    let needle = value.trim().to_ascii_lowercase();
    let mut items: Vec<Suggestion> = SIZE_PRESETS
        .iter()
        .filter(|(token, _)| token.to_ascii_lowercase().starts_with(&needle))
        .map(|(token, label)| size_item(key, token, trm!(label)))
        .collect();
    if items.is_empty() && needle.chars().all(|ch| ch.is_ascii_digit() || ch == '.') {
        let typed = [
            ("K", trf!("{size} KB", size = needle)),
            ("M", trf!("{size} MB", size = needle)),
            ("G", trf!("{size} GB", size = needle)),
        ];
        for (unit, size) in typed {
            items.push(size_item(key, &format!("{needle}{unit}"), &size));
        }
    }
    items.truncate(MAX_SUGGESTIONS);
    items
}

fn size_item(key: &str, token: &str, size: &str) -> Suggestion {
    let subtitle = if key == "smaller" {
        trf!("Smaller than {size}", size = size)
    } else {
        trf!("Larger than {size}", size = size)
    };
    Suggestion {
        insert: format!("{key}:{token}"),
        label: format!("{key}:{token}"),
        subtitle: Some(subtitle),
        icon: SuggestionIcon::Size,
    }
}

/// Today, while what is typed can still become today's date.
fn date_suggestions(key: &str, value: &str, today: &str) -> Vec<Suggestion> {
    if !today.starts_with(&value.to_ascii_lowercase()) {
        return Vec::new();
    }
    vec![Suggestion {
        insert: format!("{key}:{today}"),
        label: format!("{key}:{today}"),
        subtitle: Some(tr!("Today")),
        icon: SuggestionIcon::Date,
    }]
}

fn operator_meaning(operator: &str) -> Option<&'static str> {
    Some(match operator {
        "from:" => trs!("Sender"),
        "to:" => trs!("Recipient"),
        "subject:" => trs!("Subject text"),
        "folder:" | "in:" => trs!("Folder"),
        "in:anywhere" => trs!("All folders"),
        "after:" => trs!("After date"),
        "before:" => trs!("Before date"),
        "larger:" => trs!("Larger than a size"),
        "smaller:" => trs!("Smaller than a size"),
        "is:unread" => trs!("Unread"),
        "is:read" => trs!("Read"),
        "is:starred" => trs!("Starred"),
        "is:unstarred" => trs!("Not starred"),
        "has:attachment" => trs!("Has a file attached"),
        _ => return None,
    })
}

fn split_operator(token: &str) -> Option<(String, &str)> {
    let (key, value) = token.split_once(':')?;
    if key.is_empty() {
        return None;
    }
    Some((key.to_ascii_lowercase(), value))
}

fn strip_quotes(value: &str) -> String {
    let trimmed = value.trim();
    match trimmed.strip_prefix('"') {
        Some(rest) => rest.strip_suffix('"').unwrap_or(rest).replace("\\\"", "\""),
        None => trimmed.to_string(),
    }
}

fn quote_value(value: &str) -> String {
    if value.contains(' ') || value.contains(':') || value.contains('"') {
        let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use alcedo_core::{AccountId, ContactId, FolderId, GroupId};
    use chrono::Utc;
    use uuid::Uuid;

    use super::*;

    fn ctx<'a>(
        contacts: &'a [Contact],
        sent: &'a [Address],
        folders: &'a [(&'a str, &'a [Folder])],
    ) -> SuggestionContext<'a> {
        SuggestionContext {
            contacts,
            sent,
            folders,
            today: "2026-09-02",
        }
    }

    fn inserts(token: &str, ctx: &SuggestionContext<'_>) -> Vec<String> {
        suggestions_for_token(token, ctx)
            .into_iter()
            .map(|item| item.insert)
            .collect()
    }

    fn contact(email: &str, name: &str, status: ContactStatus) -> Contact {
        Contact {
            id: ContactId(1),
            email: email.to_string(),
            display_name: name.to_string(),
            nickname: String::new(),
            organization: String::new(),
            notes: String::new(),
            status,
            group_ids: vec![GroupId(2)],
            created_at: Utc::now(),
            updated_at: Utc::now(),
            last_used_at: None,
        }
    }

    fn folder(imap: &str, special: SpecialUse) -> Folder {
        Folder {
            id: FolderId(1),
            account_id: AccountId(Uuid::nil()),
            imap_name: imap.to_string(),
            delimiter: "/".to_string(),
            special,
            selectable: true,
            uidvalidity: None,
            uidnext: None,
            highest_modseq: None,
            unread: 0,
            total: 0,
        }
    }

    fn word_at(text: &str, cursor: usize) -> String {
        token_text(text, token_span(text, cursor))
    }

    #[test]
    fn the_word_at_the_cursor_is_completed() {
        assert_eq!(word_at("invoice from:ad", 15), "from:ad");
        assert_eq!(word_at("from:ada is:unread", 8), "from:ada");
        assert_eq!(word_at("from:ada is:unread", 99), "is:unread");
        assert_eq!(word_at("ada ", 4), "");
    }

    #[test]
    fn a_quoted_value_is_one_word() {
        let text = r#"subject:"q1 plan"#;
        assert_eq!(word_at(text, text.len()), text);
    }

    #[test]
    fn a_few_letters_offer_the_operators_that_start_with_them() {
        let ctx = ctx(&[], &[], &[]);
        assert_eq!(inserts("fr", &ctx), ["from:"]);
        assert_eq!(
            inserts("is", &ctx),
            ["is:unread", "is:read", "is:starred", "is:unstarred"]
        );
        assert!(inserts("invoice", &ctx).is_empty());
        assert!(inserts("", &ctx).is_empty());
    }

    #[test]
    fn people_are_approved_contacts_and_those_written_to() {
        let contacts = [
            contact("ada@example.com", "Ada", ContactStatus::Approved),
            contact("adam@example.com", "Adam", ContactStatus::Suggested),
        ];
        let sent = [
            Address {
                name: Some("Nada".into()),
                email: "nada@example.com".into(),
            },
            Address {
                name: None,
                email: "ADA@example.com".into(),
            },
        ];
        let ctx = ctx(&contacts, &sent, &[]);
        assert_eq!(
            inserts("from:ad", &ctx),
            ["from:ada@example.com", "from:nada@example.com"]
        );
    }

    #[test]
    fn a_folder_name_with_spaces_is_quoted() {
        let folders = [folder("[Gmail]/Sent Mail", SpecialUse::Sent)];
        let by_account: [(&str, &[Folder]); 1] = [("user@example.com", &folders)];
        let ctx = ctx(&[], &[], &by_account);
        assert!(inserts("in:sent", &ctx).contains(&r#"in:"[Gmail]/Sent Mail""#.to_string()));
    }

    #[test]
    fn flags_sizes_and_dates_have_their_values() {
        let ctx = ctx(&[], &[], &[]);
        assert_eq!(inserts("is:un", &ctx), ["is:unread", "is:unstarred"]);
        assert!(inserts("larger:", &ctx).contains(&"larger:10M".to_string()));
        assert_eq!(
            inserts("larger:3", &ctx),
            ["larger:3K", "larger:3M", "larger:3G"]
        );
        assert_eq!(inserts("after:", &ctx), ["after:2026-09-02"]);
        assert!(inserts("before:2027", &ctx).is_empty());
    }

    #[test]
    fn an_insert_replaces_the_word_and_pads_it() {
        let (text, cursor) = apply_insert("invoice fr", TokenSpan { start: 8, end: 10 }, "from:");
        assert_eq!((text.as_str(), cursor), ("invoice from:", 13));

        let (text, _) = apply_insert(
            "from:ad",
            TokenSpan { start: 0, end: 7 },
            "from:ada@example.com",
        );
        assert_eq!(text, "from:ada@example.com ");
    }

    #[test]
    fn matches_are_marked_without_regard_to_case() {
        assert_eq!(
            split_matches("Ada <ada@x>", "ada"),
            [("Ada", true), (" <", false), ("ada", true), ("@x>", false)]
        );
        assert_eq!(split_matches("Ada", " "), [("Ada", false)]);
        assert_eq!(highlight_needle(r#"from:"ada l"#), "ada l");
        assert_eq!(highlight_needle("fr"), "fr");
    }

    #[test]
    fn picked_operator_follows_what_is_already_searched_for() {
        assert_eq!(with_operator("", "from:"), "from:");
        assert_eq!(with_operator("report", "from:"), "report from:");
    }

    #[test]
    fn picked_read_or_unstarred_replaces_the_filter_it_contradicts() {
        assert_eq!(
            with_operator("is:unread report", "is:read"),
            "report is:read"
        );
        assert_eq!(with_operator("is:starred", "is:unstarred"), "is:unstarred");
    }

    #[test]
    fn picked_filter_is_not_written_twice() {
        assert_eq!(with_operator("is:unread", "is:unread"), "is:unread");
    }
}
