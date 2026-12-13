//! The address book's rules, shared by both apps: which contacts the
//! Contacts pane shows for a search and a "Show" filter, the words of a row,
//! the delete question, the contact editor's address check and the store's
//! duplicate rule, and the avatar's initials and colour. Moved from GNOME's
//! `contacts.rs` and `address_popover.rs`, which call these.
//!
//! Every function is pure: the book comes in as slices, nothing is logged
//! (names and addresses are personal data).

use std::collections::{HashMap, HashSet};

use alcedo_core::{Contact, ContactGroup, ContactStatus, GroupDraft, GroupId, parse_address_token};
use alcedo_i18n::{ntr, tr, trf};

/// The "Show" filter of the Contacts pane (GNOME's `ContactFilter`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContactFilter {
    #[default]
    All,
    Approved,
    Unapproved,
    Blocked,
    /// The contacts in one user group.
    Group(GroupId),
}

/// Whether `contact` is shown under `filter`.
pub fn matches_filter(contact: &Contact, filter: ContactFilter) -> bool {
    match filter {
        ContactFilter::All => true,
        ContactFilter::Approved => contact.status == ContactStatus::Approved,
        ContactFilter::Unapproved => contact.status == ContactStatus::Suggested,
        ContactFilter::Blocked => contact.status == ContactStatus::Blocked,
        ContactFilter::Group(id) => contact.group_ids.contains(&id),
    }
}

/// The filter's choices, in GNOME's order: All, Approved, Unapproved,
/// Blocked, then each user group as the book lists them.
pub fn filter_choices(groups: &[ContactGroup]) -> Vec<(ContactFilter, String)> {
    let mut choices = vec![
        (ContactFilter::All, tr!("All")),
        (ContactFilter::Approved, tr!("Approved")),
        (ContactFilter::Unapproved, tr!("Unapproved")),
        (ContactFilter::Blocked, tr!("Blocked")),
    ];
    choices.extend(
        groups
            .iter()
            .filter(|group| !group.is_system)
            .map(|group| (ContactFilter::Group(group.id), group.name.clone())),
    );
    choices
}

/// A filter that still names something: a group that is gone shows All, as
/// GNOME's list falls back when its choice disappears.
pub fn filter_in_book(filter: ContactFilter, groups: &[ContactGroup]) -> ContactFilter {
    match filter {
        ContactFilter::Group(id) if !groups.iter().any(|g| g.id == id && !g.is_system) => {
            ContactFilter::All
        }
        other => other,
    }
}

/// A search over name, email, nickname and the names of the contact's
/// groups (GNOME's `contact_matches_search`), ignoring case. The groups whose
/// name matches are found once, so a search is O(contacts × groups per
/// contact) rather than O(contacts × groups).
pub struct ContactSearch {
    query: String,
    matching_groups: HashSet<GroupId>,
}

impl ContactSearch {
    pub fn new(query: &str, groups: &[ContactGroup]) -> Self {
        let query = query.to_lowercase();
        let matching_groups = if query.is_empty() {
            HashSet::new()
        } else {
            groups
                .iter()
                .filter(|group| group.name.to_lowercase().contains(&query))
                .map(|group| group.id)
                .collect()
        };
        Self {
            query,
            matching_groups,
        }
    }

    pub fn matches(&self, contact: &Contact) -> bool {
        if self.query.is_empty() {
            return true;
        }
        contact.email.to_lowercase().contains(&self.query)
            || contact.display_name.to_lowercase().contains(&self.query)
            || contact.nickname.to_lowercase().contains(&self.query)
            || contact
                .group_ids
                .iter()
                .any(|id| self.matching_groups.contains(id))
    }
}

/// The contacts the pane lists, in the book's order (the store's: name, then
/// email). O(contacts × groups per contact).
pub fn visible_contacts<'a>(
    contacts: &'a [Contact],
    groups: &[ContactGroup],
    filter: ContactFilter,
    query: &str,
) -> Vec<&'a Contact> {
    let search = ContactSearch::new(query, groups);
    contacts
        .iter()
        .filter(|contact| matches_filter(contact, filter))
        .filter(|contact| search.matches(contact))
        .collect()
}

