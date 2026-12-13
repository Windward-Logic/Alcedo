//! Server rules (5.14): the dialog by the server's status, the "On the
//! server" group, "Use server instead…" with GNOME's question, Cancel,
//! Replace, and the refusals (from Rust and from the engine), with the places
//! the question meets the rest (another account, the account removed, a new
//! status from the engine).

use alcedo_core::{
    RuleExecution, SERVER_RULES_UNSUPPORTED, ServerRuleAction, ServerRuleView, ServerRulesPreview,
    SyncEvent, UiCommand,
};

use super::super::session::Session;
use super::*;
use crate::contract::ServerRulesDto;

const HERE: &str = "These rules run on this computer when Alcedo checks the Inbox.";
const ON_SERVER: &str = "These rules run on the server, including when Alcedo is closed.";
const FOREIGN: &str = "This account already has server filters. Alcedo rules run on this computer.";
const CANNOT: &str = "This account cannot run rules on the server.";

/// `ALCEDO_MOCK=server-rules`: Alice's inbox open, her server running
/// another program's filters, the start-up events heard.
fn server_session() -> Session {
    let fixture = MockFixture::server_rules(base());
    let inbox = inbox_of(&fixture, 0).id;
    let mut session = Session::new(fixture, ViewKey::Folder { id: inbox });
    for event in session.engine.startup_events() {
        let out = session.state.apply_event(event, &base());
        session.unsent.extend(out.commands);
    }
    session.answer();
    session
}

fn alice(session: &Session) -> AccountId {
    session.state.accounts[0].id
}

fn bob(session: &Session) -> AccountId {
    session.state.accounts[1].id
}

fn server_group(dialog: &RulesDialogDto) -> ServerRulesDto {
    *dialog
        .server
        .clone()
        .expect("the server's filters are shown")
}

fn use_server(session: &mut Session) -> Outcome {
    let id = shown(session).id;
    session.apply(rules(RulesAction::UseServer { dialog: id }))
}

fn answer(session: &mut Session, accept: bool) -> Outcome {
    let shown = shown(session);
    let question = shown.question.expect("a question is asked");
    session.apply(rules(RulesAction::AnswerQuestion {
        dialog: shown.id,
        question: question.id,
        accept,
    }))
}

fn choose(session: &mut Session, account: AccountId) {
    let id = shown(session).id;
    session.apply(rules(RulesAction::ChooseAccount {
        dialog: id,
        account,
    }));
}

fn status_event(account: AccountId, status: ServerRulesStatus) -> SyncEvent {
    SyncEvent::RulesUpdated {
        account,
        rules: Vec::new(),
        server_rules: status,
        preview: None,
    }
}

fn a_preview(filters: usize, unsupported: u32) -> ServerRulesPreview {
    ServerRulesPreview {
        script_name: "roundcube".into(),
        fingerprint: "f".into(),
        rules: vec![
            ServerRuleView {
                name: "Bills & <b>Receipts</b>".into(),
                match_mode: alcedo_core::RuleMatchMode::All,
                stop_processing: false,
                conditions: Vec::new(),
                actions: vec![ServerRuleAction::Star],
            };
            filters
        ],
        unsupported_count: unsupported,
    }
}

fn foreign() -> ServerRulesStatus {
    ServerRulesStatus::ForeignActive {
        name: "roundcube".into(),
    }
}

fn toast_text(dialog: &RulesDialogDto) -> Option<String> {
    dialog.toast.as_ref().map(|toast| toast.text.clone())
}

fn adopts(out: &Outcome) -> Vec<AccountId> {
    out.commands
        .iter()
        .filter_map(|command| match command {
            UiCommand::AdoptServerRules(account) => Some(*account),
            _ => None,
        })
        .collect()
}

