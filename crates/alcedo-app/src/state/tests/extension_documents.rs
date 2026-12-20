//! An extension's documents: what the rules give becomes a stored document,
//! served at an address the page is told, and nothing else.

use std::sync::{Arc, Mutex};

use serde_json::json;

use super::session::Session;
use super::*;
use crate::contract::ActionIcon;
use crate::extension_rules::{
    DOCUMENT_MAX_BYTES, ExtDocument, ExtOutcome, ExtensionRefusal, ExtensionRules, SpaceSpec,
};

/// An extension that answers each page request with the documents the test
/// queued.
#[derive(Clone, Default)]
struct Documenter {
    queued: Arc<Mutex<Vec<ExtDocument>>>,
}

impl ExtensionRules for Documenter {
    fn name(&self) -> &'static str {
        "docs"
    }

    fn spaces(&self) -> Vec<SpaceSpec> {
        vec![SpaceSpec {
            id: "s".into(),
            title: "Docs".into(),
            icon: ActionIcon::Calendar,
            palette_label: "Show Docs".into(),
        }]
    }

    fn on_web_intent(
        &mut self,
        _payload: serde_json::Value,
    ) -> Result<ExtOutcome, ExtensionRefusal> {
        Ok(ExtOutcome {
            documents: std::mem::take(&mut self.queued.lock().unwrap()),
            web: vec![json!({ "type": "Asked" })],
            ..ExtOutcome::default()
        })
    }
}

fn document(id: &str, html: &str) -> ExtDocument {
    ExtDocument {
        id: id.into(),
        html: html.into(),
    }
}

fn session_with(documenter: &Documenter) -> Session {
    let mut session = Session::inbox();
    session.state = session
        .state
        .with_extension_rules(vec![Box::new(documenter.clone())]);
    session
}

fn ask(session: &mut Session) -> Outcome {
    session.apply(Intent::Extension {
        extension: "docs".into(),
        payload: json!({}),
    })
}

