//! Extensions on the screen: their events, page requests, views, rows, menu
//! items and header toggle reach only the extension they name, and nothing
//! reaches the page unless an extension forwards it.

use std::sync::{Arc, Mutex};

use alcedo_core::{ExtensionListId, ExtensionMessage};
use serde_json::json;
use uuid::Uuid;

use super::session::Session;
use super::*;
use crate::contract::{ExtensionRefusalReason, MenuTarget, SearchDto, SearchScope};
use crate::extension_rules::{
    EXTENSION_PAYLOAD_MAX, ExtActionSpec, ExtOutcome, ExtensionRules, SECTION_TITLE_MAX_CHARS,
    SearchSaveContext,
};
use crate::extension_views::{HeaderToggleSpec, MailViewSpec};
use crate::folder_menu::FOLDER_SYNC;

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
    fn section_toggled(&mut self, title: &str) -> ExtOutcome {
        self.note(format!("section {title}"))
    }
    fn views_reordered(&mut self, dragged: ExtensionListId, target: ExtensionListId) -> ExtOutcome {
        self.note(format!("reorder {} {}", number(dragged), number(target)))
    }
    fn view_menu(&self, _id: ExtensionListId) -> Vec<ExtActionSpec> {
        vec![plain_action("menu")]
    }
    fn run_view_action(&mut self, action: &str, view: ExtensionListId) -> ExtOutcome {
        self.note(format!("view action {action} {}", number(view)))
    }
    fn search_save_actions(&self, _search: &SearchSaveContext) -> Vec<ExtActionSpec> {
        vec![plain_action("save")]
    }
    fn run_search_save_action(&mut self, action: &str, search: &SearchSaveContext) -> ExtOutcome {
        self.note(format!(
            "{action} view {:?} query {:?} saved {:?}",
            search.view.map(number),
            search.query,
            search.saved_query
        ))
    }
    fn mail_changed(&mut self) -> ExtOutcome {
        self.note("mail changed".into())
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
        if payload.get("refuse").is_some() {
            return Err(crate::extension_rules::ExtensionRefusal {
                reason: "the fake does not take that",
            });
        }
        let size = serde_json::to_vec(&payload).unwrap().len();
        Ok(self.note(format!("intent of {size} bytes")))
    }
}

fn plain_action(id: &str) -> ExtActionSpec {
    ExtActionSpec {
        id: id.into(),
        label: format!("Item {id}"),
        needs_one_message: false,
    }
}

/// The `n` of [`list_id`].
fn number(id: ExtensionListId) -> u128 {
    id.0.as_u128()
}

/// The fakes' shared handles.
struct Fakes {
    log: Log,
    views: Arc<Mutex<Vec<MailViewSpec>>>,
    /// The views of "b", none unless a test sets them.
    other_views: Arc<Mutex<Vec<MailViewSpec>>>,
    answer: Arc<Mutex<ExtOutcome>>,
}

