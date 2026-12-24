//! Mail that goes to Trash is marked read on the server and here, whichever
//! command takes it there, unless the user turned that off. So is mail that
//! another device put there. Each test drives the real worker code against a
//! scripted loopback IMAP server.

use super::mailbox_sync::{UnchangedEmit, sync_mailbox};
use super::refused_command_tests::{folder, state_with};
use super::test_support::{CopyFixture, copy_envelope, folder_named};
use super::*;
use alcedo_imap::ImapServerCaps;
use alcedo_imap::scripted_server::{CommandLog, Reply};

const UID: u32 = 2;
const MARK_READ: &str = "UID STORE 2 +FLAGS.SILENT (\\Seen)";

/// One unread INBOX message (UID 2) with no copy elsewhere, and an empty Trash.
struct TrashFixture {
    mail: CopyFixture,
    trash: FolderId,
    unread: MessageId,
}

impl TrashFixture {
    async fn new() -> Self {
        let mail = CopyFixture::new().await;
        let trash = Folder {
            account_id: mail.account.id,
            uidvalidity: Some(1),
            ..folder_named(0, SpecialUse::Trash, "Trash", true)
        };
        let stored = mail
            .store
            .replace_folders_with_mode(
                mail.account.id,
                &[trash],
                Some(FolderReplaceMode::SelectRefresh),
            )
            .await
            .expect("trash");
        let envelope = copy_envelope(&mail.account, mail.inbox, UID, 100);
        mail.store
            .upsert_envelopes(&[envelope], None)
            .await
            .expect("mail");
        let rows = mail.store.messages_by_uids(mail.inbox, &[UID]).await;
        Self {
            trash: stored[0].id,
            unread: rows.expect("row")[0].0,
            mail,
        }
    }

    async fn seen_and_folder(&self) -> (bool, FolderId) {
        let envelope = self.mail.envelope(self.unread).await;
        (envelope.seen, envelope.folder_id)
    }
}

/// A server that moves UID 2 of the selected folder to `dest`, where it is
/// UID 20, and answers `store` to a flag change.
async fn moving_server(dest: &str, store: &str) -> (WorkerImapState, CommandLog) {
    let caps = ImapServerCaps {
        supports_move: true,
        ..ImapServerCaps::default()
    };
    let select = Reply::answer(
        &["1 EXISTS", "OK [UIDVALIDITY 1] UIDs valid"],
        "OK [READ-WRITE] Select completed",
    );
    let found = |line: &str| Reply::answer(&[line], "OK done");
    state_with(
        caps,
        vec![
            ("STATUS", found(&format!("STATUS \"{dest}\" (UIDNEXT 20)"))),
            ("SELECT", select),
            ("UID STORE", Reply::Tagged(store.into())),
            ("UID MOVE", Reply::Tagged("OK moved".into())),
            ("UID SEARCH ALL", found("SEARCH 2")),
            ("UID SEARCH BEFORE", found("SEARCH 2")),
            ("UID SEARCH UID 20", found("SEARCH 20")),
            ("UID SEARCH UID 2", found("SEARCH")),
        ],
    )
    .await
}

/// Every way a message gets to Trash.
fn ways_to_trash(fixture: &TrashFixture) -> Vec<WorkerCommand> {
    let (id, trash, inbox) = (fixture.unread, fixture.trash, fixture.mail.inbox);
    vec![
        WorkerCommand::DeleteMessage(id),
        WorkerCommand::DeleteMessages { ids: vec![id] },
        WorkerCommand::MoveMessage {
            id,
            dest: SpecialUse::Trash,
        },
        WorkerCommand::MoveMessages {
            ids: vec![id],
            dest: SpecialUse::Trash,
        },
        WorkerCommand::MoveMessageToFolder { id, dest: trash },
        WorkerCommand::MoveMessagesToFolder {
            ids: vec![id],
            dest: trash,
        },
        WorkerCommand::EmptyFolder(inbox),
        WorkerCommand::DeleteFolderOnOrBefore {
            folder_id: inbox,
            through: chrono::NaiveDate::from_ymd_opt(2026, 1, 1).expect("date"),
        },
    ]
}

