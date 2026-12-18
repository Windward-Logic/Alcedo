//! Extensions' spaces: their rail buttons, showing one in place of the mail
//! (and of Contacts), going back, the hooks that tell their rules, and their
//! palette entries.

use std::sync::{Arc, Mutex};

use serde_json::json;

use super::session::Session;
use super::*;
use crate::contract::{ActionIcon, SpaceDto, SpacesDto};
use crate::extension_rules::{ExtOutcome, ExtensionRules, SpaceSpec};

/// An extension whose spaces the test changes, which records each space hook
/// and answers it, and any page request, with what the test queued.
#[derive(Clone, Default)]
struct Spacer {
    name: &'static str,
    spaces: Arc<Mutex<Vec<SpaceSpec>>>,
    told: Arc<Mutex<Vec<String>>>,
    answers: Arc<Mutex<Vec<ExtOutcome>>>,
}

impl Spacer {
    fn offering(name: &'static str, ids: &[&str]) -> Self {
        let spacer = Self {
            name,
            ..Self::default()
        };
        spacer.offer(ids);
        spacer
    }

    fn offer(&self, ids: &[&str]) {
        *self.spaces.lock().unwrap() = ids.iter().map(|id| spec(id)).collect();
    }

    fn will_answer(&self, outcome: ExtOutcome) {
        self.answers.lock().unwrap().push(outcome);
    }

    fn told(&self) -> Vec<String> {
        std::mem::take(&mut self.told.lock().unwrap())
    }

    fn note(&self, what: String) -> ExtOutcome {
        self.told.lock().unwrap().push(what);
        let mut answers = self.answers.lock().unwrap();
        if answers.is_empty() {
            ExtOutcome::default()
        } else {
            answers.remove(0)
        }
    }
}

impl ExtensionRules for Spacer {
    fn name(&self) -> &'static str {
        self.name
    }
    fn spaces(&self) -> Vec<SpaceSpec> {
        self.spaces.lock().unwrap().clone()
    }
    fn space_shown(&mut self, id: &str) -> ExtOutcome {
        self.note(format!("shown {id}"))
    }
    fn space_left(&mut self, id: &str) -> ExtOutcome {
        self.note(format!("left {id}"))
    }
    fn on_web_intent(
        &mut self,
        _payload: serde_json::Value,
    ) -> Result<ExtOutcome, crate::extension_rules::ExtensionRefusal> {
        Ok(self.note("page".into()))
    }
    fn host_replied(&mut self, _payload: serde_json::Value) -> ExtOutcome {
        self.note("host".into())
    }
}

/// The space `id`: titled and labelled after it.
fn spec(id: &str) -> SpaceSpec {
    SpaceSpec {
        id: id.into(),
        title: format!("Title {id}"),
        icon: ActionIcon::Calendar,
        palette_label: format!("Show {id}"),
    }
}

fn session_with(extensions: &[&Spacer]) -> Session {
    let mut session = Session::inbox();
    session.state = session.state.with_extension_rules(
        extensions
            .iter()
            .map(|spacer| Box::new((*spacer).clone()) as Box<dyn ExtensionRules + Send>)
            .collect(),
    );
    session
}

fn spaces(session: &Session) -> SpacesDto {
    *session.state.snapshot(0, &base()).spaces
}

fn shown(session: &Session) -> Option<String> {
    spaces(session).shown
}

fn contacts_open(session: &Session) -> bool {
    session.state.snapshot(0, &base()).contacts.pane.is_some()
}

fn run_action(session: &mut Session, action: &str) -> Outcome {
    session.apply(Intent::RunAction { id: action.into() })
}

/// The last rail `out` sends, if it sends one.
fn sent_spaces(out: &Outcome) -> Option<SpacesDto> {
    out.patches.iter().rev().find_map(|patch| match patch {
        PatchKind::Spaces { spaces } => Some((**spaces).clone()),
        _ => None,
    })
}

