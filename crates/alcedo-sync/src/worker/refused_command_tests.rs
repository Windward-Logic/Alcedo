//! What the engine does when the server refuses a `FETCH`, `STORE`,
//! `EXPUNGE` or `LIST` (`NO`/`BAD`): an unknown answer must never read as
//! "nothing changed", "done" or "no such folder". Each test drives the real
//! worker code against a scripted loopback IMAP server.

use super::mailbox_sync::{UnchangedEmit, sync_mailbox};
use super::test_support::CopyFixture;
use super::*;
use alcedo_imap::ImapServerCaps;
use alcedo_imap::scripted_server::{CommandLog, Reply, scripted_client_with};

/// Outlook answers every command this way while its back end is down.
const OUTLOOK_DOWN: &str = "BAD User is authenticated but not connected.";

pub(super) async fn state_with(
    capabilities: ImapServerCaps,
    script: Vec<(&'static str, Reply)>,
) -> (WorkerImapState, CommandLog) {
    let (client, log) = scripted_client_with(capabilities, script).await;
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

pub(super) async fn folder(fixture: &CopyFixture, id: FolderId) -> Folder {
    fixture
        .store
        .get_folder(id)
        .await
        .expect("get folder")
        .expect("folder")
}

/// Store what the last sync of `id` saw: two messages, UIDNEXT 9, and
/// `highest_modseq`.
async fn record_last_sync(fixture: &CopyFixture, id: FolderId, highest_modseq: Option<u64>) {
    let synced = Folder {
        uidnext: Some(9),
        highest_modseq,
        total: 2,
        ..folder(fixture, id).await
    };
    fixture
        .store
        .replace_folders_with_mode(
            fixture.account.id,
            &[synced],
            Some(alcedo_store::FolderReplaceMode::SelectRefresh),
        )
        .await
        .expect("record the last sync");
}

const CONDSTORE: ImapServerCaps = ImapServerCaps {
    idle: false,
    unselect: false,
    condstore: true,
    supports_move: false,
    uidplus: false,
    gmail_ext: false,
};

#[tokio::test]
async fn a_refused_changes_fetch_leaves_the_folder_state_for_the_next_sync() {
    // Another device read a message: HIGHESTMODSEQ moved from 5 to 9. The
    // FETCH that would say what changed is refused.
    let fixture = CopyFixture::new().await;
    record_last_sync(&fixture, fixture.all_mail, Some(5)).await;
    let all_mail = folder(&fixture, fixture.all_mail).await;
    let (mut state, _) = state_with(
        CONDSTORE,
        vec![
            (
                "SELECT",
                Reply::answer(
                    &[
                        "2 EXISTS",
                        "OK [UIDVALIDITY 1] UIDs valid",
                        "OK [UIDNEXT 9] Predicted next UID",
                        "OK [HIGHESTMODSEQ 9] Highest",
                    ],
                    "OK [READ-WRITE] Select completed",
                ),
            ),
            ("UID FETCH", Reply::Tagged(OUTLOOK_DOWN.into())),
            ("UID SEARCH", Reply::answer(&["SEARCH 7 8"], "OK done")),
        ],
    )
    .await;
    let (events, _rx) = flume::unbounded();

    let result = sync_mailbox(
        &mut state,
        &fixture.account,
        &all_mail,
        &fixture.store,
        &events,
        UnchangedEmit::Skip,
    )
    .await;

    // Recording modseq 9 would tell the next sync that nothing changed up to
    // 9: the read state from the other device would never arrive.
    let after = folder(&fixture, fixture.all_mail).await;
    assert_eq!(
        after.highest_modseq,
        Some(5),
        "sync result {:?}",
        result.err()
    );
    assert!(
        result.is_err(),
        "an unknown change set is not \"nothing changed\""
    );
}

#[tokio::test]
async fn a_refused_date_fetch_after_a_draft_append_keeps_the_save() {
    // The new copy is on the server already; an error here would fail the
    // save before the composer learns the new UID, so it would append again.
    let (mut state, _) = state_with(
        ImapServerCaps::default(),
        vec![("UID FETCH", Reply::Tagged(OUTLOOK_DOWN.into()))],
    )
    .await;

    let date = super::drafts::appended_copy_internaldate(&mut state, 41).await;

    assert!(matches!(date, Ok(None)), "{date:?}");
}

#[tokio::test]
async fn a_lost_connection_before_the_date_of_a_draft_append_still_stops_the_save() {
    let (mut state, _) =
        state_with(ImapServerCaps::default(), vec![("UID FETCH", Reply::Close)]).await;

    let date = super::drafts::appended_copy_internaldate(&mut state, 41).await;

    let err = date.expect_err("a lost connection is not an unknown date");
    assert!(session::is_recoverable_disconnect(&err), "{err}");
}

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

/// A Trash folder holding two messages (UIDs 3 and 4).
async fn add_trash(fixture: &CopyFixture) -> FolderId {
    let trash = Folder {
        account_id: fixture.account.id,
        uidvalidity: Some(1),
        ..test_support::folder_named(0, SpecialUse::Trash, "Trash", true)
    };
    let stored = fixture
        .store
        .replace_folders_with_mode(
            fixture.account.id,
            &[trash],
            Some(alcedo_store::FolderReplaceMode::SelectRefresh),
        )
        .await
        .expect("trash");
    let id = stored[0].id;
    let envelopes = [
        test_support::copy_envelope(&fixture.account, id, 3, 0),
        test_support::copy_envelope(&fixture.account, id, 4, 0),
    ];
    fixture
        .store
        .upsert_envelopes(&envelopes, None)
        .await
        .expect("trash mail");
    id
}

async fn live_count(fixture: &CopyFixture, id: FolderId) -> u32 {
    fixture
        .store
        .folder_live_count(id)
        .await
        .expect("live count")
}

#[tokio::test]
async fn a_refused_read_mark_is_not_shown_done() {
    // A shared folder the user may read but not change.
    let fixture = CopyFixture::new().await;
    let (mut state, _) = state_with(
        ImapServerCaps::default(),
        vec![
            ("SELECT", select_answer(2)),
            (
                "UID STORE",
                Reply::Tagged("NO [NOPERM] Permission denied".into()),
            ),
            (
                "UID FETCH",
                Reply::answer(&["2 FETCH (UID 8 FLAGS ())"], "OK done"),
            ),
        ],
    )
    .await;
    let (events, _rx) = flume::unbounded();

    let result = super::flags::set_flag(
        &mut state,
        &fixture.account,
        fixture.lookalike,
        Some(true),
        None,
        &fixture.store,
        &events,
    )
    .await;

    assert!(result.is_err(), "read mark reported done");
    assert!(!fixture.is_seen(fixture.lookalike).await, "shown read");
}

#[tokio::test]
async fn a_refused_read_mark_whose_check_is_refused_too_hides_nothing() {
    // Outlook with its back end down refuses the STORE and the FETCH that
    // checks the message; an unknown answer is not "the message is gone".
    let fixture = CopyFixture::new().await;
    let (mut state, _) = state_with(
        ImapServerCaps::default(),
        vec![
            ("SELECT", select_answer(2)),
            ("UID STORE", Reply::Tagged(OUTLOOK_DOWN.into())),
            ("UID FETCH", Reply::Tagged(OUTLOOK_DOWN.into())),
        ],
    )
    .await;
    let (events, _rx) = flume::unbounded();

    let result = super::flags::set_flag(
        &mut state,
        &fixture.account,
        fixture.lookalike,
        Some(true),
        None,
        &fixture.store,
        &events,
    )
    .await;

    assert!(result.is_err(), "read mark reported done");
    assert_eq!(
        live_count(&fixture, fixture.all_mail).await,
        2,
        "row hidden"
    );
}

#[tokio::test]
async fn a_refused_mark_folder_read_is_not_shown_done() {
    let fixture = CopyFixture::new().await;
    let (mut state, _) = state_with(
        ImapServerCaps::default(),
        vec![
            ("SELECT", select_answer(2)),
            ("UID STORE", Reply::Tagged(OUTLOOK_DOWN.into())),
        ],
    )
    .await;
    let (events, _rx) = flume::unbounded();

    let result = super::flags::mark_folder_read(
        &mut state,
        &fixture.account,
        fixture.all_mail,
        &fixture.store,
        &events,
    )
    .await;

    assert!(result.is_err(), "mark folder read reported done");
    assert!(!fixture.is_seen(fixture.copy).await, "shown read");
}

#[tokio::test]
async fn a_delete_whose_deleted_flag_was_refused_leaves_the_message_listed() {
    // No Trash folder: the delete removes the message from the mailbox.
    let fixture = CopyFixture::new().await;
    let (mut state, log) = state_with(
        ImapServerCaps::default(),
        vec![
            ("SELECT", select_answer(2)),
            (
                "UID STORE",
                Reply::Tagged("NO [NOPERM] Permission denied".into()),
            ),
            ("UID SEARCH", Reply::answer(&["SEARCH"], "OK done")),
            ("EXPUNGE", Reply::Tagged("OK Expunge completed".into())),
        ],
    )
    .await;
    let (events, _rx) = flume::unbounded();

    let result = super::delete::delete_message(
        &mut state,
        &fixture.account,
        fixture.lookalike,
        &fixture.store,
        &events,
    )
    .await;

    assert!(
        result.is_err(),
        "delete reported done: {:?}",
        log.commands()
    );
    assert_eq!(
        live_count(&fixture, fixture.all_mail).await,
        2,
        "row hidden"
    );
}

#[tokio::test]
async fn a_draft_batch_delete_whose_deleted_flag_was_refused_leaves_the_drafts_listed() {
    let fixture = CopyFixture::new().await;
    let drafts = folder(&fixture, fixture.all_mail).await;
    let locator = |id, uid, hdr: &str| alcedo_store::MessageLocator {
        id,
        account_id: fixture.account.id,
        folder_id: fixture.all_mail,
        uid,
        message_id_hdr: Some(hdr.to_string()),
    };
    let messages = vec![
        locator(fixture.copy, 7, test_support::COPY_MESSAGE_ID),
        locator(fixture.lookalike, 8, "<lookalike@example.com>"),
    ];
    let (mut state, _) = state_with(
        ImapServerCaps::default(),
        vec![
            ("SELECT", select_answer(2)),
            (
                "UID SEARCH HEADER Message-ID \"<hello",
                Reply::answer(&["SEARCH 7"], "OK done"),
            ),
            (
                "UID SEARCH HEADER Message-ID \"<lookalike",
                Reply::answer(&["SEARCH 8"], "OK done"),
            ),
            ("UID SEARCH UID", Reply::answer(&["SEARCH 7 8"], "OK done")),
            ("UID SEARCH", Reply::answer(&["SEARCH"], "OK done")),
            ("UID STORE", Reply::Tagged(OUTLOOK_DOWN.into())),
            ("EXPUNGE", Reply::Tagged("OK Expunge completed".into())),
        ],
    )
    .await;
    let (events, _rx) = flume::unbounded();

    let result = super::delete::delete_draft_messages_batch(
        &mut state,
        &fixture.account,
        &drafts,
        messages,
        &fixture.store,
        &events,
    )
    .await;

    assert!(result.is_err(), "delete reported done");
    assert_eq!(
        live_count(&fixture, fixture.all_mail).await,
        2,
        "rows hidden"
    );
}

#[tokio::test]
async fn a_refused_empty_trash_is_not_done() {
    let fixture = CopyFixture::new().await;
    let trash = add_trash(&fixture).await;
    let (mut state, _) = state_with(
        ImapServerCaps::default(),
        vec![
            ("SELECT", select_answer(2)),
            ("UID STORE", Reply::Tagged(OUTLOOK_DOWN.into())),
            ("EXPUNGE", Reply::Tagged("OK Expunge completed".into())),
        ],
    )
    .await;
    let (events, _rx) = flume::unbounded();

    let result =
        super::folders::empty_folder(&mut state, &fixture.account, trash, &fixture.store, &events)
            .await;

    assert!(result.is_err(), "Empty Trash reported done");
    assert_eq!(live_count(&fixture, trash).await, 2, "Trash shown empty");
}

#[tokio::test]
async fn a_refused_clean_up_after_a_draft_append_keeps_the_save() {
    // The new copy is saved and the composer told; the older copy stays on
    // the server, as when the server ignored the delete before.
    let (mut state, _) = state_with(
        ImapServerCaps::default(),
        vec![("UID STORE", Reply::Tagged(OUTLOOK_DOWN.into()))],
    )
    .await;

    let result = super::drafts::delete_replaced_draft_copies(&mut state, &[40, 41]).await;

    assert!(result.is_ok(), "{result:?}");
}

#[tokio::test]
async fn a_lost_connection_in_the_clean_up_after_a_draft_append_still_stops() {
    let (mut state, _) =
        state_with(ImapServerCaps::default(), vec![("UID STORE", Reply::Close)]).await;

    let result = super::drafts::delete_replaced_draft_copies(&mut state, &[40, 41]).await;

    let err = result.expect_err("a lost connection is not a kept copy");
    assert!(session::is_recoverable_disconnect(&err), "{err}");
}

fn uidplus() -> ImapServerCaps {
    ImapServerCaps {
        uidplus: true,
        ..ImapServerCaps::default()
    }
}

#[tokio::test]
async fn a_delete_whose_expunge_was_refused_leaves_the_message_listed() {
    let fixture = CopyFixture::new().await;
    let (mut state, _) = state_with(
        uidplus(),
        vec![
            ("SELECT", select_answer(2)),
            ("UID STORE", Reply::Tagged("OK Store completed".into())),
            (
                "UID EXPUNGE",
                Reply::Tagged("NO [SERVERBUG] Internal error".into()),
            ),
        ],
    )
    .await;
    let (events, _rx) = flume::unbounded();

    let result = super::delete::delete_message(
        &mut state,
        &fixture.account,
        fixture.lookalike,
        &fixture.store,
        &events,
    )
    .await;

    assert!(result.is_err(), "delete reported done");
    assert_eq!(
        live_count(&fixture, fixture.all_mail).await,
        2,
        "row hidden"
    );
}

#[tokio::test]
async fn an_empty_trash_whose_expunge_was_refused_is_not_done() {
    let fixture = CopyFixture::new().await;
    let trash = add_trash(&fixture).await;
    let (mut state, _) = state_with(
        ImapServerCaps::default(),
        vec![
            ("SELECT", select_answer(2)),
            ("UID STORE", Reply::Tagged("OK Store completed".into())),
            ("EXPUNGE", Reply::Tagged(OUTLOOK_DOWN.into())),
        ],
    )
    .await;
    let (events, _rx) = flume::unbounded();

    let result =
        super::folders::empty_folder(&mut state, &fixture.account, trash, &fixture.store, &events)
            .await;

    assert!(result.is_err(), "Empty Trash reported done");
    assert_eq!(live_count(&fixture, trash).await, 2, "Trash shown empty");
}

#[tokio::test]
async fn a_refused_folder_list_keeps_every_local_folder_and_its_mail() {
    // Outlook answers LIST this way right after a login while its back end is
    // down. An empty list used to delete every local folder with its mail.
    let fixture = CopyFixture::new().await;
    let (mut state, _) = state_with(
        ImapServerCaps::default(),
        vec![("LIST", Reply::Tagged(OUTLOOK_DOWN.into()))],
    )
    .await;
    let (events, _rx) = flume::unbounded();

    let result = super::mailbox_sync::sync_folders(
        state.client_mut(),
        &fixture.account,
        &fixture.store,
        &events,
    )
    .await;

    assert!(result.is_err(), "refused LIST synced");
    let folders = fixture.store.list_folders(fixture.account.id).await;
    assert_eq!(folders.expect("folders").len(), 2, "local folders dropped");
    assert_eq!(
        live_count(&fixture, fixture.all_mail).await,
        2,
        "mail dropped"
    );
}

#[tokio::test]
async fn a_folder_list_cut_off_keeps_the_folders_it_did_not_reach() {
    let fixture = CopyFixture::new().await;
    let (mut state, _) = state_with(
        ImapServerCaps::default(),
        vec![("LIST", Reply::cut_off(&["LIST () \"/\" INBOX"]))],
    )
    .await;
    let (events, _rx) = flume::unbounded();

    let result = super::mailbox_sync::sync_folders(
        state.client_mut(),
        &fixture.account,
        &fixture.store,
        &events,
    )
    .await;

    assert!(result.is_err(), "half a LIST synced");
    assert_eq!(
        live_count(&fixture, fixture.all_mail).await,
        2,
        "mail dropped"
    );
}

/// One `sync_folders` round against a server that answers `LIST` with `lines`
/// and `OK`.
async fn sync_folders_answered(fixture: &CopyFixture, lines: &[&str]) -> Result<Folder> {
    let (mut state, _) = state_with(
        ImapServerCaps::default(),
        vec![("LIST", Reply::answer(lines, "OK LIST completed"))],
    )
    .await;
    let (events, _rx) = flume::unbounded();
    super::mailbox_sync::sync_folders(
        state.client_mut(),
        &fixture.account,
        &fixture.store,
        &events,
    )
    .await
}

#[tokio::test]
async fn a_folder_list_without_inbox_keeps_every_local_folder_and_its_mail() {
    // Every IMAP server lists INBOX (RFC 3501 5.1), so a list without it is a
    // bad answer, not "the other folders are gone".
    let fixture = CopyFixture::new().await;

    let result = sync_folders_answered(&fixture, &["LIST () \"/\" Archive"]).await;

    assert!(result.is_err(), "a LIST without INBOX synced");
    let folders = fixture.store.list_folders(fixture.account.id).await;
    let names: Vec<String> = folders
        .expect("folders")
        .into_iter()
        .map(|f| f.imap_name)
        .collect();
    assert_eq!(
        names,
        ["INBOX", "[Gmail]/All Mail"],
        "local folders changed"
    );
    assert_eq!(
        live_count(&fixture, fixture.inbox).await,
        1,
        "inbox mail dropped"
    );
    assert_eq!(
        live_count(&fixture, fixture.all_mail).await,
        2,
        "mail dropped"
    );
}

#[tokio::test]
async fn a_folder_list_naming_inbox_in_another_case_syncs() {
    // INBOX is case-insensitive (RFC 3501 5.1).
    let fixture = CopyFixture::new().await;

    let inbox = sync_folders_answered(
        &fixture,
        &["LIST () \"/\" Inbox", "LIST () \"/\" \"[Gmail]/All Mail\""],
    )
    .await
    .expect("sync");

    assert_eq!(inbox.special, SpecialUse::Inbox);
    assert_eq!(
        live_count(&fixture, fixture.all_mail).await,
        2,
        "mail dropped"
    );
}

#[tokio::test]
async fn the_sync_after_a_folder_list_without_inbox_works_normally() {
    let fixture = CopyFixture::new().await;
    let _ = sync_folders_answered(&fixture, &["LIST () \"/\" Archive"]).await;

    let inbox = sync_folders_answered(
        &fixture,
        &[
            "LIST () \"/\" INBOX",
            "LIST () \"/\" \"[Gmail]/All Mail\"",
            "LIST () \"/\" Archive",
        ],
    )
    .await
    .expect("next sync");

    assert_eq!(inbox.id, fixture.inbox, "inbox replaced");
    let folders = fixture.store.list_folders(fixture.account.id).await;
    assert_eq!(
        folders.expect("folders").len(),
        3,
        "listed folder not added"
    );
    assert_eq!(
        live_count(&fixture, fixture.inbox).await,
        1,
        "inbox mail dropped"
    );
    assert_eq!(
        live_count(&fixture, fixture.all_mail).await,
        2,
        "mail dropped"
    );
}
