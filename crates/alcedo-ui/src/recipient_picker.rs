//! Multi-select recipient picker for compose To/Cc/Bcc fields.

use alcedo_i18n::{ntr, tr, trf, trs};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use alcedo_core::{Address, GroupId};
use relm4::adw;
use relm4::adw::prelude::*;
use relm4::gtk;
use relm4::gtk::glib;

use crate::recipient_row::{ContactBook, RecipientToken};

pub use alcedo_app::recipient_picker::{PickerItem, PickerKind};

pub fn picker_items(
    book: &ContactBook,
    sent: &[Address],
    query: &str,
    kind: PickerKind,
) -> Vec<PickerItem> {
    alcedo_app::recipient_picker::picker_items(&book.contacts, &book.groups, sent, query, kind)
}

pub fn present_recipient_picker(
    parent: &impl IsA<gtk::Widget>,
    field_title: &str,
    book: &ContactBook,
    sent: &[Address],
    already: &[RecipientToken],
    on_add: impl Fn(Vec<RecipientToken>) + 'static,
) {
    // TRANSLATORS: {field} is "To", "Cc" or "Bcc".
    let dialog_title = trf!("Add to {field}", field = field_title);
    let cancel_btn = gtk::Button::with_label(&tr!("Cancel"));
    let add_btn = gtk::Button::builder()
        .label(tr!("Add"))
        .css_classes(["suggested-action"])
        .sensitive(false)
        .build();

    let search = gtk::SearchEntry::builder()
        .placeholder_text(tr!("Search contacts and addresses"))
        .hexpand(true)
        .build();
    search.set_activates_default(true);

    let kind_group = adw::ToggleGroup::builder().homogeneous(true).build();
    kind_group.add(
        adw::Toggle::builder()
            .label(tr!("All"))
            .tooltip(tr!("All addresses"))
            .build(),
    );
    kind_group.add(
        adw::Toggle::builder()
            .label(tr!("Contacts"))
            .tooltip(tr!("Saved contacts and groups"))
            .build(),
    );
    kind_group.add(
        adw::Toggle::builder()
            .label(tr!("Sent"))
            .tooltip(tr!("Addresses from sent messages"))
            .build(),
    );
    kind_group.set_active(0);

    let listbox = gtk::ListBox::new();
    listbox.set_selection_mode(gtk::SelectionMode::None);

    let empty_label = gtk::Label::builder()
        .label("")
        .css_classes(["dim-label"])
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .justify(gtk::Justification::Center)
        .wrap(true)
        .build();

    let empty_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
    empty_box.set_halign(gtk::Align::Center);
    empty_box.set_valign(gtk::Align::Center);
    empty_box.set_vexpand(true);
    let empty_icon = gtk::Image::from_icon_name("avatar-default-symbolic");
    empty_icon.add_css_class("alcedo-picker-empty");
    empty_icon.set_halign(gtk::Align::Center);
    empty_box.append(&empty_icon);
    empty_box.append(&empty_label);

    let scroller = gtk::ScrolledWindow::builder()
        .min_content_height(280)
        .vexpand(true)
        .child(&listbox)
        .build();

    let content_stack = gtk::Stack::new();
    content_stack.set_vexpand(true);
    content_stack.add_named(&scroller, Some("list"));
    content_stack.add_named(&empty_box, Some("empty"));

    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    body.set_margin_top(12);
    body.set_margin_bottom(12);
    body.set_margin_start(12);
    body.set_margin_end(12);
    body.append(&search);
    body.append(&kind_group);
    body.append(&content_stack);

    let header = adw::HeaderBar::new();
    header.set_show_start_title_buttons(false);
    header.set_show_end_title_buttons(false);
    let title_label = gtk::Label::builder()
        .label(&dialog_title)
        .css_classes(["title"])
        .build();
    header.set_title_widget(Some(&title_label));
    header.pack_start(&cancel_btn);
    header.pack_end(&add_btn);

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&body));

    let dialog = adw::Dialog::builder()
        .title(&dialog_title)
        .content_width(440)
        .content_height(520)
        .default_widget(&add_btn)
        .focus_widget(&search)
        .child(&toolbar)
        .build();

    let book = book.clone();
    let sent = sent.to_vec();
    let already_tokens = already.to_vec();

    let kind: Rc<RefCell<PickerKind>> = Rc::new(RefCell::new(PickerKind::All));
    let selected_people: Rc<RefCell<HashSet<String>>> = Rc::new(RefCell::new(HashSet::new()));
    let selected_groups: Rc<RefCell<HashSet<GroupId>>> = Rc::new(RefCell::new(HashSet::new()));

    let update_add_btn = {
        let add_btn = add_btn.clone();
        let selected_people = selected_people.clone();
        let selected_groups = selected_groups.clone();
        let already_tokens = already_tokens.clone();
        Rc::new(move || {
            let n = count_new_selections(
                &selected_people.borrow(),
                &selected_groups.borrow(),
                &already_tokens,
            );
            if n == 0 {
                add_btn.set_label(&tr!("Add"));
                add_btn.set_sensitive(false);
            } else {
                add_btn.set_label(&ntr!("Add ({n})", "Add ({n})", n));
                add_btn.set_sensitive(true);
            }
        })
    };

    let rebuild = {
        let listbox = listbox.clone();
        let content_stack = content_stack.clone();
        let empty_label = empty_label.clone();
        let search = search.clone();
        let kind = kind.clone();
        let book = book.clone();
        let sent = sent.clone();
        let already_tokens = already_tokens.clone();
        let selected_people = selected_people.clone();
        let selected_groups = selected_groups.clone();
        let update_add_btn = update_add_btn.clone();
        Rc::new(move || {
            let query = search.text().to_string();
            let picker_kind = *kind.borrow();
            let items = picker_items(&book, &sent, &query, picker_kind);

            while let Some(row) = listbox.row_at_index(0) {
                listbox.remove(&row);
            }

            if items.is_empty() {
                let message = if !query.trim().is_empty() {
                    trs!("No matching addresses")
                } else if picker_kind == PickerKind::Sent {
                    trs!("No addresses in Sent yet")
                } else {
                    trs!("No contacts yet. Add someone or send a message.")
                };
                empty_label.set_label(message);
                content_stack.set_visible_child_name("empty");
            } else {
                content_stack.set_visible_child_name("list");
                for item in &items {
                    let (title, subtitle) = match item {
                        PickerItem::Group { name, members, .. } => {
                            let subtitle = ntr!("{n} member", "{n} members", *members);
                            (name.clone(), subtitle)
                        }
                        PickerItem::Person {
                            title,
                            subtitle: sub,
                            from_sent,
                            ..
                        } => {
                            let subtitle = if *from_sent && picker_kind == PickerKind::All {
                                // TRANSLATORS: {details} describes an address; "Sent" means it came from sent mail.
                                trf!("{details} · Sent", details = sub)
                            } else {
                                sub.clone()
                            };
                            (title.clone(), subtitle)
                        }
                    };

                    let row = adw::ActionRow::builder()
                        .use_markup(false)
                        .title(&title)
                        .subtitle(&subtitle)
                        .build();
                    match item {
                        PickerItem::Group { .. } => {
                            let badge = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                            badge.add_css_class("alcedo-picker-group-icon");
                            badge.set_halign(gtk::Align::Center);
                            badge.set_valign(gtk::Align::Center);
                            let icon = gtk::Image::from_icon_name("system-users-symbolic");
                            icon.set_halign(gtk::Align::Center);
                            icon.set_valign(gtk::Align::Center);
                            badge.append(&icon);
                            row.add_prefix(&badge);
                        }
                        PickerItem::Person { .. } => {
                            let avatar = adw::Avatar::builder()
                                .size(32)
                                .show_initials(true)
                                .text(&title)
                                .build();
                            avatar.set_can_focus(false);
                            row.add_prefix(&avatar);
                        }
                    }
                    let check = gtk::CheckButton::builder()
                        .valign(gtk::Align::Center)
                        .build();
                    row.add_suffix(&check);

                    let already_in_field = match item {
                        PickerItem::Group { id, .. } => already_tokens.iter().any(
                            |t| matches!(t, RecipientToken::Group { id: gid, .. } if *gid == *id),
                        ),
                        PickerItem::Person { email, .. } => already_tokens.iter().any(|t| {
                            matches!(t, RecipientToken::Person { email: e, .. }
                                if e.eq_ignore_ascii_case(email))
                        }),
                    };

                    if already_in_field {
                        check.set_active(true);
                        check.set_sensitive(false);
                        row.set_activatable(false);
                    } else {
                        let active = match item {
                            PickerItem::Group { id, .. } => selected_groups.borrow().contains(id),
                            PickerItem::Person { email, .. } => selected_people
                                .borrow()
                                .contains(&email.to_ascii_lowercase()),
                        };
                        check.set_active(active);
                        check.set_sensitive(true);

                        let selected_people = selected_people.clone();
                        let selected_groups = selected_groups.clone();
                        let update_add_btn = update_add_btn.clone();
                        match item {
                            PickerItem::Group { id, .. } => {
                                let group_id = *id;
                                check.connect_toggled(move |btn| {
                                    if !btn.is_sensitive() {
                                        return;
                                    }
                                    if btn.is_active() {
                                        selected_groups.borrow_mut().insert(group_id);
                                    } else {
                                        selected_groups.borrow_mut().remove(&group_id);
                                    }
                                    update_add_btn();
                                });
                            }
                            PickerItem::Person { email, .. } => {
                                let key = email.to_ascii_lowercase();
                                check.connect_toggled(move |btn| {
                                    if !btn.is_sensitive() {
                                        return;
                                    }
                                    if btn.is_active() {
                                        selected_people.borrow_mut().insert(key.clone());
                                    } else {
                                        selected_people.borrow_mut().remove(&key);
                                    }
                                    update_add_btn();
                                });
                            }
                        }
                        row.set_activatable_widget(Some(&check));
                    }

                    listbox.append(&row);
                }
            }

            update_add_btn();
        })
    };

    let rebuild_for_search = rebuild.clone();
    search.connect_search_changed(move |_| rebuild_for_search());

    kind_group.connect_active_notify({
        let kind = kind.clone();
        let rebuild = rebuild.clone();
        move |group| {
            let next = match group.active() {
                1 => PickerKind::Contacts,
                2 => PickerKind::Sent,
                _ => PickerKind::All,
            };
            let mut k = kind.borrow_mut();
            if *k != next {
                *k = next;
                drop(k);
                rebuild();
            }
        }
    });

    rebuild();

    let escape_controller = gtk::EventControllerKey::new();
    escape_controller.set_propagation_phase(gtk::PropagationPhase::Capture);
    escape_controller.connect_key_pressed({
        let dialog = dialog.clone();
        let search = search.clone();
        move |_, key, _, _| {
            if key == gtk::gdk::Key::Escape {
                if search.text().is_empty() {
                    dialog.close();
                } else {
                    search.set_text("");
                }
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        }
    });
    dialog.add_controller(escape_controller);

    cancel_btn.connect_clicked({
        let dialog = dialog.clone();
        move |_| {
            dialog.close();
        }
    });

    add_btn.connect_clicked({
        let dialog = dialog.clone();
        let selected_people = selected_people.clone();
        let selected_groups = selected_groups.clone();
        let book = book.clone();
        let sent = sent.clone();
        move |_| {
            let mut tokens = Vec::new();
            for email in selected_people.borrow().iter() {
                if already_has_person(&already_tokens, email) {
                    continue;
                }
                tokens.push(RecipientToken::Person {
                    email: email.clone(),
                    name: person_name_for_add(&book, &sent, email),
                });
            }
            for id in selected_groups.borrow().iter() {
                if already_has_group(&already_tokens, *id) {
                    continue;
                }
                if let Some(group) = book.groups.iter().find(|g| g.id == *id) {
                    tokens.push(RecipientToken::Group {
                        id: *id,
                        name: group.name.clone(),
                    });
                }
            }
            on_add(tokens);
            dialog.close();
        }
    });

    dialog.present(Some(parent));
}

