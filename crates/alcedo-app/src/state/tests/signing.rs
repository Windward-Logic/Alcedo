//! Signatures and snippets in the composer: which signature a new message,
//! a reply and a forward get, swapping it when the message moves to another
//! account, the "Include signature" switch, and inserting a snippet.

use alcedo_core::{AccountSignature, ComposeFormat, ComposeInline, Snippet, SnippetId, SyncEvent};
use uuid::Uuid;

use super::session::Session;
use super::*;
use crate::contract::{BodyFormat, ComposerChange, ComposerDto, RecipientField, ReplyMode};
use crate::mock::mock_compose_events;

const ADA: usize = 0;
const BEA: usize = 1;
const ADA_SIGNATURE: &str = "-- \nAlice\nSent from Alcedo";

fn composer(session: &Session) -> Option<ComposerDto> {
    session.state.snapshot(0, &base()).composer
}

fn open(session: &Session) -> ComposerDto {
    composer(session).expect("a composer")
}

fn account(session: &Session, index: usize) -> AccountId {
    session.state.accounts[index].id
}

/// The engine's start-up news: the demo's first account has a signature, the
/// second has none; three snippets.
fn session_that_has_heard_the_engine() -> Session {
    let mut session = Session::inbox();
    for event in mock_compose_events(&session.state.accounts) {
        session.state.apply_event(event, &base());
    }
    session
}

fn sign(session: &mut Session, index: usize, format: ComposeFormat, body: &str) {
    let account = account(session, index);
    session.state.apply_event(
        SyncEvent::SignaturesUpdated {
            account,
            signature: Some(AccountSignature {
                account_id: account,
                format,
                body: body.into(),
                inlines: Vec::new(),
            }),
        },
        &base(),
    );
}

fn compose(session: &mut Session) -> ComposerDto {
    session.apply(Intent::ComposeNew { to: None });
    open(session)
}

fn type_body(session: &mut Session, text: &str, format: BodyFormat) {
    let id = open(session).id;
    session.apply(Intent::ComposerBody {
        id,
        body: text.into(),
        format,
    });
}

fn move_to(session: &mut Session, index: usize) {
    let id = open(session).id;
    let account = account(session, index);
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::Account { account },
    });
}

fn picture(cid: &str) -> ComposeInline {
    ComposeInline {
        content_id: cid.into(),
        filename: format!("{cid}.png"),
        mime: "image/png".into(),
        bytes: vec![1, 2, 3],
    }
}

fn stored_pictures(out: &Outcome) -> usize {
    out.effects
        .iter()
        .map(|effect| match effect {
            Effect::StoreInlineImages { images } => images.len(),
            _ => 0,
        })
        .sum()
}

// A new message.

#[test]
fn a_new_message_gets_the_signature_of_its_account() {
    let mut session = session_that_has_heard_the_engine();
    assert_eq!(compose(&mut session).body, ADA_SIGNATURE);
}

#[test]
fn an_account_with_no_signature_gets_none() {
    let mut session = session_that_has_heard_the_engine();
    let other = ViewKey::Folder {
        id: session.state.folders[&account(&session, BEA)]
            .iter()
            .find(|folder| folder.special == SpecialUse::Inbox)
            .unwrap()
            .id,
    };
    session.apply(Intent::SelectView { view: other });
    session.answer();
    assert_eq!(compose(&mut session).body, "");
}

#[test]
fn a_signature_that_arrives_later_does_not_rewrite_a_message_being_written() {
    let mut session = Session::inbox();
    let before = compose(&mut session);
    for event in mock_compose_events(&session.state.accounts) {
        session.state.apply_event(event, &base());
    }
    assert_eq!(open(&session).body, before.body);
    assert_eq!(open(&session).body_revision, before.body_revision);
}

#[test]
fn a_new_html_message_gets_its_signature_in_a_block_of_its_own() {
    let mut session = Session::inbox();
    sign(&mut session, ADA, ComposeFormat::Html, "<p>Alice</p>");
    session.state.settings.compose_format = BodyFormat::Html;
    let message = compose(&mut session);
    assert!(
        message.body.contains("alcedo-signature"),
        "{}",
        message.body
    );
    assert!(message.body.contains("Alice"));
}

