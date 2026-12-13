//! The Keyboard tab, the shortcuts dialog and the Preferences search (5.7):
//! a key set in the tab works at once everywhere a key is shown or run; a key
//! in use, Escape, Backspace and Restore Defaults behave as GNOME's; the
//! search finds rows of every tab and opens one at its row.

use super::session::Session;
use super::*;
use crate::contract::{
    ActionDto, KeyDto, KeyPressDto, KeyboardTabDto, PreferencesAction, PreferencesDto,
    PreferencesRowId, PreferencesTab, PreferencesTarget, SettingsDto, ShortcutRowDto,
};

fn prefs(session: &Session) -> PreferencesDto {
    *session
        .state
        .snapshot(0, &base())
        .preferences
        .expect("the window is open")
}

fn act(session: &mut Session, action: PreferencesAction) -> Outcome {
    let id = prefs(session).id;
    session.apply(Intent::Preferences { id, action })
}

fn keyboard_tab(session: &mut Session) -> KeyboardTabDto {
    if prefs(session).tab != PreferencesTab::Keyboard {
        act(
            session,
            PreferencesAction::ShowTab {
                tab: PreferencesTab::Keyboard,
            },
        );
    }
    prefs(session).keyboard.expect("the Keyboard tab is shown")
}

fn opened() -> Session {
    let mut session = Session::inbox();
    session.apply(Intent::OpenPreferences);
    session
}

fn press(key: &str, ctrl: bool, shift: bool) -> KeyPressDto {
    KeyPressDto {
        key: key.to_string(),
        ctrl,
        shift,
        alt: false,
        meta: false,
    }
}

/// Opens "Set shortcut" for `action` and presses `key`.
fn set_key(session: &mut Session, action: &str, key: KeyPressDto) -> Outcome {
    keyboard_tab(session);
    act(
        session,
        PreferencesAction::CaptureShortcut {
            action: action.to_string(),
        },
    );
    act(session, PreferencesAction::CapturedKey { key })
}

fn tab_row(session: &mut Session, action: &str) -> ShortcutRowDto {
    keyboard_tab(session)
        .groups
        .into_iter()
        .flat_map(|group| group.rows)
        .find(|row| row.action == action)
        .expect("the row is listed")
}

/// The keys of the first binding of `id` (Reply's window key, not its list
/// key).
fn keys_run(actions: &[ActionDto], id: &str) -> Vec<KeyDto> {
    actions
        .iter()
        .find(|action| action.id == id)
        .map(|action| action.keys.clone())
        .unwrap_or_default()
}

fn ctrl(key: &str) -> KeyDto {
    KeyDto {
        key: key.to_string(),
        ctrl: true,
        shift: false,
        alt: false,
    }
}

fn saved_overrides(out: &Outcome) -> Option<Vec<String>> {
    out.effects.iter().find_map(|effect| match effect {
        Effect::SaveSettings { settings } => Some(settings.keyboard_shortcut_overrides.clone()),
        _ => None,
    })
}

fn sent_actions(out: &Outcome) -> Option<Vec<ActionDto>> {
    out.patches.iter().find_map(|patch| match patch {
        PatchKind::Actions { actions } => Some(actions.clone()),
        _ => None,
    })
}

/// Where the key of `id` shows, after a change: the shortcuts dialog's row,
/// the palette's row, the header buttons' tooltip, and the keys the page runs.
fn everywhere(session: &mut Session, id: &str, label: &str) -> (String, String, String) {
    let state = &mut session.state;
    state.apply_intent(Intent::OpenShortcuts, &base()).unwrap();
    let dialog = state.snapshot(0, &base()).shortcuts.expect("open");
    let in_dialog = dialog
        .sections
        .iter()
        .flat_map(|section| &section.rows)
        .find(|row| row.action == id)
        .map(|row| row.keys.join("+"))
        .unwrap_or_default();
    state.apply_intent(Intent::CloseShortcuts, &base()).unwrap();
    state.apply_intent(Intent::OpenPalette, &base()).unwrap();
    let palette = state.snapshot(0, &base()).palette.expect("open");
    let in_palette = palette
        .rows
        .iter()
        .find(|row| row.action == id)
        .map(|row| row.keys.join("+"))
        .unwrap_or_default();
    state
        .apply_intent(Intent::ClosePalette { id: palette.id }, &base())
        .unwrap();
    let header = state.snapshot(0, &base()).list.header;
    let tooltip = header
        .mail
        .iter()
        .find(|button| button.action == id)
        .map(|button| button.tooltip.clone())
        .unwrap_or_default();
    assert!(tooltip.starts_with(label), "{tooltip}");
    (in_dialog, in_palette, tooltip)
}

