//! Extensions on the screen: their events, page requests, views, rows, menu
//! items and header toggle reach only the extension they name, and nothing
//! reaches the page unless an extension forwards it.

use std::sync::{Arc, Mutex};

use alcedo_core::{ExtensionListId, ExtensionMessage};
use serde_json::json;
use uuid::Uuid;

use super::*;
use crate::extension_rules::{EXTENSION_PAYLOAD_MAX, ExtActionSpec, ExtOutcome, ExtensionRules};
use crate::extension_views::{HeaderToggleSpec, MailViewSpec};

/// What the fakes were told, in order, as "<name>: <what>".
type Log = Arc<Mutex<Vec<String>>>;

/// An extension whose views the test changes and whose every hook answers
/// with the outcome the test set, once.
struct Fake {
    name: &'static str,
    log: Log,
    views: Arc<Mutex<Vec<MailViewSpec>>>,
    answer: Arc<Mutex<ExtOutcome>>,
}

impl Fake {
    fn note(&self, what: String) -> ExtOutcome {
        self.log
            .lock()
            .unwrap()
            .push(format!("{}: {what}", self.name));
        std::mem::take(&mut *self.answer.lock().unwrap())
    }
}

impl ExtensionRules for Fake {
    fn name(&self) -> &'static str {
        self.name
    }
    fn mail_views(&self) -> Vec<MailViewSpec> {
        self.views.lock().unwrap().clone()
    }
    fn view_opened(&mut self, _id: ExtensionListId) -> ExtOutcome {
        self.note("opened".into())
    }
    fn header_toggled(&mut self, _id: ExtensionListId, active: bool) -> ExtOutcome {
        self.note(format!("toggle {active}"))
    }
    fn message_actions(&self) -> Vec<ExtActionSpec> {
        vec![ExtActionSpec {
            id: "x".into(),
            label: "Do X".into(),
            needs_one_message: true,
        }]
    }
    fn run_message_action(&mut self, id: &str, selection: &[MessageId]) -> ExtOutcome {
        let ids: Vec<i64> = selection.iter().map(|id| id.0).collect();
        self.note(format!("action {id} {ids:?}"))
    }
    fn on_event(&mut self, payload: &serde_json::Value) -> ExtOutcome {
        self.note(format!("event {payload}"))
    }
    fn on_web_intent(
        &mut self,
        payload: serde_json::Value,
    ) -> Result<ExtOutcome, crate::extension_rules::ExtensionRefusal> {
        let size = serde_json::to_vec(&payload).unwrap().len();
        Ok(self.note(format!("intent of {size} bytes")))
    }
}

/// The fakes' shared handles.
struct Fakes {
    log: Log,
    views: Arc<Mutex<Vec<MailViewSpec>>>,
    answer: Arc<Mutex<ExtOutcome>>,
}

