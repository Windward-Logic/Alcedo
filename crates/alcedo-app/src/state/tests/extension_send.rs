//! An extension's Send menu: the items beside Send, the checks and questions
//! a message still passes before it is handed over, and the hand-over itself,
//! which queues, holds and sends nothing.

use std::sync::{Arc, Mutex};

use alcedo_core::ComposeDraft;
use chrono::{TimeZone, Utc};
use serde_json::json;

use super::session::{Session, closed_windows};
use super::*;
use crate::contract::{
    BodyFormat, ComposerChange, ComposerDto, ConfirmDto, DateTimeChoice, MenuItemDto,
    RecipientField,
};
use crate::extension_rules::{
    ComposerSend, DateTimeAnswer, DateTimePreset, DateTimeQuestion, ExtActionSpec, ExtOutcome,
    ExtensionRules,
};

/// An extension with a Send menu, whose hooks record each call and answer
/// with the outcomes the test queued, in order.
#[derive(Clone, Default)]
struct Sender {
    calls: Arc<Mutex<Vec<String>>>,
    outcomes: Arc<Mutex<Vec<ExtOutcome>>>,
    offers: bool,
}

impl Sender {
    fn offering() -> Self {
        Self {
            offers: true,
            ..Self::default()
        }
    }

    fn note(&self, call: String) -> ExtOutcome {
        self.calls.lock().unwrap().push(call);
        let mut outcomes = self.outcomes.lock().unwrap();
        if outcomes.is_empty() {
            ExtOutcome::default()
        } else {
            outcomes.remove(0)
        }
    }

    fn will_answer(&self, outcome: ExtOutcome) {
        self.outcomes.lock().unwrap().push(outcome);
    }

    fn calls(&self) -> Vec<String> {
        std::mem::take(&mut self.calls.lock().unwrap())
    }
}

impl ExtensionRules for Sender {
    fn name(&self) -> &'static str {
        "sender"
    }
    fn send_menu(&self) -> Vec<ExtActionSpec> {
        self.offers
            .then(|| ExtActionSpec {
                id: "later".into(),
                label: "Later…".into(),
                needs_one_message: false,
            })
            .into_iter()
            .collect()
    }
    fn run_send_action(&mut self, action: &str, composer: u32) -> ExtOutcome {
        self.note(format!("run {action} {composer}"))
    }
    fn answered(&mut self, token: serde_json::Value, _answer: DateTimeAnswer) -> ExtOutcome {
        self.note(format!("answered {token}"))
    }
    fn send_with_draft(&mut self, payload: serde_json::Value, draft: ComposeDraft) -> ExtOutcome {
        self.note(format!("with {payload} {} {:?}", draft.subject, draft.to))
    }
    fn send_cancelled(&mut self, payload: serde_json::Value) -> ExtOutcome {
        self.note(format!("cancelled {payload}"))
    }
}

/// The inbox with `sender` installed.
fn inbox_with(sender: &Sender) -> Session {
    let mut session = Session::inbox();
    session.state = session
        .state
        .with_extension_rules(vec![Box::new(sender.clone())]);
    session
}

fn composer(session: &Session) -> Option<ComposerDto> {
    session.state.snapshot(0, &base()).composer
}

/// A new message to `to` (none when empty) with `subject` and a line of text.
fn write(session: &mut Session, to: &str, subject: &str) -> u32 {
    session.apply(Intent::ComposeNew { to: None });
    let id = composer(session).expect("a composer").id;
    if !to.is_empty() {
        session.apply(Intent::RecipientAdd {
            id,
            field: RecipientField::To,
            text: to.into(),
        });
    }
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::Subject {
            value: subject.into(),
        },
    });
    session.apply(Intent::ComposerBody {
        id,
        body: "See you".into(),
        format: BodyFormat::Plain,
    });
    id
}

/// The outcome that asks for the message in `composer` to go the
/// extension's way.
fn send_composer(composer: u32) -> ExtOutcome {
    ExtOutcome {
        send_composer: Some(ComposerSend {
            composer,
            payload: json!("p"),
        }),
        ..ExtOutcome::default()
    }
}

/// Choose "Later…" in the composer `id`; the extension answers `outcome`.
fn choose_later(session: &mut Session, sender: &Sender, id: u32, outcome: ExtOutcome) -> Outcome {
    sender.will_answer(outcome);
    session.apply(Intent::RunSendAction {
        id,
        action: "ext:sender:later".into(),
    })
}

