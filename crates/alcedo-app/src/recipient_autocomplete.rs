//! What the To, Cc and Bcc fields offer while an address is typed: groups,
//! then contacts, then people written to before. Pure; the GNOME app and the
//! desktop app both ask here.

use std::cmp::Ordering;
use std::collections::HashSet;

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
    if q.is_empty() {
        return true;
    }
    addr.email.to_ascii_lowercase().contains(q)
        || addr.display_name().to_ascii_lowercase().contains(q)
}

/// Up to [`MAX_AUTOCOMPLETE`] suggestions for the typed `query`.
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
    let mut items = Vec::new();
    let mut seen_emails: HashSet<String> = HashSet::new();

    let mut matching_groups: Vec<_> = groups
        .iter()
        .filter(|g| !g.is_system && g.name.to_ascii_lowercase().contains(&q))
        .collect();
    matching_groups.sort_by(|a, b| {
        let a_prefix = a.name.to_ascii_lowercase().starts_with(&q);
        let b_prefix = b.name.to_ascii_lowercase().starts_with(&q);
        match (a_prefix, b_prefix) {
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            _ => a.name.cmp(&b.name),
        }
    });
    for group in matching_groups {
        if items.len() >= MAX_AUTOCOMPLETE {
            break;
        }
        items.push(RecipientSuggestion::Group {
            id: group.id,
            name: group.name.clone(),
            members: group.member_ids.len(),
        });
    }

    let mut approved: Vec<_> = contacts
        .iter()
        .filter(|c| c.status == ContactStatus::Approved && contact_matches_query(c, &q))
        .collect();
    approved.sort_by_key(|a| contact_rank(a, &q));
    for contact in approved {
        if items.len() >= MAX_AUTOCOMPLETE {
            break;
        }
        seen_emails.insert(contact.email.to_ascii_lowercase());
        items.push(person_item(contact));
    }

    if q.len() >= 2 {
        let mut suggested: Vec<_> = contacts
            .iter()
            .filter(|c| c.status == ContactStatus::Suggested && contact_matches_query(c, &q))
            .collect();
        suggested.sort_by_key(|a| contact_rank(a, &q));
        for contact in suggested {
            if items.len() >= MAX_AUTOCOMPLETE {
                break;
            }
            if seen_emails.insert(contact.email.to_ascii_lowercase()) {
                items.push(person_item(contact));
            }
        }
    }

    let mut sent_matches: Vec<_> = sent
        .iter()
        .filter(|addr| {
            let email = addr.email.to_ascii_lowercase();
            !seen_emails.contains(&email) && sent_person_matches(addr, &q)
        })
        .collect();
    sent_matches.sort_by_key(|a| sent_rank(a, &q));
    for addr in sent_matches {
        if items.len() >= MAX_AUTOCOMPLETE {
            break;
        }
        seen_emails.insert(addr.email.to_ascii_lowercase());
        items.push(RecipientSuggestion::Person {
            email: addr.email.clone(),
            title: addr.display_name(),
        });
    }

    items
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
    contact.email.to_ascii_lowercase().contains(q)
        || contact.display_name.to_ascii_lowercase().contains(q)
        || contact.nickname.to_ascii_lowercase().contains(q)
}

fn contact_rank(contact: &Contact, q: &str) -> (bool, String) {
    let email = contact.email.to_ascii_lowercase();
    let name = contact.display_name.to_ascii_lowercase();
    let nick = contact.nickname.to_ascii_lowercase();
    (
        email.starts_with(q) || name.starts_with(q) || nick.starts_with(q),
        contact.display_name.clone(),
    )
}

fn sent_rank(addr: &Address, q: &str) -> (bool, String) {
    let email = addr.email.to_ascii_lowercase();
    let name = addr.display_name().to_ascii_lowercase();
    (email.starts_with(q) || name.starts_with(q), email)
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
}