impl Fakes {
    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

pub(super) fn list_id(n: u128) -> ExtensionListId {
    ExtensionListId(Uuid::from_u128(n))
}

pub(super) fn view(n: u128, title: &str) -> MailViewSpec {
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
        other_views: Arc::default(),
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
    let rules = vec![
        fake("a", fakes.views.clone()),
        fake("b", fakes.other_views.clone()),
    ];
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

/// A page whose request the app refuses is told why, as one fixed reason,
/// and only that page: the reply quotes nothing of the request. Any other
/// refusal, and a name no extension has, tells no page anything.
#[test]
fn a_refused_page_request_is_answered_with_a_fixed_reason_and_nothing_of_it() {
    const PLANTED: &str = "pw-PLANTED";
    let (mut state, _fakes) = with_fakes(plain_state(), Vec::new());
    let over_cap = json!({ "secret": PLANTED, "pad": "a".repeat(EXTENSION_PAYLOAD_MAX) });
    let cases = [
        (
            web_intent("a", over_cap),
            Some(ExtensionRefusalReason::TooLarge),
        ),
        (
            web_intent("b", json!({ "refuse": PLANTED })),
            Some(ExtensionRefusalReason::Unreadable),
        ),
        (web_intent("nobody", json!({ "x": PLANTED })), None),
    ];
    for (intent, reason) in cases {
        let listener = refusal_listener(&intent).expect("a page request names its extension");
        let err = state.apply_intent(intent, &base()).unwrap_err();
        let out = state.extension_request_refused(&listener, &err);
        let told: Vec<_> = out
            .patches
            .iter()
            .filter_map(|patch| match patch {
                PatchKind::ExtensionRefused { extension, reason } => {
                    Some((extension.clone(), *reason))
                }
                _ => None,
            })
            .collect();
        let wanted: Vec<_> = reason
            .map(|reason| (listener.clone(), reason))
            .into_iter()
            .collect();
        assert_eq!(told, wanted, "{listener}: {err}");
        assert_eq!(out.patches.len(), told.len(), "{listener}: nothing else");
        let sent = serde_json::to_string(&out.patches).unwrap();
        assert!(
            !sent.contains(PLANTED),
            "{listener}: the reply quotes the request"
        );
    }
    // Other refusals are the app's own business.
    assert!(
        state
            .extension_request_refused("a", &IntentError::UnknownAction)
            .patches
            .is_empty()
    );
    // A composer tool's run names its extension too; other intents none.
    let tool = Intent::RunComposerTool {
        id: 1,
        tool: "ext:a:upper".into(),
        payload: None,
    };
    assert_eq!(refusal_listener(&tool).as_deref(), Some("a"));
    assert_eq!(refusal_listener(&Intent::OpenPalette), None);
    let long = web_intent(&"x".repeat(500), json!({}));
    assert_eq!(
        refusal_listener(&long),
        None,
        "no extension has such a name"
    );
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

/// A view filled by a saved search.
pub(super) fn saved_search(n: u128, query: &str) -> MailViewSpec {
    MailViewSpec {
        search_query: Some(query.into()),
        ..view(n, "Saved")
    }
}

fn inbox_like(n: u128) -> MailViewSpec {
    MailViewSpec {
        inbox_like: true,
        ..view(n, "People")
    }
}

/// The demo data and the fakes, "a" showing `views`, with `start` on screen.
fn session_with(start: ViewKey, views: Vec<MailViewSpec>) -> (Session, Fakes) {
    let fixture = MockFixture::standard(base());
    let mut session = Session::new(fixture, start);
    let (state, fakes) = with_fakes(session.state, views);
    session.state = state;
    (session, fakes)
}

fn open_view(session: &mut Session, n: u128) -> Outcome {
    session.apply(Intent::SelectView {
        view: ViewKey::Extension { id: list_id(n) },
    })
}

fn type_search(session: &mut Session, query: &str, scope: SearchScope) -> Outcome {
    let out = session.apply(Intent::Search {
        query: query.into(),
        scope,
        filter: None,
    });
    session.answer();
    out
}

fn search_dto(session: &Session) -> SearchDto {
    session.state.list_meta().search.expect("a search")
}

/// The query and folders of each search the engine was asked for.
fn searches(out: &Outcome) -> Vec<(String, Option<Vec<FolderId>>)> {
    out.commands
        .iter()
        .filter_map(|command| match command {
            UiCommand::Search {
                query, folder_ids, ..
            } => Some((query.clone(), folder_ids.clone())),
            _ => None,
        })
        .collect()
}

fn all_inboxes() -> Vec<FolderId> {
    let fixture = MockFixture::standard(base());
    let mut inboxes: Vec<FolderId> = (0..3).map(|i| inbox_of(&fixture, i).id).collect();
    inboxes.sort_by_key(|id| id.0);
    inboxes
}

fn open_row_menu(session: &mut Session, n: u128) {
    session.apply(Intent::OpenFolderMenu {
        target: MenuTarget::View {
            view: ViewKey::Extension { id: list_id(n) },
        },
    });
}

fn menu_actions(session: &Session) -> Vec<String> {
    session
        .state
        .menu_dto()
        .expect("an open menu")
        .sections
        .iter()
        .flat_map(|section| section.items.iter().map(|item| item.action.clone()))
        .collect()
}

fn refusal(session: &mut Session, action: &str) -> Option<IntentError> {
    session
        .state
        .apply_intent(Intent::RunAction { id: action.into() }, &base())
        .err()
}

#[test]
fn opening_a_search_view_runs_its_query_and_shows_it_in_the_field() {
    let (mut session, fakes) =
        session_with(ViewKey::Everything, vec![saved_search(1, "is:starred")]);

    let out = open_view(&mut session, 1);

    assert_eq!(searches(&out), [("is:starred".to_string(), None)]);
    assert_eq!(
        session.state.view,
        ViewKey::Extension { id: list_id(1) },
        "its row stays the current one"
    );
    let shown = search_dto(&session);
    assert_eq!(shown.query, "is:starred");
    assert_eq!(shown.scope, SearchScope::All);
    assert!(shown.text_revision > 0, "the field takes the query");
    assert_eq!(fakes.log(), ["a: opened"]);
}

#[test]
fn the_results_of_a_search_view_fill_its_list() {
    let (mut session, _fakes) =
        session_with(ViewKey::Everything, vec![saved_search(1, "from:sam")]);
    open_view(&mut session, 1);

    session.answer();

    let ids = session.ids();
    assert!(!ids.is_empty());
    assert!(
        session
            .state
            .list
            .messages()
            .all(|envelope| envelope.from[0].email == "sam@client.org")
    );
    // New mail in a folder does not join the results.
    let fixture = MockFixture::standard(base());
    let inbox = inbox_of(&fixture, 0).id;
    session.state.apply_event(
        SyncEvent::EnvelopesAppended {
            folder: inbox,
            envelopes: folder_list(&fixture, inbox),
        },
        &base(),
    );
    assert_eq!(session.ids(), ids);
}

#[test]
fn editing_the_query_of_a_search_view_keeps_the_view_for_saving() {
    let fixture = MockFixture::standard(base());
    let inbox = ViewKey::Folder {
        id: inbox_of(&fixture, 0).id,
    };
    let saved_view = ViewKey::Extension { id: list_id(1) };
    let cases = [
        (
            ViewKey::Everything,
            SearchScope::All,
            r#"save view None query "lunch" saved "lunch in:anywhere""#,
        ),
        (
            ViewKey::Everything,
            SearchScope::Current,
            r#"save view None query "lunch" saved "lunch folder:inbox""#,
        ),
        (
            inbox,
            SearchScope::Current,
            r#"save view None query "lunch" saved "lunch in:INBOX""#,
        ),
        // A saved search is over all mail, whatever scope the page sends.
        (
            saved_view,
            SearchScope::Current,
            r#"save view Some(1) query "lunch" saved "lunch in:anywhere""#,
        ),
    ];
    for (from, scope, expected) in cases {
        let (mut session, fakes) =
            session_with(ViewKey::Everything, vec![saved_search(1, "is:starred")]);
        session.apply(Intent::SelectView { view: from });
        session.answer();

        type_search(&mut session, "lunch", scope);
        session.apply(Intent::RunAction {
            id: "ext:a:save".into(),
        });

        assert_eq!(
            fakes.log().last().unwrap(),
            &format!("a: {expected}"),
            "{from:?} {scope:?}"
        );
        if from == saved_view {
            assert_eq!(session.state.view, saved_view);
            assert_eq!(search_dto(&session).scope, SearchScope::All);
            // Emptying the field brings the saved query back.
            let out = type_search(&mut session, "", SearchScope::All);
            assert_eq!(searches(&out), [("is:starred".to_string(), None)]);
            assert_eq!(search_dto(&session).query, "is:starred");
        }
    }
}

#[test]
fn save_items_come_from_the_extensions_and_run_with_the_context() {
    let (mut session, fakes) = session_with(ViewKey::Everything, Vec::new());
    type_search(&mut session, "lunch", SearchScope::All);

    let items: Vec<String> = search_dto(&session)
        .save_items
        .into_iter()
        .map(|item| item.action)
        .collect();
    assert_eq!(items, ["ext:a:save", "ext:b:save"]);

    session.apply(Intent::RunAction {
        id: "ext:b:save".into(),
    });
    assert_eq!(
        fakes.log(),
        [r#"b: save view None query "lunch" saved "lunch in:anywhere""#]
    );

    // A change of the extensions' views sends the menu again.
    *fakes.answer.lock().unwrap() = ExtOutcome {
        views_changed: true,
        ..ExtOutcome::default()
    };
    let out = session
        .state
        .apply_event(event_for("a", json!(null)), &base());
    assert!(
        out.patches
            .iter()
            .any(|patch| matches!(patch, PatchKind::ListChanged { list } if list.search.is_some()))
    );

    // An empty query is no search: no menu, and nothing to run.
    type_search(&mut session, "", SearchScope::All);
    assert_eq!(session.state.list_meta().search, None);
    assert_eq!(
        refusal(&mut session, "ext:a:save"),
        Some(IntentError::UnknownAction)
    );
}

#[test]
fn view_menu_lists_the_owning_extensions_items_and_runs_them_with_the_view() {
    let (mut session, fakes) = session_with(ViewKey::Everything, vec![view(1, "Saved")]);
    *fakes.other_views.lock().unwrap() = vec![view(2, "Theirs")];

    open_row_menu(&mut session, 1);
    assert_eq!(menu_actions(&session), ["ext:a:menu"]);
    assert_eq!(
        refusal(&mut session, "ext:b:menu"),
        Some(IntentError::UnknownAction),
        "the row is not b's"
    );

    open_row_menu(&mut session, 1);
    session.apply(Intent::RunAction {
        id: "ext:a:menu".into(),
    });
    assert_eq!(fakes.log(), ["a: view action menu 1"]);
    assert_eq!(
        refusal(&mut session, "ext:a:menu"),
        Some(IntentError::UnknownAction),
        "no row menu is open"
    );
}

#[test]
fn an_inbox_like_view_searches_the_inboxes_and_syncs_every_account() {
    let (mut session, _fakes) = session_with(ViewKey::Everything, vec![inbox_like(1)]);
    open_view(&mut session, 1);

    open_row_menu(&mut session, 1);
    assert_eq!(menu_actions(&session), [FOLDER_SYNC, "ext:a:menu"]);
    let out = session.apply(Intent::RunAction {
        id: FOLDER_SYNC.into(),
    });
    let refreshed = out
        .commands
        .iter()
        .filter(|command| matches!(command, UiCommand::RefreshAccount(_)))
        .count();
    assert_eq!(refreshed, 3);

    let out = type_search(&mut session, "from:sam", SearchScope::Current);
    let mut folders = searches(&out)[0].1.clone().expect("scoped");
    folders.sort_by_key(|id| id.0);
    assert_eq!(folders, all_inboxes());
}

#[test]
fn sync_folder_is_off_in_a_view_with_no_folder_and_in_its_searches() {
    let enabled = |session: &Session| session.state.list_meta().header.list[0].enabled;
    for (spec, expected) in [(view(1, "Related"), false), (inbox_like(1), true)] {
        let (mut session, _fakes) = session_with(ViewKey::Everything, vec![spec]);

        open_view(&mut session, 1);
        assert_eq!(enabled(&session), expected, "in the view");
        type_search(&mut session, "sam", SearchScope::Current);
        assert_eq!(enabled(&session), expected, "searching from it");
    }
}

#[test]
fn section_toggle_reaches_the_extensions() {
    let (mut state, fakes) = with_fakes(plain_state(), Vec::new());
    let toggle = |title: String| Intent::ExtensionSectionToggled { title };

    state.apply_intent(toggle("Saved".into()), &base()).unwrap();
    let refused = state.apply_intent(toggle("é".repeat(SECTION_TITLE_MAX_CHARS + 1)), &base());

    assert_eq!(refused.err(), Some(IntentError::SectionTitleTooLong));
    assert_eq!(fakes.log(), ["a: section Saved", "b: section Saved"]);
}

#[test]
fn reorder_reaches_only_the_owner_of_two_reorderable_views() {
    let movable = |n| MailViewSpec {
        reorderable: true,
        ..view(n, "Saved")
    };
    let cases: [(u128, u128, &[&str]); 3] = [
        (1, 2, &["a: reorder 1 2"]),
        // Onto another extension's row.
        (1, 3, &[]),
        // A row that cannot be moved.
        (4, 1, &[]),
    ];
    for (dragged, target, expected) in cases {
        let (mut state, fakes) = with_fakes(
            plain_state(),
            vec![movable(1), movable(2), view(4, "Fixed")],
        );
        *fakes.other_views.lock().unwrap() = vec![movable(3)];

        state
            .apply_intent(
                Intent::ExtensionViewsReordered {
                    dragged: list_id(dragged),
                    target: list_id(target),
                },
                &base(),
            )
            .unwrap();

        assert_eq!(fakes.log(), expected, "{dragged} onto {target}");
    }
}

#[test]
fn reorder_onto_a_fixed_view_is_refused() {
    let movable = MailViewSpec {
        reorderable: true,
        ..view(1, "Saved")
    };
    let (mut state, fakes) = with_fakes(plain_state(), vec![movable, view(4, "Fixed")]);

    state
        .apply_intent(
            Intent::ExtensionViewsReordered {
                dragged: list_id(1),
                target: list_id(4),
            },
            &base(),
        )
        .unwrap();

    assert!(fakes.log().is_empty(), "{:?}", fakes.log());
}

#[test]
fn duplicate_or_colon_extension_names_are_refused() {
    let named = |name| -> Box<dyn ExtensionRules + Send> {
        Box::new(Fake {
            name,
            log: Log::default(),
            views: Arc::default(),
            answer: Arc::default(),
        })
    };
    let cases: [&[&str]; 2] = [&["a", "b", "a"], &["a:b"]];
    for names in cases {
        let rules = names.iter().copied().map(named).collect();
        let installed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            plain_state().with_extension_rules(rules)
        }));
        assert!(installed.is_err(), "{names:?} were accepted");
    }
}

#[test]
fn focus_search_outcome_focuses_the_search_field() {
    let (mut state, fakes) = with_fakes(plain_state(), vec![saved_search(1, "lunch")]);
    *fakes.answer.lock().unwrap() = ExtOutcome {
        show_view: Some(list_id(1)),
        focus_search: true,
        ..ExtOutcome::default()
    };

    let out = state.apply_event(event_for("a", json!(null)), &base());

    assert_eq!(state.view, ViewKey::Extension { id: list_id(1) });
    assert_eq!(
        out.patches.last(),
        Some(&PatchKind::FocusSearch { select_all: false }),
        "after the view's own patches"
    );
}

#[test]
fn mail_changed_follows_unread_counts_and_contacts() {
    let (mut state, fakes) = with_fakes(plain_state(), Vec::new());

    state.apply_event(
        SyncEvent::UnreadCounts {
            account: AccountId(Uuid::from_u128(7)),
            inbox: 1,
            total: 1,
        },
        &base(),
    );
    state.apply_event(
        SyncEvent::ContactsChanged {
            contacts: Vec::new(),
            groups: Vec::new(),
        },
        &base(),
    );

    assert_eq!(
        fakes.log(),
        [
            "a: mail changed",
            "b: mail changed",
            "a: mail changed",
            "b: mail changed"
        ]
    );
}

/// The demo conversation of three ("Team lunch on Friday?"), oldest first.
fn lunch_thread(fixture: &MockFixture) -> Vec<alcedo_core::Envelope> {
    let reply = format!("Re: {}", crate::mock::CONVERSATION_SUBJECT);
    let thread = fixture
        .envelopes
        .iter()
        .find(|envelope| envelope.subject == reply)
        .expect("a demo reply")
        .thread_id;
    let mut members: Vec<_> = fixture
        .envelopes
        .iter()
        .filter(|envelope| envelope.thread_id == thread)
        .cloned()
        .collect();
    members.sort_by_key(|envelope| envelope.date);
    assert_eq!(members.len(), 3, "the demo conversation has three messages");
    members
}

/// The demo data in `mode`, with "a" showing `views`, on the unified inbox.
fn state_in_mode(
    fixture: &MockFixture,
    mode: crate::contract::MessageListMode,
    views: Vec<MailViewSpec>,
) -> (AppState, Fakes) {
    let settings = SettingsDto {
        message_list_mode: mode,
        ..SettingsDto::default()
    };
    with_fakes(state_from(fixture, settings), views)
}

fn show_extension_view(state: &mut AppState, n: u128) {
    state
        .apply_intent(
            Intent::SelectView {
                view: ViewKey::Extension { id: list_id(n) },
            },
            &base(),
        )
        .unwrap();
}

/// Whether the list says it is grouped, to the page and to the menus.
fn grouped_flags(state: &AppState) -> (bool, bool) {
    (
        state.list_meta().conversations,
        super::super::selecting::action_context(state).grouped,
    )
}

#[test]
fn a_flat_extension_list_shows_every_message_in_conversations_mode() {
    let fixture = MockFixture::standard(base());
    let (mut state, _fakes) = state_in_mode(
        &fixture,
        crate::contract::MessageListMode::Conversation,
        vec![view(1, "Related")],
    );
    show_extension_view(&mut state, 1);

    state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: lunch_thread(&fixture),
            kind: EnvelopeListKind::Extension(list_id(1)),
        },
        &base(),
    );

    assert_eq!(state.list.len(), 3, "one row per message");
    // The list is not grouped; "Group by Conversation" still shows the setting.
    assert_eq!(grouped_flags(&state), (false, true));
}