// Moving the message to another account.

#[test]
fn changing_account_swaps_the_signature_and_leaves_the_users_text() {
    let mut session = session_that_has_heard_the_engine();
    sign(&mut session, BEA, ComposeFormat::Plain, "Bea\nBea & Co");
    compose(&mut session);
    type_body(
        &mut session,
        &format!("Hello team,\nsee you at 5.\n{ADA_SIGNATURE}"),
        BodyFormat::Plain,
    );

    move_to(&mut session, BEA);
    assert_eq!(
        open(&session).body,
        "Hello team,\nsee you at 5.\n-- \nBea\nBea & Co"
    );

    move_to(&mut session, ADA);
    assert_eq!(
        open(&session).body,
        format!("Hello team,\nsee you at 5.\n{ADA_SIGNATURE}")
    );
}

#[test]
fn moving_to_an_account_with_no_signature_takes_the_old_one_out() {
    let mut session = session_that_has_heard_the_engine();
    compose(&mut session);
    type_body(
        &mut session,
        &format!("Hi\n{ADA_SIGNATURE}"),
        BodyFormat::Plain,
    );
    move_to(&mut session, BEA);
    assert_eq!(open(&session).body, "Hi");
}

#[test]
fn a_swap_asks_the_page_to_load_the_new_body() {
    let mut session = session_that_has_heard_the_engine();
    let before = compose(&mut session);
    move_to(&mut session, BEA);
    assert!(open(&session).body_revision > before.body_revision);
}

#[test]
fn typing_just_before_the_swap_is_kept_and_sent() {
    // The page sends the body, then the change of account, in that order.
    let mut session = session_that_has_heard_the_engine();
    let id = compose(&mut session).id;
    type_body(
        &mut session,
        &format!("Quick note\n{ADA_SIGNATURE}"),
        BodyFormat::Plain,
    );
    move_to(&mut session, BEA);
    let draft = crate::state::composing::draft_of(&session.state, id, true).unwrap();
    assert_eq!(draft.body_text, "Quick note");
    assert_eq!(draft.account_id, account(&session, BEA));
}

#[test]
fn an_html_swap_keeps_the_text_and_changes_the_block() {
    let mut session = Session::inbox();
    sign(&mut session, ADA, ComposeFormat::Html, "<p>Alice</p>");
    sign(&mut session, BEA, ComposeFormat::Html, "<p>Bea</p>");
    session.state.settings.compose_format = BodyFormat::Html;
    compose(&mut session);
    let written = format!("<p>Dear Sam</p>{}", open(&session).body);
    type_body(&mut session, &written, BodyFormat::Html);
    move_to(&mut session, BEA);
    let body = open(&session).body;
    assert!(body.starts_with("<p>Dear Sam</p>"), "{body}");
    assert!(body.contains("Bea") && !body.contains("Alice"), "{body}");
}

/// Phase 3 review finding 4: the page sends the HTML body typed just before
/// a folder click, then the click. Rust keeps those words and swaps the
/// signature for that folder's account.
#[test]
fn an_html_body_sent_just_before_a_folder_click_is_kept_with_the_new_signature() {
    let mut session = Session::inbox();
    sign(&mut session, ADA, ComposeFormat::Html, "<p>Alice</p>");
    sign(&mut session, BEA, ComposeFormat::Html, "<p>Bea</p>");
    session.state.settings.compose_format = BodyFormat::Html;
    compose(&mut session);
    let written = format!("<p>Dear Sam, the last words</p>{}", open(&session).body);
    type_body(&mut session, &written, BodyFormat::Html);

    let inbox = inbox_of(&MockFixture::standard(base()), BEA).id;
    session.apply(Intent::SelectView {
        view: ViewKey::Folder { id: inbox },
    });

    let after = open(&session);
    assert_eq!(after.account, account(&session, BEA));
    assert!(
        after.body.starts_with("<p>Dear Sam, the last words</p>"),
        "{}",
        after.body
    );
    assert!(
        after.body.contains("Bea") && !after.body.contains("Alice"),
        "{}",
        after.body
    );
}