#[test]
fn spaces_show_on_the_rail_only_when_offered() {
    // No extension, or one that offers none: the rail is as it was.
    let plain = Session::inbox();
    assert_eq!(spaces(&plain), SpacesDto::default());
    let quiet = Spacer::offering("quiet", &[]);
    let mut session = session_with(&[&quiet]);
    assert_eq!(spaces(&session), SpacesDto::default());
    let out = session.apply(Intent::OpenPalette);
    assert_eq!(sent_spaces(&out), None, "nothing new to send");

    // Offered: one button each, in order, after the extensions' order.
    let first = Spacer::offering("first", &["one", "two"]);
    let second = Spacer::offering("second", &["three"]);
    let mut session = session_with(&[&first, &second]);
    let button = |extension: &str, space: &str| SpaceDto {
        action: format!("space:{extension}:{space}"),
        extension: extension.into(),
        space: space.into(),
        title: format!("Title {space}"),
        icon: ActionIcon::Calendar,
    };
    assert_eq!(
        spaces(&session),
        SpacesDto {
            spaces: vec![
                button("first", "one"),
                button("first", "two"),
                button("second", "three"),
            ],
            shown: None,
        }
    );

    // A space no longer offered leaves the rail at the next change.
    first.offer(&["two"]);
    let out = session.apply(Intent::OpenPalette);
    let rail = sent_spaces(&out).expect("the rail is sent again");
    let actions: Vec<&str> = rail.spaces.iter().map(|s| s.action.as_str()).collect();
    assert_eq!(actions, ["space:first:two", "space:second:three"]);
}

#[test]
fn showing_a_space_hides_the_mail_and_mail_brings_it_back() {
    let spacer = Spacer::offering("spacer", &["one", "two"]);
    let mut session = session_with(&[&spacer]);
    let one = "space:spacer:one";

    // Over Contacts: the space takes its place.
    run_action(&mut session, "app.contacts");
    assert!(contacts_open(&session));
    let out = run_action(&mut session, one);
    assert_eq!(shown(&session).as_deref(), Some(one));
    assert!(!contacts_open(&session), "Contacts gives way to the space");
    assert_eq!(
        sent_spaces(&out).and_then(|rail| rail.shown).as_deref(),
        Some(one)
    );
    // The mail stays as it was behind it: the same view and list.
    let view = session.state.view;
    assert!(!session.ids().is_empty());

    // The rail's Mail button, Contacts, Compose (Ctrl+N) and a folder each
    // bring the mail (or Contacts) back.
    let inbox = ViewKey::Everything;
    let back: [(&str, Intent); 4] = [
        (
            "Mail",
            Intent::RunAction {
                id: "app.show-mail".into(),
            },
        ),
        (
            "Contacts",
            Intent::RunAction {
                id: "app.contacts".into(),
            },
        ),
        ("Compose", Intent::ComposeNew { to: None }),
        ("a folder", Intent::SelectView { view: inbox }),
    ];
    for (what, intent) in back {
        run_action(&mut session, one);
        assert_eq!(shown(&session).as_deref(), Some(one), "{what}: shown first");
        let out = session.apply(intent);
        assert_eq!(shown(&session), None, "{what} leaves the space");
        assert_eq!(
            sent_spaces(&out).map(|rail| rail.shown),
            Some(None),
            "{what}"
        );
        assert_eq!(contacts_open(&session), what == "Contacts", "{what}");
        if what == "Mail" {
            assert_eq!(session.state.view, view, "the mail is as it was");
        }
    }

    // Another space replaces the one shown.
    run_action(&mut session, one);
    run_action(&mut session, "space:spacer:two");
    assert_eq!(shown(&session).as_deref(), Some("space:spacer:two"));
}

