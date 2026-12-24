//! What the To, Cc and Bcc fields offer while an address is typed: groups,
//! then contacts, then people written to before. Pure; the GNOME app and the
//! desktop app both ask here.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashSet};

use alcedo_core::{Address, Contact, ContactGroup, ContactStatus, GroupId};

/// Most suggestions offered at once.
pub const MAX_AUTOCOMPLETE: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecipientSuggestion {
    Group {
        id: GroupId,
        name: String,
        members: usize,
    },
    Person {
        email: String,
        title: String,
    },
}

impl RecipientSuggestion {
    /// The text a suggestion is listed as: `Name <email>`, or the name alone
    /// for a group and for a person whose name is the address.
    pub fn plain_label(&self) -> String {
        match self {
            Self::Group { name, .. } => name.clone(),
            Self::Person { email, title } => {
                if title.eq_ignore_ascii_case(email) {
                    email.clone()
                } else {
                    format!("{title} <{email}>")
                }
            }
        }
    }
}

/// Whether `addr` matches the lower-cased query `q`.
pub fn sent_person_matches(addr: &Address, q: &str) -> bool {
    contains_ignoring_case(&addr.email, q) || contains_ignoring_case(&addr.display_name(), q)
}

/// Up to [`MAX_AUTOCOMPLETE`] suggestions for the typed `query`: groups, then
/// contacts, then people written to before. In each part a name that starts
/// with the query comes before one that only holds it, then by name.
///
/// One pass over each list, keeping only the best few seen so far: time
/// O(contacts + groups + sent) plus a heap step (log of [`MAX_AUTOCOMPLETE`])
/// for each match that beats the kept ones; space O(MAX_AUTOCOMPLETE).
#[expect(clippy::too_many_lines)]
pub fn recipient_suggestions(
    query: &str,
    contacts: &[Contact],
    groups: &[ContactGroup],
    sent: &[Address],
) -> Vec<RecipientSuggestion> {
    if query.is_empty() {
        return Vec::new();
    }
    let q = query.to_ascii_lowercase();
    let mut items: Vec<RecipientSuggestion> = best_few(
        groups
            .iter()
            .filter(|g| !g.is_system && contains_ignoring_case(&g.name, &q)),
        MAX_AUTOCOMPLETE,
        |g| (!starts_with_ignoring_case(&g.name, &q), g.name.as_str(), ""),
    )
    .into_iter()
    .map(|group| RecipientSuggestion::Group {
        id: group.id,
        name: group.name.clone(),
        members: group.member_ids.len(),
    })
    .collect();

    let mut seen_emails: HashSet<String> = HashSet::new();
    // Contacts only suggested by mail are offered from two letters on.
    let contact_tiers = [(ContactStatus::Approved, 1), (ContactStatus::Suggested, 2)];
    for (status, shortest_query) in contact_tiers {
        let room = MAX_AUTOCOMPLETE - items.len();
        if room == 0 || q.len() < shortest_query {
            continue;
        }
        let best = best_few(
            contacts
                .iter()
                .filter(|c| c.status == status && contact_matches_query(c, &q)),
            room,
            |c| {
                (
                    !contact_starts_with(c, &q),
                    c.display_name.as_str(),
                    c.email.as_str(),
                )
            },
        );
        for contact in best {
            // A suggested contact is left out when its address was offered above.
            let is_new = seen_emails.insert(contact.email.to_ascii_lowercase());
            if status == ContactStatus::Approved || is_new {
                items.push(person_item(contact));
            }
        }
    }

    let room = MAX_AUTOCOMPLETE - items.len();
    if room > 0 {
        let best = best_few(
            sent.iter().filter(|addr| {
                sent_person_matches(addr, &q)
                    && !seen_emails.contains(&addr.email.to_ascii_lowercase())
            }),
            room,
            |addr| {
                let starts = starts_with_ignoring_case(&addr.email, &q)
                    || starts_with_ignoring_case(&addr.display_name(), &q);
                (!starts, addr.email.as_str(), "")
            },
        );
        let mut offered = HashSet::new();
        for addr in best {
            if offered.insert(addr.email.to_ascii_lowercase()) {
                items.push(RecipientSuggestion::Person {
                    email: addr.email.clone(),
                    title: addr.display_name(),
                });
            }
        }
    }
    items
}