#[test]
fn moving_a_message_to_a_format_that_converts_leaves_no_old_signature_behind() {
    // Plain text becomes HTML when the other account writes HTML: the old
    // signature must go before the text is converted, or it stays as text.
    let mut session = session_that_has_heard_the_engine();
    sign(&mut session, BEA, ComposeFormat::Html, "<p>Bea</p>");
    session.state.settings.compose_format_by_account =
        crate::compose_rules::encode_format_overrides(
            &[(account(&session, BEA), ComposeFormat::Html)]
                .into_iter()
                .collect(),
        );
    compose(&mut session);
    type_body(
        &mut session,
        &format!("Hi\n{ADA_SIGNATURE}"),
        BodyFormat::Plain,
    );
    move_to(&mut session, BEA);
    let body = open(&session).body;
    assert!(body.contains("Bea") && body.contains("Hi"), "{body}");
    assert!(
        !body.contains("Alice") && !body.contains("Sent from"),
        "{body}"
    );
}

#[test]
fn a_dash_line_the_user_wrote_is_kept_when_neither_account_has_a_signature() {
    let mut session = Session::inbox();
    compose(&mut session);
    type_body(&mut session, "Hi\n--\nbye", BodyFormat::Plain);
    move_to(&mut session, BEA);
    assert_eq!(open(&session).body, "Hi\n--\nbye");
}

#[test]
fn a_new_html_message_has_an_empty_line_to_type_in_above_its_signature() {
    let mut session = Session::inbox();
    sign(&mut session, ADA, ComposeFormat::Html, "<p>Alice</p>");
    session.state.settings.compose_format = BodyFormat::Html;
    let body = compose(&mut session).body;
    assert!(body.starts_with("<p style"), "{body}");
    assert!(body.contains("alcedo-signature"), "{body}");
}

#[test]
fn switching_the_format_keeps_the_signature_a_signature() {
    let mut session = session_that_has_heard_the_engine();
    let id = compose(&mut session).id;
    type_body(
        &mut session,
        &format!("Hello\n{ADA_SIGNATURE}"),
        BodyFormat::Plain,
    );
    session.apply(Intent::ComposerFormat {
        id,
        format: BodyFormat::Html,
        body: format!("Hello\n{ADA_SIGNATURE}"),
    });
    let html = open(&session).body;
    assert!(
        html.contains("alcedo-signature") && html.contains("Hello"),
        "{html}"
    );
    assert!(
        !html.contains("-- "),
        "the plain signature is not left as words: {html}"
    );
    // And the swap still finds it.
    move_to(&mut session, BEA);
    let moved = open(&session).body;
    assert!(
        moved.contains("Hello") && !moved.contains("Alice"),
        "{moved}"
    );
}

// The switch.

#[test]
fn switching_the_signature_off_and_on_changes_only_the_signature() {
    let mut session = session_that_has_heard_the_engine();
    let id = compose(&mut session).id;
    type_body(
        &mut session,
        &format!("Hello\n{ADA_SIGNATURE}"),
        BodyFormat::Plain,
    );

    session.apply(Intent::ComposerSignature { id, include: false });
    assert_eq!(open(&session).body, "Hello");
    assert!(!open(&session).include_signature);

    session.apply(Intent::ComposerSignature { id, include: true });
    assert_eq!(open(&session).body, format!("Hello\n{ADA_SIGNATURE}"));
    assert!(open(&session).include_signature);
}

#[test]
fn a_signature_switched_off_stays_off_when_the_account_changes() {
    let mut session = session_that_has_heard_the_engine();
    sign(&mut session, BEA, ComposeFormat::Plain, "Bea");
    let id = compose(&mut session).id;
    session.apply(Intent::ComposerSignature { id, include: false });
    move_to(&mut session, BEA);
    assert_eq!(open(&session).body, "");
}

// Something to lose.

#[test]
fn a_new_message_with_only_its_signature_is_discarded_without_a_question() {
    let mut session = session_that_has_heard_the_engine();
    let id = compose(&mut session).id;
    session.apply(Intent::Discard { id });
    assert!(session.question().is_none());
    assert!(composer(&session).is_none());
}

#[test]
fn text_written_above_the_signature_is_asked_about_on_discard() {
    let mut session = session_that_has_heard_the_engine();
    let id = compose(&mut session).id;
    type_body(
        &mut session,
        &format!("Don't lose me\n{ADA_SIGNATURE}"),
        BodyFormat::Plain,
    );
    session.apply(Intent::Discard { id });
    assert!(session.question().is_some());
}