#[test]
fn a_grouped_extension_list_still_groups_in_conversations_mode() {
    let fixture = MockFixture::standard(base());
    let (mut state, _fakes) = state_in_mode(
        &fixture,
        crate::contract::MessageListMode::Conversation,
        vec![view(1, "People")],
    );
    show_extension_view(&mut state, 1);

    state.apply_event(
        SyncEvent::ConversationsReplaced {
            conversations: alcedo_core::group_envelopes(&lunch_thread(&fixture)),
            kind: EnvelopeListKind::Extension(list_id(1)),
        },
        &base(),
    );

    assert_eq!(state.list.len(), 1, "the conversation is one row");
    assert_eq!(state.list.message_count(), 3);
    assert_eq!(grouped_flags(&state), (true, true));
}

#[test]
fn a_folder_list_of_the_other_mode_is_still_ignored() {
    use crate::contract::MessageListMode::{Conversation, Flat};

    let fixture = MockFixture::standard(base());
    let lunch = lunch_thread(&fixture);
    let folder = lunch[0].folder_id;
    let flat = || SyncEvent::EnvelopesReplaced {
        envelopes: lunch.clone(),
        kind: EnvelopeListKind::Folder(folder),
    };
    let grouped = || SyncEvent::ConversationsReplaced {
        conversations: alcedo_core::group_envelopes(&lunch),
        kind: EnvelopeListKind::Folder(folder),
    };
    // (setting, the list of that mode, the list of the other mode)
    let cases = [(Conversation, grouped(), flat()), (Flat, flat(), grouped())];
    for (mode, own, other) in cases {
        let (mut state, _fakes) = state_in_mode(&fixture, mode, Vec::new());
        state
            .apply_intent(
                Intent::SelectView {
                    view: ViewKey::Folder { id: folder },
                },
                &base(),
            )
            .unwrap();
        state.apply_event(own, &base());
        let shown: Vec<_> = state.list.messages().map(|e| e.id).collect();
        assert!(!shown.is_empty(), "{mode:?}: its own list shows");

        let out = state.apply_event(other, &base());

        let after: Vec<_> = state.list.messages().map(|e| e.id).collect();
        assert_eq!(after, shown, "{mode:?}: the other mode's list is ignored");
        assert!(
            !out.patches
                .iter()
                .any(|patch| matches!(patch, PatchKind::ListChanged { .. })),
            "{mode:?}: nothing redrawn"
        );
    }
}

