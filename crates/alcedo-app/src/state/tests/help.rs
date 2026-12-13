//! Help and its dialogs' seam (5.4a): F1, "Help" and every "?" ask the host
//! for the help window at a section; the keyboard shortcuts dialog and About
//! open and close. 5.7, 5.8 and 5.11a grow this file.

use super::*;
use crate::contract::HelpTopic;

fn help_topics(out: &Outcome) -> Vec<HelpTopic> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::OpenHelp { topic } => Some(*topic),
            _ => None,
        })
        .collect()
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
    assert_eq!(help_topics(&out), [HelpTopic::Rules]);
    assert!(out.patches.is_empty(), "the help window is the host's");
}

#[test]
fn help_with_no_topic_opens_the_overview() {
    let (_, mut state, _) = inbox_state();
    let out = state
        .apply_intent(Intent::OpenHelp { topic: None }, &base())
        .unwrap();
    assert_eq!(help_topics(&out), [HelpTopic::Overview]);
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
