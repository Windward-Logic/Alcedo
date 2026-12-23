//! What the engine does when the server refuses a `UID SEARCH` (`NO`/`BAD`):
//! an unknown answer must never read as "the messages are gone". Each test
//! drives the real worker code against a scripted loopback IMAP server.

use super::delete::{DeletePlan, apply_folder_uid_deletes_with_plan};
use super::drafts::draft_uid_confirmed_absent;
use super::mailbox_sync::purge_if_needed;
use super::sent_copy::ensure_sent_copy;
use super::test_support::{CopyFixture, folder_named};
use super::*;
use alcedo_imap::scripted_server::{CommandLog, Reply, scripted_client_with};

/// Outlook answers every command this way while its back end is down.
const OUTLOOK_DOWN: &str = "BAD User is authenticated but not connected.";

fn select_answer(exists: u32) -> Reply {
    Reply::Answer {
        untagged: vec![
            format!("{exists} EXISTS"),
            "OK [UIDVALIDITY 1] UIDs valid".to_string(),
            "OK [UIDNEXT 9] Predicted next UID".to_string(),
        ],
        tagged: "OK [READ-WRITE] Select completed".to_string(),
    }
}

async fn state_with(script: Vec<(&'static str, Reply)>) -> (WorkerImapState, CommandLog) {
    let (client, log) = scripted_client_with(Default::default(), script).await;
    let state = WorkerImapState {
        client: Some(client),
        inbox: test_support::folder_with(Some(1), None),
        recent_draft_append: None,
        unresolved_draft_append: None,
        closed_compose_sessions: Vec::new(),
        pending_sent: Vec::new(),
        watched: WatchedFolders::default(),
        search_import_generation: Arc::new(AtomicU64::new(0)),
        mark_trash_read: Arc::new(AtomicBool::new(true)),
        last_io: SystemTime::now(),
    };
    (state, log)
}

async fn folder(fixture: &CopyFixture, id: FolderId) -> Folder {
    fixture
        .store
        .get_folder(id)
        .await
        .expect("get folder")
        .expect("folder")
}

#[tokio::test]
async fn a_refused_live_search_hides_no_local_message() {
    let fixture = CopyFixture::new().await;
    let all_mail = folder(&fixture, fixture.all_mail).await;
    let (mut state, _) = state_with(vec![("UID SEARCH", Reply::Tagged(OUTLOOK_DOWN.into()))]).await;
    let (events, _rx) = flume::unbounded();
    // The server has more mail than the local list, so the sync reconciles.
    let selected = SelectedMailbox {
        uidvalidity: Some(1),
        uidnext: Some(9),
        highest_modseq: None,
        exists: 5,
    };

    let result = purge_if_needed(
        state.client_mut(),
        &all_mail,
        &selected,
        &fixture.store,
        &events,
    )
    .await;

    assert!(result.is_ok(), "{result:?}");
    let live = fixture.store.folder_live_count(fixture.all_mail).await;
    assert_eq!(live.expect("count"), 2, "local rows hidden");
}

#[tokio::test]
async fn a_delete_the_server_ignored_and_whose_check_was_refused_is_not_done() {
    // Every command answered BAD: async-imap reads a refused STORE or EXPUNGE
    // as done too, so only the check after the delete can see the truth.
    let fixture = CopyFixture::new().await;
    let all_mail = folder(&fixture, fixture.all_mail).await;
    let folders = fixture
        .store
        .list_folders(fixture.account.id)
        .await
        .expect("folders");
    let (mut state, _) = state_with(vec![
        ("SELECT", select_answer(2)),
        ("UID SEARCH", Reply::Tagged(OUTLOOK_DOWN.into())),
    ])
    .await;
    let (events, _rx) = flume::unbounded();

    let result = apply_folder_uid_deletes_with_plan(
        &mut state,
        &fixture.account,
        &all_mail,
        fixture.all_mail,
        vec![7, 8],
        DeletePlan::RemoveFromMailbox,
        &folders,
        &fixture.store,
        &events,
    )
    .await;

    assert!(result.is_err(), "delete reported done: {result:?}");
    let live = fixture.store.folder_live_count(fixture.all_mail).await;
    assert_eq!(live.expect("count"), 2, "local rows hidden");
}

#[tokio::test]
async fn a_refused_search_does_not_confirm_a_draft_gone() {
    let fixture = CopyFixture::new().await;
    let inbox = folder(&fixture, fixture.inbox).await;
    let stored = fixture
        .store
        .get_message(fixture.original)
        .await
        .expect("load")
        .expect("row");
    let (mut state, _) = state_with(vec![("UID SEARCH", Reply::Tagged(OUTLOOK_DOWN.into()))]).await;

    let absent = draft_uid_confirmed_absent(&mut state, &stored, &inbox, stored.uid).await;

    // `true` hides the local draft; an unknown answer must not.
    assert!(
        !matches!(absent, Ok(true)),
        "draft confirmed gone: {absent:?}"
    );
}

#[tokio::test]
async fn a_refused_duplicate_check_still_files_the_sent_copy() {
    // Before the search could fail, a refusal read as "not filed yet" and the
    // copy was appended; a refusal must not now lose the Sent copy.
    let sent = folder_named(5, SpecialUse::Sent, "Sent", true);
    let (mut state, log) = state_with(vec![
        ("SELECT", select_answer(0)),
        (
            "UID SEARCH",
            Reply::Tagged("NO [SERVERBUG] Search failed".into()),
        ),
        (
            "APPEND",
            Reply::Tagged("OK [APPENDUID 1 12] Append completed".into()),
        ),
    ])
    .await;

    let uid = ensure_sent_copy(&mut state, &sent, b"Subject: x\r\n\r\nbody\r\n", "<a@b.c>").await;

    assert_eq!(uid.expect("filed"), Some(12));
    assert!(log.has_command("APPEND"), "{:?}", log.commands());
}

#[tokio::test]
async fn a_failed_move_whose_check_was_refused_leaves_the_messages_listed() {
    let fixture = CopyFixture::new().await;
    let all_mail = folder(&fixture, fixture.all_mail).await;
    let inbox = folder(&fixture, fixture.inbox).await;
    let (mut state, _) = state_with(vec![
        ("SELECT", select_answer(2)),
        (
            "UID COPY",
            Reply::Tagged("NO [OVERQUOTA] Quota exceeded".into()),
        ),
        ("UID SEARCH", Reply::Tagged(OUTLOOK_DOWN.into())),
    ])
    .await;
    let (events, _rx) = flume::unbounded();

    let result = super::moves::apply_folder_uid_moves(
        &mut state,
        &fixture.account,
        &all_mail,
        fixture.all_mail,
        vec![7, 8],
        &inbox,
        "INBOX",
        None,
        &fixture.store,
        &events,
    )
    .await;

    assert!(result.is_err(), "move reported done: {result:?}");
    let live = fixture.store.folder_live_count(fixture.all_mail).await;
    assert_eq!(live.expect("count"), 2, "local rows hidden from the source");
}

#[tokio::test]
async fn a_refused_check_after_a_draft_append_keeps_the_older_copy_and_the_save() {
    // The new copy is on the server already; an error here would fail the
    // save and lose its UID, and `true` would delete the older copy on a guess.
    let (mut state, _) = state_with(vec![("UID SEARCH", Reply::Tagged(OUTLOOK_DOWN.into()))]).await;

    let present = super::drafts::replaced_copy_is_known_present(&mut state, 41).await;

    assert!(matches!(present, Ok(false)), "{present:?}");
}

#[tokio::test]
async fn a_lost_connection_after_a_draft_append_still_stops_the_save() {
    let (mut state, _) = state_with(vec![("UID SEARCH", Reply::Close)]).await;

    let present = super::drafts::replaced_copy_is_known_present(&mut state, 41).await;

    let err = present.expect_err("a lost connection is not a missing copy");
    assert!(session::is_recoverable_disconnect(&err), "{err}");
}

#[tokio::test]
async fn an_older_draft_copy_the_server_still_has_is_found() {
    let (mut state, _) = state_with(vec![(
        "UID SEARCH",
        Reply::answer(&["SEARCH 41"], "OK SEARCH completed"),
    )])
    .await;

    let present = super::drafts::replaced_copy_is_known_present(&mut state, 41).await;

    assert!(matches!(present, Ok(true)), "{present:?}");
}
