//! The main menu, the command palette and the header buttons.

use super::session::{Session, special_folder};
use super::*;
use crate::contract::{MenuAnchor, MenuDto, PaletteDto, SearchScope};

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
fn writing_buttons_are_shown_but_cannot_be_pressed_yet() {
    let session = Session::inbox();

    let header = session.state.list_meta().header;

    let buttons: Vec<(&str, bool)> = header
        .mail
        .iter()
        .map(|button| (button.label.as_str(), button.enabled))
        .collect();
    assert_eq!(
        buttons,
        [("Compose", false), ("Reply", false), ("Forward", false)]
    );
    assert_eq!(header.main_menu[0].tooltip, "Main Menu (F10)");
    assert_eq!(header.mail[0].tooltip, "Compose (Ctrl+N)");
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