#[test]
fn text_written_below_the_signature_is_asked_about_on_discard() {
    let mut session = session_that_has_heard_the_engine();
    let id = compose(&mut session).id;
    type_body(
        &mut session,
        &format!("{ADA_SIGNATURE}Don't lose me"),
        BodyFormat::Plain,
    );
    session.apply(Intent::Discard { id });
    assert!(session.question().is_some());
}

#[test]
fn text_written_below_an_html_signature_is_asked_about_on_discard() {
    let mut session = session_that_has_heard_the_engine();
    sign(&mut session, ADA, ComposeFormat::Html, "<p>Alice</p>");
    session.apply(Intent::ComposeNew { to: None });
    let id = open(&session).id;
    session.apply(Intent::ComposerFormat {
        id,
        format: BodyFormat::Html,
        body: String::new(),
    });
    let body = open(&session).body;
    type_body(
        &mut session,
        &format!("{body}<p>Below</p>"),
        BodyFormat::Html,
    );
    session.apply(Intent::Discard { id });
    assert!(session.question().is_some());
}

#[test]
fn text_written_below_the_signature_is_kept_in_a_local_save() {
    let mut session = session_that_has_heard_the_engine();
    let id = compose(&mut session).id;
    type_body(
        &mut session,
        &format!("{ADA_SIGNATURE}Below"),
        BodyFormat::Plain,
    );
    let out = session.state.autosave_local(id);
    assert!(
        out.effects
            .iter()
            .any(|effect| matches!(effect, Effect::SaveLocalDraft { .. })),
        "{:?}",
        out.effects
    );
}

#[test]
fn a_message_with_only_its_signature_is_not_saved() {
    let mut session = session_that_has_heard_the_engine();
    let id = compose(&mut session).id;
    assert!(
        session
            .state
            .autosave_local(id)
            .effects
            .iter()
            .all(|effect| !matches!(effect, Effect::SaveLocalDraft { .. }))
    );
}

#[test]
fn text_below_the_signature_is_lost_when_the_account_changes() {
    // Pinned: GNOME cuts everything from the signature line on when it swaps
    // signatures, and so does the shared rule. Text goes above the signature.
    let mut session = session_that_has_heard_the_engine();
    compose(&mut session);
    type_body(
        &mut session,
        &format!("{ADA_SIGNATURE}Below"),
        BodyFormat::Plain,
    );
    move_to(&mut session, BEA);
    assert!(!open(&session).body.contains("Below"));
}

#[test]
fn a_dash_line_the_user_wrote_is_cut_when_the_account_has_a_signature_to_swap() {
    // Pinned, as GNOME does it: a signature is found by its last "-- " line,
    // so a line the user wrote that looks the same is taken for it.
    let mut session = session_that_has_heard_the_engine();
    compose(&mut session);
    type_body(
        &mut session,
        &format!("Hi\n-- \nMy own sign-off\n{ADA_SIGNATURE}"),
        BodyFormat::Plain,
    );
    move_to(&mut session, BEA);
    move_to(&mut session, ADA);
    assert!(!open(&session).body.contains("My own sign-off"));
}

#[test]
fn words_below_an_html_signature_survive_a_format_switch() {
    let mut session = session_that_has_heard_the_engine();
    sign(&mut session, ADA, ComposeFormat::Html, "<p>Alice</p>");
    session.apply(Intent::ComposeNew { to: None });
    let id = open(&session).id;
    session.apply(Intent::ComposerFormat {
        id,
        format: BodyFormat::Html,
        body: String::new(),
    });
    let body = open(&session).body;
    type_body(
        &mut session,
        &format!("{body}<p>Below</p>"),
        BodyFormat::Html,
    );
    session.apply(Intent::ComposerFormat {
        id,
        format: BodyFormat::Plain,
        body: format!("{body}<p>Below</p>"),
    });
    assert!(
        open(&session).body.contains("Below"),
        "{}",
        open(&session).body
    );
}

// Replies and forwards.