/// The plan's "Done when": one override shows in the tab, the dialog, the
/// palette, the tooltips and the key handling, at once.
#[test]
fn a_new_key_works_at_once_in_the_tab_dialog_palette_tooltips_and_key_handling() {
    let mut session = opened();
    let out = set_key(&mut session, "app.compose", press("m", true, false));

    assert_eq!(
        saved_overrides(&out),
        Some(vec!["app.compose\u{1f}<Primary>m".to_string()])
    );
    let actions = sent_actions(&out).expect("the keys the page runs are sent");
    assert_eq!(keys_run(&actions, "app.compose"), [ctrl("m")]);
    assert!(
        out.patches
            .iter()
            .any(|patch| matches!(patch, PatchKind::Settings { .. }))
    );
    assert!(
        out.patches
            .iter()
            .any(|patch| matches!(patch, PatchKind::ListChanged { .. }))
    );
    assert_eq!(
        keys_run(&session.state.snapshot(0, &base()).actions, "app.compose"),
        [ctrl("m")]
    );

    let row = tab_row(&mut session, "app.compose");
    assert_eq!(row.keys.join("+"), "Ctrl+M");
    assert!(
        keyboard_tab(&mut session).capture.is_none(),
        "the question closed"
    );

    assert_eq!(
        everywhere(&mut session, "app.compose", "Compose"),
        (
            "Ctrl+M".to_string(),
            "Ctrl+M".to_string(),
            "Compose (Ctrl+M)".to_string()
        )
    );

    // The main menu shows the key a menu item runs.
    set_key(&mut session, "app.preferences", press("p", true, false));
    session.apply(Intent::OpenMainMenu);
    let menu = session.state.snapshot(0, &base()).menu.expect("open");
    let shortcut = menu
        .sections
        .iter()
        .flat_map(|section| &section.items)
        .find(|item| item.action == "app.preferences")
        .and_then(|item| item.shortcut.clone());
    assert_eq!(shortcut.as_deref(), Some("Ctrl+P"));
}

#[test]
fn backspace_puts_the_default_back_and_escape_changes_nothing() {
    let mut session = opened();
    set_key(&mut session, "app.compose", press("m", true, false));

    let out = set_key(
        &mut session,
        "app.compose",
        press("Backspace", false, false),
    );
    assert_eq!(saved_overrides(&out), Some(Vec::new()));
    let actions = sent_actions(&out).expect("sent again");
    assert_eq!(keys_run(&actions, "app.compose"), [ctrl("n")]);
    assert_eq!(
        tab_row(&mut session, "app.compose").keys.join("+"),
        "Ctrl+N"
    );
    assert_eq!(
        everywhere(&mut session, "app.compose", "Compose").2,
        "Compose (Ctrl+N)"
    );

    let out = set_key(&mut session, "app.compose", press("Escape", true, false));
    assert!(saved_overrides(&out).is_none());
    assert!(keyboard_tab(&mut session).capture.is_none());
}

#[test]
fn a_key_in_use_is_refused_with_the_command_that_has_it() {
    let mut session = opened();
    let out = set_key(&mut session, "win.mail-select-all", press("r", true, false));
    assert!(saved_overrides(&out).is_none(), "nothing saved");
    let capture = keyboard_tab(&mut session).capture.expect("still waiting");
    assert_eq!(
        capture.conflict.as_deref(),
        Some("That shortcut is already used by Reply.")
    );
    assert_eq!(capture.title, "Set shortcut");
    assert_eq!(
        capture.body,
        "Press a new shortcut for Select All. Press Escape to cancel, or Backspace to restore the default."
    );

    // The next free key is taken.
    let out = act(
        &mut session,
        PreferencesAction::CapturedKey {
            key: press("j", true, true),
        },
    );
    assert_eq!(
        saved_overrides(&out),
        Some(vec![
            "win.mail-select-all\u{1f}<Primary><Shift>j".to_string()
        ])
    );
    assert_eq!(
        tab_row(&mut session, "win.mail-select-all").keys.join("+"),
        "Shift+Ctrl+J"
    );
}