/// The addresses the page was told, in order, and where `Asked` came among
/// the patches.
fn told(out: &Outcome) -> Vec<(String, String, String)> {
    out.patches
        .iter()
        .filter_map(|patch| match patch {
            PatchKind::ExtensionDocument { extension, id, url } => {
                Some((extension.clone(), id.clone(), url.clone()))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn links_in_a_document_show_the_address_they_open() {
    let documenter = Documenter::default();
    let mut session = session_with(&documenter);
    documenter.queued.lock().unwrap().push(document(
        "notes",
        r#"<a href="https://evil.example/" title="https://bank.example/">Join</a>"#,
    ));

    ask(&mut session);

    let (_, html) = session.state.extension_document("docs", "notes").unwrap();
    assert_eq!(
        html,
        r#"<a href="https://evil.example/" title="https://evil.example/">Join</a>"#
    );
}

#[test]
fn a_document_from_the_rules_is_kept_and_its_address_reaches_the_page_first() {
    let documenter = Documenter::default();
    let mut session = session_with(&documenter);
    documenter
        .queued
        .lock()
        .unwrap()
        .push(document("notes", "<p>hello</p>"));

    let out = ask(&mut session);

    let told = told(&out);
    let [(extension, id, url)] = told.as_slice() else {
        panic!("one address expected: {told:?}");
    };
    assert_eq!((extension.as_str(), id.as_str()), ("docs", "notes"));
    let (key, html) = session.state.extension_document("docs", "notes").unwrap();
    assert_eq!(html, "<p>hello</p>");
    assert_eq!(
        url,
        &format!("alcedo-mail://localhost/ext/docs/notes?k={key}")
    );
    let position = |wanted: fn(&PatchKind) -> bool| out.patches.iter().position(wanted);
    let address = position(|patch| matches!(patch, PatchKind::ExtensionDocument { .. }));
    let payload = position(|patch| matches!(patch, PatchKind::Extension { .. }));
    assert!(
        address < payload,
        "the page learns the address before the payload that names it"
    );
    assert!(session.state.extension_document("other", "notes").is_none());
    assert!(session.state.extension_document("docs", "none").is_none());
}

#[test]
fn a_document_the_checks_refuse_is_neither_kept_nor_announced() {
    let documenter = Documenter::default();
    let mut session = session_with(&documenter);
    documenter.queued.lock().unwrap().extend([
        document("../x", "<p>a</p>"),
        document("big", &"x".repeat(DOCUMENT_MAX_BYTES + 1)),
        document("fine", "<p>b</p>"),
    ]);

    let out = ask(&mut session);

    let ids: Vec<String> = told(&out).into_iter().map(|(_, id, _)| id).collect();
    assert_eq!(ids, ["fine"]);
    assert!(session.state.extension_document("docs", "../x").is_none());
    assert!(session.state.extension_document("docs", "big").is_none());
    assert!(session.state.extension_document("docs", "fine").is_some());
}

#[test]
fn new_bytes_make_a_new_address_and_the_old_one_is_gone() {
    let documenter = Documenter::default();
    let mut session = session_with(&documenter);
    let mut address_of = |html: &str| {
        documenter.queued.lock().unwrap().push(document("a", html));
        told(&ask(&mut session)).remove(0).2
    };

    let first = address_of("<p>one</p>");
    let again = address_of("<p>one</p>");
    let second = address_of("<p>two</p>");

    assert_eq!(
        first, again,
        "the same bytes keep the address, so the frame stays"
    );
    assert_ne!(first, second);
    let key = |url: &str| url.rsplit("?k=").next().unwrap().to_string();
    let (kept, _) = session.state.extension_document("docs", "a").unwrap();
    assert_eq!(kept, key(&second));
    assert_ne!(kept, key(&first));
}

/// The address a mail link shows as another one: the same one a document
/// might carry.
const MISLEADING: &str = "https://evil.example/in";

/// The demo inbox with its first mail open, holding a link whose text names
/// another address than the one it opens.
fn session_with_a_misleading_mail_link() -> Session {
    let documenter = Documenter::default();
    let mut session = session_with(&documenter);
    let open = session.state.open_id().expect("a mail is open");
    let html = format!(r#"<p><a href="{MISLEADING}">bank.example</a></p>"#);
    session.state.apply_event(body_ready(open, &html), &base());
    session
}

fn click(session: &mut Session, url: &str) -> Outcome {
    session.apply(Intent::OpenLink { url: url.into() })
}

fn opened(out: &Outcome) -> Vec<String> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::OpenExternal { url } => Some(url.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_document_link_never_reads_the_open_mails_link_table() {
    // Control: with the mail on screen the misleading link asks first, so the
    // table is read.
    let mut mail = session_with_a_misleading_mail_link();
    assert!(opened(&click(&mut mail, MISLEADING)).is_empty());
    assert!(mail.question().is_some(), "the mail's link asks");

    // With a space on screen the mail is hidden: a click is the space's
    // document frame, and an address that is also the hidden mail's misleading
    // link opens with no question, through the scheme rules alone.
    let mut space = session_with_a_misleading_mail_link();
    space.apply(Intent::RunAction {
        id: "space:docs:s".into(),
    });
    let out = click(&mut space, MISLEADING);
    assert!(
        space.question().is_none(),
        "no question borrowed from the mail"
    );
    assert_eq!(opened(&out), [MISLEADING]);

    // The scheme rules still hold there: a script link opens nothing.
    let script = space.state.apply_intent(
        Intent::OpenLink {
            url: "javascript:alert(1)".into(),
        },
        &base(),
    );
    assert!(script.is_err(), "javascript: is refused");

    // Back to the mail, the question is asked again.
    space.apply(Intent::RunAction {
        id: "app.show-mail".into(),
    });
    let _ = click(&mut space, MISLEADING);
    assert!(space.question().is_some(), "the mail's link asks again");
}
