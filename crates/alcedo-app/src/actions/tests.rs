use std::collections::HashSet;

use alcedo_core::{AccountId, Contact, ContactId, ContactStatus, Folder, FolderId, SpecialUse};
use chrono::DateTime;

use super::menus::laid_out_ids;
use super::*;
use crate::contract::{MenuItemDto, PaletteRowDto, Target, ToggleState};
use crate::message_list::columns::user_column_ids;

fn overriding(id: &str, accelerator: &str) -> ActionContext {
    ActionContext {
        overrides: Overrides::saved(&[format!("{id}\u{1f}{accelerator}")]),
        ..ActionContext::default()
    }
}

fn keys_of(context: &ActionContext, id: &str) -> Vec<(ActionScope, String)> {
    action_dtos(&context.overrides)
        .into_iter()
        .filter(|action| action.id == id)
        .flat_map(|action| {
            action
                .keys
                .into_iter()
                .map(move |key| (action.scope, crate::shortcuts::key_labels(&key).join("+")))
        })
        .collect()
}

fn account_folder(id: i64, name: &str, special: SpecialUse) -> Folder {
    Folder {
        id: FolderId(id),
        account_id: AccountId(Default::default()),
        imap_name: name.into(),
        delimiter: "/".into(),
        special,
        selectable: true,
        uidvalidity: None,
        uidnext: None,
        highest_modseq: None,
        unread: 0,
        total: 0,
    }
}

fn contact(email: &str, name: &str, status: ContactStatus) -> Contact {
    Contact {
        id: ContactId(1),
        email: email.into(),
        display_name: name.into(),
        nickname: String::new(),
        organization: String::new(),
        notes: String::new(),
        status,
        group_ids: Vec::new(),
        created_at: DateTime::UNIX_EPOCH,
        updated_at: DateTime::UNIX_EPOCH,
        last_used_at: None,
    }
}

fn rows(query: &str, sources: &PaletteSources<'_>) -> Vec<PaletteRowDto> {
    palette_rows(query, &ActionContext::default(), sources)
}

/// The folder rows, which follow whatever commands match too.
fn folder_rows_of(query: &str, sources: &PaletteSources<'_>) -> Vec<PaletteRowDto> {
    let mut found = rows(query, sources);
    found.retain(|row| row.action.starts_with("go-folder:"));
    found
}

const NOTHING: PaletteSources<'static> = PaletteSources {
    accounts: &[],
    contacts: &[],
    spaces: &[],
};

#[test]
fn every_default_key_is_understood_and_belongs_to_one_action() {
    let mut ids = HashSet::new();
    let mut keys = HashSet::new();
    for action in ACTIONS {
        assert!(ids.insert(action.id), "{} listed twice", action.id);
        for accelerator in action.bindings.iter().flat_map(|binding| binding.keys) {
            let parsed = parse_accelerator(accelerator);
            assert!(parsed.is_some(), "{accelerator} does not parse");
            assert!(keys.insert(format!("{parsed:?}")), "{accelerator} is taken");
        }
    }
}

#[test]
fn every_item_a_menu_or_button_lays_out_is_an_action() {
    for id in laid_out_ids() {
        assert!(find(id).is_some(), "{id} is not an action");
    }
}

#[test]
fn saved_key_replaces_the_default_only_in_its_own_place() {
    let context = overriding("win.mail-reply", "<Primary><Shift>e");

    assert_eq!(
        keys_of(&context, "win.mail-reply"),
        [
            (ActionScope::Window, "Shift+Ctrl+E".to_string()),
            (ActionScope::List, "R".to_string()),
        ]
    );
}

#[test]
fn saved_key_that_is_not_understood_leaves_the_action_without_one() {
    let context = overriding("win.mail-archive", "<Super>e");

    assert_eq!(keys_of(&context, "win.mail-archive"), []);
}