/// A row's title: the name, or the address when there is none.
pub fn contact_title(contact: &Contact) -> &str {
    if contact.display_name.is_empty() {
        &contact.email
    } else {
        &contact.display_name
    }
}

/// The names of the user groups by id, built once per list.
pub struct GroupNames<'a>(HashMap<GroupId, &'a str>);

impl<'a> GroupNames<'a> {
    pub fn new(groups: &'a [ContactGroup]) -> Self {
        Self(
            groups
                .iter()
                .filter(|group| !group.is_system)
                .map(|group| (group.id, group.name.as_str()))
                .collect(),
        )
    }
}

/// A row's subtitle: the address, then the contact's user groups, with
/// "Unapproved," or "Blocked," in front (GNOME's `contact_list_row`).
pub fn contact_subtitle(contact: &Contact, names: &GroupNames) -> String {
    let mut subtitle = contact.email.clone();
    let in_groups: Vec<&str> = contact
        .group_ids
        .iter()
        .filter_map(|id| names.0.get(id).copied())
        .collect();
    if !in_groups.is_empty() {
        subtitle.push_str(", ");
        subtitle.push_str(&in_groups.join(", "));
    }
    match contact.status {
        ContactStatus::Suggested => trf!("Unapproved, {details}", details = subtitle),
        ContactStatus::Blocked => trf!("Blocked, {details}", details = subtitle),
        ContactStatus::Approved => subtitle,
    }
}

/// The list's line when nothing is shown: an empty book, or a search that
/// finds nothing.
pub fn empty_list_text(is_searching: bool) -> String {
    if is_searching {
        tr!("No matching contacts")
    } else {
        tr!("No contacts yet. Add someone or send a message.")
    }
}

/// The question before deleting `n` contacts.
pub fn delete_contacts_heading(n: usize) -> String {
    if n == 1 {
        tr!("Delete contact?")
    } else {
        ntr!("Delete {n} contact?", "Delete {n} contacts?", n)
    }
}

/// The toast once `n` contacts are deleted.
pub fn contacts_deleted_toast(n: usize) -> String {
    if n == 1 {
        tr!("Contact deleted")
    } else {
        ntr!("{n} contact deleted", "{n} contacts deleted", n)
    }
}

/// The address the contact editor stores for what was typed in its Email
/// field, or `None` when it does not parse (GNOME marks the field and keeps
/// Save off). "Ada <ada@example.com>" stores `ada@example.com`.
pub fn editor_address(typed: &str) -> Option<String> {
    parse_address_token(typed).map(|address| address.email)
}

/// Whether two addresses are the same for the store: trimmed, ignoring ASCII
/// case (`alcedo-store` `contacts.rs:188-197`, `COLLATE NOCASE`).
fn same_stored_email(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// The contact stored under `email`, by the store's rule.
pub fn find_by_email<'a>(contacts: &'a [Contact], email: &str) -> Option<&'a Contact> {
    contacts
        .iter()
        .find(|contact| same_stored_email(&contact.email, email))
}

/// Whether another contact than `editing` already has `email`: the store
/// would refuse the save as a duplicate.
pub fn is_taken_by_another(
    contacts: &[Contact],
    email: &str,
    editing: Option<alcedo_core::ContactId>,
) -> bool {
    contacts
        .iter()
        .any(|contact| Some(contact.id) != editing && same_stored_email(&contact.email, email))
}

/// The words for a refused save that says the address is taken.
pub fn already_in_contacts() -> String {
    tr!("Already in contacts")
}

/// Whether an engine error is the store refusing a contact save because the
/// address is taken (the exact text `alcedo-store` `contacts.rs:195` sends
/// through the runtime). "identity email already exists" is not it.
pub fn is_duplicate_refusal(message: &str) -> bool {
    message == "store: email already exists"
}

/// Why a typed group name cannot be saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupNameProblem {
    /// Nothing typed yet: Save is off, and nothing needs saying.
    Empty,
    /// The words to show under the field.
    Refused(String),
}

/// The words for a group name that another group has.
pub fn group_name_taken() -> String {
    tr!("A group with this name already exists")
}