fn answered(mode: Option<ReplyMode>) -> ComposerDto {
    let mut session = session_that_has_heard_the_engine();
    let id = session.row(0);
    session.apply(match mode {
        Some(mode) => Intent::Reply { id, mode },
        None => Intent::Forward { id },
    });
    open(&session)
}

#[test]
fn a_reply_gets_the_signature_above_the_quote() {
    let reply = answered(Some(ReplyMode::Sender));
    let at_signature = reply.body.find("Sent from Alcedo").expect("the signature");
    let at_quote = reply.body.find("wrote:").expect("the quote");
    assert!(at_signature < at_quote, "{}", reply.body);
    assert!(reply.include_signature);
}

#[test]
fn a_forward_gets_the_signature_above_the_forwarded_message() {
    let forward = answered(None);
    let at_signature = forward
        .body
        .find("Sent from Alcedo")
        .expect("the signature");
    let at_quote = forward.body.find("Forwarded message").expect("the header");
    assert!(at_signature < at_quote, "{}", forward.body);
}

#[test]
fn a_reply_that_moves_to_an_account_without_a_signature_loses_only_the_signature() {
    let mut session = session_that_has_heard_the_engine();
    let id = session.row(0);
    session.apply(Intent::Reply {
        id,
        mode: ReplyMode::Sender,
    });
    let before = open(&session).body;
    move_to(&mut session, BEA);
    let after = open(&session).body;
    assert!(!after.contains("Sent from Alcedo"), "{after}");
    assert!(after.contains("wrote:"), "{after}");
    assert_eq!(
        after,
        before.replace(
            "<div class=\"alcedo-signature\">Alice<br>Sent from Alcedo</div>",
            ""
        )
    );
}

#[test]
fn a_message_taken_back_after_a_send_keeps_its_body() {
    let mut session = session_that_has_heard_the_engine();
    session.state.settings.send_delay_seconds = 10;
    let id = compose(&mut session).id;
    session.apply(Intent::RecipientAdd {
        id,
        field: RecipientField::To,
        text: "pat@example.com".into(),
    });
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::Subject {
            value: "Lunch".into(),
        },
    });
    type_body(
        &mut session,
        &format!("Hello\n{ADA_SIGNATURE}"),
        BodyFormat::Plain,
    );
    // A new signature arrives while the message waits to go.
    sign(&mut session, ADA, ComposeFormat::Plain, "Somebody else");
    session.apply(Intent::Send { id });
    let toast = session
        .toasts()
        .into_iter()
        .find(|toast| toast.text.starts_with("Sending in"))
        .expect("a toast with Undo");
    session.apply(Intent::UndoToast { id: toast.id });
    assert_eq!(open(&session).body, format!("Hello\n{ADA_SIGNATURE}"));
}

// A hostile signature.

const HOSTILE: &str = "<p onclick=\"steal()\">Alice</p><script>steal()</script>\
    <img src=\"https://tracker.example/p.png\"><img src=\"data:image/png;base64,AAAA\">\
    <img src=\"cid:somebody-elses@x\" onerror=\"steal()\">\
    <a href=\"javascript:steal()\">link</a><iframe src=\"https://evil.example\"></iframe>";

fn nothing_active(body: &str) {
    let body = body.to_ascii_lowercase();
    for bad in [
        "<script",
        "onclick",
        "onerror",
        "tracker.example",
        "data:image",
        "javascript:",
        "<iframe",
        "somebody-elses",
    ] {
        assert!(!body.contains(bad), "kept {bad}: {body}");
    }
}

#[test]
fn a_hostile_signature_puts_nothing_active_into_a_new_message_a_reply_or_a_forward() {
    for format in ["plain", "html", "markdown"] {
        for kind in 0..3 {
            let mut session = Session::inbox();
            sign(&mut session, ADA, ComposeFormat::Html, HOSTILE);
            session.state.settings.compose_format = ComposeFormat::from_gsettings(format).into();
            let id = session.row(0);
            match kind {
                0 => {
                    session.apply(Intent::ComposeNew { to: None });
                }
                1 => {
                    session.apply(Intent::Reply {
                        id,
                        mode: ReplyMode::Sender,
                    });
                }
                _ => {
                    session.apply(Intent::Forward { id });
                }
            }
            let body = open(&session).body;
            nothing_active(&body);
            assert!(
                body.to_ascii_lowercase().contains("alice"),
                "{format} {kind}"
            );
        }
    }
}