#[test]
fn delete_key_stays_when_the_delete_shortcut_is_changed() {
    let context = overriding("win.mail-delete", "x");

    assert_eq!(
        keys_of(&context, "win.mail-delete"),
        [
            (ActionScope::List, "X".to_string()),
            (ActionScope::List, "Delete".to_string()),
        ]
    );
}

#[test]
fn menus_show_the_keys_that_work_anywhere_and_follow_the_saved_ones() {
    let menu = main_menu_dto(&overriding("app.quit", "<Primary>w"));
    let shortcut = |action: &str| {
        menu.items()
            .find(|item| item.action == action)
            .and_then(|item| item.shortcut.clone())
    };

    assert_eq!(shortcut("app.quit").as_deref(), Some("Ctrl+W"));
    assert_eq!(shortcut("app.help").as_deref(), Some("F1"));
}

#[test]
fn message_submenu_shows_no_keys() {
    let menu = main_menu_dto(&ActionContext::default());
    let message = menu
        .items()
        .find(|item| item.action == "submenu.message")
        .and_then(|item| item.submenu.as_ref())
        .expect("message submenu");

    assert!(
        message
            .iter()
            .flat_map(|section| &section.items)
            .all(|item| item.shortcut.is_none())
    );
}

#[test]
fn view_submenu_marks_the_switches_that_are_on() {
    let menu = main_menu_dto(&ActionContext {
        rail_visible: true,
        grouped: true,
        ..ActionContext::default()
    });
    let view = menu
        .items()
        .find(|item| item.action == "submenu.view")
        .and_then(|item| item.submenu.as_ref())
        .expect("view submenu");
    let switches: Vec<(&str, bool)> = view
        .iter()
        .flat_map(|section| &section.items)
        .filter_map(|item| Some((item.action.as_str(), item.checked?)))
        .collect();

    assert_eq!(
        switches,
        [
            ("app.toggle-rail", true),
            ("app.toggle-preview", false),
            ("app.message-list-mode", true),
            ("app.reading-pane-right", true),
            ("app.reading-pane-bottom", false),
        ]
    );
}

#[test]
fn action_that_cannot_run_now_asks_for_nothing() {
    let context = ActionContext::default();

    assert_eq!(resolve("win.mail-delete", &context), Some(None));
    assert_eq!(resolve("app.compose", &context), Some(None));
    assert_eq!(resolve("no.such-action", &context), None);
    assert_eq!(resolve("go-folder:inbox", &context), None);
}

#[test]
fn palette_rows_beyond_the_table_resolve_to_their_intents() {
    let context = ActionContext::default();

    assert_eq!(
        resolve("search.op.from", &context),
        Some(Some(Intent::InsertSearchOperator {
            token: "from:".into()
        }))
    );
    assert_eq!(
        resolve("go-folder:7", &context),
        Some(Some(Intent::SelectView {
            view: ViewKey::Folder { id: FolderId(7) }
        }))
    );
}

#[test]
fn palette_keys_close_it_when_it_is_open() {
    let context = ActionContext {
        is_palette_open: true,
        ..ActionContext::default()
    };

    assert_eq!(resolve(COMMAND_PALETTE, &context), Some(None));
}

#[test]
fn empty_palette_lists_commands_by_heading_then_name() {
    let listed = rows("", &NOTHING);
    let headings: Vec<&str> = listed.iter().map(|row| row.subtitle.as_str()).collect();
    let mut grouped = headings.clone();
    grouped.dedup();

    assert_eq!(grouped, ["Mail", "Go to", "Compose", "Search", "View"]);
    let mail: Vec<&str> = listed
        .iter()
        .take_while(|row| row.subtitle == "Mail")
        .map(|row| row.label.as_str())
        .collect();
    assert!(mail.is_sorted(), "{mail:?}");
}

