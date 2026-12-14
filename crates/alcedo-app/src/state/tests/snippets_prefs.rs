//! The Snippets group on the Composing tab and its editor (5.15): the rows,
//! Add, change, delete, every refusal said under the fields, and the places
//! it meets other features (the composer's menu, the engine's list changing
//! under an open editor, a stale editor, the window closing).

use alcedo_core::{ComposeFormat, Snippet, SnippetId, UiCommand};

use super::session::Session;
use super::*;
use crate::contract::{
    BodyFormat, PreferencesAction, PreferencesDto, PreferencesTab, SnippetDialogDto,
    SnippetsGroupDto,
};

/// The inbox with the demo's three snippets, as the engine tells them at
/// start.
fn started() -> Session {
    let mut session = Session::inbox();
    session.state.apply_event(
        alcedo_core::SyncEvent::SnippetsUpdated {
            snippets: crate::mock::mock_snippets(),
        },
        &base(),
    );
    session
}

fn prefs(session: &Session) -> Option<PreferencesDto> {
    session.state.snapshot(0, &base()).preferences.map(|p| *p)
}

fn window(session: &Session) -> PreferencesDto {
    prefs(session).expect("the window is open")
}

fn act(session: &mut Session, action: PreferencesAction) -> Outcome {
    let id = window(session).id;
    session.apply(Intent::Preferences { id, action })
}

/// Preferences on the Composing tab, from the composer's menu.
fn open(session: &mut Session) {
    session.apply(Intent::ManageSnippets);
}

fn group(session: &Session) -> SnippetsGroupDto {
    window(session).snippets.expect("the Snippets group")
}

fn names(session: &Session) -> Vec<String> {
    group(session)
        .rows
        .into_iter()
        .map(|row| row.name)
        .collect()
}

fn editor(session: &Session) -> Option<SnippetDialogDto> {
    window(session).snippet_dialog
}

fn id_of(session: &Session, name: &str) -> SnippetId {
    group(session)
        .rows
        .into_iter()
        .find(|row| row.name == name)
        .expect("a snippet row")
        .snippet
}

fn upserts(out: &Outcome) -> Vec<Snippet> {
    out.commands
        .iter()
        .filter_map(|command| match command {
            UiCommand::UpsertSnippet(snippet) => Some(snippet.clone()),
            _ => None,
        })
        .collect()
}

fn save(session: &mut Session, name: &str, format: BodyFormat, body: &str) -> Outcome {
    let dialog = editor(session).expect("the editor is open").id;
    act(
        session,
        PreferencesAction::SaveSnippet {
            dialog,
            name: name.into(),
            format,
            body: body.into(),
        },
    )
}

/// A new message's menu, as the composer shows it.
fn menu(session: &mut Session) -> Vec<String> {
    session.apply(Intent::ComposeNew { to: None });
    session
        .state
        .snapshot(0, &base())
        .composer
        .expect("a composer")
        .snippets
        .into_iter()
        .map(|snippet| snippet.name)
        .collect()
}

#[test]
fn manage_snippets_opens_preferences_on_the_composing_tab_with_the_group() {
    let mut session = started();
    open(&mut session);
    let window = window(&session);
    assert_eq!(window.tab, PreferencesTab::Composing);
    let group = window.snippets.expect("the group");
    assert_eq!(group.title, "Snippets");
    assert_eq!(group.add_label, "Add Snippet");
    assert_eq!(
        group.description,
        "Insert from the compose toolbar. Placeholders: {{first_name}}, {{full_name}}, {{email}}."
    );
    assert_eq!(
        names(&session),
        ["Thanks", "Meeting request", "Out of office"]
    );
    assert!(
        group
            .rows
            .iter()
            .all(|row| row.format_label == "Plain text")
    );
    // No group on the other tabs.
    act(
        &mut session,
        PreferencesAction::ShowTab {
            tab: PreferencesTab::Privacy,
        },
    );
    assert_eq!(prefs(&session).unwrap().snippets, None);
}

#[test]
fn a_new_snippet_goes_last_and_reaches_the_composer_menu() {
    let mut session = started();
    open(&mut session);
    act(
        &mut session,
        PreferencesAction::OpenSnippet { snippet: None },
    );
    let dialog = editor(&session).expect("the editor");
    assert_eq!(dialog.labels.title, "New snippet");
    assert_eq!((dialog.name.as_str(), dialog.body.as_str()), ("", ""));
    assert_eq!(dialog.format, BodyFormat::Plain);
    let formats: Vec<_> = dialog
        .labels
        .formats
        .iter()
        .map(|f| f.label.as_str())
        .collect();
    assert_eq!(formats, ["Plain text", "HTML", "Markdown"]);

    let out = save(
        &mut session,
        "  Regards ",
        BodyFormat::Markdown,
        "Best,\n{{first_name}}",
    );
    let sent = upserts(&out);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].name, "Regards", "spaces around the name are cut");
    assert_eq!(sent[0].format, ComposeFormat::Markdown);
    assert_eq!(sent[0].position, -1, "after the others");
    assert!(editor(&session).is_none(), "the editor closes at once");

    session.answer();
    assert_eq!(names(&session).last().map(String::as_str), Some("Regards"));
    assert_eq!(
        group(&session).rows.last().unwrap().format_label,
        "Markdown"
    );
    assert_eq!(
        menu(&mut session).last().map(String::as_str),
        Some("Regards")
    );
}