#[test]
fn search_results_in_a_search_backed_view_keep_the_mode_check() {
    let fixture = MockFixture::standard(base());
    let lunch = lunch_thread(&fixture);
    let (mut state, _fakes) = state_in_mode(
        &fixture,
        crate::contract::MessageListMode::Conversation,
        vec![saved_search(1, "lunch")],
    );
    show_extension_view(&mut state, 1);
    assert!(state.search.is_some(), "the view runs its saved search");

    for kind in [
        EnvelopeListKind::Search,
        EnvelopeListKind::Extension(list_id(1)),
    ] {
        state.apply_event(
            SyncEvent::EnvelopesReplaced {
                envelopes: lunch.clone(),
                kind,
            },
            &base(),
        );
        assert_eq!(state.list.len(), 0, "a flat {kind:?} list is not shown");
    }

    state.apply_event(
        SyncEvent::ConversationsReplaced {
            conversations: alcedo_core::group_envelopes(&lunch),
            kind: EnvelopeListKind::Search,
        },
        &base(),
    );
    assert_eq!(state.list.len(), 1, "grouped results group");
    assert_eq!(grouped_flags(&state), (true, true));
}

#[test]
fn group_by_conversation_shows_and_changes_the_setting_in_a_flat_extension_list() {
    use crate::contract::MessageListMode::{Conversation, Flat};

    let fixture = MockFixture::standard(base());
    let (mut state, _fakes) = state_in_mode(&fixture, Conversation, vec![view(1, "Related")]);
    show_extension_view(&mut state, 1);
    state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: lunch_thread(&fixture),
            kind: EnvelopeListKind::Extension(list_id(1)),
        },
        &base(),
    );
    let toggle = || Intent::RunAction {
        id: "app.message-list-mode".into(),
    };

    // (the setting the click leaves, whether the menu item then reads grouped)
    for (setting, checked) in [(Flat, false), (Conversation, true)] {
        state.apply_intent(toggle(), &base()).unwrap();

        assert_eq!(state.settings.message_list_mode, setting);
        assert_eq!(grouped_flags(&state), (false, checked), "{setting:?}");
        assert_eq!(
            state.list.len(),
            3,
            "{setting:?}: still one row per message"
        );
    }
}