#[test]
fn each_status_says_where_the_rules_run_and_only_foreign_filters_offer_the_server() {
    let (fixture, mut state, _) = inbox_state();
    let alice = fixture.accounts[0].id;

    // No `RulesUpdated` yet (an account waiting for sign-in): Unknown.
    let unknown = open(&mut state, None);
    assert_eq!(unknown.banner, HERE);
    assert_eq!(unknown.use_server, None);
    assert_eq!(unknown.server, None);

    for (status, banner, offers) in [
        (ServerRulesStatus::Unavailable, HERE, false),
        (ServerRulesStatus::Ready, ON_SERVER, false),
        (foreign(), FOREIGN, true),
    ] {
        state.apply_event(status_event(alice, status.clone()), &base());
        let shown = dialog(&state).unwrap();
        assert_eq!(shown.banner, banner, "{status:?}");
        assert_eq!(
            shown.use_server.as_deref(),
            offers.then_some("Use server instead…"),
            "{status:?}"
        );
        assert_eq!(shown.server, None, "no preview, no group: {status:?}");
    }
}

#[test]
fn the_server_rules_demo_shows_the_banner_the_button_and_the_servers_filters() {
    let mut session = server_session();
    let shown = open_in(&mut session);
    assert_eq!(shown.account, Some(alice(&session)));
    assert_eq!(shown.banner, FOREIGN);
    assert_eq!(shown.use_server.as_deref(), Some("Use server instead…"));

    let group = server_group(&shown);
    assert_eq!(group.title, "On the server");
    assert_eq!(
        group.description,
        "Already running on this account. Alcedo cannot edit them here."
    );
    assert_eq!(group.list_label, "Server rules");
    let filters: Vec<(&str, &str)> = group
        .rows
        .iter()
        .map(|row| (row.name.as_str(), row.summary.as_str()))
        .collect();
    assert_eq!(
        filters,
        [
            ("Receipts", "Subject contains receipt → Projects/Work"),
            ("Mailing lists", "From contains lists. → Mark as read"),
            ("Old shop", "From is news@shop.example → Trash"),
        ]
    );
    let other = group.other.expect("the filters Alcedo cannot show");
    assert_eq!(other.title, "Other server filters");
    assert_eq!(other.detail, "2 more filters Alcedo can’t display");

    // Alcedo's own rules still run here, so no row says where it runs.
    assert_eq!(
        row_named(&shown, "Invoices").summary,
        "Subject contains invoice → Projects/Work"
    );
    assert_eq!(shown.none_here, None);
    assert_eq!(shown.empty, None);
}

#[test]
fn use_server_asks_gnomes_question_with_cancel_first_and_sends_nothing_yet() {
    let mut session = server_session();
    open_in(&mut session);
    let asked = use_server(&mut session);
    assert!(asked.commands.is_empty());

    let question = shown(&session).question.expect("Replace server filters?");
    assert_eq!(question.title, "Replace server filters?");
    assert_eq!(
        question.body,
        "Alcedo will turn on its own server rules. Existing server filters stay on the server but will not run."
    );
    assert_eq!(question.cancel_label, "Cancel");
    assert_eq!(question.accept_label, "Replace");
    assert!(question.is_destructive, "GNOME's Replace is destructive");
    assert_eq!(question.other_label, None);
}

#[test]
fn cancel_changes_nothing_even_after_a_later_step() {
    let mut session = server_session();
    let before = open_in(&mut session);
    use_server(&mut session);
    let cancelled = answer(&mut session, false);
    assert!(cancelled.commands.is_empty());
    session.answer();

    // A later step that goes through the engine: a switch off and on.
    let invoices = row_named(&before, "Invoices").id;
    for enabled in [false, true] {
        session.apply(rules(RulesAction::SetEnabled {
            dialog: before.id,
            rule: invoices,
            enabled,
        }));
        session.answer();
    }
    let after = shown(&session);
    assert_eq!(after.question, None);
    assert_eq!(after.banner, FOREIGN);
    assert_eq!(after.server, before.server);
    assert_eq!(after.use_server, before.use_server);
    assert_eq!(after.rows, before.rows);
    assert!(matches!(
        session.state.rules.accounts[&alice(&session)].server,
        ServerRulesStatus::ForeignActive { .. }
    ));
}