#[test]
fn a_moved_key_frees_its_old_one() {
    let mut session = opened();
    set_key(&mut session, "win.mail-reply", press("j", true, false));
    let out = set_key(&mut session, "win.mail-select-all", press("r", true, false));
    assert!(saved_overrides(&out).is_some(), "Ctrl+R is free now");
    let out = set_key(&mut session, "app.compose", press("j", true, false));
    assert!(saved_overrides(&out).is_none(), "Ctrl+J is Reply's now");
    assert_eq!(
        keyboard_tab(&mut session)
            .capture
            .and_then(|c| c.conflict)
            .as_deref(),
        Some("That shortcut is already used by Reply.")
    );
}

/// Review finding: Backspace put the command's own key back without asking
/// whether another command had taken that key since, so two commands ended
/// up on one key and the page ran only the first.
#[test]
fn backspace_is_refused_while_another_command_has_the_default_key() {
    let mut session = opened();
    set_key(&mut session, "win.mail-reply", press("j", true, false));
    set_key(&mut session, "win.mail-select-all", press("r", true, false));

    let out = set_key(
        &mut session,
        "win.mail-reply",
        press("Backspace", false, false),
    );
    assert!(saved_overrides(&out).is_none(), "nothing saved");
    let capture = keyboard_tab(&mut session).capture.expect("still waiting");
    assert_eq!(
        capture.conflict.as_deref(),
        Some("That shortcut is already used by Select All.")
    );
    assert_eq!(
        tab_row(&mut session, "win.mail-reply").keys.join("+"),
        "Ctrl+J",
        "Reply keeps its key"
    );
}

#[test]
fn a_modifier_alone_keeps_the_question_waiting() {
    let mut session = opened();
    let out = set_key(&mut session, "app.compose", press("Control", true, false));
    assert!(saved_overrides(&out).is_none());
    let capture = keyboard_tab(&mut session).capture.expect("still waiting");
    assert!(capture.conflict.is_none());
    act(&mut session, PreferencesAction::CancelCapture);
    assert!(keyboard_tab(&mut session).capture.is_none());
}

#[test]
fn pressing_the_commands_own_key_keeps_nothing_saved() {
    let mut session = opened();
    set_key(&mut session, "app.compose", press("m", true, false));
    let out = set_key(&mut session, "app.compose", press("n", true, false));
    assert_eq!(saved_overrides(&out), Some(Vec::new()));
}

#[test]
fn only_a_changeable_key_opens_the_question() {
    let mut session = opened();
    keyboard_tab(&mut session);
    let id = prefs(&session).id;
    for action in ["app.main-menu", "win.mail-unstar", "nothing", ""] {
        let refused = session.state.apply_intent(
            Intent::Preferences {
                id,
                action: PreferencesAction::CaptureShortcut {
                    action: action.to_string(),
                },
            },
            &base(),
        );
        assert!(
            matches!(refused, Err(IntentError::UnknownAction)),
            "{action}"
        );
    }
    assert!(keyboard_tab(&mut session).capture.is_none());
    // A key with no question open is let go.
    let out = act(
        &mut session,
        PreferencesAction::CapturedKey {
            key: press("j", true, false),
        },
    );
    assert!(saved_overrides(&out).is_none());
}

