//! A host extension gets only the requests its rules address to it, and
//! what it sends back reaches the page.

use alcedo_app::extension_rules::{ExtOutcome, ExtensionRefusal, ExtensionRules};
use serde_json::{Value, json};

use alcedo_app::contract::ExtensionRefusalReason;
use alcedo_app::state::IntentError;

use super::*;
use crate::{FilePick, HostContext, HostExtension, PickAnswer};

/// Rules that pass every page request on to their host side.
struct PassOn(&'static str);

impl ExtensionRules for PassOn {
    fn name(&self) -> &'static str {
        self.0
    }
    fn on_web_intent(&mut self, payload: Value) -> Result<ExtOutcome, ExtensionRefusal> {
        Ok(ExtOutcome {
            host: vec![payload],
            ..ExtOutcome::default()
        })
    }
}

/// A host side that notes what it was handed and answers the page.
struct Noting {
    name: &'static str,
    handed: Arc<Mutex<Vec<Value>>>,
}

impl HostExtension for Noting {
    fn name(&self) -> &'static str {
        self.name
    }
    fn handle(&self, request: Value, ctx: HostContext) {
        self.handed.lock().unwrap().push(request);
        ctx.emit_to_web(json!({"from": self.name}));
    }
}

#[tokio::test]
async fn host_request_reaches_the_named_host_extension() {
    let a = Arc::new(Mutex::new(Vec::new()));
    let b = Arc::new(Mutex::new(Vec::new()));
    let host = |name, handed: &Arc<Mutex<Vec<Value>>>| -> Arc<dyn HostExtension> {
        Arc::new(Noting {
            name,
            handed: handed.clone(),
        })
    };
    let mut app = start_full(
        MockFixture::standard(base()),
        SettingsDto::default(),
        Vec::new(),
        demo_sign_in(),
        TestExtensions {
            rules: vec![Box::new(PassOn("a")), Box::new(PassOn("b"))],
            host: vec![host("a", &a), host("b", &b)],
            ..TestExtensions::default()
        },
    );

    app.bridge
        .intent(Intent::Extension {
            extension: "b".into(),
            payload: json!({"ask": 1}),
        })
        .await
        .unwrap();

    let answer = app
        .wait_for(|kind| match kind {
            PatchKind::Extension { extension, payload } => {
                Some((extension.clone(), (**payload).clone()))
            }
            _ => None,
        })
        .await;
    assert_eq!(answer, ("b".to_string(), json!({"from": "b"})));
    assert_eq!(*b.lock().unwrap(), [json!({"ask": 1})]);
    assert!(
        a.lock().unwrap().is_empty(),
        "the other extension saw nothing"
    );
}

/// Rules that ask their host for something and learn its answer from
/// `host_replied`: a toast and a patch for their page.
struct Asking(&'static str);

impl ExtensionRules for Asking {
    fn name(&self) -> &'static str {
        self.0
    }
    fn on_web_intent(&mut self, payload: Value) -> Result<ExtOutcome, ExtensionRefusal> {
        Ok(ExtOutcome {
            host: vec![payload],
            ..ExtOutcome::default()
        })
    }
    fn host_replied(&mut self, payload: Value) -> ExtOutcome {
        ExtOutcome {
            toast: Some("Host replied".into()),
            web: vec![json!({"told": payload})],
            ..ExtOutcome::default()
        }
    }
}

/// A host side that answers its rules, not the page, with the length of the
/// guide it can read.
struct Telling(&'static str);

impl HostExtension for Telling {
    fn name(&self) -> &'static str {
        self.0
    }
    fn handle(&self, _request: Value, ctx: HostContext) {
        ctx.tell_rules(json!({"guide": ctx.help_guide_text().len()}));
    }
}

#[tokio::test]
async fn a_host_reply_reaches_its_rules_and_the_outcome_is_carried_out() {
    let mut app = start_full(
        MockFixture::standard(base()),
        SettingsDto::default(),
        Vec::new(),
        demo_sign_in(),
        TestExtensions {
            rules: vec![Box::new(Asking("a")), Box::new(Asking("b"))],
            host: vec![Arc::new(Telling("b"))],
            guide_text: Arc::from("the guide"),
        },
    );

    app.bridge
        .intent(Intent::Extension {
            extension: "b".into(),
            payload: json!({"ask": 1}),
        })
        .await
        .unwrap();

    let told = app
        .wait_for(|kind| match kind {
            PatchKind::Extension { extension, payload } => {
                Some((extension.clone(), (**payload).clone()))
            }
            _ => None,
        })
        .await;
    assert_eq!(
        told,
        ("b".to_string(), json!({"told": {"guide": 9}})),
        "its own rules answered, and the host read the guide's text"
    );
    let toast = app
        .wait_for(|kind| match kind {
            PatchKind::Toasts { toasts } => toasts
                .iter()
                .find(|toast| toast.text == "Host replied")
                .map(|toast| toast.text.clone()),
            _ => None,
        })
        .await;
    assert_eq!(toast, "Host replied");
}

