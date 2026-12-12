//! What the recipient picker dialog lists: groups, approved contacts and
//! people written to, filtered by the typed text. Shared by GNOME and the
//! desktop app; pure (no I/O).

use std::collections::{HashMap, HashSet};

use alcedo_core::{Address, Contact, ContactGroup, ContactId, ContactStatus, GroupId};

use crate::recipient_autocomplete::sent_person_matches;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerKind {
    All,
    Contacts,
    Sent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerItem {
    Group {
        id: GroupId,
        name: String,
        members: usize,
    },
    Person {
        email: String,
        title: String,
        subtitle: String,
        from_sent: bool,
    },
}

/// What the picker lists for `query` on the tab `kind`, in display order.
///
/// Time: O(G + C + S + M) per call with M the total group membership; the
/// members are looked up in a map built once, not scanned per group.
pub fn picker_items(
    contacts: &[Contact],
    groups: &[ContactGroup],
    sent: &[Address],
    query: &str,
    kind: PickerKind,
) -> Vec<PickerItem> {
    let q = query.trim().to_ascii_lowercase();

    match kind {
        PickerKind::Contacts => contact_picker_items(contacts, groups, &q),
        PickerKind::Sent => sent_picker_items(sent, &q),
        PickerKind::All => {
            let listed = contact_picker_items(contacts, groups, &q);
            let approved_emails: HashSet<String> = contacts
                .iter()
                .filter(|c| c.status == ContactStatus::Approved)
                .map(|c| c.email.to_ascii_lowercase())
                .collect();
            let mut items = listed;
            for addr in sent {
                let email = addr.email.to_ascii_lowercase();
                if approved_emails.contains(&email) {
                    continue;
                }
                if !sent_person_matches(addr, &q) {
                    continue;
                }
                items.push(person_item_from_address(addr, true));
            }
            items
        }
    }
}

fn contact_picker_items(contacts: &[Contact], groups: &[ContactGroup], q: &str) -> Vec<PickerItem> {
    let mut items = Vec::new();
    let by_id: HashMap<ContactId, &Contact> = contacts.iter().map(|c| (c.id, c)).collect();

    let mut shown_groups: Vec<_> = groups
        .iter()
        .filter(|g| !g.is_system && group_matches(g, &by_id, q))
        .collect();
    shown_groups.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    });
    for group in shown_groups {
        items.push(PickerItem::Group {
            id: group.id,
            name: group.name.clone(),
            members: group.member_ids.len(),
        });
    }

    let mut people: Vec<_> = contacts
        .iter()
        .filter(|c| c.status == ContactStatus::Approved && contact_matches(c, q))
        .collect();
    people.sort_by(|a, b| {
        let a_name = person_sort_key(a);
        let b_name = person_sort_key(b);
        a_name.cmp(&b_name)
    });
    for contact in people {
        items.push(person_item_from_contact(contact));
    }

    items
}

fn sent_picker_items(sent: &[Address], q: &str) -> Vec<PickerItem> {
    sent.iter()
        .filter(|addr| sent_person_matches(addr, q))
        .map(|addr| person_item_from_address(addr, false))
        .collect()
}

fn person_sort_key(contact: &Contact) -> String {
    if contact.display_name.is_empty() {
        contact.email.to_ascii_lowercase()
    } else {
        contact.display_name.to_ascii_lowercase()
    }
}

fn contact_matches(contact: &Contact, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    contact.email.to_ascii_lowercase().contains(q)
        || contact.display_name.to_ascii_lowercase().contains(q)
        || contact.nickname.to_ascii_lowercase().contains(q)
}

fn group_matches(group: &ContactGroup, by_id: &HashMap<ContactId, &Contact>, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    if group.name.to_ascii_lowercase().contains(q) {
        return true;
    }
    for contact_id in &group.member_ids {
        if let Some(contact) = by_id.get(contact_id)
            && contact_matches(contact, q)
        {
            return true;
        }
    }
    false
}

fn person_item_from_contact(contact: &Contact) -> PickerItem {
    let title = if contact.display_name.is_empty() {
        contact.email.clone()
    } else {
        contact.display_name.clone()
    };
    PickerItem::Person {
        email: contact.email.clone(),
        title,
        subtitle: contact.email.clone(),
        from_sent: false,
    }
}