#[test]
fn an_unknown_space_is_refused() {
    let spacer = Spacer::offering("spacer", &["one"]);
    let mut session = session_with(&[&spacer]);
    session.apply(Intent::OpenPalette);
    let long = format!("space:spacer:{}", "x".repeat(500));

    for action in ["space:spacer:none", "space:nobody:one", "space:one", &long] {
        let refused = session
            .state
            .apply_intent(Intent::RunAction { id: action.into() }, &base());
        let Err(IntentError::UnknownSpace { id }) = refused else {
            panic!("{action:.80} was not refused as an unknown space: {refused:?}");
        };
        assert!(id.chars().count() <= 64, "the id is cut short");
        assert!(action.starts_with(&id));
    }
    assert_eq!(shown(&session), None);
    assert!(
        session.state.snapshot(0, &base()).palette.is_some(),
        "a refused request changes nothing on screen"
    );
    assert!(spacer.told().is_empty());

    // Rules may show only their own space.
    let other = Spacer::offering("other", &["mine"]);
    let mut session = session_with(&[&spacer, &other]);
    spacer.will_answer(ExtOutcome {
        show_space: Some("mine".into()),
        ..ExtOutcome::default()
    });
    session.apply(Intent::Extension {
        extension: "spacer".into(),
        payload: json!({}),
    });
    assert_eq!(shown(&session), None);
    assert!(other.told().is_empty());
}

#[test]
fn space_shown_and_left_reach_the_rules() {
    let spacer = Spacer::offering("spacer", &["one", "two"]);
    let mut session = session_with(&[&spacer]);

    run_action(&mut session, "space:spacer:one");
    assert_eq!(spacer.told(), ["shown one"]);
    // Shown again: not news.
    run_action(&mut session, "space:spacer:one");
    assert!(spacer.told().is_empty());
    run_action(&mut session, "space:spacer:two");
    assert_eq!(spacer.told(), ["left one", "shown two"]);
    run_action(&mut session, "app.show-mail");
    assert_eq!(spacer.told(), ["left two"]);

    // Its rules show it from a page request, and its answer is carried
    // out; a space it asks for from the hook itself is let go.
    spacer.will_answer(ExtOutcome {
        show_space: Some("one".into()),
        ..ExtOutcome::default()
    });
    spacer.will_answer(ExtOutcome {
        toast: Some("one is here".into()),
        show_space: Some("two".into()),
        ..ExtOutcome::default()
    });
    session.apply(Intent::Extension {
        extension: "spacer".into(),
        payload: json!({}),
    });
    assert_eq!(spacer.told(), ["page", "shown one"]);
    assert_eq!(shown(&session).as_deref(), Some("space:spacer:one"));
    assert!(session.toast_texts().contains(&"one is here".to_string()));

    // From the host side too, which redraws nothing else.
    run_action(&mut session, "app.show-mail");
    spacer.told();
    spacer.will_answer(ExtOutcome {
        show_space: Some("two".into()),
        ..ExtOutcome::default()
    });
    let out = session.state.extension_host_replied("spacer", json!({}));
    assert_eq!(spacer.told(), ["host", "shown two"]);
    assert_eq!(
        sent_spaces(&out).and_then(|rail| rail.shown).as_deref(),
        Some("space:spacer:two")
    );

    // Taken off the rail while shown: left, and the mail comes back.
    spacer.offer(&["one"]);
    session.apply(Intent::OpenPalette);
    assert_eq!(spacer.told(), ["left two"]);
    assert_eq!(shown(&session), None);
}