#[test]
fn restore_defaults_asks_then_clears_every_key() {
    let mut session = opened();
    set_key(&mut session, "app.compose", press("m", true, false));
    set_key(&mut session, "win.mail-reply", press("j", true, false));

    act(&mut session, PreferencesAction::RestoreShortcuts);
    let question = keyboard_tab(&mut session)
        .restore_question
        .expect("asked first");
    assert_eq!(question.title, "Restore default shortcuts?");
    assert!(question.is_destructive);

    let out = act(
        &mut session,
        PreferencesAction::AnswerQuestion {
            question: question.id,
            accept: false,
        },
    );
    assert!(saved_overrides(&out).is_none());
    assert!(keyboard_tab(&mut session).restore_question.is_none());
    assert_eq!(session.state.settings.keyboard_shortcut_overrides.len(), 2);

    act(&mut session, PreferencesAction::RestoreShortcuts);
    let question = keyboard_tab(&mut session).restore_question.expect("asked");
    let out = act(
        &mut session,
        PreferencesAction::AnswerQuestion {
            question: question.id,
            accept: true,
        },
    );
    assert_eq!(saved_overrides(&out), Some(Vec::new()));
    let actions = sent_actions(&out).expect("sent");
    assert_eq!(keys_run(&actions, "app.compose"), [ctrl("n")]);
    assert_eq!(keys_run(&actions, "win.mail-reply"), [ctrl("r")]);
    assert_eq!(
        tab_row(&mut session, "win.mail-reply").keys.join("+"),
        "Ctrl+R"
    );

    // An answer to a question no longer asked does nothing.
    let out = act(
        &mut session,
        PreferencesAction::AnswerQuestion {
            question: question.id,
            accept: true,
        },
    );
    assert!(saved_overrides(&out).is_none());
}

#[test]
fn the_shortcuts_dialog_lists_gnomes_sections_and_opens_from_its_action() {
    let mut session = Session::inbox();
    session.apply(Intent::RunAction {
        id: "app.keyboard-shortcuts".to_string(),
    });
    let dialog = session.state.snapshot(0, &base()).shortcuts.expect("open");
    let titles: Vec<&str> = dialog
        .sections
        .iter()
        .map(|section| section.title.as_str())
        .collect();
    assert_eq!(titles, ["Mail", "Go to", "Compose", "View"]);
    let first = &dialog.sections[0].rows[..3];
    assert_eq!(
        first
            .iter()
            .map(|row| (row.title.as_str(), row.keys.clone()))
            .collect::<Vec<_>>(),
        [
            ("Select All", vec!["Ctrl".to_string(), "A".to_string()]),
            ("Reply", vec!["Ctrl".to_string(), "R".to_string()]),
            ("Reply", vec!["R".to_string()]),
        ]
    );
    assert_eq!(
        first[2].subtitle.as_deref(),
        Some("When the message list is focused")
    );
}

#[test]
fn a_saved_key_from_the_file_shows_after_a_restart() {
    let settings = SettingsDto {
        keyboard_shortcut_overrides: vec!["win.mail-reply\u{1f}<Control>j".to_string()],
        ..SettingsDto::default()
    };
    let state = AppState::new(config(), settings);
    assert_eq!(
        keys_run(&state.snapshot(0, &base()).actions, "win.mail-reply"),
        [ctrl("j")]
    );
}

// The search.

fn search(session: &mut Session, query: &str) -> Vec<(String, String)> {
    act(
        session,
        PreferencesAction::Search {
            query: query.to_string(),
        },
    );
    prefs(session)
        .search
        .map(|search| {
            search
                .results
                .into_iter()
                .map(|result| (result.title, result.path))
                .collect()
        })
        .unwrap_or_default()
}

fn found(titles: &[(&str, &str)]) -> Vec<(String, String)> {
    titles
        .iter()
        .map(|(title, path)| (title.to_string(), path.to_string()))
        .collect()
}

/// GNOME's `57-prefs-search`: "image" finds these two rows, in this order.
#[test]
fn image_finds_gnomes_two_rows() {
    let mut session = opened();
    assert_eq!(
        search(&mut session, "image"),
        found(&[
            ("Typical inline images", "Composing → Messages"),
            ("Load remote images", "Privacy → Incoming mail"),
        ])
    );
}

