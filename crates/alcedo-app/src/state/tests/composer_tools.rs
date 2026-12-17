//! Extensions' composer tools: the toolbar buttons and their keys, the body
//! a tool is told of, and a body an extension puts back, which is made safe
//! and reloads the editor.

use std::sync::{Arc, Mutex};

use alcedo_core::ComposeFormat;
use serde_json::json;

use super::session::Session;
use super::*;
use crate::actions::{Overrides, action_dtos};
use crate::contract::{
    ActionScope, BodyFormat, ComposerDto, ComposerToolDto, ComposerToolIcon, KeyDto,
};
use crate::extension_rules::{
    ComposerBodyChange, ComposerFacts, ComposerToolSpec, EXTENSION_PAYLOAD_MAX, ExtOutcome,
    ExtensionRules,
};
use crate::shortcuts::encode_overrides;

/// One call of a tool: its id, what it was told, and the page's payload.
type ToolCall = (String, ComposerFacts, Option<serde_json::Value>);

/// An extension with composer tools, which records each call and answers
/// with the outcomes the test queued, in order.
#[derive(Clone, Default)]
struct Toolkit {
    name: &'static str,
    tools: Arc<Mutex<Vec<ComposerToolSpec>>>,
    calls: Arc<Mutex<Vec<ToolCall>>>,
    outcomes: Arc<Mutex<Vec<ExtOutcome>>>,
}

impl Toolkit {
    fn named(name: &'static str, tools: Vec<ComposerToolSpec>) -> Self {
        Self {
            name,
            tools: Arc::new(Mutex::new(tools)),
            ..Self::default()
        }
    }

    fn will_answer(&self, outcome: ExtOutcome) {
        self.outcomes.lock().unwrap().push(outcome);
    }

    fn calls(&self) -> Vec<ToolCall> {
        std::mem::take(&mut self.calls.lock().unwrap())
    }

    fn next_outcome(&self) -> ExtOutcome {
        let mut outcomes = self.outcomes.lock().unwrap();
        if outcomes.is_empty() {
            ExtOutcome::default()
        } else {
            outcomes.remove(0)
        }
    }
}

impl ExtensionRules for Toolkit {
    fn name(&self) -> &'static str {
        self.name
    }
    fn composer_tools(&self) -> Vec<ComposerToolSpec> {
        self.tools.lock().unwrap().clone()
    }
    fn run_composer_tool(
        &mut self,
        tool: &str,
        composer: &ComposerFacts,
        payload: Option<serde_json::Value>,
    ) -> ExtOutcome {
        self.calls
            .lock()
            .unwrap()
            .push((tool.to_string(), composer.clone(), payload));
        self.next_outcome()
    }
    fn on_web_intent(
        &mut self,
        _payload: serde_json::Value,
    ) -> Result<ExtOutcome, crate::extension_rules::ExtensionRefusal> {
        Ok(self.next_outcome())
    }
}

fn spec(id: &str, shortcut: Option<char>) -> ComposerToolSpec {
    ComposerToolSpec {
        id: id.into(),
        label: format!("{id} tool"),
        icon: ComposerToolIcon::Replace,
        shortcut,
    }
}

fn ctrl_shift(letter: &str) -> KeyDto {
    KeyDto {
        key: letter.into(),
        ctrl: true,
        shift: true,
        alt: false,
    }
}

fn session_with(extensions: &[&Toolkit]) -> Session {
    let mut session = Session::inbox();
    session.state = session.state.with_extension_rules(
        extensions
            .iter()
            .map(|toolkit| Box::new((*toolkit).clone()) as Box<dyn ExtensionRules + Send>)
            .collect(),
    );
    session
}

fn composer(session: &Session) -> ComposerDto {
    session
        .state
        .snapshot(0, &base())
        .composer
        .expect("a composer")
}

/// A new message in the main window holding `body` in `format`.
fn write(session: &mut Session, format: BodyFormat, body: &str) -> u32 {
    session.apply(Intent::ComposeNew { to: None });
    let id = composer(session).id;
    if composer(session).format != format {
        session.apply(Intent::ComposerFormat {
            id,
            format,
            body: String::new(),
        });
    }
    session.apply(Intent::ComposerBody {
        id,
        body: body.into(),
        format,
    });
    id
}

fn run(id: u32, tool: &str, payload: Option<serde_json::Value>) -> Intent {
    Intent::RunComposerTool {
        id,
        tool: tool.into(),
        payload,
    }
}

fn body_of(session: &Session, id: u32) -> (String, u32) {
    let shown = session
        .state
        .snapshot(0, &base())
        .composer
        .filter(|open| open.id == id)
        .unwrap_or_else(|| session.window(id));
    (shown.body, shown.body_revision)
}

fn autosaves(out: &Outcome, id: u32) -> bool {
    out.effects
        .iter()
        .any(|effect| matches!(effect, Effect::AutosaveSoon { composer } if *composer == id))
}

