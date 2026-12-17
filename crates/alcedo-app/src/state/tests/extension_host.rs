//! What an extension's host side and its own outcomes can do to the screen
//! state's shell: tell its rules, open Preferences on a tab, add groups to
//! the Composing tab and items after "Help" in the main menu.

use std::sync::{Arc, Mutex};

use serde_json::json;

use super::session::Session;
use super::*;
use crate::contract::{MenuDto, PreferencesAction, PreferencesDto, PreferencesTab};
use crate::extension_rules::{
    ExtActionSpec, ExtOutcome, ExtensionGroupSpec, ExtensionPageSpec, ExtensionRefusal,
    ExtensionRules,
};
use crate::state::desktop::PlatformCall;
use crate::state::desktop::window_state::WindowCall;

/// What the hooks of a [`Shell`] were called with.
#[derive(Default)]
struct Calls {
    host_replied: Vec<serde_json::Value>,
    help_actions_run: Vec<String>,
}

/// An extension with a page, a group, help items, and the outcome it will
/// give to its next page request.
#[derive(Clone)]
struct Shell {
    name: &'static str,
    calls: Arc<Mutex<Calls>>,
    group_tab: Option<PreferencesTab>,
    help: Arc<Mutex<Vec<ExtActionSpec>>>,
    next: Arc<Mutex<ExtOutcome>>,
}

impl Shell {
    fn named(name: &'static str) -> Self {
        Self {
            name,
            calls: Arc::default(),
            group_tab: None,
            help: Arc::default(),
            next: Arc::default(),
        }
    }

    fn offering_help(self, ids: &[&str]) -> Self {
        *self.help.lock().unwrap() = ids
            .iter()
            .map(|id| ExtActionSpec {
                id: (*id).into(),
                label: format!("{id} label"),
                needs_one_message: false,
            })
            .collect();
        self
    }

    fn install(&self, session: &mut Session) {
        let state = std::mem::replace(
            &mut session.state,
            AppState::new(config(), SettingsDto::default()),
        );
        session.state = state.with_extension_rules(vec![Box::new(self.clone())]);
    }
}

impl ExtensionRules for Shell {
    fn name(&self) -> &'static str {
        self.name
    }
    fn preferences_pages(&self) -> Vec<ExtensionPageSpec> {
        vec![ExtensionPageSpec {
            id: "page".into(),
            title: "Shell".into(),
            icon: "mail".into(),
        }]
    }
    fn preferences_groups(&self) -> Vec<ExtensionGroupSpec> {
        self.group_tab
            .map(|tab| ExtensionGroupSpec {
                id: "group".into(),
                tab,
            })
            .into_iter()
            .collect()
    }
    fn help_actions(&self) -> Vec<ExtActionSpec> {
        self.help.lock().unwrap().clone()
    }
    fn run_help_action(&mut self, id: &str) -> ExtOutcome {
        self.calls.lock().unwrap().help_actions_run.push(id.into());
        ExtOutcome {
            toast: Some(format!("Help item {id}")),
            ..ExtOutcome::default()
        }
    }
    fn host_replied(&mut self, payload: serde_json::Value) -> ExtOutcome {
        self.calls.lock().unwrap().host_replied.push(payload);
        ExtOutcome::default()
    }
    fn on_web_intent(
        &mut self,
        _payload: serde_json::Value,
    ) -> Result<ExtOutcome, ExtensionRefusal> {
        Ok(std::mem::take(&mut self.next.lock().unwrap()))
    }
}

fn preferences(session: &Session) -> PreferencesDto {
    *session
        .state
        .snapshot(0, &base())
        .preferences
        .expect("Preferences is open")
}

fn main_menu(session: &mut Session) -> MenuDto {
    session.apply(Intent::OpenMainMenu);
    session
        .state
        .snapshot(0, &base())
        .menu
        .expect("the main menu is open")
}

fn actions_of(menu: &MenuDto) -> Vec<String> {
    menu.sections
        .iter()
        .flat_map(|section| section.items.iter().map(|item| item.action.clone()))
        .collect()
}

#[test]
fn a_host_reply_for_an_unknown_extension_is_dropped() {
    let shell = Shell::named("shell");
    let mut session = Session::inbox();
    shell.install(&mut session);

    let out = session
        .state
        .extension_host_replied("nobody", json!({"secret": "payload"}));

    assert!(out.patches.is_empty() && out.effects.is_empty() && out.commands.is_empty());
    assert!(
        shell.calls.lock().unwrap().host_replied.is_empty(),
        "no other extension heard it"
    );

    session
        .state
        .extension_host_replied("shell", json!({"n": 1}));
    assert_eq!(shell.calls.lock().unwrap().host_replied, [json!({"n": 1})]);
}