#[test]
fn typed_words_find_commands_by_their_other_names() {
    let first = rows("expunge", &NOTHING).remove(0);

    assert_eq!(first.action, "win.mail-delete-permanently");
    assert_eq!(first.keys, ["Shift", "Delete"]);
    assert!(!first.enabled);
}

#[test]
fn folders_are_listed_only_once_something_is_typed() {
    let folders = [account_folder(3, "Receipts", SpecialUse::Other)];
    let accounts = [("sam@example.com", folders.as_slice())];
    let sources = PaletteSources {
        accounts: &accounts,
        contacts: &[],
        spaces: &[],
    };

    assert!(folder_rows_of("", &sources).is_empty());
    let found = folder_rows_of("receip", &sources);
    assert_eq!(found[0].action, "go-folder:3");
    assert_eq!(found[0].subtitle, "sam@example.com");
}

#[test]
fn folders_name_their_account_when_there_are_several() {
    let first = [account_folder(1, "Receipts", SpecialUse::Other)];
    let second = [account_folder(2, "Travel", SpecialUse::Other)];
    let accounts = [
        ("a@example.com", first.as_slice()),
        ("b@example.com", second.as_slice()),
    ];
    let found = folder_rows_of(
        "travel",
        &PaletteSources {
            accounts: &accounts,
            contacts: &[],
            spaces: &[],
        },
    );

    assert_eq!(found[0].label, "b@example.com / Travel");
}

#[test]
fn only_approved_people_are_offered_and_not_before_writing_exists() {
    let contacts = [
        contact("pat@example.com", "Pat", ContactStatus::Approved),
        contact("pam@example.com", "Pam", ContactStatus::Suggested),
    ];
    let found = rows(
        "pa",
        &PaletteSources {
            accounts: &[],
            contacts: &contacts,
            spaces: &[],
        },
    );
    let people: Vec<(&str, bool)> = found
        .iter()
        .filter(|row| row.action == "compose-to:pat@example.com")
        .map(|row| (row.subtitle.as_str(), row.enabled))
        .collect();

    assert_eq!(people, [("pat@example.com", false)]);
}

#[test]
fn column_menu_switches_every_column_and_keeps_the_last_text_one() {
    let context = ActionContext {
        visible_columns: ["unread", "subject"].map(String::from).into(),
        ..ActionContext::default()
    };
    let menu = column_menu_dto(&context);
    let listed: Vec<&str> = menu
        .items()
        .filter_map(|item| item.action.strip_prefix("cols."))
        .collect();
    assert_eq!(listed, user_column_ids().collect::<Vec<_>>());
    let item =
        |action: &str| -> &MenuItemDto { menu.items().find(|item| item.action == action).unwrap() };
    assert_eq!(item("cols.subject").checked, Some(true));
    assert!(!item("cols.subject").enabled);
    assert_eq!(item("cols.from").checked, Some(false));
    assert!(item("cols.from").enabled);
}

#[test]
fn row_menu_offers_star_only_while_something_has_none() {
    let enabled = |any_unstarred| {
        row_menu_dto(&ActionContext {
            selected: 1,
            any_unstarred,
            any_starred: true,
            ..ActionContext::default()
        })
        .items()
        .find(|item| item.action == "win.mail-star")
        .expect("star item")
        .enabled
    };
    assert!(enabled(true));
    assert!(!enabled(false));
}

#[test]
fn star_key_unstars_only_when_every_selected_message_has_a_star() {
    let wanted = |any_unstarred| {
        resolve(
            "win.mail-star",
            &ActionContext {
                any_unstarred,
                any_starred: true,
                ..ActionContext::default()
            },
        )
    };
    let flagged = |flagged| {
        Some(Some(Intent::SetFlagged {
            target: Target::Selection,
            flagged,
        }))
    };
    assert_eq!(wanted(true), flagged(true));
    assert_eq!(wanted(false), flagged(false));
}

