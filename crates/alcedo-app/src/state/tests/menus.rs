//! The main menu, the command palette and the header buttons.

use super::session::{Session, select_rows, special_folder};
use super::*;
use crate::actions::{find, main_menu_dto};
use crate::contract::{MenuAnchor, MenuDto, MenuItemDto, MenuSectionDto, PaletteDto, SearchScope};
use crate::state::selecting::action_context;

fn snapshot_menu(session: &Session) -> Option<MenuDto> {
    session.state.snapshot(0, &base()).menu
}

fn palette(session: &Session) -> Option<PaletteDto> {
    session.state.snapshot(0, &base()).palette
}

fn run_action(session: &mut Session, id: &str) -> Outcome {
    session.apply(Intent::RunAction { id: id.into() })
}

fn saved_settings(out: &Outcome) -> Option<&SettingsDto> {
    out.effects.iter().find_map(|effect| match effect {
        Effect::SaveSettings { settings } => Some(settings.as_ref()),
        _ => None,
    })
}

#[test]
fn the_main_menu_keys_open_it_and_close_it_again() {
    let mut session = Session::inbox();

    run_action(&mut session, "app.main-menu");
    let menu = snapshot_menu(&session).expect("the main menu");
    assert_eq!(menu.anchor, MenuAnchor::MainButton);

    run_action(&mut session, "app.main-menu");
    assert_eq!(snapshot_menu(&session), None);
}

#[test]
fn a_command_run_from_the_palette_closes_it() {
    let mut session = Session::inbox();
    run_action(&mut session, "app.command-palette");
    assert!(palette(&session).is_some());

    run_action(&mut session, "win.mail-select-all");

    assert_eq!(palette(&session), None);
    assert_eq!(session.selected().len(), session.ids().len());
}

#[test]
fn the_palette_keys_close_the_open_palette() {
    let mut session = Session::inbox();
    run_action(&mut session, "app.command-palette");

    run_action(&mut session, "app.command-palette");

    assert_eq!(palette(&session), None);
}

#[test]
fn typing_in_the_palette_narrows_its_rows_and_a_closed_one_is_ignored() {
    let mut session = Session::inbox();
    run_action(&mut session, "app.command-palette");
    let id = palette(&session).expect("palette").id;

    session.apply(Intent::FilterPalette {
        id,
        query: "expunge".into(),
    });
    let rows = palette(&session).expect("palette").rows;
    assert_eq!(rows[0].action, "win.mail-delete-permanently");
    assert!(rows[0].enabled);

    session.apply(Intent::ClosePalette { id });
    let late = session.apply(Intent::FilterPalette {
        id,
        query: "x".into(),
    });
    assert!(late.patches.is_empty());
}

#[test]
fn an_overlong_palette_query_is_refused() {
    let mut session = Session::inbox();
    run_action(&mut session, "app.command-palette");
    let id = palette(&session).expect("palette").id;

    let refused = session.state.apply_intent(
        Intent::FilterPalette {
            id,
            query: "x".repeat(201),
        },
        &base(),
    );

    assert_eq!(refused.unwrap_err(), IntentError::QueryTooLong);
}

#[test]
fn switching_previews_off_is_saved_and_shown() {
    let mut session = Session::inbox();

    let out = run_action(&mut session, "app.toggle-preview");

    assert!(!saved_settings(&out).expect("saved").show_message_preview);
    assert!(out.patches.iter().any(|patch| matches!(
        patch,
        PatchKind::Settings { settings } if !settings.show_message_preview
    )));
}

#[test]
fn hiding_the_app_rail_is_saved() {
    let mut session = Session::inbox();

    let out = run_action(&mut session, "app.toggle-rail");

    assert!(!saved_settings(&out).expect("saved").rail_visible);
}

#[test]
fn picking_a_search_operator_adds_it_to_the_search_and_keeps_the_cursor_at_the_end() {
    let mut session = Session::inbox();
    session.apply(Intent::Search {
        query: "is:starred report".into(),
        scope: SearchScope::All,
        filter: None,
    });
    session.answer();

    let out = run_action(&mut session, "search.op.is-unstarred");

    let search = session.state.list_meta().search.expect("a search");
    assert_eq!(search.query, "report is:unstarred");
    assert_eq!(search.scope, SearchScope::All);
    assert!(matches!(
        out.patches.last(),
        Some(PatchKind::FocusSearch { select_all: false })
    ));
}