#[test]
fn a_hostile_signature_cannot_pass_a_swap_either() {
    let mut session = Session::inbox();
    sign(&mut session, BEA, ComposeFormat::Markdown, HOSTILE);
    session.state.settings.compose_format = BodyFormat::Html;
    compose(&mut session);
    move_to(&mut session, BEA);
    nothing_active(&open(&session).body);
}

// Signature pictures.

fn with_a_picture_signature(session: &mut Session, index: usize, cids: &[&str]) {
    let account = account(session, index);
    let imgs: String = cids
        .iter()
        .map(|cid| format!("<img src=\"cid:{cid}\">"))
        .collect();
    session.state.apply_event(
        SyncEvent::SignaturesUpdated {
            account,
            signature: Some(AccountSignature {
                account_id: account,
                format: ComposeFormat::Html,
                body: format!("<p>Alice</p>{imgs}"),
                inlines: cids.iter().map(|cid| picture(cid)).collect(),
            }),
        },
        &base(),
    );
}

#[test]
fn the_signatures_pictures_go_with_the_message_and_with_the_signature() {
    let mut session = Session::inbox();
    with_a_picture_signature(&mut session, ADA, &["logo@x"]);
    session.state.settings.compose_format = BodyFormat::Html;
    let out = session.apply(Intent::ComposeNew { to: None });
    let id = open(&session).id;
    assert_eq!(stored_pictures(&out), 1, "the editor can show it");
    let draft = crate::state::composing::draft_of(&session.state, id, true).unwrap();
    assert_eq!(draft.inlines.len(), 1);
    assert!(draft.body_text.contains("cid:logo@x"));

    session.apply(Intent::ComposerSignature { id, include: false });
    let draft = crate::state::composing::draft_of(&session.state, id, true).unwrap();
    assert!(
        draft.inlines.is_empty(),
        "a picture with no signature is not sent"
    );
    assert!(!draft.body_text.contains("logo@x"));

    session.apply(Intent::ComposerSignature { id, include: true });
    let draft = crate::state::composing::draft_of(&session.state, id, true).unwrap();
    assert_eq!(draft.inlines.len(), 1);
}

#[test]
fn moving_to_another_account_lets_go_of_the_old_signatures_pictures() {
    let mut session = Session::inbox();
    with_a_picture_signature(&mut session, ADA, &["logo@x"]);
    session.state.settings.compose_format = BodyFormat::Html;
    let id = compose(&mut session).id;
    move_to(&mut session, BEA);
    let draft = crate::state::composing::draft_of(&session.state, id, true).unwrap();
    assert!(draft.inlines.is_empty());
    assert!(!draft.body_text.contains("logo@x"));
}

#[test]
fn a_reply_carries_the_signatures_pictures() {
    let mut session = Session::inbox();
    with_a_picture_signature(&mut session, ADA, &["logo@x"]);
    let id = session.row(0);
    let out = session.apply(Intent::Reply {
        id,
        mode: ReplyMode::Sender,
    });
    let composer_id = open(&session).id;
    assert_eq!(stored_pictures(&out), 1);
    let draft = crate::state::composing::draft_of(&session.state, composer_id, true).unwrap();
    assert_eq!(draft.inlines.len(), 1);
}

#[test]
fn pictures_beyond_the_ten_a_message_may_hold_are_left_out_with_a_toast() {
    let mut session = Session::inbox();
    let cids: Vec<String> = (0..11).map(|n| format!("p{n:02}@x")).collect();
    let names: Vec<&str> = cids.iter().map(String::as_str).collect();
    with_a_picture_signature(&mut session, ADA, &names);
    session.state.settings.compose_format = BodyFormat::Html;
    let id = compose(&mut session).id;
    let draft = crate::state::composing::draft_of(&session.state, id, true).unwrap();
    assert_eq!(draft.inlines.len(), 10);
    assert!(!draft.body_text.contains("p10@x"));
    assert!(session.toast_texts().contains(
        &"Signature images were left out because this message already has 10 images.".to_string()
    ));
}

// Snippets.