#[test]
fn replace_puts_alcedos_rules_on_the_server_and_rows_say_where_they_run() {
    let mut session = server_session();
    open_in(&mut session);
    use_server(&mut session);
    let replaced = answer(&mut session, true);
    assert_eq!(adopts(&replaced), vec![alice(&session)]);
    // Nothing waits: the question is gone at once, before any answer.
    assert_eq!(shown(&session).question, None);
    session.answer();

    let after = shown(&session);
    assert_eq!(after.banner, ON_SERVER);
    assert_eq!(after.use_server, None);
    assert_eq!(after.server, None, "the engine sends no preview once Ready");
    let summaries: Vec<(String, String)> = after
        .rows
        .iter()
        .map(|row| (row.name.clone(), row.summary.clone()))
        .collect();
    assert_eq!(
        summaries,
        [
            (
                "Invoices".to_string(),
                "Subject contains invoice → Projects/Work · On the server".to_string()
            ),
            (
                "Security alerts".to_string(),
                "Subject contains security alert → Star · On the server".to_string()
            ),
            (
                "Keep attachments".to_string(),
                "Has attachment → Projects/Home · On this computer".to_string()
            ),
        ]
    );
    let kept = &session.state.rules.accounts[&alice(&session)].rules;
    assert_eq!(kept[2].execution, RuleExecution::Client);
}

#[test]
fn use_server_on_an_account_whose_server_cannot_run_rules_shows_why() {
    let mut session = server_session();
    open_in(&mut session);
    let bob = bob(&session);
    choose(&mut session, bob);
    let on_bob = shown(&session);
    assert_eq!(on_bob.banner, HERE);
    assert_eq!(on_bob.use_server, None, "GNOME shows no button");

    // Sent anyway (a stale page): refused here, with a message.
    let refused = use_server(&mut session);
    assert!(refused.commands.is_empty());
    let after = shown(&session);
    assert_eq!(after.question, None);
    assert_eq!(toast_text(&after).as_deref(), Some(CANNOT));
}

#[test]
fn use_server_when_alcedos_rules_already_run_there_says_so() {
    let mut session = server_session();
    open_in(&mut session);
    session.state.apply_event(
        status_event(alice(&session), ServerRulesStatus::Ready),
        &base(),
    );
    let refused = use_server(&mut session);
    assert!(refused.commands.is_empty());
    assert_eq!(toast_text(&shown(&session)).as_deref(), Some(ON_SERVER));
}

#[test]
fn an_adopt_the_engine_refuses_shows_in_the_dialog() {
    // Bob's server cannot run rules, but the window heard otherwise (an
    // earlier probe): the engine is the one to refuse.
    let mut session = server_session();
    open_in(&mut session);
    let bob = bob(&session);
    session
        .state
        .apply_event(status_event(bob, foreign()), &base());
    choose(&mut session, bob);
    use_server(&mut session);
    let replaced = answer(&mut session, true);
    assert_eq!(adopts(&replaced), vec![bob]);
    session.answer();

    let after = shown(&session);
    assert_eq!(toast_text(&after).as_deref(), Some(CANNOT));
    // The main window's error toast still has it too, as for any error.
    assert!(
        session
            .toasts()
            .iter()
            .any(|toast| toast.text.ends_with(SERVER_RULES_UNSUPPORTED)),
        "the main window's error toast"
    );
}

#[test]
fn only_the_engines_adopt_refusal_for_the_account_shown_reaches_the_dialog() {
    let mut session = server_session();
    open_in(&mut session);
    let (alice, bob) = (alice(&session), bob(&session));
    for (account, message) in [
        (Some(bob), SERVER_RULES_UNSUPPORTED),
        (None, SERVER_RULES_UNSUPPORTED),
        (Some(alice), "imap: connection reset"),
    ] {
        session.state.apply_event(
            SyncEvent::Error {
                account,
                message: message.to_string(),
            },
            &base(),
        );
        assert_eq!(toast_text(&shown(&session)), None, "{account:?} {message}");
    }
    session.state.apply_event(
        SyncEvent::Error {
            account: Some(alice),
            message: SERVER_RULES_UNSUPPORTED.to_string(),
        },
        &base(),
    );
    assert_eq!(toast_text(&shown(&session)).as_deref(), Some(CANNOT));
}