async fn run(state: &mut WorkerImapState, fixture: &TrashFixture, command: WorkerCommand) {
    let (account, store) = (&fixture.mail.account, &fixture.mail.store);
    let (events, _received) = flume::unbounded();
    let done = match command {
        WorkerCommand::DeleteMessage(id) => {
            delete_message(state, account, id, store, &events).await
        }
        WorkerCommand::DeleteMessages { ids } => {
            delete_messages(state, account, ids, store, &events).await
        }
        WorkerCommand::MoveMessage { id, dest } => {
            move_message(state, account, id, dest, store, &events).await
        }
        WorkerCommand::MoveMessages { ids, dest } => {
            move_messages_batch(state, account, ids, dest, store, &events).await
        }
        WorkerCommand::MoveMessageToFolder { id, dest } => {
            move_message_to_folder(state, account, id, dest, store, &events, false).await
        }
        WorkerCommand::MoveMessagesToFolder { ids, dest } => {
            move_messages_to_folder_batch(state, account, ids, dest, store, &events, false).await
        }
        WorkerCommand::EmptyFolder(id) => empty_folder(state, account, id, store, &events).await,
        WorkerCommand::DeleteFolderOnOrBefore { folder_id, through } => {
            delete_folder_on_or_before(state, account, folder_id, through, store, &events).await
        }
        other => panic!("not a way to Trash: {other:?}"),
    };
    done.expect("the command");
}

#[tokio::test]
async fn every_way_to_trash_marks_the_mail_read_before_it_moves() {
    let ways = ways_to_trash(&TrashFixture::new().await).len();
    for way in 0..ways {
        let fixture = TrashFixture::new().await;
        let command = ways_to_trash(&fixture).swap_remove(way);
        let name = format!("{command:?}");
        let (mut state, log) = moving_server("Trash", "OK stored").await;

        run(&mut state, &fixture, command).await;

        let commands = log.commands();
        let at = |start: &str| commands.iter().position(|line| line.starts_with(start));
        let marked = at(MARK_READ).unwrap_or_else(|| panic!("{name}: {commands:?}"));
        assert!(Some(marked) < at("UID MOVE 2"), "{name}: {commands:?}");
        assert_eq!(
            fixture.seen_and_folder().await,
            (true, fixture.trash),
            "{name}"
        );
        let trash = folder(&fixture.mail, fixture.trash).await;
        assert_eq!(trash.unread, 0, "{name}");
    }
}

#[tokio::test]
async fn with_the_setting_off_no_way_to_trash_touches_the_read_state() {
    let ways = ways_to_trash(&TrashFixture::new().await).len();
    for way in 0..ways {
        let fixture = TrashFixture::new().await;
        let command = ways_to_trash(&fixture).swap_remove(way);
        let name = format!("{command:?}");
        let (mut state, log) = moving_server("Trash", "OK stored").await;
        state.mark_trash_read.store(false, Ordering::Relaxed);

        run(&mut state, &fixture, command).await;

        assert!(
            !log.has_command("UID STORE"),
            "{name}: {:?}",
            log.commands()
        );
        assert_eq!(
            fixture.seen_and_folder().await,
            (false, fixture.trash),
            "{name}"
        );
    }
}

#[tokio::test]
async fn a_refused_read_mark_does_not_stop_the_delete_and_is_not_shown_done() {
    let fixture = TrashFixture::new().await;
    let (mut state, _) = moving_server("Trash", "NO [NOPERM] Permission denied").await;

    let ids = vec![fixture.unread];
    run(&mut state, &fixture, WorkerCommand::DeleteMessages { ids }).await;

    assert_eq!(fixture.seen_and_folder().await, (false, fixture.trash));
}

#[tokio::test]
async fn a_move_to_another_folder_leaves_the_mail_unread() {
    let fixture = TrashFixture::new().await;
    let (mut state, log) = moving_server("[Gmail]/All Mail", "OK stored").await;
    let command = WorkerCommand::MoveMessagesToFolder {
        ids: vec![fixture.unread],
        dest: fixture.mail.all_mail,
    };

    run(&mut state, &fixture, command).await;

    assert!(!log.has_command("UID STORE"), "{:?}", log.commands());
    assert_eq!(
        fixture.seen_and_folder().await,
        (false, fixture.mail.all_mail)
    );
}

#[tokio::test]
async fn taking_mail_back_out_of_trash_does_not_touch_its_read_state() {
    let fixture = TrashFixture::new().await;
    let store = &fixture.mail.store;
    store
        .rehome_message(fixture.unread, fixture.trash, UID, Some(Utc::now()))
        .await
        .expect("in Trash");
    let (mut state, log) = moving_server("INBOX", "OK stored").await;
    let (events, _received) = flume::unbounded();

    let (account, inbox) = (&fixture.mail.account, fixture.mail.inbox);
    undelete_message(&mut state, account, fixture.unread, inbox, store, &events)
        .await
        .expect("undelete");

    assert!(!log.has_command("UID STORE"), "{:?}", log.commands());
    assert_eq!(fixture.seen_and_folder().await, (false, inbox));
}

const ARRIVAL_MARK: &str = "UID STORE 9 +FLAGS.SILENT (\\Seen)";

