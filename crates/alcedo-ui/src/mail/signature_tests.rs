//! The signature from account settings is cleaned before it goes into a new
//! message, a reply, a forward, or back in with Include signature: the same
//! rule as the desktop app (`alcedo_app::signature_rules`).

use super::account_move_tests::Harness;
use super::compose::new_message_draft;
use super::reply::{build_forward_draft, build_reply_draft};
use super::test_support::envelope;
use super::*;

use alcedo_core::ComposeInline;

use crate::test_helpers::gtk_test_run;

/// Markup a signature must not bring into a message: script, handlers, remote
/// and data pictures, a `cid:` picture that is not its own, a script link and
/// a frame.
const UNSAFE: [&str; 8] = [
    "<script",
    "onclick",
    "onerror",
    "tracker.example",
    "data:image",
    "javascript:",
    "<iframe",
    "somebody-elses",
];

fn hostile_signature(account_id: AccountId) -> AccountSignature {
    AccountSignature {
        account_id,
        format: ComposeFormat::Html,
        body: "<p onclick=\"steal()\">Alice</p>\
               <script>alert(1)</script>\
               <img src=\"https://tracker.example/p.png\">\
               <img src=\"data:image/png;base64,AAAA\">\
               <img src=\"cid:somebody-elses@x\" onerror=\"steal()\">\
               <img src=\"cid:logo@x\">\
               <a href=\"javascript:steal()\">link</a>\
               <iframe src=\"https://evil.example\"></iframe>"
            .into(),
        inlines: vec![ComposeInline {
            content_id: "logo@x".into(),
            filename: "logo.png".into(),
            mime: "image/png".into(),
            bytes: vec![1],
        }],
    }
}

fn assert_clean(what: &str, body: &str) {
    let lower = body.to_ascii_lowercase();
    for bad in UNSAFE {
        assert!(!lower.contains(bad), "{what} kept {bad}: {body}");
    }
    assert!(lower.contains("alice"), "{what} lost the signature: {body}");
}

fn account() -> AccountId {
    AccountId(Uuid::from_u128(1))
}

#[test]
fn a_new_html_message_gets_a_clean_signature() {
    let signature = hostile_signature(account());
    let draft = new_message_draft(account(), Vec::new(), ComposeFormat::Html, Some(&signature));
    assert_clean("a new message", &draft.body_text);
    assert!(
        draft.body_text.contains("cid:logo@x"),
        "{}",
        draft.body_text
    );
    let held: Vec<&str> = draft
        .inlines
        .iter()
        .map(|inline| inline.content_id.as_str())
        .collect();
    assert_eq!(held, ["logo@x"]);
}

#[test]
fn a_reply_and_a_forward_get_a_clean_signature() {
    let signature = hostile_signature(account());
    let original = envelope("bob@example.com", &["me@example.com"], &[]);
    let reply = build_reply_draft(
        &original,
        "<p>Hello</p>",
        account(),
        vec!["bob@example.com".into()],
        Vec::new(),
        None,
        None,
        None,
        ComposeFormat::Html,
        Some(&signature),
    );
    assert_clean("a reply", &reply.body_text);
    let forward = build_forward_draft(
        &original,
        "<p>Hello</p>",
        account(),
        ComposeFormat::Html,
        Some(&signature),
    );
    assert_clean("a forward", &forward.body_text);
}

/// Include signature puts the signature back through the same cleaning. The
/// editor's own cleaning keeps any `cid:` picture, so a picture the signature
/// does not own got through it.
///
/// The toggle's handler is called directly and the body read at once, with no
/// turn of the main loop between: the live HTML editor posts its own copy of
/// the body back when it gets one, which would race the check.
#[test]
fn include_signature_puts_back_a_clean_signature() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        let account_id = harness
            .mail
            .model()
            .compose_account()
            .expect("a demo account")
            .id;
        // As `SignaturesUpdated` keeps it; that handler also refreshes the
        // preferences screen, which the harness does not build.
        harness
            .mail
            .state()
            .get_mut()
            .model
            .signatures
            .insert(account_id, hostile_signature(account_id));
        harness.send(MailMsg::Compose);

        let model = harness.mail.model();
        let composer = &model.composer;
        // The test's text must never reach the user's own drafts folder.
        composer.suspend_autosave();
        composer.toolbar.apply_body(
            &composer.body_view,
            &composer.body_frame,
            ComposeFormat::Html,
            "<p>Hi</p>",
            false,
        );
        model.reapply_composer_signature(composer, true);

        let body = composer.toolbar.body_text_for_send(&composer.body_view);
        assert_clean("Include signature", &body);
        assert!(body.contains("Hi"), "the user's words stay: {body}");
    });
}