#[test]
fn font_finds_the_three_font_rows_by_their_group() {
    let mut session = opened();
    assert_eq!(
        search(&mut session, "FONT"),
        found(&[
            ("Application", "Appearance → Font size"),
            ("Reader", "Appearance → Font size"),
            ("Editor", "Appearance → Font size"),
        ])
    );
}

#[test]
fn the_search_covers_the_accounts_and_keyboard_tabs() {
    let mut session = opened();
    let account = session.state.accounts[0].clone();
    let by_address = search(&mut session, &account.email.to_uppercase());
    assert_eq!(
        by_address,
        found(&[(account.label(), "Accounts → Accounts")])
    );
    let replies = search(&mut session, "reply all");
    assert_eq!(
        replies,
        found(&[
            ("Reply All", "Keyboard → Mail"),
            ("Reply All", "Keyboard → Mail")
        ])
    );
    assert_eq!(
        search(&mut session, "restore defaults"),
        found(&[("Restore Defaults", "Keyboard")])
    );
    assert!(search(&mut session, "zzzz").is_empty());
    assert!(
        prefs(&session).search.is_some(),
        "no results is still a search"
    );
    search(&mut session, "");
    assert!(prefs(&session).search.is_none(), "the tab shows again");
}

#[test]
fn a_result_opens_its_tab_at_its_row() {
    let mut session = opened();
    search(&mut session, "remote");
    act(
        &mut session,
        PreferencesAction::OpenSearchResult { result: 0 },
    );
    let shown = prefs(&session);
    assert_eq!(shown.tab, PreferencesTab::Privacy);
    assert!(shown.search.is_none(), "the search ends");
    let reveal = shown.reveal.expect("the row is shown");
    assert_eq!(
        reveal.target,
        PreferencesTarget::Row {
            row: PreferencesRowId::LoadRemoteImages
        }
    );

    search(&mut session, "select all");
    act(
        &mut session,
        PreferencesAction::OpenSearchResult { result: 0 },
    );
    let shown = prefs(&session);
    assert_eq!(shown.tab, PreferencesTab::Keyboard);
    let again = shown.reveal.expect("shown");
    assert!(again.number > reveal.number, "each opening scrolls again");
    assert_eq!(
        again.target,
        PreferencesTarget::Shortcut {
            action: "win.mail-select-all".to_string()
        }
    );

    // A number the results do not have is let go.
    search(&mut session, "select all");
    act(
        &mut session,
        PreferencesAction::OpenSearchResult { result: 9 },
    );
    assert!(prefs(&session).search.is_some());
}

/// As libadwaita: the rows a group holds are searched, not the rows an
/// expander row unfolds (GNOME's `57` does not find "Insert tracking pixel",
/// whose subtitle says "image").
#[test]
fn the_rows_inside_an_expander_are_not_searched() {
    let mut session = opened();
    assert!(search(&mut session, "tracking pixel url").is_empty());
    assert_eq!(
        search(&mut session, "open tracking"),
        found(&[("Open tracking", "Privacy → Outgoing mail")])
    );
}

/// The Snippets group (Composing tab) is searched as its own rows: each
/// snippet by its name and format, and "Add Snippet".
#[test]
fn the_search_finds_the_snippets_and_opens_one_at_its_row() {
    let mut session = opened();
    session.state.apply_event(
        alcedo_core::SyncEvent::SnippetsUpdated {
            snippets: crate::mock::mock_snippets(),
        },
        &base(),
    );
    assert_eq!(
        search(&mut session, "meeting"),
        found(&[("Meeting request", "Composing → Snippets")])
    );
    assert_eq!(
        search(&mut session, "add snippet"),
        found(&[("Add Snippet", "Composing → Snippets")])
    );
    search(&mut session, "out of office");
    act(
        &mut session,
        PreferencesAction::OpenSearchResult { result: 0 },
    );
    let shown = prefs(&session);
    assert_eq!(shown.tab, PreferencesTab::Composing);
    let wanted = shown
        .snippets
        .expect("the Snippets group")
        .rows
        .into_iter()
        .find(|row| row.name == "Out of office")
        .expect("its row")
        .snippet;
    assert_eq!(
        shown.reveal.expect("shown").target,
        PreferencesTarget::Snippet { snippet: wanted }
    );
}