#[test]
fn a_mode_switch_in_an_extension_view_tells_the_engine_and_asks_for_the_list_again() {
    use crate::contract::MessageListMode::Conversation;

    let fixture = MockFixture::standard(base());
    let lunch = lunch_thread(&fixture);
    let (mut state, fakes) = state_in_mode(&fixture, Conversation, vec![view(1, "People")]);
    show_extension_view(&mut state, 1);
    state.apply_event(
        SyncEvent::ConversationsReplaced {
            conversations: alcedo_core::group_envelopes(&lunch),
            kind: EnvelopeListKind::Extension(list_id(1)),
        },
        &base(),
    );
    *fakes.answer.lock().unwrap() = ExtOutcome {
        engine: vec![json!({"reload": 1})],
        ..ExtOutcome::default()
    };

    let out = state
        .apply_intent(Intent::SetConversationMode { enabled: false }, &base())
        .unwrap();

    // The engine fills an extension's list in the mode it last heard of, so
    // it hears of the new one before the extension asks again.
    let sent: Vec<&str> = out
        .commands
        .iter()
        .map(|command| match command {
            UiCommand::SelectUnifiedInbox {
                mode: MessageListMode::Flat,
            } => "flat mode",
            UiCommand::Extension(_) => "extension",
            _ => "other",
        })
        .collect();
    assert_eq!(sent, ["flat mode", "extension"]);
    assert_eq!(
        fakes.log(),
        ["a: opened", "a: opened"],
        "asked again, not left"
    );

    state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: lunch,
            kind: EnvelopeListKind::Extension(list_id(1)),
        },
        &base(),
    );
    assert_eq!(state.list.len(), 3, "the reload shows in the new mode");
    assert_eq!(grouped_flags(&state), (false, false));
}
