//! Questions over the main window: a second one waits for the first
//! (Phase 3 review finding 5).

use alcedo_core::ComposeDraft;

use super::session::Session;
use super::*;
use crate::compose_draft_store::RecoveredDraft;

const MISLEADING: &str = "https://evil.example/in";

/// The demo inbox with its first mail open, showing a link whose text names
/// another address than the one it opens.
fn session_with_a_misleading_link() -> Session {
    let mut session = Session::inbox();
    let open = session.state.open_id().expect("a mail is open");
    let html = format!(r#"<p><a href="{MISLEADING}">bank.example</a></p>"#);
    session.state.apply_event(body_ready(open, &html), &base());
    session
}

/// A draft a crash left, of the first account.
fn a_saved_draft(session: &Session) -> RecoveredDraft {
    let mut draft: ComposeDraft = serde_json::from_value(serde_json::json!({
        "account_id": "00000000-0000-0000-0000-000000000001",
        "to": ["sam@client.org"], "cc": [], "bcc": [], "subject": "Plan",
        "body_text": "Hello Sam", "request_mdn": false, "tracking_pixel_url": null
    }))
    .expect("a draft");
    draft.account_id = session.state.accounts[0].id;
    RecoveredDraft::without_file(draft, Vec::new())
}

fn click_the_misleading_link(session: &mut Session) {
    session.apply(Intent::OpenLink {
        url: MISLEADING.into(),
    });
}

fn title(session: &Session) -> String {
    session.question().expect("a question").title
}

#[test]
fn a_links_question_waits_for_the_restore_question() {
    let mut session = session_with_a_misleading_link();
    session
        .state
        .recovered_drafts(vec![a_saved_draft(&session)]);
    assert_eq!(title(&session), "Restore unsent message?");

    click_the_misleading_link(&mut session);

    assert_eq!(
        title(&session),
        "Restore unsent message?",
        "the restore question stays on screen"
    );
    // Escape: decide at the next start.
    session.reply(false);
    assert_eq!(title(&session), "Open This Link?", "then the link is asked");
    session.reply(false);
    assert!(session.question().is_none());
}

#[test]
fn the_waiting_question_is_answered_as_itself() {
    let mut session = session_with_a_misleading_link();
    session
        .state
        .recovered_drafts(vec![a_saved_draft(&session)]);
    click_the_misleading_link(&mut session);
    session.reply(false);

    let out = session.reply(true);

    assert!(
        out.effects.iter().any(|effect| matches!(
            effect,
            Effect::OpenExternal { url } if url == MISLEADING
        )),
        "{:?}",
        out.effects
    );
}

#[test]
fn a_link_clicked_again_is_asked_about_once() {
    let mut session = session_with_a_misleading_link();
    click_the_misleading_link(&mut session);
    click_the_misleading_link(&mut session);

    session.reply(false);

    assert!(session.question().is_none(), "{:?}", session.question());
}

#[test]
fn a_question_about_a_folder_that_is_gone_holds_up_no_other() {
    let mut session = session_with_a_misleading_link();
    let account = session.state.accounts[0].id;
    let mut folders = session.state.account_folders(account).to_vec();
    let doomed = folders.pop().expect("a folder");
    session.apply(Intent::EmptyFolder { folder: doomed.id });

    session
        .state
        .apply_event(SyncEvent::FoldersUpdated { account, folders }, &base());
    session
        .state
        .recovered_drafts(vec![a_saved_draft(&session)]);

    assert_eq!(title(&session), "Restore unsent message?");
}

#[test]
fn a_question_waiting_behind_one_about_a_folder_that_went_is_shown() {
    let mut session = session_with_a_misleading_link();
    let account = session.state.accounts[0].id;
    let mut folders = session.state.account_folders(account).to_vec();
    let doomed = folders.pop().expect("a folder");
    session.apply(Intent::EmptyFolder { folder: doomed.id });
    click_the_misleading_link(&mut session);
    assert_ne!(title(&session), "Open This Link?");

    let out = session
        .state
        .apply_event(SyncEvent::FoldersUpdated { account, folders }, &base());

    assert_eq!(title(&session), "Open This Link?");
    assert!(
        out.patches.iter().any(|patch| matches!(
            patch,
            PatchKind::Confirm { confirm: Some(confirm) } if confirm.title == "Open This Link?"
        )),
        "the page is told"
    );
}