fn snippet(position: i32, name: &str, format: ComposeFormat, body: &str) -> Snippet {
    Snippet {
        id: SnippetId(Uuid::new_v5(&Uuid::NAMESPACE_OID, name.as_bytes())),
        name: name.into(),
        format,
        body: body.into(),
        position,
    }
}

fn hear_snippets(session: &mut Session, snippets: Vec<Snippet>) {
    session
        .state
        .apply_event(SyncEvent::SnippetsUpdated { snippets }, &base());
}

#[test]
fn the_menu_lists_the_snippets_by_position_and_offers_search_from_the_sixth() {
    let mut session = Session::inbox();
    compose(&mut session);
    hear_snippets(
        &mut session,
        vec![
            snippet(1, "Second", ComposeFormat::Plain, "b"),
            snippet(0, "First", ComposeFormat::Plain, "a"),
        ],
    );
    let message = open(&session);
    let names: Vec<_> = message.snippets.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["First", "Second"]);
    assert!(!message.offers_snippet_search);

    let many = (0..6)
        .map(|n| snippet(n, &format!("S{n}"), ComposeFormat::Plain, ""))
        .collect();
    hear_snippets(&mut session, many);
    assert!(open(&session).offers_snippet_search);
}

#[test]
fn a_snippet_goes_to_the_page_with_its_placeholders_filled_from_the_first_recipient() {
    let mut session = session_that_has_heard_the_engine();
    let (contacts, groups) = crate::mock::mock_contacts(base().to_utc());
    session
        .state
        .apply_event(SyncEvent::ContactsChanged { contacts, groups }, &base());
    hear_snippets(
        &mut session,
        vec![snippet(
            0,
            "Hello",
            ComposeFormat::Plain,
            "Hi {{first_name}}, ({{email}})",
        )],
    );
    let id = compose(&mut session).id;
    let sam = session.state.contacts.first().expect("a contact").clone();
    session.apply(Intent::RecipientAdd {
        id,
        field: RecipientField::To,
        text: sam.email.clone(),
    });
    let before = open(&session);
    session.apply(Intent::InsertSnippet {
        id,
        snippet: open(&session).snippets[0].id,
    });
    let after = open(&session);
    let first = sam.display_name.split_whitespace().next().unwrap();
    assert_eq!(after.snippet_text, format!("Hi {first}, ({})", sam.email));
    assert_eq!(after.snippet_request, before.snippet_request + 1);
    assert_eq!(
        after.body, before.body,
        "the page puts it in; Rust hears of it as typing"
    );
}

#[test]
fn a_snippet_in_an_html_message_arrives_as_safe_html() {
    let mut session = Session::inbox();
    hear_snippets(
        &mut session,
        vec![
            snippet(0, "Plain", ComposeFormat::Plain, "1 < 2"),
            snippet(
                1,
                "Rich",
                ComposeFormat::Html,
                "<p onclick=\"x()\">Hi</p><script>x()</script>",
            ),
        ],
    );
    session.state.settings.compose_format = BodyFormat::Html;
    let id = compose(&mut session).id;
    let menu = open(&session).snippets;
    session.apply(Intent::InsertSnippet {
        id,
        snippet: menu[0].id,
    });
    assert!(open(&session).snippet_text.contains("&lt;"));
    session.apply(Intent::InsertSnippet {
        id,
        snippet: menu[1].id,
    });
    let text = open(&session).snippet_text.to_ascii_lowercase();
    assert!(text.contains("hi") && !text.contains("onclick") && !text.contains("<script"));
}

#[test]
fn a_snippet_that_is_not_known_is_refused() {
    let mut session = Session::inbox();
    let id = compose(&mut session).id;
    let unknown = SnippetId(Uuid::new_v4());
    let result = session.state.apply_intent(
        Intent::InsertSnippet {
            id,
            snippet: unknown,
        },
        &base(),
    );
    assert_eq!(result.unwrap_err(), IntentError::UnknownSnippet);
}

#[test]
fn a_snippet_for_a_message_that_is_not_open_is_refused() {
    let mut session = session_that_has_heard_the_engine();
    let result = session.state.apply_intent(
        Intent::InsertSnippet {
            id: 99,
            snippet: SnippetId(Uuid::nil()),
        },
        &base(),
    );
    assert!(result.is_err());
}