fn count_new_selections(
    selected_people: &HashSet<String>,
    selected_groups: &HashSet<GroupId>,
    already: &[RecipientToken],
) -> usize {
    selected_people
        .iter()
        .filter(|e| !already_has_person(already, e))
        .count()
        + selected_groups
            .iter()
            .filter(|id| !already_has_group(already, **id))
            .count()
}

fn person_name_for_add(book: &ContactBook, sent: &[Address], email: &str) -> Option<String> {
    if let Some(contact) = book
        .contacts
        .iter()
        .find(|c| c.email.eq_ignore_ascii_case(email))
        && !contact.display_name.is_empty()
    {
        return Some(contact.display_name.clone());
    }
    sent.iter()
        .find(|addr| addr.email.eq_ignore_ascii_case(email))
        .and_then(|addr| addr.name.clone())
        .filter(|name| !name.is_empty())
}

fn already_has_person(already: &[RecipientToken], email: &str) -> bool {
    already.iter().any(
        |t| matches!(t, RecipientToken::Person { email: e, .. } if e.eq_ignore_ascii_case(email)),
    )
}

fn already_has_group(already: &[RecipientToken], id: GroupId) -> bool {
    already
        .iter()
        .any(|t| matches!(t, RecipientToken::Group { id: gid, .. } if *gid == id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcedo_core::{Contact, ContactId, ContactStatus};
    use chrono::Utc;

    fn sample_book() -> ContactBook {
        ContactBook {
            contacts: vec![Contact {
                id: ContactId(1),
                email: "alice@example.com".to_string(),
                display_name: "Alice".to_string(),
                nickname: String::new(),
                organization: String::new(),
                notes: String::new(),
                status: ContactStatus::Approved,
                group_ids: Vec::new(),
                created_at: Utc::now(),
                updated_at: Utc::now(),
                last_used_at: None,
            }],
            groups: Vec::new(),
        }
    }

    fn sample_sent() -> Vec<Address> {
        vec![Address {
            name: Some("Jordan Lee".to_string()),
            email: "jordan@example.com".to_string(),
        }]
    }

    #[test]
    fn add_uses_sent_display_name_when_not_a_contact() {
        let book = sample_book();
        let sent = sample_sent();
        assert_eq!(
            person_name_for_add(&book, &sent, "jordan@example.com").as_deref(),
            Some("Jordan Lee")
        );
        assert_eq!(
            person_name_for_add(&book, &sent, "alice@example.com").as_deref(),
            Some("Alice")
        );
    }

    #[test]
    fn count_new_selections_zero_when_all_already_in_field() {
        let already = vec![
            RecipientToken::Person {
                email: "alice@example.com".to_string(),
                name: Some("Alice".to_string()),
            },
            RecipientToken::Group {
                id: GroupId(2),
                name: "Family".to_string(),
            },
        ];
        let mut people = HashSet::new();
        people.insert("alice@example.com".to_string());
        let mut groups = HashSet::new();
        groups.insert(GroupId(2));
        assert_eq!(count_new_selections(&people, &groups, &already), 0);
    }

    #[test]
    fn count_new_selections_counts_people_and_groups() {
        let already = vec![RecipientToken::Person {
            email: "alice@example.com".to_string(),
            name: Some("Alice".to_string()),
        }];
        let mut people = HashSet::new();
        people.insert("alice@example.com".to_string());
        people.insert("carol@example.com".to_string());
        let mut groups = HashSet::new();
        groups.insert(GroupId(2));
        assert_eq!(count_new_selections(&people, &groups, &already), 2);
    }

    #[test]
    fn count_new_selections_ignores_already_added_case_insensitively() {
        let already = vec![RecipientToken::Person {
            email: "Alice@example.com".to_string(),
            name: Some("Alice".to_string()),
        }];
        let mut people = HashSet::new();
        people.insert("alice@example.com".to_string());
        assert_eq!(
            count_new_selections(&people, &groups_default(), &already),
            0
        );
    }

    fn groups_default() -> HashSet<GroupId> {
        HashSet::new()
    }
}
