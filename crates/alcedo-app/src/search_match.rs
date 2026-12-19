//! Whether a message matches a parsed search, for the mock data of both apps
//! (GNOME's mock list and the desktop's mock engine). Moved from the GNOME
//! window (`mail/search.rs`), with the folder and size rules of the real
//! store (`alcedo-store/src/search.rs`). The query itself is parsed only by
//! `alcedo-core`.
//!
//! One difference from the store: free words match parts of the subject,
//! snippet and sender, where the store matches whole words of the subject,
//! addresses and body.

use alcedo_core::{
    Envelope, Exclusion, Folder, FolderId, FolderToken, SearchQuery, SpecialUse,
    hide_special_in_unscoped_search,
};
use chrono::{DateTime, NaiveDate, Utc};

/// `folder` is the message's own folder, when known. `folder_ids` is the scope
/// asked for; a `folder:` or `in:` operator in the query overrides it, and
/// without either, Trash and Junk are left out.
pub fn matches_search(
    envelope: &Envelope,
    folder: Option<&Folder>,
    query: &SearchQuery,
    folder_ids: Option<&[FolderId]>,
) -> bool {
    in_scope(envelope, folder, query, folder_ids)
        && has_flags(envelope, query)
        && in_dates_and_sizes(envelope, query)
        && has_words(envelope, query)
}

fn in_scope(
    envelope: &Envelope,
    folder: Option<&Folder>,
    query: &SearchQuery,
    folder_ids: Option<&[FolderId]>,
) -> bool {
    match (&query.folder, folder_ids) {
        (Some(FolderToken::All), _) => folder.is_some(),
        (Some(FolderToken::Name(name)), _) => {
            folder.is_some_and(|folder| folder_name_matches(folder, name))
        }
        (None, Some(ids)) => ids.contains(&envelope.folder_id),
        (None, None) => {
            !folder.is_some_and(|folder| hide_special_in_unscoped_search(&folder.special))
        }
    }
}

/// Whether `name`, as typed after `in:`, means this folder: its role, its path,
/// or the last part of its path.
fn folder_name_matches(folder: &Folder, name: &str) -> bool {
    let lowered = name.to_ascii_lowercase();
    let normalized = match lowered.as_str() {
        "spam" => "junk",
        "deleted" | "bin" => "trash",
        other => other,
    };
    let special = match folder.special {
        SpecialUse::Inbox => "inbox",
        SpecialUse::Sent => "sent",
        SpecialUse::Drafts => "drafts",
        SpecialUse::Trash => "trash",
        SpecialUse::Junk => "junk",
        SpecialUse::Archive => "archive",
        SpecialUse::All => "all",
        SpecialUse::Snoozed => "snoozed",
        SpecialUse::Outbox => "outbox",
        SpecialUse::Other => "other",
    };
    if special != "other" && special == normalized {
        return true;
    }
    if folder.imap_name.eq_ignore_ascii_case(name) {
        return true;
    }
    !folder.delimiter.is_empty()
        && folder
            .imap_name
            .to_ascii_lowercase()
            .ends_with(&format!("{}{lowered}", folder.delimiter))
}

fn has_flags(envelope: &Envelope, query: &SearchQuery) -> bool {
    (!query.has_attachment || envelope.has_attachments)
        && query.unread.is_none_or(|unread| unread != envelope.seen)
        && query
            .starred
            .is_none_or(|starred| starred == envelope.flagged)
}

fn in_dates_and_sizes(envelope: &Envelope, query: &SearchQuery) -> bool {
    let size = u64::try_from(envelope.size_bytes).unwrap_or(0);
    query
        .after
        .as_deref()
        .and_then(start_of_day)
        .is_none_or(|cutoff| envelope.date >= cutoff)
        && query
            .before
            .as_deref()
            .and_then(start_of_day)
            .is_none_or(|cutoff| envelope.date < cutoff)
        && query.larger_than.is_none_or(|min| size > min)
        && query.smaller_than.is_none_or(|max| size < max)
}

fn start_of_day(date: &str) -> Option<DateTime<Utc>> {
    let day = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    Some(day.and_hms_opt(0, 0, 0)?.and_utc())
}

fn has_words(envelope: &Envelope, query: &SearchQuery) -> bool {
    let subject = envelope.display_subject().to_ascii_lowercase();
    query
        .from
        .iter()
        .all(|term| address_contains(envelope, term, true))
        && query
            .to
            .iter()
            .all(|term| address_contains(envelope, term, false))
        && query
            .subject
            .iter()
            .all(|term| subject.contains(&term.to_ascii_lowercase()))
        && query.free.iter().all(|term| text_contains(envelope, term))
        && !query.exclude.iter().any(|exclusion| match exclusion {
            Exclusion::Word(term) => text_contains(envelope, term),
            Exclusion::From(term) => address_contains(envelope, term, true),
            Exclusion::To(term) => address_contains(envelope, term, false),
            Exclusion::Subject(term) => subject.contains(&term.to_ascii_lowercase()),
        })
}

