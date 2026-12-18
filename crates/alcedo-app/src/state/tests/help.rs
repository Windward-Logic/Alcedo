//! Help and its dialogs' seam (5.4a): F1, "Help" and every "?" ask the host
//! for the help window at a section; the keyboard shortcuts dialog and About
//! open and close. 5.7, 5.8 and 5.11a grow this file.

use super::*;
use crate::contract::{ColorScheme, HelpPlace, HelpTopic, SettingChange, ThemeName};
use crate::help_sections::{HelpPageSections, HelpSectionSpec};

fn help_topics(out: &Outcome) -> Vec<HelpPlace> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::OpenHelp { place, .. } => Some(place.clone()),
            _ => None,
        })
        .collect()
}

/// The help effects of `out`, as (reload?, place, theme).
fn help_effects(out: &Outcome) -> Vec<(bool, HelpPlace, ThemeName)> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::OpenHelp { place, theme } => Some((false, place.clone(), *theme)),
            Effect::ReloadHelp { place, theme } => Some((true, place.clone(), *theme)),
            _ => None,
        })
        .collect()
}

fn at(topic: HelpTopic) -> HelpPlace {
    HelpPlace::Topic(topic)
}

fn set_scheme(state: &mut AppState, scheme: ColorScheme) -> Outcome {
    state
        .apply_intent(
            Intent::SetSetting {
                change: SettingChange::ColorScheme(scheme),
            },
            &base(),
        )
        .unwrap()
}

fn open_help_at(state: &mut AppState, topic: HelpTopic) -> Outcome {
    state
        .apply_intent(Intent::OpenHelp { topic: Some(topic) }, &base())
        .unwrap()
}

#[test]
fn help_opens_in_the_theme_in_effect() {
    let (_, mut state, _) = inbox_state();
    set_scheme(&mut state, ColorScheme::Dark);
    let out = open_help_at(&mut state, HelpTopic::Privacy);
    assert_eq!(
        help_effects(&out),
        [(false, at(HelpTopic::Privacy), ThemeName::Dark)]
    );
}

#[test]
fn a_theme_change_reloads_open_help_at_its_last_topic() {
    let (_, mut state, _) = inbox_state();
    open_help_at(&mut state, HelpTopic::Overview);
    open_help_at(&mut state, HelpTopic::Rules);
    let dark = set_scheme(&mut state, ColorScheme::Dark);
    assert_eq!(
        help_effects(&dark),
        [(true, at(HelpTopic::Rules), ThemeName::Dark)]
    );
    // The same theme again, or a setting that leaves it: nothing.
    assert!(help_effects(&set_scheme(&mut state, ColorScheme::Dark)).is_empty());
    let light = set_scheme(&mut state, ColorScheme::Light);
    assert_eq!(
        help_effects(&light),
        [(true, at(HelpTopic::Rules), ThemeName::Light)]
    );
}

#[test]
fn a_system_switch_reloads_help_only_while_the_theme_follows_the_system() {
    let (_, mut state, _) = inbox_state();
    set_scheme(&mut state, ColorScheme::System);
    open_help_at(&mut state, HelpTopic::Search);
    let switched = state
        .apply_intent(Intent::SetTheme { system_dark: true }, &base())
        .unwrap();
    assert_eq!(
        help_effects(&switched),
        [(true, at(HelpTopic::Search), ThemeName::Dark)]
    );

    set_scheme(&mut state, ColorScheme::Dark);
    let back = state
        .apply_intent(Intent::SetTheme { system_dark: false }, &base())
        .unwrap();
    assert!(
        help_effects(&back).is_empty(),
        "Dark is set, whatever the system says"
    );
}

#[test]
fn a_theme_change_before_help_was_opened_asks_nothing_of_the_host() {
    let (_, mut state, _) = inbox_state();
    let out = set_scheme(&mut state, ColorScheme::Dark);
    assert!(help_effects(&out).is_empty());
}

#[test]
fn help_opens_at_the_topic_asked_for() {
    let (_, mut state, _) = inbox_state();
    let out = state
        .apply_intent(
            Intent::OpenHelp {
                topic: Some(HelpTopic::Rules),
            },
            &base(),
        )
        .unwrap();
    assert_eq!(help_topics(&out), [at(HelpTopic::Rules)]);
    assert!(out.patches.is_empty(), "the help window is the host's");
}

#[test]
fn help_with_no_topic_opens_the_overview() {
    let (_, mut state, _) = inbox_state();
    let out = state
        .apply_intent(Intent::OpenHelp { topic: None }, &base())
        .unwrap();
    assert_eq!(help_topics(&out), [at(HelpTopic::Overview)]);
}

fn with_echo_section(state: AppState) -> AppState {
    state.with_help_sections(HelpPageSections::new(&[HelpSectionSpec {
        id: "echo-guide".into(),
        nav_label: "Echo guide".into(),
        html: "<h2>Echo guide</h2>".into(),
        after: "overview".into(),
    }]))
}

