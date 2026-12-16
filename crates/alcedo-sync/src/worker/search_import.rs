//! Search every folder on the server and store the messages not yet local.

use super::backfill::{persist_fetched_message_ids, persist_fetched_sizes};
use super::mailbox_sync::{ensure_selected, fetched_to_envelope, partition_imap_deleted};
use super::*;
use crate::extension::SearchProgress;
use alcedo_i18n::{tr, trf};

async fn import_folder_search(
    state: &mut WorkerImapState,
    account: &Account,
    folder: &Folder,
    store: &StoreHandle,
    criteria: &str,
) -> Result<()> {
    ensure_selected(state, &folder.imap_name).await?;
    let uids = with_imap_timeout(
        IMAP_COMMAND_TIMEOUT,
        state.client_mut().uid_search(criteria),
    )
    .await?;
    if uids.is_empty() {
        return Ok(());
    }
    let stored = store.messages_by_uids(folder.id, &uids).await?;
    let have: HashSet<u32> = stored.iter().map(|(_, uid, _)| *uid).collect();
    let missing: Vec<u32> = uids.into_iter().filter(|uid| !have.contains(uid)).collect();
    if missing.is_empty() {
        return Ok(());
    }
    for chunk_set in format_uid_set_chunks(&missing, 250) {
        let fetched = with_fetch_timeout(uid_fetch_envelopes(
            state.client_mut(),
            folder.id,
            &chunk_set,
            None,
        ))
        .await?;
        let deleted_uids: Vec<u32> = fetched
            .iter()
            .filter(|item| item.imap_deleted)
            .map(|item| item.uid)
            .collect();
        let envelopes: Vec<alcedo_core::Envelope> = fetched
            .iter()
            .map(|item| fetched_to_envelope(item, account, folder.id))
            .collect();
        store.upsert_envelopes(&envelopes, None).await?;
        if !deleted_uids.is_empty() {
            store.mark_deleted_by_uids(folder.id, deleted_uids).await?;
        }
        let (live, _) = partition_imap_deleted(fetched);
        if !live.is_empty() {
            persist_fetched_message_ids(store, folder.id, &live).await?;
            persist_fetched_sizes(store, folder.id, &live).await?;
        }
    }
    Ok(())
}

/// Ends a search the worker cannot run now: the error, then `finished()`, so
/// the caller's scan stops instead of waiting for a connection.
async fn refuse_server_search(events: &flume::Sender<SyncEvent>, progress: SearchProgress) {
    emit_error(events, None, tr!("This account isn't connected"));
    progress.0.finished().await;
}

/// Answers every server search in `cmds` as refused and returns the other
/// commands, in their order. For commands held while the account has no
/// session: a search does not wait for a reconnect, every other command does.
pub(super) async fn refuse_held_server_searches(
    cmds: Vec<WorkerCommand>,
    events: &flume::Sender<SyncEvent>,
) -> Vec<WorkerCommand> {
    let mut kept = Vec::with_capacity(cmds.len());
    for cmd in cmds {
        match cmd {
            WorkerCommand::ImportServerSearch { progress, .. } => {
                refuse_server_search(events, progress).await;
            }
            other => kept.push(other),
        }
    }
    kept
}

pub(super) async fn import_server_search(
    state: &mut WorkerImapState,
    account: &Account,
    store: &StoreHandle,
    events: &flume::Sender<SyncEvent>,
    criteria: &str,
    generation: u64,
    progress: SearchProgress,
) -> Result<()> {
    let cancelled = |state: &WorkerImapState| {
        state.search_import_generation.load(Ordering::Relaxed) != generation
    };
    if state.client.is_none() {
        refuse_server_search(events, progress).await;
        return Ok(());
    }
    let folders = match store.list_folders(account.id).await {
        Ok(folders) => folders,
        Err(err) => {
            emit_error(events, None, err.to_string());
            if !cancelled(state) {
                progress.0.finished().await;
            }
            return Ok(());
        }
    };
    for folder in folders.into_iter().filter(|folder| folder.selectable) {
        if cancelled(state) {
            return Ok(());
        }
        if let Err(err) = import_folder_search(state, account, &folder, store, criteria).await {
            emit_error(
                events,
                None,
                trf!(
                    "Couldn't search {folder}: {reason}",
                    folder = folder_display_name(&folder),
                    reason = err
                ),
            );
        }
        if cancelled(state) {
            return Ok(());
        }
        progress.0.folder_done().await;
    }
    progress.0.finished().await;
    Ok(())
}