#[test]
fn sync_folder_during_a_search_asks_about_the_folder_searched_from() {
    let mut session = Session::inbox();
    let ViewKey::Folder { id: inbox } = session.state.view else {
        panic!("the inbox");
    };
    session.apply(Intent::Search {
        query: "report".into(),
        scope: SearchScope::All,
        filter: None,
    });
    session.answer();

    let out = run_action(&mut session, "win.mail-sync-folder");

    assert!(sent(&out, UiCommand::SyncFolder(inbox)));
}

#[test]
fn edit_folder_is_offered_only_for_a_folder_that_can_be_renamed() {
    let fixture = MockFixture::standard(base());
    let inbox = special_folder(&fixture, 0, SpecialUse::Inbox);
    let projects = fixture.folders[0]
        .1
        .iter()
        .find(|folder| folder.imap_name == "Projects")
        .expect("Alice has Projects")
        .id;
    let can_edit = |folder| {
        let mut session = Session::new(
            MockFixture::standard(base()),
            ViewKey::Folder { id: folder },
        );
        run_action(&mut session, "app.main-menu");
        snapshot_menu(&session)
            .expect("menu")
            .items()
            .find(|item| item.action == "win.mail-edit-folder")
            .expect("edit folder")
            .enabled
    };

    assert!(can_edit(projects));
    assert!(!can_edit(inbox));
}

#[test]
fn reply_and_forward_can_be_pressed_with_exactly_one_message_selected() {
    let mut session = Session::inbox();
    let buttons = |session: &Session| -> Vec<(String, bool)> {
        let header = session.state.list_meta().header;
        header
            .mail
            .iter()
            .map(|button| (button.label.clone(), button.enabled))
            .collect()
    };
    let pressed = |reply, forward| {
        vec![
            ("Compose".to_string(), true),
            ("Reply".to_string(), reply),
            ("Forward".to_string(), forward),
        ]
    };

    assert_eq!(
        buttons(&session),
        pressed(true, true),
        "one message is open"
    );
    select_rows(&mut session, &[0, 2]);
    assert_eq!(buttons(&session), pressed(false, false), "two are selected");
    select_rows(&mut session, &[0]);
    let first = session.row(0);
    session.apply(Intent::Select {
        ids: vec![first],
        mode: SelectMode::Toggle,
    });
    assert_eq!(buttons(&session), pressed(false, false), "none is selected");

    let header = session.state.list_meta().header;
    assert_eq!(header.main_menu[0].tooltip, "Main Menu (F10)");
    assert_eq!(header.mail[0].tooltip, "Compose (Ctrl+N)");
    let arrows: Vec<Option<&str>> = header
        .mail
        .iter()
        .map(|button| button.menu_label.as_deref())
        .collect();
    assert_eq!(
        arrows,
        [
            None,
            Some("More reply options"),
            Some("More forward options")
        ],
        "Reply and Forward have a menu, as GNOME's split buttons"
    );
}

/// The item for `action` anywhere in `menu`, submenus included.
fn menu_item<'a>(sections: &'a [MenuSectionDto], action: &str) -> Option<&'a MenuItemDto> {
    sections
        .iter()
        .flat_map(|section| &section.items)
        .find_map(|item| {
            if item.action == action {
                return Some(item);
            }
            item.submenu
                .as_ref()
                .and_then(|submenu| menu_item(submenu, action))
        })
}

/// For every toolbar button: what the toolbar says, what the action's own
/// rule says on the context the menus and the palette use, and what the menu
/// item says when the main menu has one.
fn assert_toolbar_agrees_with_menus(state: &AppState, when: &str) {
    let context = action_context(state);
    let header = state.list_meta().header;
    let menu = MenuDto {
        anchor: MenuAnchor::MainButton,
        ..main_menu_dto(&context)
    };
    let buttons: Vec<_> = header
        .main_menu
        .iter()
        .chain(&header.mail)
        .chain(&header.list)
        .collect();
    assert!(buttons.len() >= 3, "the toolbar has its buttons: {when}");
    for button in buttons {
        let rule = find(&button.action).expect("a button of the table");
        let by_rule = (rule.enabled_when)(&context);
        assert_eq!(
            button.enabled, by_rule,
            "{when}: the toolbar's {} is not what the action's rule gives on the menus' context",
            button.action
        );
        if let Some(item) = menu_item(&menu.sections, &button.action) {
            assert_eq!(
                button.enabled, item.enabled,
                "{when}: the toolbar's {} and its menu item differ",
                button.action
            );
        }
    }
}