fn open_section(state: &mut AppState, section: &str) -> Outcome {
    state
        .apply_intent(
            Intent::OpenHelpSection {
                section: section.into(),
            },
            &base(),
        )
        .unwrap()
}

#[test]
fn an_extension_page_opens_help_only_at_a_section_the_page_has() {
    let (_, state, _) = inbox_state();
    let mut state = with_echo_section(state);
    let table: [(&str, Option<HelpPlace>); 6] = [
        ("echo-guide", Some(HelpPlace::Added("echo-guide".into()))),
        ("rules", Some(at(HelpTopic::Rules))),
        ("javascript:alert(1)", None),
        ("elsewhere", None),
        ("Echo-Guide", None),
        ("", None),
    ];
    for (section, expected) in table {
        let out = open_section(&mut state, section);
        assert_eq!(help_topics(&out), Vec::from_iter(expected), "{section:?}");
        assert!(out.patches.is_empty(), "{section:?}");
    }
    // Without the sections the host serves, only the bundled topics open.
    let (_, mut bare, _) = inbox_state();
    assert!(help_topics(&open_section(&mut bare, "echo-guide")).is_empty());
}

#[test]
fn a_theme_change_reloads_help_at_the_added_section_it_shows() {
    let (_, state, _) = inbox_state();
    let mut state = with_echo_section(state);
    open_section(&mut state, "echo-guide");
    // Text that opens nothing leaves the window where it is.
    open_section(&mut state, "nowhere");
    let dark = set_scheme(&mut state, ColorScheme::Dark);
    assert_eq!(
        help_effects(&dark),
        [(true, HelpPlace::Added("echo-guide".into()), ThemeName::Dark)]
    );
}

#[test]
fn the_shortcuts_dialog_opens_and_closes() {
    let (_, mut state, _) = inbox_state();
    let opened = state.apply_intent(Intent::OpenShortcuts, &base()).unwrap();
    let dialog = opened
        .patches
        .iter()
        .find_map(|patch| match patch {
            PatchKind::Shortcuts { dialog } => dialog.clone(),
            _ => None,
        })
        .expect("the dialog is sent");
    assert_eq!(dialog.title, "Keyboard Shortcuts");
    assert_eq!(state.snapshot(0, &base()).shortcuts, Some(dialog));

    // Opening it again changes nothing on screen.
    let again = state.apply_intent(Intent::OpenShortcuts, &base()).unwrap();
    assert!(again.patches.is_empty());

    let closed = state.apply_intent(Intent::CloseShortcuts, &base()).unwrap();
    assert!(
        closed
            .patches
            .iter()
            .any(|patch| matches!(patch, PatchKind::Shortcuts { dialog: None }))
    );
    assert!(state.snapshot(0, &base()).shortcuts.is_none());
}

#[test]
fn about_shows_the_apps_name_and_version() {
    let (_, mut state, _) = inbox_state();
    state.apply_intent(Intent::OpenAbout, &base()).unwrap();
    let about = state.snapshot(0, &base()).about.expect("About is open");
    assert_eq!(about.name, "Alcedo");
    assert_eq!(about.version, config().version);

    let closed = state.apply_intent(Intent::CloseAbout, &base()).unwrap();
    assert!(
        closed
            .patches
            .iter()
            .any(|patch| matches!(patch, PatchKind::About { dialog: None }))
    );
    assert!(state.snapshot(0, &base()).about.is_none());
}

#[test]
fn about_offers_the_third_party_notice_only_when_the_app_has_one() {
    let (_, mut without, _) = inbox_state();
    without.apply_intent(Intent::OpenAbout, &base()).unwrap();
    assert_eq!(
        without.snapshot(0, &base()).about.unwrap().third_party,
        None
    );

    let mut with = AppState::new(
        AppConfig {
            has_third_party_licenses: true,
            ..config()
        },
        SettingsDto::default(),
    );
    with.apply_intent(Intent::OpenAbout, &base()).unwrap();
    let row = with.snapshot(0, &base()).about.unwrap().third_party;
    let row = row.expect("the row is offered");
    assert_eq!(row.title, "Third-Party Licenses");
    assert_eq!(row.url, "alcedo-mail://localhost/legal/third-party");
}

#[test]
fn the_about_action_opens_the_dialog_and_its_licence_link_goes_through_the_link_policy() {
    let (_, mut state, _) = inbox_state();

    run(&mut state, "app.about");
    let about = state.snapshot(0, &base()).about.expect("About is open");
    assert_eq!(about.license, "GPL-3.0-or-later");

    let opened = state
        .apply_intent(
            Intent::OpenLink {
                url: about.license_url.clone(),
            },
            &base(),
        )
        .unwrap();
    assert!(
        opened.effects.iter().any(
            |effect| matches!(effect, Effect::OpenExternal { url } if *url == about.license_url)
        ),
        "{:?}",
        opened.effects
    );
    assert!(about.license_url.starts_with("https://"));
}