fn person_item_from_address(addr: &Address, from_sent: bool) -> PickerItem {
    let title = addr.display_name();
    PickerItem::Person {
        email: addr.email.clone(),
        title,
        subtitle: addr.email.clone(),
        from_sent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcedo_core::UNAPPROVED_GROUP_ID;
    use chrono::Utc;

    fn sample_book() -> (Vec<Contact>, Vec<ContactGroup>) {
        let alice = Contact {
            id: ContactId(1),
            email: "alice@example.com".to_string(),
            display_name: "Alice".to_string(),
            nickname: String::new(),
            organization: String::new(),
            notes: String::new(),
            status: ContactStatus::Approved,
            group_ids: vec![GroupId(2)],
            created_at: Utc::now(),
            updated_at: Utc::now(),
            last_used_at: None,
        };
        let bob = Contact {
            id: ContactId(4),
            email: "bob@example.com".to_string(),
            display_name: "Bob".to_string(),
            nickname: String::new(),
            organization: String::new(),
            notes: String::new(),
            status: ContactStatus::Suggested,
            group_ids: vec![UNAPPROVED_GROUP_ID],
            created_at: Utc::now(),
            updated_at: Utc::now(),
            last_used_at: None,
        };
        let carol = Contact {
            id: ContactId(3),
            email: "carol@example.com".to_string(),
            display_name: "Carol".to_string(),
            nickname: String::new(),
            organization: String::new(),
            notes: String::new(),
            status: ContactStatus::Approved,
            group_ids: vec![GroupId(2)],
            created_at: Utc::now(),
            updated_at: Utc::now(),
            last_used_at: None,
        };
        (
            vec![alice, bob, carol],
            vec![
                ContactGroup {
                    id: UNAPPROVED_GROUP_ID,
                    name: "Unapproved".to_string(),
                    is_system: true,
                    member_ids: vec![ContactId(4)],
                    created_at: Utc::now(),
                },
                ContactGroup {
                    id: GroupId(2),
                    name: "Family".to_string(),
                    is_system: false,
                    member_ids: vec![ContactId(1), ContactId(3)],
                    created_at: Utc::now(),
                },
            ],
        )
    }

    fn sample_sent() -> Vec<Address> {
        vec![
            Address {
                name: Some("Jordan Lee".to_string()),
                email: "jordan@example.com".to_string(),
            },
            Address {
                name: Some("Alice".to_string()),
                email: "alice@example.com".to_string(),
            },
            Address {
                name: Some("Priya Shah".to_string()),
                email: "priya@company.io".to_string(),
            },
        ]
    }

    fn item_emails(items: &[PickerItem]) -> Vec<String> {
        items
            .iter()
            .filter_map(|item| match item {
                PickerItem::Person { email, .. } => Some(email.clone()),
                _ => None,
            })
            .collect()
    }

    fn item_group_names(items: &[PickerItem]) -> Vec<String> {
        items
            .iter()
            .filter_map(|item| match item {
                PickerItem::Group { name, .. } => Some(name.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn contacts_tab_lists_approved_only() {
        let (contacts, groups) = sample_book();
        let items = picker_items(&contacts, &groups, &sample_sent(), "", PickerKind::Contacts);
        assert_eq!(item_group_names(&items), vec!["Family".to_string()]);
        let emails = item_emails(&items);
        assert!(emails.contains(&"alice@example.com".to_string()));
        assert!(emails.contains(&"carol@example.com".to_string()));
        assert!(!emails.contains(&"jordan@example.com".to_string()));
        assert!(!emails.contains(&"priya@company.io".to_string()));
        assert!(!emails.contains(&"bob@example.com".to_string()));
    }

    #[test]
    fn sent_tab_keeps_order() {
        let (contacts, groups) = sample_book();
        let items = picker_items(&contacts, &groups, &sample_sent(), "", PickerKind::Sent);
        assert_eq!(
            item_emails(&items),
            vec![
                "jordan@example.com".to_string(),
                "alice@example.com".to_string(),
                "priya@company.io".to_string(),
            ]
        );
    }

    #[test]
    fn all_tab_dedupes_contacts() {
        let (contacts, groups) = sample_book();
        let items = picker_items(&contacts, &groups, &sample_sent(), "", PickerKind::All);
        assert_eq!(item_group_names(&items), vec!["Family".to_string()]);
        let emails = item_emails(&items);
        assert!(emails.contains(&"alice@example.com".to_string()));
        assert!(emails.contains(&"carol@example.com".to_string()));
        assert!(emails.contains(&"jordan@example.com".to_string()));
        assert!(emails.contains(&"priya@company.io".to_string()));
        assert_eq!(
            emails.iter().filter(|e| *e == "alice@example.com").count(),
            1
        );
    }

    #[test]
    fn query_fam_matches_family_group() {
        let (contacts, groups) = sample_book();
        let items = picker_items(
            &contacts,
            &groups,
            &sample_sent(),
            "fam",
            PickerKind::Contacts,
        );
        assert_eq!(item_group_names(&items), vec!["Family".to_string()]);
    }

    #[test]
    fn query_jord_matches_sent() {
        let (contacts, groups) = sample_book();
        let sent = picker_items(&contacts, &groups, &sample_sent(), "jord", PickerKind::Sent);
        assert_eq!(item_emails(&sent), vec!["jordan@example.com".to_string()]);
        let all = picker_items(&contacts, &groups, &sample_sent(), "jord", PickerKind::All);
        assert_eq!(item_emails(&all), vec!["jordan@example.com".to_string()]);
        let contacts = picker_items(
            &contacts,
            &groups,
            &sample_sent(),
            "jord",
            PickerKind::Contacts,
        );
        assert!(contacts.is_empty());
    }

    #[test]
    fn query_alice_matches_person_and_family() {
        let (contacts, groups) = sample_book();
        let listed = picker_items(
            &contacts,
            &groups,
            &sample_sent(),
            "alice",
            PickerKind::Contacts,
        );
        assert_eq!(item_group_names(&listed), vec!["Family".to_string()]);
        assert!(item_emails(&listed).contains(&"alice@example.com".to_string()));
        let sent = picker_items(
            &contacts,
            &groups,
            &sample_sent(),
            "alice",
            PickerKind::Sent,
        );
        assert_eq!(item_emails(&sent), vec!["alice@example.com".to_string()]);
    }

    #[test]
    fn a_group_is_found_by_the_name_of_a_member() {
        let (contacts, groups) = sample_book();
        let items = picker_items(&contacts, &groups, &[], "carol", PickerKind::Contacts);
        assert_eq!(item_group_names(&items), vec!["Family".to_string()]);
    }
}