/// A host side that asks for a text file on each request and notes what it
/// heard; the path stays with it.
struct Picking {
    answers: Arc<Mutex<Vec<PickAnswer>>>,
}

impl HostExtension for Picking {
    fn name(&self) -> &'static str {
        "a"
    }
    fn handle(&self, _request: Value, ctx: HostContext) {
        let pick = FilePick::new("Pick a note", "Text files", &[".TXT", "md"]).unwrap();
        let answers = self.answers.clone();
        ctx.pick_file(pick, move |answer| answers.lock().unwrap().push(answer));
    }
}

/// How many answers `answers` holds once it holds `count`.
async fn answered(answers: &Arc<Mutex<Vec<PickAnswer>>>, count: usize) {
    tokio::time::timeout(WAIT, async {
        while answers.lock().unwrap().len() < count {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the host side answered in time");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_extension_pick_opens_one_dialog_at_a_time_and_its_file_reaches_only_its_host() {
    let log = super::sign_in::captured_log();
    let answers = Arc::new(Mutex::new(Vec::new()));
    let mut app = start_full(
        MockFixture::standard(base()),
        SettingsDto::default(),
        Vec::new(),
        demo_sign_in(),
        TestExtensions {
            rules: vec![Box::new(PassOn("a"))],
            host: vec![Arc::new(Picking {
                answers: answers.clone(),
            })],
            ..TestExtensions::default()
        },
    );
    let ask = || Intent::Extension {
        extension: "a".into(),
        payload: json!({"pick": 1}),
    };
    let chosen = std::path::PathBuf::from("/sandbox/pw-PLANTED/notes.txt");

    // The first opens the dialog, with the extension's title and filter; a
    // second while it is open is answered "busy" and shows nothing.
    app.bridge.intent(ask()).await.unwrap();
    app.bridge.intent(ask()).await.unwrap();
    answered(&answers, 1).await;
    assert_eq!(*answers.lock().unwrap(), [PickAnswer::Busy]);
    let picks = app.recorded.lock().unwrap().extension_picks.clone();
    assert_eq!(picks.len(), 1, "one dialog");
    assert_eq!(
        (
            picks[0].title(),
            picks[0].filter_name(),
            picks[0].extensions()
        ),
        (
            "Pick a note",
            "Text files",
            &["txt".to_string(), "md".to_string()][..]
        )
    );

    // The person picks: the host side hears the file; another may open.
    let open = app.recorded.lock().unwrap().open_extension_pick.take();
    (open.expect("the dialog is open"))(vec![chosen.clone()]);
    answered(&answers, 2).await;
    assert_eq!(
        answers.lock().unwrap()[1],
        PickAnswer::Chosen(chosen.clone())
    );
    app.bridge.intent(ask()).await.unwrap();
    let reopened = tokio::time::timeout(WAIT, async {
        loop {
            if let Some(done) = app.recorded.lock().unwrap().open_extension_pick.take() {
                return done;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("a new dialog after the first ended");
    reopened(Vec::new());
    answered(&answers, 3).await;
    assert_eq!(answers.lock().unwrap()[2], PickAnswer::Cancelled);

    // The path reached no patch and no log line.
    app.bridge.flush().await;
    while let Ok(patch) = app.patches.try_recv() {
        let sent = serde_json::to_string(&patch).unwrap();
        assert!(
            !sent.contains("pw-PLANTED"),
            "a patch names the file: {sent}"
        );
    }
    assert!(
        !log.text().contains("pw-PLANTED"),
        "a log line names the file"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_page_request_is_answered_to_its_page_with_no_text_of_it() {
    let log = super::sign_in::captured_log();
    let mut app = start_full(
        MockFixture::standard(base()),
        SettingsDto::default(),
        Vec::new(),
        demo_sign_in(),
        TestExtensions {
            rules: vec![Box::new(PassOn("a")), Box::new(PassOn("b"))],
            ..TestExtensions::default()
        },
    );
    let over_cap = json!({
        "secret": "pw-PLANTED",
        "pad": "a".repeat(alcedo_app::extension_rules::EXTENSION_PAYLOAD_MAX),
    });

    let refused = app
        .bridge
        .intent(Intent::Extension {
            extension: "b".into(),
            payload: over_cap,
        })
        .await;

    assert!(
        matches!(
            refused,
            Err(BridgeError::Intent(IntentError::ExtensionPayloadTooLarge))
        ),
        "still refused: {refused:?}"
    );
    let told = app
        .wait_for(|kind| match kind {
            PatchKind::ExtensionRefused { extension, reason } => Some((extension.clone(), *reason)),
            PatchKind::Extension { .. } => panic!("the page heard more than the refusal"),
            _ => None,
        })
        .await;
    assert_eq!(told, ("b".to_string(), ExtensionRefusalReason::TooLarge));
    app.bridge.flush().await;
    while let Ok(patch) = app.patches.try_recv() {
        let sent = serde_json::to_string(&patch).unwrap();
        assert!(
            !sent.contains("pw-PLANTED"),
            "a patch quotes the request: {sent}"
        );
    }
    assert!(
        !log.text().contains("pw-PLANTED"),
        "a log line quotes the request"
    );
}
