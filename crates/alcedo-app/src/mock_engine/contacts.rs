//! How the mock answers the contact commands: as `alcedo-sync`'s runtime does
//! (`runtime.rs:347-396`, 770-847), over the store's checks
//! (`alcedo-store/src/contacts.rs`), on the demo's address book in memory.
//! `alcedo-core`'s pure helpers do the changes they cover (`*_in_memory`,
//! `GroupDraft::validate`); the store's own checks have no helper and are
//! copied here, each naming its line.
//!
//! Events, in the engine's order: after a change to a contact, the address
//! book, every account's unread counts and the unified-inbox list
//! (`refresh_virtual_inboxes`); after a change to a group, the address book
//! only. A refusal is one `Error` with no account, worded as the store words
//! it ("store: …"), and changes nothing.
//!
//! Not modelled: a write the store leaves half done. The store writes a
//! contact (or renames a group) before it adds the memberships, so a draft
//! naming an unknown group (or contact) fails on the foreign key after the
//! first write; here nothing is written.

use std::collections::BTreeSet;

use alcedo_core::{
    Contact, ContactDraft, ContactGroup, ContactId, ContactStatus, GroupDraft, GroupId, SyncEvent,
    UNAPPROVED_GROUP_ID, block_contact_in_memory, canonical_email, promote_contact_in_memory,
    remove_contacts_in_memory,
};
use alcedo_i18n::tr;

use super::EngineState;
use super::moves::error;

/// SQLite's refusal of a membership whose group or contact does not exist,
/// as the store reports it (`StoreError::Sqlite`; foreign keys are on,
/// `alcedo-store/src/schema.rs:214`).
const FOREIGN_KEY_FAILED: &str = "store: sqlite: FOREIGN KEY constraint failed";

/// `query_row` finding no row, as the store reports it.
const NO_ROW: &str = "store: sqlite: Query returned no rows";

impl EngineState {
    /// `upsert_contact` (`runtime.rs:770-779`).
    pub(super) fn upsert_contact(&mut self, draft: ContactDraft) -> Vec<SyncEvent> {
        match self.write_contact(draft) {
            Ok(()) => self.contact_change_events(),
            Err(message) => vec![error(None, &message)],
        }
    }

    /// `delete_contacts` (`runtime.rs:781-793`): an empty list changes
    /// nothing, and the runtime still sends the unified inbox.
    pub(super) fn delete_contacts(&mut self, ids: &[ContactId]) -> Vec<SyncEvent> {
        if ids.is_empty() {
            return vec![self.unified_inbox_list()];
        }
        let (contacts, groups) = self.address_book();
        remove_contacts_in_memory(contacts, groups, ids);
        self.contact_change_events()
    }

    /// `upsert_group` (`runtime.rs:795-803`).
    pub(super) fn upsert_group(&mut self, draft: GroupDraft) -> Vec<SyncEvent> {
        match self.write_group(draft) {
            Ok(()) => vec![self.contacts_changed()],
            Err(message) => vec![error(None, &message)],
        }
    }

    /// The runtime refuses the Unapproved group itself (`runtime.rs:366-371`),
    /// then the store refuses any other system group and deletes the rest,
    /// with its memberships (`contacts.rs:338-356`; an unknown id deletes
    /// nothing and still succeeds).
    pub(super) fn delete_group(&mut self, id: GroupId) -> Vec<SyncEvent> {
        if id == UNAPPROVED_GROUP_ID {
            return vec![error(None, &tr!("Cannot delete the Unapproved group"))];
        }
        let (contacts, groups) = self.address_book();
        if groups.iter().any(|group| group.id == id && group.is_system) {
            return vec![error(None, "store: cannot delete system group")];
        }
        groups.retain(|group| group.id != id);
        for contact in contacts.iter_mut() {
            contact.group_ids.retain(|group| *group != id);
        }
        vec![self.contacts_changed()]
    }

    /// `promote_contact` (`runtime.rs:815-824`, store `contacts.rs:358-372`).
    pub(super) fn promote_contact(&mut self, id: ContactId) -> Vec<SyncEvent> {
        self.restatus_contact(id, promote_contact_in_memory)
    }