/// The `limit` smallest of `candidates` by `key`, smallest first, in one pass:
/// a heap of the best so far loses its worst whenever it is over `limit`.
fn best_few<'a, T>(
    candidates: impl Iterator<Item = &'a T>,
    limit: usize,
    key: impl Fn(&'a T) -> (bool, &'a str, &'a str),
) -> Vec<&'a T> {
    let mut heap = BinaryHeap::with_capacity(limit + 1);
    for candidate in candidates {
        heap.push(Ranked {
            key: key(candidate),
            item: candidate,
        });
        if heap.len() > limit {
            heap.pop();
        }
    }
    heap.into_sorted_vec()
        .into_iter()
        .map(|ranked| ranked.item)
        .collect()
}

/// A candidate with its rank. Only the key is compared.
struct Ranked<'a, T> {
    key: (bool, &'a str, &'a str),
    item: &'a T,
}

impl<T> PartialEq for Ranked<'_, T> {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl<T> Eq for Ranked<'_, T> {}

impl<T> PartialOrd for Ranked<'_, T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<T> Ord for Ranked<'_, T> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key.cmp(&other.key)
    }
}

fn person_item(contact: &Contact) -> RecipientSuggestion {
    let title = if contact.display_name.is_empty() {
        contact.email.clone()
    } else {
        contact.display_name.clone()
    };
    RecipientSuggestion::Person {
        email: contact.email.clone(),
        title,
    }
}

fn contact_matches_query(contact: &Contact, q: &str) -> bool {
    contains_ignoring_case(&contact.email, q)
        || contains_ignoring_case(&contact.display_name, q)
        || contains_ignoring_case(&contact.nickname, q)
}

fn contact_starts_with(contact: &Contact, q: &str) -> bool {
    starts_with_ignoring_case(&contact.email, q)
        || starts_with_ignoring_case(&contact.display_name, q)
        || starts_with_ignoring_case(&contact.nickname, q)
}

/// `q` is lower case. Letters are compared as ASCII, as GNOME did.
fn contains_ignoring_case(text: &str, q: &str) -> bool {
    q.is_empty()
        || text
            .as_bytes()
            .windows(q.len())
            .any(|window| window.eq_ignore_ascii_case(q.as_bytes()))
}