/// `id` as the last sync left it: one message, UIDNEXT `uidnext`, with UID 8
/// unread because the user marked it so.
async fn synced_before(fixture: &TrashFixture, id: FolderId, uidnext: Option<u32>) -> Folder {
    let mail = &fixture.mail;
    let synced = Folder {
        uidnext,
        highest_modseq: Some(5),
        total: 1,
        ..folder(mail, id).await
    };
    let kept = copy_envelope(&mail.account, id, 8, 200);
    mail.store
        .upsert_envelopes(&[kept], None)
        .await
        .expect("mail kept unread");
    mail.store
        .replace_folders_with_mode(
            mail.account.id,
            &[synced],
            Some(FolderReplaceMode::SelectRefresh),
        )
        .await
        .expect("last sync");
    folder(mail, id).await
}

/// A server where another device just put unread UID 9 in the folder.
async fn server_with_arrival(store: Reply) -> (WorkerImapState, CommandLog) {
    let caps = ImapServerCaps {
        condstore: true,
        ..ImapServerCaps::default()
    };
    let select = Reply::answer(
        &[
            "2 EXISTS",
            "OK [UIDVALIDITY 1] UIDs valid",
            "OK [UIDNEXT 10] Predicted next UID",
            "OK [HIGHESTMODSEQ 9] Highest",
        ],
        "OK [READ-WRITE] Select completed",
    );
    let arrival = "2 FETCH (UID 9 FLAGS () MODSEQ (9) RFC822.SIZE 10 \
        INTERNALDATE \"24-Dec-2026 05:41:40 +0000\" \
        ENVELOPE (\"Thu, 24 Dec 2026 05:41:40 +0000\" \"Order\" \
        ((NIL NIL \"shop\" \"example.com\")) NIL NIL NIL NIL NIL NIL \"<order@example.com>\"))";
    state_with(
        caps,
        vec![
            ("SELECT", select),
            ("UID STORE", store),
            ("UID FETCH", Reply::answer(&[arrival], "OK done")),
            (
                "UID SEARCH UID 9:* UNSEEN",
                Reply::answer(&["SEARCH 9"], "OK done"),
            ),
            ("UID SEARCH", Reply::answer(&["SEARCH 8 9"], "OK done")),
        ],
    )
    .await
}

async fn sync(state: &mut WorkerImapState, fixture: &TrashFixture, folder: &Folder) -> Result<()> {
    let (events, _received) = flume::unbounded();
    let (account, store) = (&fixture.mail.account, &fixture.mail.store);
    sync_mailbox(state, account, folder, store, &events, UnchangedEmit::Skip)
        .await
        .map(|_| ())
}

async fn unread_uids(fixture: &TrashFixture, id: FolderId) -> Vec<u32> {
    let mut unread = Vec::new();
    let rows = fixture.mail.store.messages_by_uids(id, &[8, 9]).await;
    for (id, uid, _) in rows.expect("rows") {
        if !fixture.mail.envelope(id).await.seen {
            unread.push(uid);
        }
    }
    unread.sort_unstable();
    unread
}

#[tokio::test]
async fn mail_another_device_put_in_trash_is_marked_read_but_older_mail_is_not() {
    let fixture = TrashFixture::new().await;
    let trash = synced_before(&fixture, fixture.trash, Some(9)).await;
    let (mut state, log) = server_with_arrival(Reply::Tagged("OK stored".into())).await;

    sync(&mut state, &fixture, &trash).await.expect("sync");

    assert!(log.has_command(ARRIVAL_MARK), "{:?}", log.commands());
    assert_eq!(unread_uids(&fixture, trash.id).await, [8]);
    assert_eq!(folder(&fixture.mail, trash.id).await.unread, 1);
}

#[tokio::test]
async fn arrivals_stay_unread_outside_trash_on_a_first_sync_or_with_the_setting_off() {
    for (name, in_trash, uidnext, setting) in [
        ("another folder", false, Some(9), true),
        ("first sync", true, None, true),
        ("setting off", true, Some(9), false),
    ] {
        let fixture = TrashFixture::new().await;
        let id = if in_trash {
            fixture.trash
        } else {
            fixture.mail.all_mail
        };
        let synced = synced_before(&fixture, id, uidnext).await;
        let (mut state, log) = server_with_arrival(Reply::Tagged("OK stored".into())).await;
        state.mark_trash_read.store(setting, Ordering::Relaxed);

        sync(&mut state, &fixture, &synced).await.expect(name);

        assert!(
            !log.has_command("UID STORE"),
            "{name}: {:?}",
            log.commands()
        );
        assert!(unread_uids(&fixture, id).await.contains(&9), "{name}");
    }
}

#[tokio::test]
async fn a_connection_lost_while_marking_arrivals_leaves_them_for_the_next_sync() {
    let fixture = TrashFixture::new().await;
    let trash = synced_before(&fixture, fixture.trash, Some(9)).await;
    let (mut state, _) = server_with_arrival(Reply::Close).await;

    let result = sync(&mut state, &fixture, &trash).await;

    assert!(result.is_err());
    assert_eq!(folder(&fixture.mail, trash.id).await.uidnext, Some(9));
}