#[test]
fn the_palette_lists_each_space() {
    let palette_actions = |session: &Session| -> Vec<(String, String, String, ActionIcon)> {
        session
            .state
            .snapshot(0, &base())
            .palette
            .expect("the palette is open")
            .rows
            .into_iter()
            .filter(|row| row.action.starts_with("space:"))
            .map(|row| (row.action, row.label, row.subtitle, row.icon))
            .collect()
    };
    let mut plain = Session::inbox();
    plain.apply(Intent::OpenPalette);
    assert!(palette_actions(&plain).is_empty());

    let first = Spacer::offering("first", &["one"]);
    let second = Spacer::offering("second", &["two"]);
    let mut session = session_with(&[&first, &second]);
    session.apply(Intent::OpenPalette);
    let entry = |extension: &str, space: &str| {
        (
            format!("space:{extension}:{space}"),
            format!("Show {space}"),
            "Go to".to_string(),
            ActionIcon::Calendar,
        )
    };
    assert_eq!(
        palette_actions(&session),
        [entry("first", "one"), entry("second", "two")]
    );

    // Found by its words, and run from there: the palette closes.
    let id = session.state.snapshot(0, &base()).palette.unwrap().id;
    session.apply(Intent::FilterPalette {
        id,
        query: "show two".into(),
    });
    let rows = session.state.snapshot(0, &base()).palette.unwrap().rows;
    assert_eq!(
        rows.first().map(|row| row.action.as_str()),
        Some("space:second:two")
    );
    run_action(&mut session, "space:second:two");
    assert_eq!(shown(&session).as_deref(), Some("space:second:two"));
    assert!(session.state.snapshot(0, &base()).palette.is_none());
}

/// A link clicked in a space's document frame (`link_clicked` names no frame,
/// so it arrives as `OpenLink` while the space is on screen): a `mailto:`
/// link starts a message to its address that is on screen, so the space
/// gives way to the mail as it does for Compose; a web link is left to the
/// host and the space stays; any other scheme is refused and nothing moves.
#[test]
fn a_link_from_a_space_follows_the_link_rule_and_a_mail_link_shows_its_message() {
    let one = "space:spacer:one";
    let composer_to = |session: &Session| -> Option<Vec<String>> {
        let composer = session.state.snapshot(0, &base()).composer?;
        Some(
            composer
                .to
                .chips
                .into_iter()
                .map(|chip| chip.text)
                .collect(),
        )
    };
    struct Row {
        link: &'static str,
        to: Option<&'static [&'static str]>,
        opened: Option<&'static str>,
        space_stays: bool,
        refused: bool,
    }
    let rows = [
        Row {
            link: "mailto:notes@example.com",
            to: Some(&["notes@example.com"]),
            opened: None,
            space_stays: false,
            refused: false,
        },
        Row {
            link: "https://example.org/notes",
            to: None,
            opened: Some("https://example.org/notes"),
            space_stays: true,
            refused: false,
        },
        Row {
            link: "javascript:alert(1)",
            to: None,
            opened: None,
            space_stays: true,
            refused: true,
        },
        Row {
            link: "file:///etc/passwd",
            to: None,
            opened: None,
            space_stays: true,
            refused: true,
        },
    ];
    for row in rows {
        let spacer = Spacer::offering("spacer", &["one"]);
        let mut session = session_with(&[&spacer]);
        run_action(&mut session, one);
        let result = session.state.apply_intent(
            Intent::OpenLink {
                url: row.link.into(),
            },
            &base(),
        );
        let link = row.link;
        if row.refused {
            assert!(
                matches!(result, Err(IntentError::LinkSchemeRefused { .. })),
                "{link}: {result:?}"
            );
        } else {
            let out = result.unwrap_or_else(|err| panic!("{link}: {err}"));
            let opened: Vec<&str> = out
                .effects
                .iter()
                .filter_map(|effect| match effect {
                    Effect::OpenExternal { url } => Some(url.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(opened, row.opened.into_iter().collect::<Vec<_>>(), "{link}");
        }
        let to = row.to.map(|to| to.iter().map(|a| a.to_string()).collect());
        assert_eq!(composer_to(&session), to, "{link}: the message on screen");
        let stays = shown(&session).as_deref() == Some(one);
        assert_eq!(stays, row.space_stays, "{link}: the space");
    }
}
