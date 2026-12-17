//! An extension's documents: what the rules give becomes a stored document,
//! served at an address the page is told, and nothing else.

use std::sync::{Arc, Mutex};

use serde_json::json;

use super::session::Session;
use super::*;
use crate::extension_rules::{
    DOCUMENT_MAX_BYTES, ExtDocument, ExtOutcome, ExtensionRefusal, ExtensionRules,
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