#[test]
fn composer_tools_show_only_when_an_extension_offers_them() {
    // No extension, and one that offers no tool: no buttons.
    for extensions in [vec![], vec![Toolkit::named("quiet", Vec::new())]] {
        let mut session = session_with(&extensions.iter().collect::<Vec<_>>());
        let id = write(&mut session, BodyFormat::Plain, "Hi");
        assert_eq!(composer(&session).tools, []);
        session.apply(Intent::PopOut { id });
        assert_eq!(session.window(id).tools, []);
    }

    // One that offers a tool: in the main window and in a window of its own.
    let toolkit = Toolkit::named("toolkit", vec![spec("echo", Some('E'))]);
    let mut session = session_with(&[&toolkit]);
    let id = write(&mut session, BodyFormat::Plain, "Hi");
    let expected = vec![ComposerToolDto {
        tool: "ext:toolkit:echo".into(),
        label: "echo tool".into(),
        icon: ComposerToolIcon::Replace,
        shortcut: Some(ctrl_shift("e")),
    }];
    assert_eq!(composer(&session).tools, expected);
    session.apply(Intent::PopOut { id });
    assert_eq!(session.window(id).tools, expected);
}

#[test]
fn a_composer_tool_gets_the_sent_body_and_runs_in_its_composers_window() {
    let toolkit = Toolkit::named("toolkit", vec![spec("echo", None)]);
    let mut session = session_with(&[&toolkit]);
    let id = write(&mut session, BodyFormat::Html, "<p>Draft</p>");
    let account = composer(&session).account;
    let told = |body: &str| ComposerFacts {
        composer: id,
        account,
        format: ComposeFormat::Html,
        body: body.into(),
    };

    // In the main window: the body the page sent just before, then the tool.
    session.apply(Intent::ComposerBody {
        id,
        body: "<p>Typed last</p>".into(),
        format: BodyFormat::Html,
    });
    toolkit.will_answer(ExtOutcome {
        toast: Some("Tool ran".into()),
        ..ExtOutcome::default()
    });
    session.apply(run(id, "ext:toolkit:echo", None));
    assert_eq!(
        toolkit.calls(),
        [("echo".to_string(), told("<p>Typed last</p>"), None)]
    );
    let toast = session.toasts().into_iter().find(|t| t.text == "Tool ran");
    assert_eq!(toast.expect("its toast").window, None);

    // In a window of its own: the toast shows there, with the page's payload.
    session.apply(Intent::PopOut { id });
    session.apply(Intent::ComposerBody {
        id,
        body: "<p>Typed in its window</p>".into(),
        format: BodyFormat::Html,
    });
    toolkit.will_answer(ExtOutcome {
        toast: Some("Tool ran there".into()),
        ..ExtOutcome::default()
    });
    session.apply(run(id, "ext:toolkit:echo", Some(json!({ "step": 2 }))));
    assert_eq!(
        toolkit.calls(),
        [(
            "echo".to_string(),
            told("<p>Typed in its window</p>"),
            Some(json!({ "step": 2 }))
        )]
    );
    let toast = session
        .toasts()
        .into_iter()
        .find(|t| t.text == "Tool ran there");
    assert_eq!(toast.expect("its toast").window, Some(id));
}

#[test]
fn a_tool_not_offered_now_or_a_gone_composer_is_refused() {
    let toolkit = Toolkit::named("toolkit", vec![spec("echo", None)]);
    let other = Toolkit::named("other", vec![spec("own", None)]);
    let mut session = session_with(&[&toolkit, &other]);
    let id = write(&mut session, BodyFormat::Plain, "Hi");
    let refused = |session: &mut Session, intent| session.state.apply_intent(intent, &base()).err();

    // A tool its extension does not offer, one named by another extension,
    // a name that is not a tool's, and one taken back since it was drawn.
    for tool in ["ext:toolkit:own", "ext:ghost:echo", "echo", "ext:toolkit"] {
        assert_eq!(
            refused(&mut session, run(id, tool, None)),
            Some(IntentError::UnknownAction),
            "{tool}"
        );
    }
    toolkit.tools.lock().unwrap().clear();
    assert_eq!(
        refused(&mut session, run(id, "ext:toolkit:echo", None)),
        Some(IntentError::UnknownAction)
    );
    *toolkit.tools.lock().unwrap() = vec![spec("echo", None)];

    // A payload over the cap.
    let heavy = json!("x".repeat(EXTENSION_PAYLOAD_MAX));
    assert_eq!(
        refused(&mut session, run(id, "ext:toolkit:echo", Some(heavy))),
        Some(IntentError::ExtensionPayloadTooLarge)
    );

    // A composer that is gone.
    session.apply(Intent::Discard { id });
    session.reply(true);
    assert_eq!(
        refused(&mut session, run(id, "ext:toolkit:echo", None)),
        Some(IntentError::UnknownComposer)
    );
    assert!(toolkit.calls().is_empty() && other.calls().is_empty());
}