impl Fakes {
    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

fn list_id(n: u128) -> ExtensionListId {
    ExtensionListId(Uuid::from_u128(n))
}

fn view(n: u128, title: &str) -> MailViewSpec {
    MailViewSpec {
        id: list_id(n),
        title: title.into(),
        icon_name: "edit-find-symbolic",
        tooltip: String::new(),
        unread: 0,
        status_detail: String::new(),
        column_scope: "related".into(),
        search_query: None,
        section: None,
        reorderable: false,
        restore_on_start: false,
        inbox_like: false,
        sort_newest_first: true,
        loading: false,
        empty_title: "Nothing here",
        empty_description: None,
        header_toggle: Some(HeaderToggleSpec {
            active: false,
            busy: false,
            tooltip: "Scan".into(),
        }),
        handles_delete: false,
    }
}

/// `state` with two fakes, "a" and "b"; "a" shows the views, "b" none.
fn with_fakes(state: AppState, views: Vec<MailViewSpec>) -> (AppState, Fakes) {
    let fakes = Fakes {
        log: Log::default(),
        views: Arc::new(Mutex::new(views)),
        answer: Arc::default(),
    };
    let fake = |name, views| -> Box<dyn ExtensionRules + Send> {
        Box::new(Fake {
            name,
            log: fakes.log.clone(),
            views,
            answer: fakes.answer.clone(),
        })
    };
    let rules = vec![fake("a", fakes.views.clone()), fake("b", Arc::default())];
    (state.with_extension_rules(rules), fakes)
}

fn plain_state() -> AppState {
    AppState::new(config(), SettingsDto::default())
}

fn event_for(extension: &str, payload: serde_json::Value) -> SyncEvent {
    SyncEvent::Extension(ExtensionMessage {
        extension: extension.into(),
        payload,
    })
}

fn web_intent(extension: &str, payload: serde_json::Value) -> Intent {
    Intent::Extension {
        extension: extension.into(),
        payload,
    }
}

fn extension_patches(out: &Outcome) -> Vec<(&str, &serde_json::Value)> {
    out.patches
        .iter()
        .filter_map(|patch| match patch {
            PatchKind::Extension { extension, payload } => Some((extension.as_str(), &**payload)),
            _ => None,
        })
        .collect()
}

#[test]
fn extension_event_goes_only_to_the_named_extension() {
    let (mut state, fakes) = with_fakes(plain_state(), Vec::new());

    state.apply_event(event_for("b", json!({"n": 1})), &base());
    state.apply_event(event_for("nobody", json!({"n": 2})), &base());

    assert_eq!(fakes.log(), [r#"b: event {"n":1}"#]);
}

#[test]
fn an_extension_event_with_a_non_object_payload_reaches_it_unchanged() {
    let (mut state, fakes) = with_fakes(plain_state(), Vec::new());

    state.apply_event(event_for("a", json!([1, "two"])), &base());

    assert_eq!(fakes.log(), [r#"a: event [1,"two"]"#]);
}

#[test]
fn extension_event_reaches_the_page_only_when_forwarded() {
    let (mut state, fakes) = with_fakes(plain_state(), Vec::new());

    let out = state.apply_event(event_for("a", json!({"secret": "kept"})), &base());
    assert!(extension_patches(&out).is_empty(), "not forwarded");

    *fakes.answer.lock().unwrap() = ExtOutcome {
        web: vec![json!({"shown": 1})],
        ..ExtOutcome::default()
    };
    let out = state.apply_event(event_for("a", json!({"any": 0})), &base());
    assert_eq!(extension_patches(&out), [("a", &json!({"shown": 1}))]);
}

#[test]
fn web_intent_for_an_unknown_extension_is_refused() {
    let (mut state, fakes) = with_fakes(plain_state(), Vec::new());

    let refused = state.apply_intent(web_intent("nobody", json!({})), &base());

    assert_eq!(
        refused.err(),
        Some(IntentError::UnknownExtension {
            name: "nobody".into()
        })
    );
    assert!(fakes.log().is_empty());
}

#[test]
fn web_intent_over_the_size_cap_is_refused() {
    let (mut state, fakes) = with_fakes(plain_state(), Vec::new());
    // A JSON string weighs its characters and two quotes.
    let at_cap = json!("a".repeat(EXTENSION_PAYLOAD_MAX - 2));
    let over_cap = json!("a".repeat(EXTENSION_PAYLOAD_MAX - 1));

    let refused = state.apply_intent(web_intent("a", over_cap), &base());
    assert_eq!(refused.err(), Some(IntentError::ExtensionPayloadTooLarge));
    assert!(fakes.log().is_empty(), "the extension never saw it");

    state
        .apply_intent(web_intent("a", at_cap), &base())
        .expect("exactly at the cap is accepted");
    assert_eq!(fakes.log(), ["a: intent of 65536 bytes"]);
}

#[test]
fn extension_list_view_accepts_its_envelopes() {
    let fixture = MockFixture::standard(base());
    let inbox = inbox_of(&fixture, 0).id;
    let envelopes = folder_list(&fixture, inbox);
    let (mut state, fakes) = with_fakes(
        state_with(&fixture, ViewKey::Everything),
        vec![view(1, "Related"), view(2, "Other")],
    );

    let out = state
        .apply_intent(
            Intent::SelectView {
                view: ViewKey::Extension { id: list_id(1) },
            },
            &base(),
        )
        .unwrap();
    assert!(out.commands.is_empty(), "the extension fills its own list");
    assert_eq!(fakes.log(), ["a: opened"]);

    state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: envelopes[..2].to_vec(),
            kind: EnvelopeListKind::Extension(list_id(1)),
        },
        &base(),
    );
    assert_eq!(state.list.len(), 2);

    let out = state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: envelopes.clone(),
            kind: EnvelopeListKind::Extension(list_id(2)),
        },
        &base(),
    );
    assert!(out.patches.is_empty(), "another view's list is ignored");
    assert_eq!(state.list.len(), 2);
    let extension = state.list_meta().extension.expect("the view's own part");
    assert_eq!(extension.title, "Related");
}

#[test]
fn extension_rows_follow_mail_views() {
    let (mut state, fakes) = with_fakes(plain_state(), vec![view(1, "Related")]);
    let titles = |rows: &[crate::contract::ExtensionRowDto]| -> Vec<String> {
        rows.iter().map(|row| row.title.clone()).collect()
    };
    assert_eq!(
        titles(&state.snapshot(0, &base()).extension_rows),
        ["Related"]
    );

    let changed = || ExtOutcome {
        views_changed: true,
        ..ExtOutcome::default()
    };
    *fakes.views.lock().unwrap() = vec![view(1, "Related (3)"), view(2, "Saved")];
    *fakes.answer.lock().unwrap() = changed();
    let out = state.apply_event(event_for("a", json!(null)), &base());
    let rows: Vec<_> = out
        .patches
        .iter()
        .filter_map(|patch| match patch {
            PatchKind::ExtensionRows { rows } => Some(titles(rows)),
            _ => None,
        })
        .collect();
    assert_eq!(rows, [["Related (3)", "Saved"]]);

    // No views left: the rows go.
    fakes.views.lock().unwrap().clear();
    *fakes.answer.lock().unwrap() = changed();
    let out = state.apply_event(event_for("a", json!(null)), &base());
    assert!(
        out.patches
            .iter()
            .any(|patch| matches!(patch, PatchKind::ExtensionRows { rows } if rows.is_empty()))
    );
}

#[test]
fn extension_menu_action_runs_with_the_selection() {
    let (_, state, _) = inbox_state();
    let (mut state, fakes) = with_fakes(state, Vec::new());
    let selected: Vec<MessageId> = state.selected_rows().iter().map(|row| row.id).collect();
    assert_eq!(selected.len(), 1, "the first row is open");

    run(&mut state, "ext:a:x");
    assert_eq!(fakes.log(), [format!("a: action x [{}]", selected[0].0)]);

    let refused = state.apply_intent(
        Intent::RunAction {
            id: "ext:nobody:x".into(),
        },
        &base(),
    );
    assert_eq!(refused.err(), Some(IntentError::UnknownAction));
}

#[test]
fn header_toggle_reaches_the_extension() {
    let (mut state, fakes) = with_fakes(plain_state(), vec![view(1, "Related")]);
    state
        .apply_intent(
            Intent::SelectView {
                view: ViewKey::Extension { id: list_id(1) },
            },
            &base(),
        )
        .unwrap();

    state
        .apply_intent(
            Intent::ExtensionHeaderToggle {
                id: list_id(1),
                active: true,
            },
            &base(),
        )
        .unwrap();

    assert_eq!(fakes.log(), ["a: opened", "a: toggle true"]);
}