#[test]
fn open_preferences_opens_the_tab_asked_for() {
    let shell = Shell::named("shell");
    let mut session = Session::inbox();
    shell.install(&mut session);
    let ask = |session: &mut Session, tab| {
        *shell.next.lock().unwrap() = ExtOutcome {
            open_preferences: Some(tab),
            ..ExtOutcome::default()
        };
        session.apply(Intent::Extension {
            extension: "shell".into(),
            payload: json!({}),
        })
    };

    // Window closed: it opens on the tab, and the main window comes forward.
    let out = ask(&mut session, PreferencesTab::Composing);
    assert_eq!(preferences(&session).tab, PreferencesTab::Composing);
    assert!(
        out.effects.iter().any(|effect| matches!(
            effect,
            Effect::Platform(PlatformCall::Window(
                WindowCall::Present | WindowCall::Rebuild
            ))
        )),
        "the main window is brought forward"
    );

    // Window open on an extension's own page: the tab takes its place.
    session.apply(Intent::Preferences {
        id: preferences(&session).id,
        action: PreferencesAction::ShowExtensionTab {
            id: "shell:page".into(),
        },
    });
    assert_eq!(
        preferences(&session).extension_tab.as_deref(),
        Some("shell:page")
    );
    ask(&mut session, PreferencesTab::Composing);
    let shown = preferences(&session);
    assert_eq!(
        (shown.tab, shown.extension_tab),
        (PreferencesTab::Composing, None)
    );

    // And another tab moves it again.
    ask(&mut session, PreferencesTab::Privacy);
    assert_eq!(preferences(&session).tab, PreferencesTab::Privacy);
}

#[test]
fn extension_groups_show_on_the_composing_tab() {
    let shell = Shell {
        group_tab: Some(PreferencesTab::Composing),
        ..Shell::named("shell")
    };
    let mut session = Session::inbox();
    shell.install(&mut session);
    session.apply(Intent::OpenPreferences);
    let id = preferences(&session).id;
    let groups = |session: &Session| -> Vec<String> {
        preferences(session)
            .extension_groups
            .into_iter()
            .map(|group| group.id)
            .collect()
    };

    for (tab, wanted) in [
        (PreferencesTab::General, vec![]),
        (PreferencesTab::Composing, vec!["shell:group".to_string()]),
        (PreferencesTab::Privacy, vec![]),
    ] {
        session.apply(Intent::Preferences {
            id,
            action: PreferencesAction::ShowTab { tab },
        });
        assert_eq!(groups(&session), wanted, "{tab:?}");
    }
}

#[test]
fn help_actions_show_in_the_main_menu_only_when_offered() {
    let mut plain = Session::inbox();
    let without = main_menu(&mut plain);

    // An extension that offers none leaves the menu as it was.
    let silent = Shell::named("shell");
    let mut session = Session::inbox();
    silent.install(&mut session);
    assert_eq!(main_menu(&mut session), without);

    // Two items follow "Help", in order; the rest is as it was.
    let shell = Shell::named("shell").offering_help(&["ask", "guide"]);
    let mut session = Session::inbox();
    shell.install(&mut session);
    let with = main_menu(&mut session);
    let mut expected = actions_of(&without);
    let help = expected.iter().position(|id| id == "app.help").unwrap();
    expected.splice(
        help + 1..help + 1,
        ["ext:shell:ask".to_string(), "ext:shell:guide".to_string()],
    );
    assert_eq!(actions_of(&with), expected);
    let labels: Vec<_> = with
        .sections
        .iter()
        .flat_map(|section| &section.items)
        .filter(|item| item.action.starts_with("ext:"))
        .map(|item| (item.label.as_str(), item.enabled))
        .collect();
    assert_eq!(labels, [("ask label", true), ("guide label", true)]);

    // Chosen, an item runs in the extension's rules, in the main window.
    session.apply(Intent::RunAction {
        id: "ext:shell:guide".into(),
    });
    assert_eq!(shell.calls.lock().unwrap().help_actions_run, ["guide"]);
    assert_eq!(session.toast_texts(), ["Help item guide"]);

    // Asked each time the menu opens: an item that went is gone, and cannot
    // be run as a help item either.
    shell.help.lock().unwrap().clear();
    assert_eq!(main_menu(&mut session), without);
    let refused = session.state.apply_intent(
        Intent::RunAction {
            id: "ext:shell:guide".into(),
        },
        &base(),
    );
    assert_eq!(refused.unwrap_err(), IntentError::UnknownAction);
    assert_eq!(shell.calls.lock().unwrap().help_actions_run, ["guide"]);
}