fn has_send(out: &Outcome) -> bool {
    out.commands.iter().any(|command| {
        matches!(
            command,
            UiCommand::Send(_) | UiCommand::PersistQueuedSend { .. }
        )
    })
}

fn queues(out: &Outcome) -> bool {
    out.commands
        .iter()
        .any(|command| matches!(command, UiCommand::PersistQueuedSend { .. }))
}

fn holds(out: &Outcome) -> bool {
    out.effects
        .iter()
        .any(|effect| matches!(effect, Effect::HoldSend { .. }))
}

#[test]
fn the_send_menu_shows_only_with_extension_items() {
    // No extension, and one that offers nothing: no menu.
    let mut session = Session::inbox();
    write(&mut session, "bob@example.com", "Plans");
    assert_eq!(composer(&session).unwrap().send_menu, []);
    let mut session = inbox_with(&Sender::default());
    let id = write(&mut session, "bob@example.com", "Plans");
    assert_eq!(composer(&session).unwrap().send_menu, []);
    let refused = session.state.apply_intent(
        Intent::RunSendAction {
            id,
            action: "ext:sender:later".into(),
        },
        &base(),
    );
    assert_eq!(refused.err(), Some(IntentError::UnknownAction));

    // One that offers an item: in the composer and in a window of its own.
    let sender = Sender::offering();
    let mut session = inbox_with(&sender);
    let id = write(&mut session, "bob@example.com", "Plans");
    let menu = composer(&session).unwrap().send_menu;
    assert_eq!(
        menu,
        [MenuItemDto {
            action: "ext:sender:later".into(),
            label: "Later…".into(),
            enabled: true,
            checked: None,
            shortcut: None,
            submenu: None,
        }]
    );
    session.apply(Intent::PopOut { id });
    assert_eq!(session.window(id).send_menu, menu);

    // Choosing it asks the rules about that message, and sends nothing.
    let out = choose_later(&mut session, &sender, id, ExtOutcome::default());
    assert_eq!(sender.calls(), [format!("run later {id}")]);
    assert!(!has_send(&out));
    for (id, action) in [
        (id, "ext:sender:sooner"),
        (id, "ext:other:later"),
        (id + 1, "ext:sender:later"),
    ] {
        let refused = session.state.apply_intent(
            Intent::RunSendAction {
                id,
                action: action.into(),
            },
            &base(),
        );
        assert!(refused.is_err(), "{action} for {id}");
    }
    assert!(sender.calls().is_empty());
}

fn later_question(composer: u32) -> ExtOutcome {
    ExtOutcome {
        ask_date_time: Some(DateTimeQuestion {
            heading: "Send when?".into(),
            confirm_label: "Send Later".into(),
            message: None,
            presets: vec![DateTimePreset {
                label: "Monday".into(),
                at: Utc.with_ymd_and_hms(2030, 1, 7, 8, 0, 0).unwrap(),
            }],
            default: chrono::NaiveDate::from_ymd_opt(2030, 1, 2)
                .and_then(|date| date.and_hms_opt(8, 0, 0))
                .unwrap(),
            time_chips: Vec::new(),
            summary: None,
            composer: Some(composer),
            token: json!(composer),
        }),
        ..ExtOutcome::default()
    }
}

fn question(session: &Session) -> ConfirmDto {
    session.question().expect("a question")
}

#[test]
fn send_later_runs_the_composers_checks_before_handing_over_the_draft() {
    let sender = Sender::offering();
    let mut session = inbox_with(&sender);
    // No subject: Send would ask first. An address still being typed
    // counts, as it does for Send.
    let id = write(&mut session, "", "");
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::To {
            value: "bob@example.com".into(),
        },
    });
    choose_later(&mut session, &sender, id, later_question(id));
    sender.will_answer(send_composer(id));
    let asked = question(&session).id;
    let out = session.apply(Intent::AnswerDateTime {
        id: asked,
        choice: DateTimeChoice::Preset { index: 0 },
    });

    // The same question as Send's, and nothing handed over yet.
    assert_eq!(
        sender.calls(),
        [format!("run later {id}"), format!("answered {id}")]
    );
    assert_eq!(question(&session).title, "Send Without a Subject?");
    assert!(!has_send(&out));
    assert!(composer(&session).is_some_and(|open| open.id == id));

    // Answered: the composer closes and the message goes to the extension.
    let out = session.reply(true);
    assert_eq!(
        sender.calls(),
        [r#"with "p"  ["bob@example.com"]"#.to_string()]
    );
    assert!(composer(&session).is_none_or(|open| open.id != id));
    assert!(
        out.effects.iter().any(
            |effect| matches!(effect, Effect::ClearLocalDraft { composer } if *composer == id)
        )
    );
    assert!(!has_send(&out) && !holds(&out));

    // In a window of its own, the window closes with it.
    let id = write(&mut session, "bob@example.com", "Plans");
    session.apply(Intent::PopOut { id });
    let out = choose_later(&mut session, &sender, id, send_composer(id));
    assert_eq!(closed_windows(&out), [id]);
    assert_eq!(
        sender.calls(),
        [
            format!("run later {id}"),
            r#"with "p" Plans ["bob@example.com"]"#.to_string()
        ]
    );
}

