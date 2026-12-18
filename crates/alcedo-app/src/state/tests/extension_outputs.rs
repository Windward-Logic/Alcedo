//! What extensions put on screen besides their own pages: rows in the
//! Activity Log, and a toast with a button of their own.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::session::Session;
use super::*;
use crate::activity_log::ActivityOutcome;
use crate::contract::{ActivityDto, LogCategory, LogOutcome, ToastDto};
use crate::extension_rules::{
    ACTIVITY_DETAIL_MAX_BYTES, ACTIVITY_ROWS_PER_OUTCOME_MAX, ACTIVITY_TITLE_MAX_BYTES,
    ExtActivity, ExtActivityKind, ExtOutcome, ExtToastButton, ExtensionRefusal, ExtensionRules,
    TOAST_BUTTON_LABEL_MAX_BYTES,
};

const PLANTED_PASSWORD: &str = "pw-PLANTED";
const PLANTED_PAYLOAD: &str = "payload-PLANTED";

/// An extension that answers its page's requests as the test queued, and
/// records the payloads its toast buttons hand back.
#[derive(Clone)]
struct Scripted {
    name: &'static str,
    answers: Arc<Mutex<Vec<ExtOutcome>>>,
    pressed: Arc<Mutex<Vec<Value>>>,
}

impl Scripted {
    fn named(name: &'static str) -> Self {
        Self {
            name,
            answers: Arc::default(),
            pressed: Arc::default(),
        }
    }

    /// Its next page request is answered with `outcome`, which is carried out
    /// at once.
    fn answers_with(&self, session: &mut Session, outcome: ExtOutcome) -> Outcome {
        self.answers.lock().unwrap().push(outcome);
        session.apply(Intent::Extension {
            extension: self.name.into(),
            payload: json!({}),
        })
    }

    /// The payloads its toast buttons gave back since the last call.
    fn pressed(&self) -> Vec<Value> {
        std::mem::take(&mut self.pressed.lock().unwrap())
    }
}

impl ExtensionRules for Scripted {
    fn name(&self) -> &'static str {
        self.name
    }
    fn toast_button_pressed(&mut self, payload: Value) -> ExtOutcome {
        self.pressed.lock().unwrap().push(payload);
        ExtOutcome::default()
    }
    fn on_web_intent(&mut self, _payload: Value) -> Result<ExtOutcome, ExtensionRefusal> {
        let mut answers = self.answers.lock().unwrap();
        Ok(if answers.is_empty() {
            ExtOutcome::default()
        } else {
            answers.remove(0)
        })
    }
}

fn with_extensions(extensions: &[&Scripted]) -> Session {
    let mut session = Session::inbox();
    session.state = session.state.with_extension_rules(
        extensions
            .iter()
            .map(|extension| Box::new((*extension).clone()) as Box<dyn ExtensionRules + Send>)
            .collect(),
    );
    session
}

fn row(title: &str) -> ExtActivity {
    ExtActivity {
        kind: ExtActivityKind::Sync,
        outcome: ActivityOutcome::Success,
        account: String::new(),
        title: title.into(),
        detail: String::new(),
        debug: String::new(),
        repeat_key: None,
    }
}

fn rows(rows: Vec<ExtActivity>) -> ExtOutcome {
    ExtOutcome {
        activity: rows,
        ..ExtOutcome::default()
    }
}

fn log_now(session: &mut Session) -> ActivityDto {
    session.apply(Intent::OpenActivityLog);
    session
        .state
        .snapshot(0, &base())
        .activity
        .expect("the dialog is open")
}

fn titles(log: &ActivityDto) -> Vec<String> {
    log.entries
        .iter()
        .map(|entry| entry.title.clone())
        .collect()
}

/// The text Copy gives for the whole log.
fn exported(session: &mut Session) -> String {
    session
        .apply(Intent::CopyActivityLog)
        .effects
        .iter()
        .find_map(|effect| match effect {
            Effect::CopyText { text } => Some(text.clone()),
            _ => None,
        })
        .expect("text to copy")
}

fn button(text: &str, label: &str, payload: Value) -> ExtOutcome {
    ExtOutcome {
        toast_button: Some(ExtToastButton {
            text: text.into(),
            label: label.into(),
            payload,
        }),
        ..ExtOutcome::default()
    }
}