fn starts_with_ignoring_case(text: &str, q: &str) -> bool {
    text.as_bytes()
        .get(..q.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(q.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcedo_core::ContactId;
    use chrono::Utc;

    fn contact(id: i64, name: &str, email: &str, status: ContactStatus) -> Contact {
        Contact {
            id: ContactId(id),
            email: email.to_string(),
            display_name: name.to_string(),
            nickname: String::new(),
            organization: String::new(),
            notes: String::new(),
            status,
            group_ids: Vec::new(),
            created_at: Utc::now(),
            updated_at: Utc::now(),
            last_used_at: None,
        }
    }

    fn approved(id: i64, name: &str, email: &str) -> Contact {
        contact(id, name, email, ContactStatus::Approved)
    }

    fn sample_contacts() -> Vec<Contact> {
        vec![
            approved(1, "Alice", "alice@example.com"),
            approved(3, "Carol", "carol@example.com"),
        ]
    }

    fn emails(items: &[RecipientSuggestion]) -> Vec<&str> {
        items
            .iter()
            .filter_map(|item| match item {
                RecipientSuggestion::Person { email, .. } => Some(email.as_str()),
                RecipientSuggestion::Group { .. } => None,
            })
            .collect()
    }

    #[test]
    fn plain_label_uses_name_and_email() {
        let named = RecipientSuggestion::Person {
            email: "alice@example.com".to_string(),
            title: "Alice".to_string(),
        };
        assert_eq!(named.plain_label(), "Alice <alice@example.com>");
    }

    #[test]
    fn plain_label_skips_redundant_email() {
        let email_only = RecipientSuggestion::Person {
            email: "carter@codeinfusion.com".to_string(),
            title: "carter@codeinfusion.com".to_string(),
        };
        assert_eq!(email_only.plain_label(), "carter@codeinfusion.com");
        let cased = RecipientSuggestion::Person {
            email: "Carter@codeinfusion.com".to_string(),
            title: "carter@codeinfusion.com".to_string(),
        };
        assert_eq!(cased.plain_label(), "Carter@codeinfusion.com");
    }

    #[test]
    fn plain_label_group_is_name_only() {
        let group = RecipientSuggestion::Group {
            id: GroupId(2),
            name: "Family".to_string(),
            members: 2,
        };
        assert_eq!(group.plain_label(), "Family");
    }

    #[test]
    fn includes_sent_addresses_matching_query() {
        let sent = vec![
            Address {
                name: Some("Jordan".to_string()),
                email: "jordan@example.com".to_string(),
            },
            Address {
                name: None,
                email: "bob@example.com".to_string(),
            },
        ];
        let items = recipient_suggestions("example.com", &sample_contacts(), &[], &sent);
        let emails = emails(&items);
        for wanted in [
            "alice@example.com",
            "carol@example.com",
            "jordan@example.com",
            "bob@example.com",
        ] {
            assert!(emails.contains(&wanted), "{wanted} is offered");
        }
    }

    #[test]
    fn dedupes_sent_against_contacts() {
        let sent = vec![Address {
            name: Some("Alice Again".to_string()),
            email: "alice@example.com".to_string(),
        }];
        let items = recipient_suggestions("alice", &sample_contacts(), &[], &sent);
        let count = emails(&items)
            .iter()
            .filter(|email| **email == "alice@example.com")
            .count();
        assert_eq!(count, 1);
    }

    #[test]
    fn nothing_is_offered_for_an_empty_query() {
        assert!(recipient_suggestions("", &sample_contacts(), &[], &[]).is_empty());
    }

    fn names(items: &[RecipientSuggestion]) -> Vec<String> {
        items
            .iter()
            .map(|item| match item {
                RecipientSuggestion::Person { title, .. } => title.clone(),
                RecipientSuggestion::Group { name, .. } => name.clone(),
            })
            .collect()
    }

    #[test]
    fn a_name_that_starts_with_the_query_comes_before_one_that_only_holds_it() {
        let contacts = vec![
            approved(1, "Isabel", "isabel@example.com"),
            approved(2, "Sam Rivera", "sam@example.com"),
            approved(3, "Rosa", "rosa@example.com"),
        ];
        let items = recipient_suggestions("sa", &contacts, &[], &[]);
        assert_eq!(names(&items), ["Sam Rivera", "Isabel", "Rosa"]);
    }

    #[test]
    fn a_sent_address_that_starts_with_the_query_comes_before_one_that_only_holds_it() {
        let sent = vec![
            Address {
                name: None,
                email: "elsa@example.com".to_string(),
            },
            Address {
                name: None,
                email: "sam@example.com".to_string(),
            },
        ];
        let items = recipient_suggestions("sa", &[], &[], &sent);
        assert_eq!(emails(&items), ["sam@example.com", "elsa@example.com"]);
    }

    #[test]
    fn a_long_address_book_gives_the_best_few_in_order() {
        let contacts: Vec<Contact> = (0..5_000)
            .map(|n| approved(n, &format!("Person {n:05}"), &format!("p{n}@example.com")))
            .chain([approved(9_000, "Zed Sam", "zed@example.com")])
            .collect();
        let items = recipient_suggestions("per", &contacts, &[], &[]);
        assert_eq!(items.len(), MAX_AUTOCOMPLETE);
        assert_eq!(
            names(&items),
            (0..MAX_AUTOCOMPLETE)
                .map(|n| format!("Person {n:05}"))
                .collect::<Vec<_>>()
        );
    }
}