/// The name a group may be saved under: trimmed (the store trims it, and
/// `GroupDraft::validate` does not, so " unapproved " would pass it and then
/// be refused as taken), checked by `GroupDraft::validate`, and not the name
/// of another group (the store's `COLLATE NOCASE` rule, which counts the
/// system group too). O(groups).
pub fn check_group_name(
    typed: &str,
    groups: &[ContactGroup],
    editing: Option<GroupId>,
) -> Result<String, GroupNameProblem> {
    let name = typed.trim();
    if name.is_empty() {
        return Err(GroupNameProblem::Empty);
    }
    let draft = GroupDraft {
        id: editing,
        name: name.to_string(),
        member_ids: Vec::new(),
    };
    if let Err(message) = draft.validate() {
        return Err(GroupNameProblem::Refused(message.to_string()));
    }
    let taken = groups
        .iter()
        .any(|group| Some(group.id) != editing && group.name.eq_ignore_ascii_case(name));
    if taken {
        return Err(GroupNameProblem::Refused(group_name_taken()));
    }
    Ok(name.to_string())
}

/// The words for an engine error that is the store refusing a group save,
/// or `None` for any other error. `GroupDraft::validate`'s two texts reach
/// the store already translated, so they are rebuilt the same way; the
/// store's own two are fixed English (`alcedo-store` `contacts.rs:260-318`).
pub fn group_refusal(message: &str) -> Option<String> {
    let invalid = |name: &str| {
        let draft = GroupDraft {
            id: None,
            name: name.to_string(),
            member_ids: Vec::new(),
        };
        draft.validate().err().map(|text| format!("store: {text}"))
    };
    if message == "store: group name already exists" {
        return Some(group_name_taken());
    }
    if message == "store: cannot modify system group" {
        return Some(tr!("This group cannot be changed"));
    }
    [invalid(""), invalid("Unapproved")]
        .into_iter()
        .flatten()
        .find(|text| text == message)
        .map(|text| text.trim_start_matches("store: ").to_string())
}

/// The avatar's letters, as libadwaita's `AdwAvatar` makes them: the first
/// letter, and the first letter after the last space, upper-cased.
pub fn avatar_initials(text: &str) -> String {
    let upper = text.trim().to_uppercase();
    let mut initials: String = upper.chars().take(1).collect();
    if let Some(space) = upper.rfind(' ')
        && let Some(last) = upper[space + 1..].chars().next()
    {
        initials.push(last);
    }
    initials
}

/// Number of avatar colours libadwaita has.
const AVATAR_COLOURS: u32 = 14;

