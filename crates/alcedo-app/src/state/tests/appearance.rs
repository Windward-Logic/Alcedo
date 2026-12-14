//! Live appearance (5.6): the theme Rust resolves from `color-scheme` and the
//! system's answer, the accent and text sizes, each reaching every window,
//! the reader document and the Markdown previews (inline and popped out) at
//! once.

use super::session::Session;
use super::*;
use crate::accent_colors::accent_paint;
use crate::contract::{
    AccentColor, AppearanceDto, BodyFormat, ColorScheme, ComposerDto, SettingChange, ThemeName,
};
use crate::list_density::ListDensity;

fn appearance_patch(out: &Outcome) -> Option<&AppearanceDto> {
    out.patches.iter().rev().find_map(|patch| match patch {
        PatchKind::Appearance { appearance } => Some(appearance.as_ref()),
        _ => None,
    })
}

fn previews(out: &Outcome) -> Vec<(u32, &str)> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::StorePreview {
                composer, document, ..
            } => Some((*composer, document.html.as_str())),
            _ => None,
        })
        .collect()
}

fn set(session: &mut Session, change: SettingChange) -> Outcome {
    session.apply(Intent::SetSetting { change })
}

fn system(session: &mut Session, dark: bool) -> Outcome {
    session.apply(Intent::SetTheme { system_dark: dark })
}

/// The inbox with its first message's body shown in the reader.
fn reading() -> Session {
    let mut session = Session::inbox();
    let open = session.state.open_id().expect("a message is open");
    session.state.apply_event(
        body_ready(
            open,
            "<p>Hello <a href=\"https://example.com\">there</a></p>",
        ),
        &base(),
    );
    session
}

/// A Markdown message showing its preview; `in_window` pops it out first.
fn previewing(session: &mut Session, in_window: bool) -> u32 {
    session.apply(Intent::ComposeNew { to: None });
    let snapshot = session.state.snapshot(0, &base());
    let id = snapshot
        .composer
        .as_ref()
        .map(|composer: &ComposerDto| composer.id)
        .expect("a composer");
    session.apply(Intent::ComposerFormat {
        id,
        format: BodyFormat::Markdown,
        body: "**hi**".into(),
    });
    if in_window {
        session.apply(Intent::PopOut { id });
    }
    session.apply(Intent::ComposerPreview { id, shown: true });
    id
}

fn snapshot_appearance(session: &Session) -> AppearanceDto {
    *session.state.snapshot(0, &base()).appearance
}

#[test]
fn a_new_window_starts_from_the_appearance_in_the_snapshot() {
    let mut session = reading();
    let shown = snapshot_appearance(&session);
    assert_eq!(shown.theme, ThemeName::Light);
    assert_eq!(shown.application_font_px, 14);
    assert_eq!(
        shown.accent,
        accent_paint(AccentColor::Default, ThemeName::Light)
    );

    set(&mut session, SettingChange::ColorScheme(ColorScheme::Dark));
    assert_eq!(snapshot_appearance(&session).theme, ThemeName::Dark);
}

#[test]
fn system_follows_the_desktops_answer_and_redraws_the_reader() {
    let mut session = reading();

    let out = system(&mut session, true);

    assert_eq!(
        appearance_patch(&out).map(|a| a.theme),
        Some(ThemeName::Dark)
    );
    let documents = stored_documents(&out);
    assert_eq!(documents.len(), 1);
    assert!(documents[0].html.contains("color-scheme: dark"));
    assert!(documents[0].html.contains("background: #1d1d20"));

    let again = system(&mut session, true);
    assert!(appearance_patch(&again).is_none(), "nothing changed");
    assert!(stored_documents(&again).is_empty());
}

#[test]
fn light_and_dark_hold_whatever_the_desktop_says() {
    let mut session = reading();
    set(&mut session, SettingChange::ColorScheme(ColorScheme::Light));

    let out = system(&mut session, true);

    assert!(appearance_patch(&out).is_none());
    assert!(stored_documents(&out).is_empty());
    assert_eq!(snapshot_appearance(&session).theme, ThemeName::Light);

    let dark = set(&mut session, SettingChange::ColorScheme(ColorScheme::Dark));
    assert_eq!(
        appearance_patch(&dark).map(|a| a.theme),
        Some(ThemeName::Dark)
    );
    let back = set(
        &mut session,
        SettingChange::ColorScheme(ColorScheme::System),
    );
    assert_eq!(
        appearance_patch(&back).map(|a| a.theme),
        None,
        "system is dark too, so the look stays"
    );
}