    /// `block_contact` (`runtime.rs:826-835`, store `contacts.rs:374-388`).
    pub(super) fn block_contact(&mut self, id: ContactId) -> Vec<SyncEvent> {
        self.restatus_contact(id, block_contact_in_memory)
    }

    /// `allow_sender` (`runtime.rs:837-847`, store `contacts.rs:390-426`):
    /// the contact with the same canonical address is approved (its stored
    /// name stays as it was: the store changes only the copy it returns);
    /// with none, a new approved contact in no group.
    pub(super) fn allow_sender(&mut self, email: &str, display_name: &str) -> Vec<SyncEvent> {
        let wanted = canonical_email(email);
        let (contacts, _) = self.address_book();
        let existing = wanted.as_ref().and_then(|wanted| {
            contacts
                .iter()
                .find(|contact| canonical_email(&contact.email).as_ref() == Some(wanted))
                .map(|contact| contact.id)
        });
        if let Some(id) = existing {
            return self.promote_contact(id);
        }
        self.upsert_contact(ContactDraft {
            id: None,
            email: email.to_string(),
            display_name: display_name.to_string(),
            nickname: String::new(),
            organization: String::new(),
            notes: String::new(),
            status: ContactStatus::Approved,
            group_ids: Vec::new(),
        })
    }

    /// Promote or block: the store's `UPDATE` changes no row for an unknown
    /// id, and reading the contact back then fails.
    fn restatus_contact(
        &mut self,
        id: ContactId,
        change: fn(&mut [Contact], &mut [ContactGroup], ContactId),
    ) -> Vec<SyncEvent> {
        let now = (self.clock)();
        let (contacts, groups) = self.address_book();
        let Some(contact) = contacts.iter_mut().find(|contact| contact.id == id) else {
            return vec![error(None, "store: contact not found")];
        };
        contact.updated_at = now;
        change(contacts, groups, id);
        self.contact_change_events()
    }

    /// The store's `upsert_contact` (`contacts.rs:188-245`): the address is
    /// trimmed and lower-cased, must not be empty, and no other contact may
    /// have it (`COLLATE NOCASE`, not the canonical form); a new contact
    /// takes the next row id. Its groups are replaced by the draft's.
    fn write_contact(&mut self, draft: ContactDraft) -> Result<(), String> {
        let email = draft.email.trim().to_ascii_lowercase();
        if email.is_empty() {
            return Err("store: email is required".to_string());
        }
        let now = (self.clock)();
        let (contacts, groups) = self.address_book();
        if contacts.iter().any(|contact| {
            Some(contact.id) != draft.id && contact.email.eq_ignore_ascii_case(&email)
        }) {
            return Err("store: email already exists".to_string());
        }
        let wanted_groups: BTreeSet<GroupId> = draft.group_ids.iter().copied().collect();
        let known_groups: BTreeSet<GroupId> = groups.iter().map(|group| group.id).collect();
        if !wanted_groups.is_subset(&known_groups) {
            return Err(FOREIGN_KEY_FAILED.to_string());
        }
        let id = match draft.id {
            Some(id) => {
                let Some(contact) = contacts.iter_mut().find(|contact| contact.id == id) else {
                    // The UPDATE matches no row; a membership for it breaks
                    // the foreign key, and with none the read-back finds
                    // nothing.
                    return Err(if wanted_groups.is_empty() {
                        "store: contact not found after upsert".to_string()
                    } else {
                        FOREIGN_KEY_FAILED.to_string()
                    });
                };
                contact.email = email;
                contact.display_name = draft.display_name;
                contact.nickname = draft.nickname;
                contact.organization = draft.organization;
                contact.notes = draft.notes;
                contact.status = draft.status;
                contact.updated_at = now;
                id
            }
            None => {
                let id = ContactId(contacts.iter().map(|c| c.id.0).max().unwrap_or(0) + 1);
                contacts.push(Contact {
                    id,
                    email,
                    display_name: draft.display_name,
                    nickname: draft.nickname,
                    organization: draft.organization,
                    notes: draft.notes,
                    status: draft.status,
                    group_ids: Vec::new(),
                    created_at: now,
                    updated_at: now,
                    last_used_at: None,
                });
                id
            }
        };
        set_groups_of_contact(contacts, groups, id, &wanted_groups);
        Ok(())
    }