fn text_contains(envelope: &Envelope, term: &str) -> bool {
    let needle = term.to_ascii_lowercase();
    envelope
        .display_subject()
        .to_ascii_lowercase()
        .contains(&needle)
        || envelope.snippet.to_ascii_lowercase().contains(&needle)
        || address_contains(envelope, term, true)
}

fn address_contains(envelope: &Envelope, term: &str, from: bool) -> bool {
    let needle = term.to_ascii_lowercase();
    let addresses = if from { &envelope.from } else { &envelope.to };
    addresses.iter().any(|address| {
        address.email.to_ascii_lowercase().contains(&needle)
            || address
                .name
                .as_ref()
                .is_some_and(|name| name.to_ascii_lowercase().contains(&needle))
    })
}

#[cfg(test)]
mod tests {
    use alcedo_core::parse_search_query;
    use chrono::TimeZone;

    use super::*;
    use crate::mock_engine::MockFixture;

    fn fixture() -> MockFixture {
        MockFixture::standard(Utc.with_ymd_and_hms(2026, 9, 9, 12, 0, 0).unwrap())
    }

    /// Subjects and special use of what `raw` finds in the demo data, with its
    /// first message moved to Trash.
    fn found(raw: &str, folder_ids: Option<&[FolderId]>) -> Vec<(String, SpecialUse)> {
        let mut fixture = fixture();
        let trash = fixture
            .folders
            .iter()
            .flat_map(|(_, folders)| folders)
            .find(|folder| folder.special == SpecialUse::Trash)
            .expect("a Trash folder")
            .id;
        fixture.envelopes[0].folder_id = trash;
        let query = parse_search_query(raw);
        let folders: Vec<&Folder> = fixture.folders.iter().flat_map(|(_, f)| f).collect();
        fixture
            .envelopes
            .iter()
            .filter_map(|envelope| {
                let folder = folders.iter().find(|f| f.id == envelope.folder_id).copied();
                matches_search(envelope, folder, &query, folder_ids)
                    .then(|| (envelope.display_subject(), folder.unwrap().special.clone()))
            })
            .collect()
    }

    #[test]
    fn unscoped_search_leaves_out_trash_and_junk() {
        let specials: Vec<SpecialUse> = found("", None).into_iter().map(|(_, s)| s).collect();
        assert!(!specials.is_empty());
        assert!(
            !specials
                .iter()
                .any(|s| matches!(s, SpecialUse::Trash | SpecialUse::Junk))
        );
    }

    #[test]
    fn a_folder_operator_beats_the_asked_folders() {
        let trashed = found("in:trash", Some(&[]));
        assert!(!trashed.is_empty());
        assert!(trashed.iter().all(|(_, s)| *s == SpecialUse::Trash));
        assert!(found("", Some(&[])).is_empty());
        assert!(found("in:anywhere", None).len() > found("", None).len());
    }

    #[test]
    fn words_senders_and_exclusions_narrow_the_result() {
        let invoices = found("invoice from:sam", None);
        assert_eq!(invoices.len(), 3);
        assert!(invoices.iter().all(|(s, _)| s.contains("Invoice")));
        assert!(found("invoice -sam", None).is_empty());
        assert!(found("invoice -from:sam", None).is_empty());
        assert!(found("from:sam subject:kickoff", None).is_empty());
    }

    #[test]
    fn size_operators_are_strict() {
        let mut envelope = fixture().envelopes[0].clone();
        envelope.size_bytes = 2 * 1024 * 1024;
        let matches = |raw: &str| matches_search(&envelope, None, &parse_search_query(raw), None);
        assert!(matches("larger:1M"));
        assert!(!matches("larger:2M"));
        assert!(matches("smaller:3M"));
        assert!(!matches("smaller:2M"));
    }

    #[test]
    fn dates_include_the_first_day_and_exclude_the_last() {
        let mut envelope = fixture().envelopes[0].clone();
        envelope.date = Utc.with_ymd_and_hms(2026, 9, 9, 0, 0, 0).unwrap();
        let matches = |raw: &str| matches_search(&envelope, None, &parse_search_query(raw), None);
        assert!(matches("after:2026-09-09"));
        assert!(!matches("before:2026-09-09"));
        assert!(matches("before:2026-09-10"));
    }
}
