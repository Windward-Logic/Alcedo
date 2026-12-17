//! A host extension gets only the requests its rules address to it, and
//! what it sends back reaches the page.

use alcedo_app::extension_rules::{ExtOutcome, ExtensionRefusal, ExtensionRules};
use serde_json::{Value, json};

use super::*;
use crate::{HostContext, HostExtension};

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
