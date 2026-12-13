//! The keys the user can change, as the Keyboard tab and the shortcuts
//! dialog list them (GNOME's `remappable_commands`, `scope_subtitle` and
//! `present_shortcuts_dialog`), and which command a key already belongs to.
//! Everything comes from [`ACTIONS`]: a key is changeable when its binding
//! has an override id.

use std::collections::HashMap;

use alcedo_i18n::trs;

use super::{ACTIONS, ActionSpec, Binding, Category, Overrides};
use crate::contract::{ActionScope, HelpTopic, ShortcutGroupDto, ShortcutRowDto};
use crate::shortcuts::{accel_in_use, key_labels, parse_accelerator, same_key};

/// The categories in the order GNOME's Keyboard page lists them.
const CATEGORIES: [Category; 5] = [
    Category::Mail,
    Category::GoTo,
    Category::Compose,
    Category::Search,
    Category::View,
];

/// A changeable key: its action and binding.
struct Remappable {
    action: &'static ActionSpec,
    binding: &'static Binding,
    id: &'static str,
}

/// Every changeable key, in the table's order (GNOME's catalog order).
fn remappable() -> impl Iterator<Item = Remappable> {
    ACTIONS.iter().flat_map(|action| {
        action.bindings.iter().filter_map(move |binding| {
            Some(Remappable {
                action,
                binding,
                id: binding.override_id?,
            })
        })
    })
}

fn category_of(action: &ActionSpec) -> Option<Category> {
    action.palette.as_ref().map(|palette| palette.category)
}

/// Whether `id` names a changeable key.
pub fn is_remappable(id: &str) -> bool {
    remappable().any(|key| key.id == id)
}

/// The command's name for the changeable key `id`.
pub fn remappable_label(id: &str) -> Option<&'static str> {
    remappable()
        .find(|key| key.id == id)
        .map(|key| (key.action.label)())
}

/// The changeable key `id`'s own default key, if it has one.
pub fn default_key(id: &str) -> Option<&'static str> {
    remappable()
        .find(|key| key.id == id)
        .and_then(|key| key.binding.keys.first().copied())
}

/// Whether `accelerator` is the changeable key `id`'s own default.
pub fn is_default_key(id: &str, accelerator: &str) -> bool {
    let Some(pressed) = parse_accelerator(accelerator) else {
        return false;
    };
    remappable()
        .filter(|key| key.id == id)
        .flat_map(|key| key.binding.keys.iter())
        .filter_map(|default| parse_accelerator(default))
        .any(|default| same_key(&default, &pressed))
}

/// GNOME's words for where a key works; none where it works everywhere.
pub fn scope_subtitle(scope: ActionScope) -> Option<&'static str> {
    match scope {
        ActionScope::List => Some(trs!("When the message list is focused")),
        ActionScope::Palette => Some(trs!("Everywhere except compose and other text fields")),
        ActionScope::App | ActionScope::Window => None,
    }
}

/// Each category's changeable keys, as rows with the key in effect.
fn rows_by_category(overrides: &Overrides) -> Vec<(Category, Vec<ShortcutRowDto>)> {
    let mut groups: Vec<(Category, Vec<ShortcutRowDto>)> = CATEGORIES
        .iter()
        .map(|&category| (category, Vec::new()))
        .collect();
    for key in remappable() {
        let Some(category) = category_of(key.action) else {
            continue;
        };
        let keys = overrides
            .keys(key.binding)
            .first()
            .map_or_else(Vec::new, key_labels);
        let row = ShortcutRowDto {
            action: key.id.to_string(),
            title: (key.action.label)().to_string(),
            subtitle: scope_subtitle(key.binding.scope).map(str::to_string),
            keys,
        };
        if let Some((_, rows)) = groups.iter_mut().find(|(each, _)| *each == category) {
            rows.push(row);
        }
    }
    groups.retain(|(_, rows)| !rows.is_empty());
    groups
}

/// The Keyboard tab's groups: every changeable key, the first group with
/// GNOME's line and help.
pub fn keyboard_groups(overrides: &Overrides) -> Vec<ShortcutGroupDto> {
    rows_by_category(overrides)
        .into_iter()
        .map(|(category, rows)| {
            let is_first = category == Category::Mail;
            ShortcutGroupDto {
                title: category.label().to_string(),
                description: is_first
                    .then(|| trs!("Select a command to change its shortcut.").to_string()),
                help: is_first.then_some(HelpTopic::Keyboard),
                rows,
            }
        })
        .collect()
}

/// The shortcuts dialog's sections: only the commands that have a key.
pub fn shortcut_sections(overrides: &Overrides) -> Vec<ShortcutGroupDto> {
    rows_by_category(overrides)
        .into_iter()
        .filter_map(|(category, mut rows)| {
            rows.retain(|row| !row.keys.is_empty());
            (!rows.is_empty()).then(|| ShortcutGroupDto {
                title: category.label().to_string(),
                description: None,
                help: None,
                rows,
            })
        })
        .collect()
}