#[test]
fn a_snippet_is_renamed_in_its_own_place_and_the_menu_follows() {
    let mut session = started();
    open(&mut session);
    let thanks = id_of(&session, "Thanks");
    act(
        &mut session,
        PreferencesAction::OpenSnippet {
            snippet: Some(thanks),
        },
    );
    let dialog = editor(&session).unwrap();
    assert_eq!(dialog.labels.title, "Edit snippet");
    assert_eq!(dialog.name, "Thanks");
    assert_eq!(dialog.body, "Thank you, I appreciate it.");

    let out = save(&mut session, "Many thanks", BodyFormat::Plain, &dialog.body);
    let sent = upserts(&out);
    assert_eq!(
        (sent[0].id, sent[0].position),
        (thanks, 0),
        "same snippet, same place"
    );

    session.answer();
    assert_eq!(names(&session)[0], "Many thanks");
    assert_eq!(menu(&mut session)[0], "Many thanks");
}

#[test]
fn deleting_from_the_row_removes_it_from_the_group_and_the_menu() {
    let mut session = started();
    open(&mut session);
    let thanks = id_of(&session, "Thanks");
    let out = act(
        &mut session,
        PreferencesAction::DeleteSnippet { snippet: thanks },
    );
    assert!(
        out.commands
            .iter()
            .any(|c| matches!(c, UiCommand::DeleteSnippet(id) if *id == thanks))
    );
    session.answer();
    assert_eq!(names(&session), ["Meeting request", "Out of office"]);
    assert!(!menu(&mut session).contains(&"Thanks".to_string()));
}

#[test]
fn a_snippet_that_cannot_be_kept_says_why_under_the_fields_and_stays_open() {
    let mut session = started();
    open(&mut session);
    act(
        &mut session,
        PreferencesAction::OpenSnippet { snippet: None },
    );

    for (name, why) in [
        ("   ", "Snippet name must be 1–80 characters"),
        (&"x".repeat(81), "Snippet name must be 1–80 characters"),
        ("THANKS ", "A snippet with this name already exists"),
    ] {
        let out = save(&mut session, name, BodyFormat::Plain, "text");
        assert!(upserts(&out).is_empty(), "{name:?} sends nothing");
        let dialog = editor(&session).expect("the editor stays");
        assert_eq!(dialog.error.as_deref(), Some(why), "{name:?}");
    }
    let too_long = "y".repeat(100_000);
    let out = save(&mut session, "Long", BodyFormat::Plain, &too_long);
    assert!(upserts(&out).is_empty());
    assert_eq!(
        editor(&session).unwrap().error.as_deref(),
        Some("Snippet body is too long")
    );

    // The same editor then takes a good one.
    let out = save(&mut session, "Fine", BodyFormat::Plain, "text");
    assert_eq!(upserts(&out).len(), 1);
    assert!(editor(&session).is_none());
}

#[test]
fn a_snippet_may_keep_its_own_name_and_a_name_differing_only_in_case_is_taken() {
    let mut session = started();
    open(&mut session);
    let thanks = id_of(&session, "Thanks");
    act(
        &mut session,
        PreferencesAction::OpenSnippet {
            snippet: Some(thanks),
        },
    );
    let out = save(&mut session, "thanks", BodyFormat::Plain, "changed");
    assert_eq!(
        upserts(&out).len(),
        1,
        "its own name in other case is its own"
    );
}

#[test]
fn an_editor_that_is_not_open_is_refused_and_closing_it_again_is_harmless() {
    let mut session = started();
    open(&mut session);
    act(
        &mut session,
        PreferencesAction::OpenSnippet { snippet: None },
    );
    let dialog = editor(&session).unwrap().id;
    act(&mut session, PreferencesAction::CloseSnippet { dialog });
    assert!(editor(&session).is_none());

    let id = window(&session).id;
    let stale = session.state.apply_intent(
        Intent::Preferences {
            id,
            action: PreferencesAction::SaveSnippet {
                dialog,
                name: "Late".into(),
                format: BodyFormat::Plain,
                body: String::new(),
            },
        },
        &base(),
    );
    assert!(matches!(stale, Err(IntentError::NoSnippetDialog)));
    assert!(
        session
            .state
            .apply_intent(
                Intent::Preferences {
                    id,
                    action: PreferencesAction::CloseSnippet { dialog },
                },
                &base(),
            )
            .is_ok()
    );
    // A new editor has a new number, so the old one's Save still does nothing.
    act(
        &mut session,
        PreferencesAction::OpenSnippet { snippet: None },
    );
    assert_ne!(editor(&session).unwrap().id, dialog);
}