/// The avatar's colour, 1 to 14, as libadwaita picks it: `g_str_hash` of the
/// text (djb2 over signed bytes) modulo 14, plus one.
pub fn avatar_colour(text: &str) -> u8 {
    let hash = text.bytes().fold(5381u32, |hash, byte| {
        // GLib reads the text as `signed char`.
        let signed = byte as i8 as i32 as u32;
        hash.wrapping_shl(5).wrapping_add(hash).wrapping_add(signed)
    });
    // At most 14: fits.
    (hash % AVATAR_COLOURS + 1) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcedo_core::ContactId;
    use chrono::DateTime;

    fn contact(id: i64, name: &str, email: &str, status: ContactStatus, groups: &[i64]) -> Contact {
        Contact {
            id: ContactId(id),
            email: email.to_string(),
            display_name: name.to_string(),
            nickname: String::new(),
            organization: String::new(),
            notes: String::new(),
            status,
            group_ids: groups.iter().copied().map(GroupId).collect(),
            created_at: DateTime::UNIX_EPOCH,
            updated_at: DateTime::UNIX_EPOCH,
            last_used_at: None,
        }
    }

    fn group(id: i64, name: &str, is_system: bool) -> ContactGroup {
        ContactGroup {
            id: GroupId(id),
            name: name.to_string(),
            is_system,
            member_ids: Vec::new(),
            created_at: DateTime::UNIX_EPOCH,
        }
    }

    fn book() -> (Vec<Contact>, Vec<ContactGroup>) {
        let contacts = vec![
            contact(
                2,
                "Alice",
                "alice@example.com",
                ContactStatus::Approved,
                &[3],
            ),
            contact(4, "Bob", "bob@example.com", ContactStatus::Suggested, &[1]),
            contact(
                5,
                "Carol",
                "carol@example.com",
                ContactStatus::Approved,
                &[3],
            ),
            contact(
                8,
                "Daily Deals",
                "deals@offers.example",
                ContactStatus::Blocked,
                &[],
            ),
        ];
        let groups = vec![group(1, "Unapproved", true), group(3, "Family", false)];
        (contacts, groups)
    }

    fn names(listed: &[&Contact]) -> Vec<String> {
        listed
            .iter()
            .map(|c| contact_title(c).to_string())
            .collect()
    }

    #[test]
    fn delete_contacts_heading_single_and_multi() {
        assert_eq!(delete_contacts_heading(1), "Delete contact?");
        assert_eq!(delete_contacts_heading(3), "Delete 3 contacts?");
    }

    #[test]
    fn deleted_toast_counts() {
        assert_eq!(contacts_deleted_toast(1), "Contact deleted");
        assert_eq!(contacts_deleted_toast(2), "2 contacts deleted");
    }

    #[test]
    fn each_filter_shows_its_status_or_group() {
        let (contacts, groups) = book();
        let shown = |filter| names(&visible_contacts(&contacts, &groups, filter, ""));
        assert_eq!(shown(ContactFilter::All).len(), 4);
        assert_eq!(shown(ContactFilter::Approved), ["Alice", "Carol"]);
        assert_eq!(shown(ContactFilter::Unapproved), ["Bob"]);
        assert_eq!(shown(ContactFilter::Blocked), ["Daily Deals"]);
        assert_eq!(shown(ContactFilter::Group(GroupId(3))), ["Alice", "Carol"]);
    }

    #[test]
    fn search_finds_name_email_nickname_and_group_ignoring_case() {
        let (mut contacts, groups) = book();
        contacts[2].nickname = "Caz".into();
        let found = |query| {
            names(&visible_contacts(
                &contacts,
                &groups,
                ContactFilter::All,
                query,
            ))
        };
        assert_eq!(found("ALI"), ["Alice"]);
        assert_eq!(found("offers.example"), ["Daily Deals"]);
        assert_eq!(found("caz"), ["Carol"]);
        assert_eq!(found("fam"), ["Alice", "Carol"]);
        // The Unapproved group's name finds its member, as in GNOME.
        assert_eq!(found("unappr"), ["Bob"]);
        assert!(found("nobody").is_empty());
    }

    #[test]
    fn search_and_filter_combine() {
        let (contacts, groups) = book();
        let shown = visible_contacts(&contacts, &groups, ContactFilter::Approved, "example.com");
        assert_eq!(names(&shown), ["Alice", "Carol"]);
    }

    #[test]
    fn a_row_says_unapproved_or_blocked_first_and_lists_user_groups() {
        let (contacts, groups) = book();
        let names = GroupNames::new(&groups);
        let subtitles: Vec<String> = contacts
            .iter()
            .map(|c| contact_subtitle(c, &names))
            .collect();
        assert_eq!(
            subtitles,
            [
                "alice@example.com, Family",
                "Unapproved, bob@example.com",
                "carol@example.com, Family",
                "Blocked, deals@offers.example",
            ]
        );
    }

    #[test]
    fn a_contact_with_no_name_is_titled_by_its_address() {
        let nameless = contact(9, "", "x@example.com", ContactStatus::Approved, &[]);
        assert_eq!(contact_title(&nameless), "x@example.com");
    }

    #[test]
    fn the_filter_lists_user_groups_after_the_four_statuses() {
        let (_, groups) = book();
        let labels: Vec<String> = filter_choices(&groups)
            .into_iter()
            .map(|(_, l)| l)
            .collect();
        assert_eq!(
            labels,
            ["All", "Approved", "Unapproved", "Blocked", "Family"]
        );
    }

    #[test]
    fn a_filter_on_a_group_that_went_shows_all() {
        let (_, groups) = book();
        assert_eq!(
            filter_in_book(ContactFilter::Group(GroupId(3)), &groups),
            ContactFilter::Group(GroupId(3))
        );
        assert_eq!(
            filter_in_book(ContactFilter::Group(GroupId(99)), &groups),
            ContactFilter::All
        );
        // The system group is no filter choice of its own.
        assert_eq!(
            filter_in_book(ContactFilter::Group(GroupId(1)), &groups),
            ContactFilter::All
        );
    }

    #[test]
    fn the_editor_stores_the_bare_address_of_what_parses() {
        assert_eq!(
            editor_address(" ada@example.com ").as_deref(),
            Some("ada@example.com")
        );
        assert_eq!(
            editor_address("Ada <ada@example.com>").as_deref(),
            Some("ada@example.com")
        );
        assert_eq!(editor_address("not an address"), None);
        assert_eq!(editor_address(""), None);
    }

    #[test]
    fn the_duplicate_rule_is_the_stores_trimmed_and_ascii_case_blind() {
        let (contacts, _) = book();
        assert!(is_taken_by_another(&contacts, " ALICE@example.com", None));
        // Editing Alice keeps her own address.
        assert!(!is_taken_by_another(
            &contacts,
            "alice@example.com",
            Some(ContactId(2))
        ));
        assert!(is_taken_by_another(
            &contacts,
            "alice@example.com",
            Some(ContactId(5))
        ));
        // Not the canonical form: a plus address is someone else.
        assert!(!is_taken_by_another(
            &contacts,
            "alice+news@example.com",
            None
        ));
        assert_eq!(
            find_by_email(&contacts, "Deals@Offers.Example").map(|c| c.id),
            Some(ContactId(8))
        );
    }

    #[test]
    fn only_the_contact_stores_own_duplicate_text_is_a_duplicate_refusal() {
        assert!(is_duplicate_refusal("store: email already exists"));
        assert!(!is_duplicate_refusal(
            "store: identity email already exists"
        ));
        assert!(!is_duplicate_refusal("store: email is required"));
    }

    #[test]
    fn avatars_take_libadwaitas_initials_and_colours() {
        assert_eq!(avatar_initials("Alice"), "A");
        assert_eq!(avatar_initials("daily deals"), "DD");
        assert_eq!(avatar_initials("Ana María de la Peña"), "AP");
        assert_eq!(avatar_initials(" "), "");
        // The colours GNOME's capture 15 shows: Alice lime, Bob and Carol green.
        assert_eq!(avatar_colour("Alice"), 4);
        assert_eq!(avatar_colour("Bob"), 3);
        assert_eq!(avatar_colour("Carol"), 3);
        assert!((1..=14).contains(&avatar_colour("Ünïcödé")));
    }
    #[test]
    fn a_group_name_is_trimmed_checked_and_not_another_groups() {
        let groups = vec![group(1, "Unapproved", true), group(3, "Family", false)];
        assert_eq!(
            check_group_name("  Friends ", &groups, None),
            Ok("Friends".to_string())
        );
        assert_eq!(
            check_group_name("   ", &groups, None),
            Err(GroupNameProblem::Empty)
        );
        // `GroupDraft::validate` alone lets " unapproved " through; the trim
        // makes it the refused name rather than a taken one.
        for typed in ["Unapproved", " unapproved ", "UNAPPROVED"] {
            assert_eq!(
                check_group_name(typed, &groups, None),
                Err(GroupNameProblem::Refused(
                    "Cannot use the name Unapproved".to_string()
                )),
                "{typed:?}"
            );
        }
        let taken = Err(GroupNameProblem::Refused(group_name_taken()));
        assert_eq!(check_group_name("family", &groups, None), taken);
        assert_eq!(check_group_name("family", &groups, Some(GroupId(9))), taken);
        // A group keeps its own name, in any case.
        assert_eq!(
            check_group_name("FAMILY", &groups, Some(GroupId(3))),
            Ok("FAMILY".to_string())
        );
    }

    #[test]
    fn only_the_stores_group_refusals_have_words() {
        assert_eq!(
            group_refusal("store: group name already exists"),
            Some("A group with this name already exists".to_string())
        );
        assert_eq!(
            group_refusal("store: cannot modify system group"),
            Some("This group cannot be changed".to_string())
        );
        assert_eq!(
            group_refusal("store: Cannot use the name Unapproved"),
            Some("Cannot use the name Unapproved".to_string())
        );
        assert_eq!(
            group_refusal("store: Group name is required"),
            Some("Group name is required".to_string())
        );
        assert_eq!(group_refusal("store: email already exists"), None);
        assert_eq!(group_refusal("store: cannot delete system group"), None);
    }
}