    /// The store's `upsert_group` (`contacts.rs:260-318`): `GroupDraft::
    /// validate` first, then for an existing group: it must exist, not be a
    /// system group, and no other group may have the name (`COLLATE
    /// NOCASE`); for a new one only the name check. Members are replaced by
    /// the draft's.
    fn write_group(&mut self, draft: GroupDraft) -> Result<(), String> {
        draft
            .validate()
            .map_err(|message| format!("store: {message}"))?;
        let name = draft.name.trim().to_string();
        let now = (self.clock)();
        let (contacts, groups) = self.address_book();
        let name_taken = |groups: &[ContactGroup], other_than: Option<GroupId>| {
            groups
                .iter()
                .any(|group| Some(group.id) != other_than && group.name.eq_ignore_ascii_case(&name))
        };
        let members: BTreeSet<ContactId> = draft.member_ids.iter().copied().collect();
        let known: BTreeSet<ContactId> = contacts.iter().map(|contact| contact.id).collect();
        let id = match draft.id {
            Some(id) => {
                let Some(group) = groups.iter().find(|group| group.id == id) else {
                    return Err(NO_ROW.to_string());
                };
                if group.is_system {
                    return Err("store: cannot modify system group".to_string());
                }
                if name_taken(groups, Some(id)) {
                    return Err("store: group name already exists".to_string());
                }
                if !members.is_subset(&known) {
                    return Err(FOREIGN_KEY_FAILED.to_string());
                }
                if let Some(group) = groups.iter_mut().find(|group| group.id == id) {
                    group.name = name;
                }
                id
            }
            None => {
                if name_taken(groups, None) {
                    return Err("store: group name already exists".to_string());
                }
                if !members.is_subset(&known) {
                    return Err(FOREIGN_KEY_FAILED.to_string());
                }
                let id = GroupId(groups.iter().map(|g| g.id.0).max().unwrap_or(0) + 1);
                groups.push(ContactGroup {
                    id,
                    name,
                    is_system: false,
                    member_ids: Vec::new(),
                    created_at: now,
                });
                id
            }
        };
        set_members_of_group(contacts, groups, id, &members);
        Ok(())
    }

    /// The address book, the unread counts of every account, and the unified
    /// inbox: what the engine sends after a contact changes (the counts and
    /// the inbox can depend on who is approved or blocked).
    fn contact_change_events(&mut self) -> Vec<SyncEvent> {
        let mut events = vec![self.contacts_changed()];
        events.extend(self.all_unread_counts());
        events.push(self.unified_inbox_list());
        events
    }
}

/// `replace_contact_groups` (`contacts.rs:170-186`), on both sides of the
/// membership: the contact's groups, and each group's members (both in id
/// order, as the store reads them).
fn set_groups_of_contact(
    contacts: &mut [Contact],
    groups: &mut [ContactGroup],
    id: ContactId,
    wanted: &BTreeSet<GroupId>,
) {
    if let Some(contact) = contacts.iter_mut().find(|contact| contact.id == id) {
        contact.group_ids = wanted.iter().copied().collect();
    }
    for group in groups.iter_mut() {
        group.member_ids.retain(|member| *member != id);
        if wanted.contains(&group.id) {
            group.member_ids.push(id);
            group.member_ids.sort();
        }
    }
}

/// `replace_group_members` (`contacts.rs:320-336`), on both sides of the
/// membership.
fn set_members_of_group(
    contacts: &mut [Contact],
    groups: &mut [ContactGroup],
    id: GroupId,
    members: &BTreeSet<ContactId>,
) {
    if let Some(group) = groups.iter_mut().find(|group| group.id == id) {
        group.member_ids = members.iter().copied().collect();
    }
    for contact in contacts.iter_mut() {
        contact.group_ids.retain(|group| *group != id);
        if members.contains(&contact.id) {
            contact.group_ids.push(id);
            contact.group_ids.sort();
        }
    }
}