#[test]
fn get_pro_is_in_the_main_menu_until_pro_is_installed() {
    let has_get_pro = |context: &ActionContext| {
        main_menu_dto(context)
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .any(|item| item.action == "app.get-pro")
    };

    assert!(has_get_pro(&ActionContext::default()));
    assert!(!has_get_pro(&ActionContext {
        pro_installed: true,
        ..ActionContext::default()
    }));
}

fn selecting(selected: u32, total: u32) -> ActionContext {
    ActionContext {
        total,
        selected,
        any_unseen: true,
        any_unstarred: true,
        any_not_archive: true,
        ..ActionContext::default()
    }
}

#[test]
fn selection_bar_shows_only_while_several_are_selected() {
    assert_eq!(selection_bar_dto(&selecting(0, 10)), None);
    assert_eq!(selection_bar_dto(&selecting(1, 10)), None);
    assert!(selection_bar_dto(&selecting(2, 10)).is_some());
}

#[test]
fn selection_bar_counts_with_a_thousands_separator() {
    let bar = selection_bar_dto(&selecting(50_000, 50_000)).unwrap();
    assert_eq!(bar.label, "50,000 selected");
}

#[test]
fn selection_bar_read_button_marks_read_until_all_are_read() {
    let toggle = |any_seen, any_unseen| {
        let context = ActionContext {
            any_seen,
            any_unseen,
            ..selecting(3, 10)
        };
        selection_bar_dto(&context).unwrap().read
    };

    let unread = toggle(false, true);
    assert_eq!(unread.state, ToggleState::Off);
    assert_eq!(unread.button.action, "win.mail-mark-read");
    assert_eq!(unread.button.icon, ActionIcon::Mail);

    let read = toggle(true, false);
    assert_eq!(read.state, ToggleState::On);
    assert_eq!(read.button.action, "win.mail-mark-unread");
    assert_eq!(read.button.icon, ActionIcon::MailRead);

    let mixed = toggle(true, true);
    assert_eq!(mixed.state, ToggleState::Mixed);
    assert_eq!(mixed.button.action, "win.mail-mark-read");
    assert_eq!(
        mixed.button.tooltip,
        "Mixed read state — click to mark all read or unread"
    );
    assert!(mixed.button.enabled);
}

#[test]
fn selection_bar_star_button_unstars_only_when_all_are_starred() {
    let toggle = |any_starred, any_unstarred| {
        let context = ActionContext {
            any_starred,
            any_unstarred,
            ..selecting(3, 10)
        };
        selection_bar_dto(&context).unwrap().star
    };

    assert_eq!(toggle(false, true).button.action, "win.mail-star");
    assert_eq!(toggle(true, true).button.action, "win.mail-star");
    assert_eq!(toggle(true, true).state, ToggleState::Mixed);
    let starred = toggle(true, false);
    assert_eq!(starred.state, ToggleState::On);
    assert_eq!(starred.button.action, "win.mail-unstar");
    assert_eq!(starred.button.label, "Unstar");
}

#[test]
fn selection_bar_buttons_follow_what_the_actions_allow() {
    // Everything is selected and already filed in the archive.
    let context = ActionContext {
        any_not_archive: false,
        ..selecting(10, 10)
    };
    let bar = selection_bar_dto(&context).unwrap();

    assert!(!bar.select_all.enabled);
    assert!(!bar.archive.enabled);
    assert!(bar.delete.enabled);

    let partly = selection_bar_dto(&selecting(2, 10)).unwrap();
    assert!(partly.select_all.enabled);
    assert!(partly.archive.enabled);
}

#[test]
fn selection_bar_actions_are_actions_of_the_table() {
    let bar = selection_bar_dto(&selecting(2, 10)).unwrap();
    for id in [
        &bar.read.button.action,
        &bar.star.button.action,
        &bar.archive.action,
        &bar.delete.action,
        &bar.select_all.action,
    ] {
        assert!(find(id).is_some(), "{id} is not an action");
    }
}
