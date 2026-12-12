//! Typed recipients: cutting what was typed or pasted into addresses, and
//! reading each one. Pure; the desktop composer asks here, so what a chip
//! holds is decided in Rust.

use std::collections::{HashMap, HashSet};

use alcedo_core::{Address, Contact, ContactGroup, parse_address_token};

/// One recipient as it stands in a To, Cc or Bcc field.
#[derive(Clone, Debug, PartialEq)]
pub struct Recipient {
    /// Names the recipient: `Name <email>` for an address, what was typed for
    /// text that is not one.
    pub text: String,
    /// `None` for text that is not an address; it is kept, marked, so the
    /// user can fix it.
    pub address: Option<Address>,
}

impl Recipient {
    /// Read one piece of typed text.
    pub fn read(typed: &str) -> Self {
        let typed = typed.trim();
        match parse_deliverable(typed) {
            Some(address) => Self {
                text: address.formatted(),
                address: Some(address),
            },
            None => Self {
                text: typed.to_string(),
                address: None,
            },
        }
    }

    pub fn from_address(address: Address) -> Self {
        Self {
            text: address.formatted(),
            address: Some(address),
        }
    }

    pub fn is_valid(&self) -> bool {
        self.address.is_some()
    }

    /// What the chip shows.
    pub fn label(&self) -> String {
        self.address
            .as_ref()
            .map_or_else(|| self.text.clone(), Address::display_name)
    }

    /// Two recipients are the same when their addresses are, whatever the
    /// case; text that is not an address is compared as typed.
    fn identity(&self) -> String {
        match &self.address {
            Some(address) => address.email.to_ascii_lowercase(),
            None => self.text.to_lowercase(),
        }
    }
}

/// An address `parse_address_token` accepts, whose address part holds no
/// space, control character or second `@`, and that has nothing after its
/// `>` (the parser would drop it unseen).
fn parse_deliverable(typed: &str) -> Option<Address> {
    if typed.contains('<') && !typed.ends_with('>') {
        return None;
    }
    let address = parse_address_token(typed)?;
    let (local, domain) = address.email.split_once('@')?;
    let is_plain = |part: &str| {
        !part.chars().any(|ch| {
            ch.is_whitespace() || ch.is_control() || matches!(ch, '@' | '<' | '>' | ',' | ';' | '"')
        })
    };
    (is_plain(local) && is_plain(domain)).then_some(address)
}

/// The pieces of `text` between commas, semicolons and line breaks. A comma
/// inside a quoted name (`"Doe, Jo" <jo@x>`) does not cut. Empty pieces are
/// left out. One pass.
pub fn split_recipients(text: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut start = 0;
    let mut in_quote = false;
    let mut is_escaped = false;
    for (at, ch) in text.char_indices() {
        if is_escaped {
            is_escaped = false;
            continue;
        }
        match ch {
            '\\' if in_quote => is_escaped = true,
            '"' => in_quote = !in_quote,
            ',' | ';' | '\n' | '\r' if !in_quote => {
                pieces.push(&text[start..at]);
                start = at + ch.len_utf8();
            }
            _ => {}
        }
    }
    pieces.push(&text[start..]);
    pieces
        .into_iter()
        .map(str::trim)
        .filter(|piece| !piece.is_empty())
        .collect()
}

/// Everything typed or pasted in `text`, as recipients.
pub fn read_recipients(text: &str) -> Vec<Recipient> {
    split_recipients(text)
        .into_iter()
        .map(Recipient::read)
        .collect()
}

/// Add `more` after `list`, leaving out any that `list` (or an earlier one of
/// `more`) holds already. One pass over both.
pub fn add_recipients(list: &mut Vec<Recipient>, more: impl IntoIterator<Item = Recipient>) {
    let mut held: HashSet<String> = list.iter().map(Recipient::identity).collect();
    for recipient in more {
        if held.insert(recipient.identity()) {
            list.push(recipient);
        }
    }
}