#[test]
fn the_toolbar_and_the_menus_agree_for_every_action_in_every_state() {
    let mut session = Session::inbox();
    assert_toolbar_agrees_with_menus(&session.state, "one message open at start");

    // A read message and an unread one, each alone: a rule that looks at
    // what the selection has (not just how many) gives different answers.
    for row in 0..session.ids().len().min(6) {
        select_rows(&mut session, &[row]);
        assert_toolbar_agrees_with_menus(&session.state, &format!("row {row} alone"));
    }

    select_rows(&mut session, &[0, 2]);
    assert_toolbar_agrees_with_menus(&session.state, "two rows");

    run_action(&mut session, "win.mail-select-all");
    session.answer();
    assert_toolbar_agrees_with_menus(&session.state, "every row");

    // Something that can be undone, a menu open, a search on screen.
    select_rows(&mut session, &[1]);
    run_action(&mut session, "win.mail-delete");
    session.answer();
    assert_toolbar_agrees_with_menus(&session.state, "after a delete, with Undo on offer");

    run_action(&mut session, "app.main-menu");
    assert_toolbar_agrees_with_menus(&session.state, "main menu open");
    run_action(&mut session, "app.main-menu");

    session.apply(Intent::Search {
        query: "lunch".into(),
        scope: SearchScope::All,
        filter: None,
    });
    session.answer();
    assert_toolbar_agrees_with_menus(&session.state, "a search on screen");
}

#[test]
fn the_message_icons_act_on_exactly_one_message_and_the_star_shows_its_state() {
    let mut session = Session::inbox();
    let icons = |session: &Session| *session.state.list_meta().header.message.expect("the icons");
    let enabled = |session: &Session| {
        let icons = icons(session);
        [icons.archive, icons.star.button, icons.delete].map(|button| button.enabled)
    };

    select_rows(&mut session, &[0, 2]);
    assert_eq!(enabled(&session), [false; 3], "several have their own bar");
    select_rows(&mut session, &[0]);
    assert_eq!(enabled(&session), [true; 3]);

    let before = icons(&session).star;
    let out = run_action(&mut session, &before.button.action);
    let after = icons(&session).star;
    assert_ne!(after.state, before.state);
    assert_ne!(
        after.button.action, before.button.action,
        "a press undoes it"
    );
    assert!(
        out.patches.iter().any(|patch| matches!(
            patch,
            PatchKind::ListChanged { list } if list.header.message.as_ref().is_some_and(|m| m.star == after)
        )),
        "the new state reaches the screen"
    );
}

#[test]
fn view_options_has_the_reading_pane_the_previews_and_the_columns() {
    let mut session = Session::inbox();
    session.apply(Intent::OpenViewOptions);

    let menu = snapshot_menu(&session).expect("the menu");
    let titles: Vec<_> = menu.sections.iter().map(|s| s.title.as_deref()).collect();
    assert_eq!(titles, [Some("Reading Pane"), None, Some("Columns")]);
    let actions: Vec<_> = menu.items().map(|item| item.action.as_str()).collect();
    assert!(actions.starts_with(&[
        "app.reading-pane-right",
        "app.reading-pane-bottom",
        "app.toggle-preview",
    ]));
    assert!(actions.contains(&"cols.subject"));

    run_action(&mut session, "app.reading-pane-right");
    assert_eq!(snapshot_menu(&session), None, "a choice closes it");
}

#[test]
fn get_pro_opens_the_web_page_and_quit_closes_the_app() {
    let mut session = Session::inbox();

    let pro = run_action(&mut session, "app.get-pro");
    let quit = run_action(&mut session, "app.quit");

    assert!(matches!(
        pro.effects.as_slice(),
        [Effect::OpenExternal { url }] if url.ends_with("#pro")
    ));
    assert!(matches!(quit.effects.as_slice(), [Effect::Quit]));
}

#[test]
fn the_main_menu_hides_get_pro_when_the_paid_edition_is_installed() {
    let main_menu_items = |pro_installed: bool| {
        let mut state = AppState::new(
            AppConfig {
                pro_installed,
                ..config()
            },
            SettingsDto::default(),
        );
        state.apply_intent(Intent::OpenMainMenu, &base()).unwrap();
        state
            .snapshot(0, &base())
            .menu
            .expect("the menu is open")
            .sections
            .iter()
            .flat_map(|section| section.items.iter().map(|item| item.action.clone()))
            .collect::<Vec<_>>()
    };

    assert!(main_menu_items(false).contains(&"app.get-pro".to_string()));
    assert!(!main_menu_items(true).contains(&"app.get-pro".to_string()));
}