#[test]
fn a_change_with_a_composer_popped_out_reaches_every_window_and_document() {
    let mut session = reading();
    let window = previewing(&mut session, true);
    let inline = previewing(&mut session, false);
    assert_ne!(window, inline);

    // Theme: every window (patches go to all of them), the reader and both
    // previews.
    let out = set(&mut session, SettingChange::ColorScheme(ColorScheme::Dark));
    assert_eq!(
        appearance_patch(&out).map(|a| a.theme),
        Some(ThemeName::Dark)
    );
    assert!(
        stored_documents(&out)[0]
            .html
            .contains("color-scheme: dark")
    );
    let shown = previews(&out);
    assert_eq!(
        shown.len(),
        2,
        "{:?}",
        shown.iter().map(|(id, _)| id).collect::<Vec<_>>()
    );
    assert!(
        shown
            .iter()
            .all(|(_, html)| html.contains("color-scheme: dark"))
    );

    // Accent: the variables, and the reader's and previews' links.
    let out = set(&mut session, SettingChange::AccentColor(AccentColor::Green));
    let accent = &appearance_patch(&out).expect("the accent changed").accent;
    assert_eq!(accent.accent, "#3a944a");
    assert!(stored_documents(&out)[0].html.contains("color: #8de698"));
    assert!(
        previews(&out)
            .iter()
            .all(|(_, html)| html.contains("color: #8de698"))
    );

    // Application size: the windows' root, nothing else.
    let out = set(&mut session, SettingChange::ApplicationFontSize(18));
    assert_eq!(
        appearance_patch(&out).map(|a| a.application_font_px),
        Some(18)
    );
    assert!(stored_documents(&out).is_empty());
    assert!(previews(&out).is_empty());

    // Reader size: the reader document only.
    let out = set(&mut session, SettingChange::ReaderFontSize(20));
    assert!(appearance_patch(&out).is_none());
    assert!(stored_documents(&out)[0].html.contains("font: 20px/"));
    assert!(previews(&out).is_empty());

    // Editor size: both previews (the editor frames read it from the
    // settings every window gets).
    let out = set(&mut session, SettingChange::EditorFontSize(20));
    assert!(stored_documents(&out).is_empty());
    let shown = previews(&out);
    assert_eq!(shown.len(), 2);
    assert!(shown.iter().all(|(_, html)| html.contains("font: 20px/")));
    assert!(out.patches.iter().any(|patch| matches!(
        patch,
        PatchKind::Settings { settings } if settings.editor_font_size == 20
    )));

    // Density: the reader document, as the rows follow the settings.
    let out = set(
        &mut session,
        SettingChange::ListDensity(ListDensity::Compact),
    );
    assert!(stored_documents(&out)[0].html.contains("padding: 4px 8px"));
}

#[test]
fn the_reader_starts_at_the_saved_reader_size() {
    let fixture = MockFixture::standard(base());
    let settings = SettingsDto {
        reader_font_size: 22,
        ..SettingsDto::default()
    };
    let mut session = Session::restarted(fixture, settings);
    let open = session.state.open_id().expect("a message is open");
    let out = session
        .state
        .apply_event(body_ready(open, "<p>x</p>"), &base());
    assert!(stored_documents(&out)[0].html.contains("font: 22px/"));
}

/// Every item of the open menu, its submenus included.
fn menu_items(session: &Session) -> Vec<crate::contract::MenuItemDto> {
    fn walk(
        sections: &[crate::contract::MenuSectionDto],
        into: &mut Vec<crate::contract::MenuItemDto>,
    ) {
        for item in sections.iter().flat_map(|section| &section.items) {
            into.push(item.clone());
            if let Some(sub) = &item.submenu {
                walk(sub, into);
            }
        }
    }
    let menu = session
        .state
        .snapshot(0, &base())
        .menu
        .expect("a menu is open");
    let mut items = Vec::new();
    walk(&menu.sections, &mut items);
    items
}

fn checked(session: &Session, action: &str) -> Option<bool> {
    let item = menu_items(session)
        .into_iter()
        .find(|item| item.action == action)
        .unwrap_or_else(|| panic!("{action} in the menu"));
    assert!(item.enabled, "{action} is enabled");
    item.checked
}

#[test]
fn the_main_menus_theme_items_show_and_set_the_color_scheme() {
    let mut session = reading();
    session.apply(Intent::OpenMainMenu);
    assert_eq!(checked(&session, "app.theme-system"), Some(true));
    assert_eq!(checked(&session, "app.theme-dark"), Some(false));

    let out = session.apply(Intent::RunAction {
        id: "app.theme-dark".into(),
    });

    assert_eq!(session.state.settings.color_scheme, ColorScheme::Dark);
    assert_eq!(
        appearance_patch(&out).map(|a| a.theme),
        Some(ThemeName::Dark)
    );
    session.apply(Intent::OpenMainMenu);
    assert_eq!(checked(&session, "app.theme-dark"), Some(true));
    assert_eq!(checked(&session, "app.theme-system"), Some(false));

    session.apply(Intent::RunAction {
        id: "app.theme-light".into(),
    });
    assert_eq!(session.state.settings.color_scheme, ColorScheme::Light);
}