#[test]
fn a_send_stopped_by_a_check_or_a_closed_composer_is_cancelled_for_the_extension() {
    let sender = Sender::offering();
    let mut session = inbox_with(&sender);
    session.state.settings.send_delay_seconds = 0;

    // A check stops it: the person is told why and the message stays.
    let id = write(&mut session, "", "Plans");
    choose_later(&mut session, &sender, id, send_composer(id));
    assert_eq!(
        sender.calls(),
        [format!("run later {id}"), r#"cancelled "p""#.into()]
    );
    assert!(
        session
            .toast_texts()
            .contains(&"Add at least one recipient".to_string())
    );
    assert!(composer(&session).is_some_and(|open| open.id == id));
    session.apply(Intent::Discard { id });
    session.reply(true);

    // A composer that is gone.
    let gone = id;
    let other = write(&mut session, "bob@example.com", "Other");
    choose_later(&mut session, &sender, other, send_composer(gone));
    assert_eq!(
        sender.calls(),
        [format!("run later {other}"), r#"cancelled "p""#.into()]
    );
    session.apply(Intent::Discard { id: other });
    session.reply(true);

    // The question before it is declined; Send afterwards sends as usual.
    let id = write(&mut session, "bob@example.com", "");
    choose_later(&mut session, &sender, id, send_composer(id));
    sender.calls();
    session.reply(false);
    assert_eq!(sender.calls(), [r#"cancelled "p""#]);
    session.apply(Intent::Send { id });
    let out = session.reply(true);
    assert!(queues(&out), "the plain Send went the usual way");
    assert!(sender.calls().is_empty());
    session.answer();

    // Send pressed while the extension's question is open takes its place.
    let id = write(&mut session, "bob@example.com", "");
    choose_later(&mut session, &sender, id, send_composer(id));
    sender.calls();
    session.apply(Intent::Send { id });
    assert_eq!(sender.calls(), [r#"cancelled "p""#]);
    let out = session.reply(true);
    assert!(queues(&out));
    assert!(sender.calls().is_empty());
    session.answer();

    // Its window is closed while the question is open: the Discard question
    // takes the window, and the composer goes.
    let id = write(&mut session, "bob@example.com", "");
    session.apply(Intent::PopOut { id });
    choose_later(&mut session, &sender, id, send_composer(id));
    sender.calls();
    let asked = session
        .window(id)
        .confirm
        .expect("the question in its window");
    assert_eq!(asked.title, "Send Without a Subject?");
    session.apply(Intent::Discard { id });
    let discard = session.window(id).confirm.expect("Discard draft?").id;
    session.apply(Intent::AnswerConfirm {
        id: discard,
        accept: true,
        date: None,
        other: false,
    });
    assert!(session.windows().is_empty());
    assert_eq!(sender.calls(), [r#"cancelled "p""#]);
}

#[test]
fn an_extension_send_makes_no_queued_send_row() {
    let sender = Sender::offering();
    let mut session = inbox_with(&sender);
    session.state.settings.send_delay_seconds = 10;
    let id = write(&mut session, "bob@example.com", "Plans");

    let out = choose_later(&mut session, &sender, id, send_composer(id));

    assert!(!queues(&out), "no queued copy");
    assert!(!has_send(&out) && !holds(&out), "nothing held or sent");
    assert!(
        !session
            .toast_texts()
            .iter()
            .any(|text| text.contains("Undo") || text == "Sending…"),
        "no send toast"
    );
    assert!(session.toasts().iter().all(|toast| !toast.undo));
    // Nothing is under way: the next Send is not refused as a second one.
    let next = write(&mut session, "bob@example.com", "Next");
    let out = session.apply(Intent::Send { id: next });
    assert!(queues(&out) && holds(&out));
}