#[cfg(test)]
pub(super) mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;
    use crate::extension::ServerSearchProgress;
    use crate::server_rules::BoxFuture;

    /// Counts the calls a search makes back.
    #[derive(Default)]
    pub(in crate::worker) struct RecordingProgress {
        pub(in crate::worker) finished: AtomicUsize,
    }

    impl ServerSearchProgress for RecordingProgress {
        fn folder_done(&self) -> BoxFuture<'_, ()> {
            Box::pin(std::future::ready(()))
        }
        fn finished(&self) -> BoxFuture<'_, ()> {
            self.finished.fetch_add(1, Ordering::Relaxed);
            Box::pin(std::future::ready(()))
        }
    }

    pub(in crate::worker) fn server_search(progress: &Arc<RecordingProgress>) -> WorkerCommand {
        WorkerCommand::ImportServerSearch {
            criteria: "ALL".to_string(),
            generation: 1,
            progress: SearchProgress(progress.clone()),
        }
    }

    /// The "isn't connected" errors among the events sent so far.
    pub(in crate::worker) fn not_connected_errors(events: &flume::Receiver<SyncEvent>) -> usize {
        events
            .try_iter()
            .filter(|event| {
                matches!(
                    event,
                    SyncEvent::Error { message, .. } if message == "This account isn't connected"
                )
            })
            .count()
    }

    fn short_name(cmd: &WorkerCommand) -> &'static str {
        match cmd {
            WorkerCommand::ImportServerSearch { .. } => "search",
            WorkerCommand::MoveMessage { .. } => "move",
            WorkerCommand::SetFlag { .. } => "flag",
            _ => "other",
        }
    }

    #[tokio::test]
    async fn searches_in_a_reconnect_retry_list_are_answered_and_other_commands_kept() {
        let move_cmd = || WorkerCommand::MoveMessage {
            id: MessageId(1),
            dest: SpecialUse::Archive,
        };
        let flag_cmd = || WorkerCommand::SetFlag {
            id: MessageId(2),
            seen: Some(true),
            flagged: None,
        };
        // (held commands, commands kept for the reconnect, searches answered)
        type Case = (Vec<&'static str>, Vec<&'static str>, usize);
        let cases: [Case; 5] = [
            (vec!["search"], vec![], 1),
            (vec!["move"], vec!["move"], 0),
            (vec!["flag"], vec!["flag"], 0),
            (vec!["move", "search", "flag"], vec!["move", "flag"], 1),
            (vec!["search", "flag", "search"], vec!["flag"], 2),
        ];
        for (held, wanted_kept, wanted_answered) in cases {
            let progress = Arc::new(RecordingProgress::default());
            let cmds = held
                .iter()
                .map(|name| match *name {
                    "search" => server_search(&progress),
                    "move" => move_cmd(),
                    _ => flag_cmd(),
                })
                .collect();
            let (events, received) = flume::unbounded();

            let kept = refuse_held_server_searches(cmds, &events).await;

            let kept: Vec<_> = kept.iter().map(short_name).collect();
            assert_eq!(kept, wanted_kept, "{held:?}");
            assert_eq!(
                progress.finished.load(Ordering::Relaxed),
                wanted_answered,
                "finished() for {held:?}"
            );
            assert_eq!(
                not_connected_errors(&received),
                wanted_answered,
                "errors for {held:?}"
            );
        }
    }
}