#[test]
fn a_snippet_that_is_not_there_is_refused() {
    let mut session = started();
    open(&mut session);
    let id = window(&session).id;
    let ghost = SnippetId(uuid::Uuid::new_v4());
    for action in [
        PreferencesAction::OpenSnippet {
            snippet: Some(ghost),
        },
        PreferencesAction::DeleteSnippet { snippet: ghost },
    ] {
        let refused = session
            .state
            .apply_intent(Intent::Preferences { id, action }, &base());
        assert!(matches!(refused, Err(IntentError::UnknownSnippet)));
    }
    assert!(editor(&session).is_none());
}

#[test]
fn the_engines_list_changing_under_an_open_editor() {
    let mut session = started();
    open(&mut session);
    let thanks = id_of(&session, "Thanks");
    act(
        &mut session,
        PreferencesAction::OpenSnippet {
            snippet: Some(thanks),
        },
    );
    let others: Vec<Snippet> = session
        .state
        .composing
        .signing
        .all()
        .iter()
        .filter(|snippet| snippet.id != thanks)
        .cloned()
        .collect();

    // Another snippet changed: the editor stays.
    let mut changed = others.clone();
    changed[0].body = "other words".into();
    let mut with_thanks = vec![session.state.composing.signing.all()[0].clone()];
    with_thanks.extend(changed);
    session.state.apply_event(
        alcedo_core::SyncEvent::SnippetsUpdated {
            snippets: with_thanks,
        },
        &base(),
    );
    assert!(editor(&session).is_some());

    // The one being changed is gone: the editor goes with it.
    session.state.apply_event(
        alcedo_core::SyncEvent::SnippetsUpdated { snippets: others },
        &base(),
    );
    assert!(editor(&session).is_none());
    assert_eq!(names(&session), ["Meeting request", "Out of office"]);
}

#[test]
fn a_new_snippet_editor_stays_while_the_list_changes() {
    let mut session = started();
    open(&mut session);
    act(
        &mut session,
        PreferencesAction::OpenSnippet { snippet: None },
    );
    session.state.apply_event(
        alcedo_core::SyncEvent::SnippetsUpdated {
            snippets: Vec::new(),
        },
        &base(),
    );
    assert!(editor(&session).is_some());
}

#[test]
fn closing_the_window_takes_an_open_editor_with_it() {
    let mut session = started();
    open(&mut session);
    act(
        &mut session,
        PreferencesAction::OpenSnippet { snippet: None },
    );
    let id = window(&session).id;
    session.apply(Intent::ClosePreferences { id });
    assert!(prefs(&session).is_none());
    open(&mut session);
    assert!(editor(&session).is_none());
}

#[test]
fn a_second_press_on_add_while_the_editor_is_open_changes_nothing() {
    let mut session = started();
    open(&mut session);
    act(
        &mut session,
        PreferencesAction::OpenSnippet { snippet: None },
    );
    let first = editor(&session).unwrap();
    let thanks = id_of(&session, "Thanks");
    act(
        &mut session,
        PreferencesAction::OpenSnippet {
            snippet: Some(thanks),
        },
    );
    assert_eq!(editor(&session), Some(first));
}

/// What the effects of `outcome` ask of the main window.
fn window_calls(outcome: &Outcome) -> Vec<crate::state::desktop::window_state::WindowCall> {
    use crate::state::desktop::PlatformCall;
    outcome
        .effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Platform(PlatformCall::Window(call)) => Some(*call),
            _ => None,
        })
        .collect()
}

#[test]
fn manage_snippets_brings_the_main_window_forward() {
    // A message in a window of its own sends this; the main window may be
    // behind it, or hidden in the tray.
    use crate::state::desktop::window_state::WindowCall;
    let mut session = started();
    let outcome = session.apply(Intent::ManageSnippets);
    assert_eq!(window_calls(&outcome), [WindowCall::Present]);
    assert_eq!(window(&session).tab, PreferencesTab::Composing);
}

#[test]
fn manage_snippets_over_open_preferences_moves_to_composing_and_brings_it_forward() {
    use crate::state::desktop::window_state::WindowCall;
    let mut session = started();
    session.apply(Intent::OpenPreferences);
    act(
        &mut session,
        PreferencesAction::ShowTab {
            tab: PreferencesTab::Privacy,
        },
    );
    let outcome = session.apply(Intent::ManageSnippets);
    assert_eq!(window(&session).tab, PreferencesTab::Composing);
    assert_eq!(window_calls(&outcome), [WindowCall::Present]);
}