/// The members of `group` that `contacts` knows, in the group's order. One
/// pass over the contacts, not one per member.
pub fn group_members(group: &ContactGroup, contacts: &[Contact]) -> Vec<Address> {
    let by_id: HashMap<_, _> = contacts.iter().map(|c| (c.id, c)).collect();
    group
        .member_ids
        .iter()
        .filter_map(|id| by_id.get(id))
        .map(|contact| Address {
            name: Some(contact.display_name.clone()).filter(|name| !name.is_empty()),
            email: contact.email.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use alcedo_core::ContactId;
    use chrono::Utc;

    use super::*;

    fn texts(list: &[Recipient]) -> Vec<&str> {
        list.iter().map(|r| r.text.as_str()).collect()
    }

    #[test]
    fn a_pasted_list_gives_one_chip_per_address() {
        let pasted = r#"a@x.org, "B" <b@y.org>; c@z.org"#;
        let list = read_recipients(pasted);
        assert_eq!(list.len(), 3);
        assert!(list.iter().all(Recipient::is_valid));
        assert_eq!(list[1].address.as_ref().unwrap().email, "b@y.org");
        assert_eq!(list[1].label(), "B");
    }

    #[test]
    fn a_comma_inside_a_quoted_name_does_not_cut() {
        let list = read_recipients(r#""Doe, Jo" <jo@x.org>, kim@y.org"#);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].address.as_ref().unwrap().email, "jo@x.org");
        assert_eq!(list[0].label(), "Doe, Jo");
    }

    #[test]
    fn line_breaks_and_empty_pieces_are_separators() {
        assert_eq!(
            split_recipients("a@x.org\r\nb@y.org\n\n, ;c@z.org,"),
            ["a@x.org", "b@y.org", "c@z.org"]
        );
        assert!(split_recipients("  ,; \n").is_empty());
    }

    #[test]
    fn an_open_quote_keeps_the_rest_together_and_is_marked() {
        let list = read_recipients(r#""Doe <jo@x.org>, kim@y.org"#);
        assert_eq!(list.len(), 1);
        assert!(!list[0].is_valid());
    }

    #[test]
    fn text_that_is_not_an_address_is_kept_and_marked() {
        for typed in [
            "hello",
            "john smith@x.org",
            "a@b@c.org",
            "@x.org",
            "a@",
            "a@x .org",
        ] {
            let recipient = Recipient::read(typed);
            assert!(!recipient.is_valid(), "{typed} is not an address");
            assert_eq!(recipient.text, typed);
            assert_eq!(recipient.label(), typed);
        }
    }

    #[test]
    fn an_address_is_read_with_its_name_and_lower_case() {
        let recipient = Recipient::read("  Ada Lovelace <Ada@Example.ORG> ");
        let address = recipient.address.unwrap();
        assert_eq!(address.email, "ada@example.org");
        assert_eq!(address.name.as_deref(), Some("Ada Lovelace"));
        assert_eq!(recipient.text, "Ada Lovelace <ada@example.org>");
    }

    #[test]
    fn the_same_address_is_added_once_whatever_the_case_or_the_name() {
        let mut list = read_recipients("Ada <ada@x.org>");
        add_recipients(
            &mut list,
            read_recipients("ADA@x.org, bob@x.org, bob@X.org, oops, OOPS"),
        );
        assert_eq!(texts(&list), ["Ada <ada@x.org>", "bob@x.org", "oops"]);
    }

    #[test]
    fn group_members_follow_the_groups_order_and_skip_unknown_contacts() {
        let contact = |id: i64, name: &str, email: &str| Contact {
            id: ContactId(id),
            email: email.to_string(),
            display_name: name.to_string(),
            nickname: String::new(),
            organization: String::new(),
            notes: String::new(),
            status: alcedo_core::ContactStatus::Approved,
            group_ids: Vec::new(),
            created_at: Utc::now(),
            updated_at: Utc::now(),
            last_used_at: None,
        };
        let contacts = [contact(1, "Ada", "ada@x.org"), contact(2, "", "bob@x.org")];
        let group = ContactGroup {
            id: alcedo_core::GroupId(9),
            name: "Team".to_string(),
            is_system: false,
            member_ids: vec![ContactId(2), ContactId(77), ContactId(1)],
            created_at: Utc::now(),
        };
        let members = group_members(&group, &contacts);
        let formatted: Vec<String> = members.iter().map(Address::formatted).collect();
        assert_eq!(formatted, ["bob@x.org", "Ada <ada@x.org>"]);
    }
}