#[test]
fn the_view_menu_moves_the_reading_pane() {
    use crate::contract::ReadingPane;
    let mut session = reading();
    session.apply(Intent::OpenMainMenu);
    assert_eq!(checked(&session, "app.reading-pane-right"), Some(true));
    assert_eq!(checked(&session, "app.reading-pane-bottom"), Some(false));

    let out = session.apply(Intent::RunAction {
        id: "app.reading-pane-bottom".into(),
    });

    assert_eq!(session.state.settings.reading_pane, ReadingPane::Bottom);
    assert!(out.effects.iter().any(|effect| matches!(
        effect,
        Effect::SaveSettings { settings } if settings.reading_pane == ReadingPane::Bottom
    )));
    session.apply(Intent::OpenMainMenu);
    assert_eq!(checked(&session, "app.reading-pane-bottom"), Some(true));
    assert_eq!(checked(&session, "app.reading-pane-right"), Some(false));
}

fn frame_calls(out: &Outcome) -> Vec<Option<ThemeName>> {
    use crate::state::desktop::PlatformCall;
    use crate::state::desktop::window_state::WindowCall;
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Platform(PlatformCall::Window(WindowCall::FrameTheme(theme))) => Some(*theme),
            _ => None,
        })
        .collect()
}

#[test]
fn a_forced_scheme_gives_every_frame_that_theme_and_system_lets_go() {
    let mut session = Session::inbox();
    let dark = set(&mut session, SettingChange::ColorScheme(ColorScheme::Dark));
    assert_eq!(frame_calls(&dark), [Some(ThemeName::Dark)]);
    let light = set(&mut session, SettingChange::ColorScheme(ColorScheme::Light));
    assert_eq!(frame_calls(&light), [Some(ThemeName::Light)]);
    // "System" pins nothing: the frame follows the desktop again.
    let back = set(
        &mut session,
        SettingChange::ColorScheme(ColorScheme::System),
    );
    assert_eq!(frame_calls(&back), [None]);
    assert_eq!(session.state.frame_theme(), None);
}

#[test]
fn a_change_that_is_not_the_scheme_leaves_the_frames_alone() {
    let mut session = Session::inbox();
    let accent = set(&mut session, SettingChange::AccentColor(AccentColor::Green));
    assert!(frame_calls(&accent).is_empty());
    // System stays System, and a desktop switch moves no frame.
    assert!(frame_calls(&system(&mut session, true)).is_empty());
    let again = set(
        &mut session,
        SettingChange::ColorScheme(ColorScheme::System),
    );
    assert!(frame_calls(&again).is_empty());
}

#[test]
fn a_desktop_switch_while_a_theme_is_forced_forces_it_again() {
    let mut session = Session::inbox();
    set(&mut session, SettingChange::ColorScheme(ColorScheme::Dark));
    // The page reports the desktop going light (the switch undid the force).
    system(&mut session, true);
    let switched = system(&mut session, false);
    assert_eq!(frame_calls(&switched), [Some(ThemeName::Dark)]);
    // The same report again changes nothing (no loop).
    assert!(frame_calls(&system(&mut session, false)).is_empty());
}

#[test]
fn a_new_window_takes_the_frame_theme_of_the_setting() {
    let mut session = Session::inbox();
    assert_eq!(session.state.frame_theme(), None);
    set(&mut session, SettingChange::ColorScheme(ColorScheme::Dark));
    assert_eq!(session.state.frame_theme(), Some(ThemeName::Dark));
}

fn opened(session: &mut Session, window_is_dark: bool) -> Outcome {
    use crate::state::desktop::PlatformEvent;
    use crate::state::desktop::window_state::MainWindowEvent;
    use crate::window_state::Placing;
    session.state.platform_event(
        PlatformEvent::Window(MainWindowEvent::Opened {
            placing: Placing::ByApp,
            window_is_dark,
        }),
        &base(),
    )
}

#[test]
fn on_a_dark_desktop_the_first_snapshot_is_dark_before_the_page_reports() {
    // Item 15: "System" used to start light and turn dark one patch later,
    // when the page said what it saw.
    let mut session = Session::inbox();
    opened(&mut session, true);
    assert_eq!(snapshot_appearance(&session).theme, ThemeName::Dark);
}

#[test]
fn a_forced_scheme_takes_nothing_from_the_window_at_start() {
    let mut session = Session::inbox();
    set(&mut session, SettingChange::ColorScheme(ColorScheme::Light));
    // The frame is forced dark here, so "dark" is not the desktop's answer.
    opened(&mut session, true);
    assert_eq!(snapshot_appearance(&session).theme, ThemeName::Light);
    set(
        &mut session,
        SettingChange::ColorScheme(ColorScheme::System),
    );
    assert_eq!(snapshot_appearance(&session).theme, ThemeName::Light);
}