#[test]
fn the_question_goes_when_the_engine_says_the_filters_are_gone() {
    let mut session = server_session();
    let opened = open_in(&mut session);
    use_server(&mut session);
    let asked = shown(&session).question.unwrap();
    session.state.apply_event(
        status_event(alice(&session), ServerRulesStatus::Ready),
        &base(),
    );
    assert_eq!(shown(&session).question, None);

    // A late Replace for the question that went does nothing.
    let late = session.apply(rules(RulesAction::AnswerQuestion {
        dialog: opened.id,
        question: asked.id,
        accept: true,
    }));
    assert!(late.commands.is_empty());
}

#[test]
fn the_question_stays_while_the_filters_are_still_there() {
    let mut session = server_session();
    open_in(&mut session);
    use_server(&mut session);
    // The same status again (another rule change on the account).
    session
        .state
        .apply_event(status_event(alice(&session), foreign()), &base());
    assert!(shown(&session).question.is_some());
}

#[test]
fn the_question_goes_with_another_account_or_the_account_removed() {
    let mut session = server_session();
    open_in(&mut session);
    use_server(&mut session);
    let bob = bob(&session);
    choose(&mut session, bob);
    assert_eq!(shown(&session).question, None);
    let alice = alice(&session);
    choose(&mut session, alice);

    use_server(&mut session);
    let asked = shown(&session).question.unwrap();
    session
        .state
        .apply_event(SyncEvent::AccountRemoved(alice), &base());
    let after = shown(&session);
    assert_ne!(after.account, Some(alice));
    assert_eq!(after.question, None);
    let late = session.apply(rules(RulesAction::AnswerQuestion {
        dialog: after.id,
        question: asked.id,
        accept: true,
    }));
    assert!(adopts(&late).is_empty());
}

#[test]
fn an_adopt_with_no_answer_holds_nothing() {
    // The engine sends nothing for an account with no worker: the dialog
    // stays usable and can ask again.
    let mut session = server_session();
    open_in(&mut session);
    use_server(&mut session);
    let replaced = answer(&mut session, true);
    assert_eq!(adopts(&replaced).len(), 1);
    session.unsent.clear();

    let after = shown(&session);
    assert_eq!(after.question, None);
    assert_eq!(after.use_server.as_deref(), Some("Use server instead…"));
    use_server(&mut session);
    assert!(shown(&session).question.is_some());
    session.apply(rules(RulesAction::Close { dialog: after.id }));
    assert!(dialog(&session.state).is_none());
}

#[test]
fn with_no_rule_here_the_servers_filters_show_with_none_on_this_computer() {
    let (fixture, mut state, _) = inbox_state();
    let alice = fixture.accounts[0].id;
    open(&mut state, None);
    state.apply_event(
        SyncEvent::RulesUpdated {
            account: alice,
            rules: Vec::new(),
            server_rules: foreign(),
            preview: Some(a_preview(1, 0)),
        },
        &base(),
    );
    let shown = dialog(&state).unwrap();
    assert_eq!(shown.empty, None, "no 'No message rules' page");
    assert_eq!(shown.none_here.as_deref(), Some("None on this computer"));
    let group = server_group(&shown);
    // The script's name for a filter is text, never markup.
    assert_eq!(group.rows[0].name, "Bills & <b>Receipts</b>");
    assert_eq!(group.other, None);

    // Only filters Alcedo cannot show: still the group, with the count.
    state.apply_event(
        SyncEvent::RulesUpdated {
            account: alice,
            rules: Vec::new(),
            server_rules: foreign(),
            preview: Some(a_preview(0, 1)),
        },
        &base(),
    );
    let group = server_group(&dialog(&state).unwrap());
    assert!(group.rows.is_empty());
    assert_eq!(
        group.other.unwrap().detail,
        "1 more filter Alcedo can’t display"
    );

    // An empty preview shows nothing: GNOME's empty page again.
    state.apply_event(
        SyncEvent::RulesUpdated {
            account: alice,
            rules: Vec::new(),
            server_rules: foreign(),
            preview: Some(a_preview(0, 0)),
        },
        &base(),
    );
    let shown = dialog(&state).unwrap();
    assert_eq!(shown.server, None);
    assert_eq!(shown.none_here, None);
    assert_eq!(shown.empty.unwrap().title, "No message rules");
}