/// The name of the command that `accelerator` already runs, other than the
/// key `except` is about: a changeable key in effect (GNOME's
/// `accel_in_use`), else a key that cannot be changed (Delete, the arrows,
/// Ctrl+F, F10), which GNOME binds outside its catalog.
pub fn key_owner(
    accelerator: &str,
    except: &str,
    overrides: &HashMap<String, String>,
) -> Option<&'static str> {
    let defaults = remappable().filter_map(|key| Some((key.id, *key.binding.keys.first()?)));
    if let Some(id) = accel_in_use(accelerator, except, defaults, overrides) {
        return remappable_label(id);
    }
    let pressed = parse_accelerator(accelerator)?;
    let own_action = remappable()
        .find(|key| key.id == except)
        .map(|key| key.action.id);
    ACTIONS
        .iter()
        .filter(|action| Some(action.id) != own_action)
        .find(|action| {
            action
                .bindings
                .iter()
                .filter(|binding| binding.override_id.is_none())
                .flat_map(|binding| binding.keys.iter())
                .filter_map(|fixed| parse_accelerator(fixed))
                .any(|fixed| same_key(&fixed, &pressed))
        })
        .map(|action| (action.label)())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(groups: &[ShortcutGroupDto]) -> Vec<&str> {
        groups.iter().map(|group| group.title.as_str()).collect()
    }

    #[test]
    fn every_changeable_key_has_a_category() {
        for key in remappable() {
            assert!(
                category_of(key.action).is_some(),
                "{} has no category",
                key.id
            );
        }
    }

    /// GNOME's Keyboard page (`11`): Select All, Reply twice (the second
    /// for the list), each with the key in effect.
    #[test]
    fn the_keyboard_tab_lists_gnomes_rows_by_category() {
        let groups = keyboard_groups(&Overrides::default());
        assert_eq!(titles(&groups), ["Mail", "Go to", "Compose", "View"]);
        let mail = &groups[0];
        assert_eq!(
            mail.description.as_deref(),
            Some("Select a command to change its shortcut.")
        );
        assert_eq!(mail.help, Some(HelpTopic::Keyboard));
        let shown: Vec<(&str, Option<&str>, String)> = mail.rows[..3]
            .iter()
            .map(|row| {
                (
                    row.title.as_str(),
                    row.subtitle.as_deref(),
                    row.keys.join("+"),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("Select All", None, "Ctrl+A".to_string()),
                ("Reply", None, "Ctrl+R".to_string()),
                (
                    "Reply",
                    Some("When the message list is focused"),
                    "R".to_string()
                ),
            ]
        );
        assert!(groups[1..].iter().all(|group| group.help.is_none()));
        let count: usize = groups.iter().map(|group| group.rows.len()).sum();
        assert_eq!(count, remappable().count());
    }

    #[test]
    fn a_saved_key_shows_in_the_tab_and_the_dialog() {
        let overrides = Overrides(HashMap::from([(
            "win.mail-reply".to_string(),
            "<Primary>j".to_string(),
        )]));
        let reply = |groups: Vec<ShortcutGroupDto>| {
            groups[0]
                .rows
                .iter()
                .find(|row| row.action == "win.mail-reply")
                .map(|row| row.keys.join("+"))
        };
        assert_eq!(
            reply(keyboard_groups(&overrides)).as_deref(),
            Some("Ctrl+J")
        );
        assert_eq!(
            reply(shortcut_sections(&overrides)).as_deref(),
            Some("Ctrl+J")
        );
    }

    #[test]
    fn the_dialog_leaves_out_a_command_whose_key_is_not_understood() {
        let overrides = Overrides(HashMap::from([(
            "app.quit".to_string(),
            "<Super>q".to_string(),
        )]));
        let sections = shortcut_sections(&overrides);
        assert!(
            sections
                .iter()
                .flat_map(|section| &section.rows)
                .all(|row| row.action != "app.quit")
        );
        let tab = keyboard_groups(&overrides);
        let quit = tab
            .iter()
            .flat_map(|group| &group.rows)
            .find(|row| row.action == "app.quit")
            .expect("the tab keeps the row");
        assert!(quit.keys.is_empty());
    }

    #[test]
    fn a_key_in_use_is_named_by_its_command() {
        let none = HashMap::new();
        assert_eq!(
            key_owner("<Primary>r", "win.mail-select-all", &none),
            Some("Reply")
        );
        assert_eq!(
            key_owner("<Control>n", "win.mail-reply", &none),
            Some("New Message")
        );
        assert_eq!(key_owner("e", "win.mail-reply", &none), Some("Archive"));
        // Keys GNOME binds outside its catalog.
        assert_eq!(key_owner("Delete", "win.mail-reply", &none), Some("Delete"));
        assert_eq!(
            key_owner("<Primary>f", "win.mail-reply", &none),
            Some("Search")
        );
        assert_eq!(
            key_owner("Down", "win.mail-reply", &none),
            Some("Next Message")
        );
        // A command's own keys, and a free key.
        assert_eq!(key_owner("<Primary>r", "win.mail-reply", &none), None);
        assert_eq!(key_owner("Delete", "win.mail-delete", &none), None);
        assert_eq!(key_owner("<Primary>j", "win.mail-reply", &none), None);
    }

    #[test]
    fn a_key_is_its_commands_default_however_it_is_spelled() {
        assert!(is_default_key("win.mail-reply", "<Control>r"));
        assert!(is_default_key(
            "app.keyboard-shortcuts",
            "<Primary>question"
        ));
        assert!(!is_default_key("win.mail-reply", "<Primary>j"));
        assert!(!is_default_key("win.mail-reply", "r"));
    }

    #[test]
    fn only_changeable_keys_can_be_changed() {
        assert!(is_remappable("win.mail-reply"));
        assert!(is_remappable("list.win.mail-reply"));
        assert!(!is_remappable("app.main-menu"));
        assert!(!is_remappable("win.mail-unstar"));
        assert!(!is_remappable("<script>"));
    }
}