fn toast_saying(session: &Session, text: &str) -> ToastDto {
    session
        .toasts()
        .into_iter()
        .find(|toast| toast.text == text)
        .unwrap_or_else(|| panic!("no toast {text:?} in {:?}", session.toast_texts()))
}

#[test]
fn extension_activity_rows_are_capped_and_redacted() {
    let probe = Scripted::named("probe");
    let mut session = with_extensions(&[&probe]);
    let address = format!("https://user:{PLANTED_PASSWORD}@dav.example/cal");
    // Redacted, the whole title is exactly the cap. Cut first, it would end
    // inside the password with no `@` left for the redaction to find.
    let straddling = format!("{} {address}", "a".repeat(ACTIVITY_TITLE_MAX_BYTES - 24));
    let long_detail = format!("{}é", "d".repeat(ACTIVITY_DETAIL_MAX_BYTES + 10));
    let two_byte = "é".repeat(ACTIVITY_TITLE_MAX_BYTES);

    probe.answers_with(
        &mut session,
        rows(vec![
            ExtActivity {
                account: address.clone(),
                detail: format!("failed for {address}"),
                debug: format!("error: {address}"),
                ..row(&format!("Could not reach {address}"))
            },
            row(&straddling),
            ExtActivity {
                detail: long_detail,
                ..row("Long detail")
            },
            row(&two_byte),
            ExtActivity {
                kind: ExtActivityKind::Account,
                outcome: ActivityOutcome::Failure,
                account: "Work".into(),
                ..row("Sign-in lost")
            },
        ]),
    );
    let log = log_now(&mut session);

    // Newest first: the five rows reversed.
    assert_eq!(log.entries.len(), 5);
    let [signed_out, cut_in_twos, long, straddle, redacted] = &log.entries[..] else {
        panic!("five rows");
    };
    assert_eq!(redacted.title, "Could not reach https://dav.example/cal");
    assert_eq!(redacted.detail, "failed for https://dav.example/cal");
    assert_eq!(redacted.debug, "error: https://dav.example/cal");
    assert_eq!(
        straddle.title,
        straddling.replace(&address, "https://dav.example/cal")
    );
    assert_eq!(straddle.title.len(), ACTIVITY_TITLE_MAX_BYTES);
    assert_eq!(long.detail.len(), ACTIVITY_DETAIL_MAX_BYTES);
    assert!(long.detail.ends_with('…'));
    assert!(cut_in_twos.title.len() <= ACTIVITY_TITLE_MAX_BYTES);
    assert!(cut_in_twos.title.ends_with('…'));
    assert_eq!(
        (signed_out.category, signed_out.outcome),
        (LogCategory::Account, LogOutcome::Failure)
    );
    assert_eq!(signed_out.title, "Work · Sign-in lost");
    assert_eq!(
        (redacted.category, redacted.outcome),
        (LogCategory::Sync, LogOutcome::Success)
    );

    // Not in the page's dialog, and not in what Copy and Save would write.
    let everything = format!(
        "{}{}",
        serde_json::to_string(&log).unwrap(),
        exported(&mut session)
    );
    assert!(!everything.contains(PLANTED_PASSWORD), "{everything}");
    assert!(!everything.contains("user:"), "{everything}");

    rows_follow_the_dedupe_rule_and_the_row_limit();
}

