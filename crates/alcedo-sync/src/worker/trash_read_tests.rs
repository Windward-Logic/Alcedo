//! Mail that goes to Trash is marked read on the server and here, whichever
//! command takes it there, unless the user turned that off. Each test drives the real worker code against a
//! scripted loopback IMAP server.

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