#[test]
fn a_body_from_an_extension_is_sanitised_and_reloads_the_editor() {
    struct Case {
        format: BodyFormat,
        given: &'static str,
        kept: &'static str,
    }
    let cases = [
        Case {
            format: BodyFormat::Html,
            given: r#"<p onclick="steal()">NEW</p><script>steal()</script><img src="https://tracker.example/p.gif">"#,
            kept: "<p>NEW</p>",
        },
        Case {
            format: BodyFormat::Plain,
            given: "<b>NEW</b> as typed",
            kept: "<b>NEW</b> as typed",
        },
        Case {
            format: BodyFormat::Markdown,
            given: "**NEW** <script>x</script>",
            kept: "**NEW** <script>x</script>",
        },
    ];
    for case in cases {
        let toolkit = Toolkit::named("toolkit", vec![spec("echo", None)]);
        let mut session = session_with(&[&toolkit]);
        let id = write(&mut session, case.format, "old");
        let (_, revision) = body_of(&session, id);
        toolkit.will_answer(ExtOutcome {
            set_composer_body: Some(ComposerBodyChange {
                composer: id,
                body: case.given.into(),
            }),
            ..ExtOutcome::default()
        });

        let out = session.apply(run(id, "ext:toolkit:echo", None));

        let (body, new_revision) = body_of(&session, id);
        assert_eq!(body, case.kept, "{:?}", case.format);
        assert_eq!(new_revision, revision + 1, "the editor reloads");
        assert_eq!(composer(&session).format, case.format, "the format stays");
        assert!(autosaves(&out, id), "the copy kept after a crash follows");
    }
}

#[test]
fn a_body_for_a_closed_composer_is_dropped() {
    let toolkit = Toolkit::named("toolkit", vec![spec("echo", None)]);
    let mut session = session_with(&[&toolkit]);
    let id = write(&mut session, BodyFormat::Plain, "Mine");
    let gone = id + 100;
    toolkit.will_answer(ExtOutcome {
        set_composer_body: Some(ComposerBodyChange {
            composer: gone,
            body: "Not mine".into(),
        }),
        ..ExtOutcome::default()
    });

    let out = session.apply(Intent::Extension {
        extension: "toolkit".into(),
        payload: json!({ "late": true }),
    });

    assert_eq!(body_of(&session, id).0, "Mine");
    assert!(out.patches.is_empty());
    assert!(!autosaves(&out, gone) && !autosaves(&out, id));
}

#[test]
fn a_taken_shortcut_is_ignored() {
    let first = Toolkit::named(
        "first",
        vec![
            spec("mine", Some('e')),
            spec("source", Some('h')),
            spec("digit", Some('7')),
            spec("compose", Some('k')),
        ],
    );
    let second = Toolkit::named(
        "second",
        vec![spec("same", Some('E')), spec("free", Some('j'))],
    );
    let mut session = session_with(&[&first, &second]);
    // The person put Compose, which works everywhere, on Ctrl+Shift+K.
    session.state.settings.keyboard_shortcut_overrides =
        encode_overrides(&[("app.compose".to_string(), "<Primary><Shift>k".to_string())].into());
    write(&mut session, BodyFormat::Plain, "Hi");

    let keys: Vec<(String, Option<KeyDto>)> = composer(&session)
        .tools
        .into_iter()
        .map(|tool| (tool.tool, tool.shortcut))
        .collect();
    assert_eq!(
        keys,
        [
            ("ext:first:mine".to_string(), Some(ctrl_shift("e"))),
            ("ext:first:source".to_string(), None),
            ("ext:first:digit".to_string(), None),
            ("ext:first:compose".to_string(), None),
            ("ext:second:same".to_string(), None),
            ("ext:second:free".to_string(), Some(ctrl_shift("j"))),
        ]
    );
}

#[test]
fn a_tool_shortcut_wins_only_inside_the_composer() {
    let toolkit = Toolkit::named("toolkit", vec![spec("shout", Some('r'))]);
    let mut session = session_with(&[&toolkit]);
    write(&mut session, BodyFormat::Plain, "Hi");

    // Reply All keeps Ctrl+Shift+R in the window, outside the composer...
    let reply_all = action_dtos(&Overrides::saved(
        &session.state.settings.keyboard_shortcut_overrides,
    ))
    .into_iter()
    .find(|action| action.id == "win.mail-reply-all" && action.scope == ActionScope::Window)
    .expect("Reply All in the window");
    assert!(reply_all.keys.contains(&ctrl_shift("r")));
    // ...and inside it the tool has the same keys (the page runs the tool there).
    assert_eq!(composer(&session).tools[0].shortcut, Some(ctrl_shift("r")));
}