/// The part of the rows test about the repeat key, Clear and the row limit.
fn rows_follow_the_dedupe_rule_and_the_row_limit() {
    let probe = Scripted::named("probe");
    let other = Scripted::named("other");
    let mut session = with_extensions(&[&probe, &other]);
    let keyed = |account: &str, title: &str, key: &str| ExtActivity {
        account: account.into(),
        repeat_key: Some(key.into()),
        ..row(title)
    };

    probe.answers_with(
        &mut session,
        rows(vec![
            keyed("Work", "Up to date", "ok"),
            // The same key for the same account is a repeat.
            keyed("Work", "Up to date", "ok"),
            // Another account, another extension: each has its own last key.
            keyed("Home", "Up to date", "ok"),
            keyed("Work", "Failed", "bad"),
            keyed("Work", "Up to date", "ok"),
            // No key: always written.
            row("Added"),
            row("Added"),
        ]),
    );
    other.answers_with(&mut session, rows(vec![keyed("Work", "Up to date", "ok")]));
    assert_eq!(
        titles(&log_now(&mut session)),
        [
            "Work · Up to date",
            "Added",
            "Added",
            "Work · Up to date",
            "Work · Failed",
            "Home · Up to date",
            "Work · Up to date",
        ]
    );

    // Clear starts the rule again, as it does for the app's own statuses.
    session.apply(Intent::ClearActivityLog);
    session.apply(Intent::AnswerConfirm {
        id: session.question().expect("the question").id,
        accept: true,
        date: None,
        other: false,
    });
    probe.answers_with(&mut session, rows(vec![keyed("Work", "Up to date", "ok")]));
    assert_eq!(titles(&log_now(&mut session)), ["Work · Up to date"]);

    // One outcome writes only so many rows.
    let flood = (0..ACTIVITY_ROWS_PER_OUTCOME_MAX + 8)
        .map(|n| row(&format!("Row {n}")))
        .collect();
    probe.answers_with(&mut session, rows(flood));
    let shown = titles(&log_now(&mut session));
    assert_eq!(shown.len(), ACTIVITY_ROWS_PER_OUTCOME_MAX + 1);
    assert_eq!(
        shown[0],
        format!("Row {}", ACTIVITY_ROWS_PER_OUTCOME_MAX - 1)
    );
}

#[test]
fn a_toast_button_hands_its_payload_back_to_its_extension_only() {
    let one = Scripted::named("one");
    let two = Scripted::named("two");
    let mut session = with_extensions(&[&one, &two]);
    let payload = json!({ "secret": PLANTED_PAYLOAD });

    let out = one.answers_with(
        &mut session,
        button("Added to Work", "Show", payload.clone()),
    );
    let toast = toast_saying(&session, "Added to Work");
    assert_eq!(toast.action_label.as_deref(), Some("Show"));
    assert!(!toast.undo);

    // The payload stays in Rust: not in the toasts, nor in any patch.
    let sent = serde_json::to_string(&(&out.patches, &session.toasts())).unwrap();
    assert!(!sent.contains(PLANTED_PAYLOAD), "{sent}");

    // It is not the Undo button, and a toast with no Undo takes no Undo.
    session.apply(Intent::UndoToast { id: toast.id });
    assert!(one.pressed().is_empty() && two.pressed().is_empty());
    assert_eq!(session.toasts().len(), 1);

    session.apply(Intent::ToastAction { id: toast.id });
    assert_eq!(one.pressed(), [payload]);
    assert!(two.pressed().is_empty(), "another extension is not asked");
    assert!(session.toasts().is_empty(), "the press closes the toast");

    // It is used up: the same press again, or one for a toast that is gone.
    session.apply(Intent::ToastAction { id: toast.id });
    assert!(one.pressed().is_empty());

    // The second extension's toast goes to the second one.
    two.answers_with(&mut session, button("Saved", "Show", json!("two's")));
    let toast = toast_saying(&session, "Saved");
    session.apply(Intent::ToastAction { id: toast.id });
    assert_eq!(two.pressed(), [json!("two's")]);
    assert!(one.pressed().is_empty());

    button_labels_are_cut_shown_as_they_are_and_never_empty();
}

/// The part of the toast test about the label.
fn button_labels_are_cut_shown_as_they_are_and_never_empty() {
    let one = Scripted::named("one");
    let mut session = with_extensions(&[&one]);

    one.answers_with(&mut session, button("Long", &"é".repeat(100), json!(1)));
    let long = toast_saying(&session, "Long").action_label.unwrap();
    assert!(long.len() <= TOAST_BUTTON_LABEL_MAX_BYTES && long.ends_with('…'));

    // Markup is the extension's words, passed on whole for the page to draw
    // as text.
    one.answers_with(&mut session, button("Marked", "<b>Show</b>", json!(2)));
    let marked = toast_saying(&session, "Marked");
    assert_eq!(marked.action_label.as_deref(), Some("<b>Show</b>"));

    // No label, no button: the words still show.
    one.answers_with(&mut session, button("Plain", "  ", json!(3)));
    assert_eq!(toast_saying(&session, "Plain").action_label, None);
}
