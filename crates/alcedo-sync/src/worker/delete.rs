//! Delete, permanent delete, expunge, reconcile and undelete.
#![allow(clippy::too_many_arguments)]

use super::flags::{locators_by_folder, mark_read_for_trash};
use super::folders::{imap_error_text, replace_folder_envelopes_after_delete};
use super::mailbox_sync::{emit_folder_envelopes, ensure_selected, persist_folder_unread};
use super::moves::{
    refresh_trash_after_move, rehome_moved_uids, resolve_moved_uid, snapshot_mailbox_uidnext,
    uid_move_from_selected, uids_at_or_above,
};
use super::session::is_recoverable_disconnect;
use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum DeletePlan {
    MoveToTrash {
        dest_imap_name: String,
        trash_id: FolderId,
    },
    RemoveFromMailbox,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PermanentPlan {
    ExpungeHere,
    PurgeViaTrash {
        trash_imap_name: String,
        trash_id: FolderId,
    },
}

/// Per-message failures of a batch delete, reported once as `MessageDeleteFailed`.
///
/// A dropped connection is not recorded: it aborts the batch so the queue can
/// reconnect and retry the whole command.
#[derive(Default)]
struct DeleteFailures {
    errors: Vec<String>,
    failed: Vec<MessageId>,
}

impl DeleteFailures {
    fn record(&mut self, reason: impl ToString, ids: impl IntoIterator<Item = MessageId>) {
        self.errors.push(reason.to_string());
        self.failed.extend(ids);
    }

    /// Record a failed step against `ids`; a disconnect is returned to abort.
    fn absorb<T>(
        &mut self,
        result: Result<T>,
        ids: impl IntoIterator<Item = MessageId>,
    ) -> Result<Option<T>> {
        match result {
            Ok(value) => Ok(Some(value)),
            Err(err) if is_recoverable_disconnect(&err) => Err(err),
            Err(err) => {
                self.record(err, ids);
                Ok(None)
            }
        }
    }

    fn report(self, events: &flume::Sender<SyncEvent>) {
        if !self.failed.is_empty() {
            let _ = events.send(SyncEvent::MessageDeleteFailed {
                ids: self.failed,
                reason: self.errors.join("; "),
            });
        }
    }
}

fn locator_ids(locators: &[MessageLocator]) -> Vec<MessageId> {
    locators.iter().map(|locator| locator.id).collect()
}

type LocatorsByFolder = HashMap<FolderId, Vec<MessageLocator>>;

/// The account's folders and the batch grouped by folder. `None` once every id
/// has been reported failed because either lookup failed.
async fn load_delete_batch(
    account: &Account,
    ids: &[MessageId],
    what: &str,
    store: &StoreHandle,
    events: &flume::Sender<SyncEvent>,
) -> Option<(Vec<Folder>, LocatorsByFolder)> {
    let loaded = async {
        let folders = store.list_folders(account.id).await?;
        let by_folder = locators_by_folder(store, ids, what).await?;
        Ok::<_, Error>((folders, by_folder))
    };
    match loaded.await {
        Ok(batch) => Some(batch),
        Err(err) => {
            let _ = events.send(SyncEvent::MessageDeleteFailed {
                ids: ids.to_vec(),
                reason: err.to_string(),
            });
            None
        }
    }
}

/// Which of `locators`' UIDs the selected mailbox still has, in one `UID SEARCH`
/// per 250 UIDs rather than one per message.
async fn present_uids(
    state: &mut WorkerImapState,
    locators: &[MessageLocator],
) -> Result<HashSet<u32>> {
    let uids: Vec<u32> = locators.iter().map(|locator| locator.uid).collect();
    let mut present = HashSet::new();
    for set in format_uid_set_chunks(&uids, 250) {
        present.extend(state.client_mut().uid_search(&format!("UID {set}")).await?);
    }
    Ok(present)
}

/// Repaint the folder (the row was hidden optimistically) and report one failed delete.
async fn report_single_delete_failure(
    id: MessageId,
    folder_id: FolderId,
    err: Error,
    store: &StoreHandle,
    events: &flume::Sender<SyncEvent>,
) -> Error {
    if let Err(emit_err) = emit_folder_envelopes(store, folder_id, events).await {
        warn!(error = %emit_err, "failed to restore folder list after delete");
    }
    let _ = events.send(SyncEvent::MessageDeleteFailed {
        ids: vec![id],
        reason: err.to_string(),
    });
    err
}

pub(super) fn plan_permanent_delete(
    account: &Account,
    folders: &[Folder],
    source: &Folder,
) -> PermanentPlan {
    let gmail = account.imap_host.eq_ignore_ascii_case("imap.gmail.com");
    let trash = folders
        .iter()
        .find(|f| f.selectable && matches!(f.special, SpecialUse::Trash));
    if gmail
        && !matches!(source.special, SpecialUse::Trash | SpecialUse::Junk)
        && let Some(trash) = trash
    {
        PermanentPlan::PurgeViaTrash {
            trash_imap_name: trash.imap_name.clone(),
            trash_id: trash.id,
        }
    } else {
        PermanentPlan::ExpungeHere
    }
}

pub(super) fn plan_message_delete(
    folders: &[Folder],
    source: &Folder,
    has_other_copy: bool,
) -> DeletePlan {
    if has_other_copy || matches!(source.special, SpecialUse::Trash) {
        return DeletePlan::RemoveFromMailbox;
    }
    if matches!(source.special, SpecialUse::Drafts) {
        // Drafts should be expunged instead of moved to Trash, otherwise some
        // servers/UID reconciliation paths can leave copies behind that later
        // reappear in the Drafts list.
        return DeletePlan::RemoveFromMailbox;
    }
    folders
        .iter()
        .find(|f| f.selectable && matches!(f.special, SpecialUse::Trash))
        .map(|f| DeletePlan::MoveToTrash {
            dest_imap_name: f.imap_name.clone(),
            trash_id: f.id,
        })
        .unwrap_or(DeletePlan::RemoveFromMailbox)
}

pub(super) fn assign_remaining_trash_dest_uids(
    map: &mut HashMap<MessageId, u32>,
    mut pending: Vec<(MessageId, u32)>,
    mut available: Vec<u32>,
) {
    pending.sort_by_key(|(_, src_uid)| *src_uid);
    available.sort_unstable();
    for ((id, _), dest_uid) in pending.iter().zip(available.iter()) {
        map.insert(*id, *dest_uid);
    }
}

pub(super) async fn resolve_dest_uids_for_trash_chunk(
    state: &mut WorkerImapState,
    records: &[(MessageId, u32, Option<String>)],
    trash_uidnext_before: Option<u32>,
) -> Result<HashMap<MessageId, u32>> {
    let mut map = HashMap::new();
    let mut pending = Vec::new();
    for (id, uid, hdr) in records {
        match resolve_moved_uid(state, hdr.as_deref(), trash_uidnext_before).await? {
            Some(dest_uid) if !map.values().any(|mapped| *mapped == dest_uid) => {
                map.insert(*id, dest_uid);
            }
            _ => pending.push((*id, *uid)),
        }
    }
    if pending.is_empty() {
        return Ok(map);
    }
    if let Some(uidnext) = trash_uidnext_before {
        let new_uids = state
            .client_mut()
            .uid_search(&format!("UID {uidnext}:*"))
            .await?;
        let available: Vec<u32> = uids_at_or_above(&new_uids, uidnext)
            .into_iter()
            .filter(|uid| !map.values().any(|mapped| mapped == uid))
            .collect();
        assign_remaining_trash_dest_uids(&mut map, pending, available);
    }
    Ok(map)
}

pub(super) async fn finish_trash_move_chunk(
    state: &mut WorkerImapState,
    store: &StoreHandle,
    chunk_set: &str,
    chunk_uids: &[u32],
    source_folder_id: FolderId,
    trash: &Folder,
    trash_uidnext_before: Option<u32>,
) -> Result<(usize, HashSet<u32>)> {
    let still_present = state
        .client_mut()
        .uid_search(&format!("UID {chunk_set}"))
        .await?;
    let still_present_set: HashSet<u32> = still_present.into_iter().collect();
    let chunk_uids_set: HashSet<u32> = chunk_uids.iter().copied().collect();
    let gone: Vec<u32> = chunk_uids_set
        .difference(&still_present_set)
        .copied()
        .collect();
    if gone.is_empty() {
        return Ok((0, still_present_set));
    }

    let (rehomed, tombstone_ids) = rehome_moved_uids(
        state,
        store,
        source_folder_id,
        trash,
        trash_uidnext_before,
        &gone,
    )
    .await?;
    Ok((rehomed + tombstone_ids.len(), still_present_set))
}

#[expect(clippy::too_many_lines)]
pub(super) async fn delete_message(
    state: &mut WorkerImapState,
    account: &Account,
    id: MessageId,
    store: &StoreHandle,
    events: &flume::Sender<SyncEvent>,
) -> Result<()> {
    let stored = load_message(store, id).await?;
    let folders = store.list_folders(account.id).await?;
    let folder = folder_of(&folders, &stored)?;

    let source_name = folder.imap_name.clone();
    let has_other_copy = store.has_live_copy_elsewhere(id).await?;

    ensure_selected(state, &source_name).await?;
    let mut delete_plan = plan_message_delete(&folders, folder, has_other_copy);
    if matches!(folder.special, SpecialUse::Drafts) {
        // Avoid MOVE-to-trash: it only targets a single UID, and stale UI UIDs
        // can otherwise leave the newer APPEND copy behind.
        delete_plan = DeletePlan::RemoveFromMailbox;
    }

    match delete_plan {
        DeletePlan::MoveToTrash {
            dest_imap_name,
            trash_id,
        } => {
            let trash = folders
                .iter()
                .find(|f| f.id == trash_id)
                .ok_or_else(|| Error::Store("destination folder not found".to_string()))?;
            let trash_uidnext =
                snapshot_mailbox_uidnext(state, &dest_imap_name, trash.uidnext).await?;
            if let Err(err) = uid_move_from_selected(
                state, folder, stored.uid, trash, account, None, store, events,
            )
            .await
            {
                return Err(
                    report_single_delete_failure(id, stored.folder_id, err, store, events).await,
                );
            }
            ensure_selected(state, &dest_imap_name).await?;
            let dest_uid =
                resolve_moved_uid(state, stored.message_id_hdr.as_deref(), trash_uidnext).await?;
            if let Some(dest_uid) = dest_uid {
                let rehomed = store
                    .rehome_message(id, trash_id, dest_uid, Some(Utc::now()))
                    .await?;
                if !rehomed {
                    store.mark_deleted(id).await?;
                }
            } else {
                store.mark_deleted(id).await?;
            }
        }
        DeletePlan::RemoveFromMailbox => {
            if matches!(folder.special, SpecialUse::Drafts) {
                // Try bulk delete by stable Message-ID first.
                let hdr = stored.message_id_hdr.as_deref().unwrap_or_default().trim();
                if !hdr.is_empty() {
                    let criteria = imap_header_message_id_search(hdr);
                    let uids = state.client_mut().uid_search(&criteria).await?;
                    if !uids.is_empty() {
                        for chunk_set in format_uid_set_chunks(&uids, 250) {
                            state.client_mut().uid_delete_set(&chunk_set).await?;
                        }

                        let rows = store.messages_by_uids(folder.id, &uids).await?;
                        store.mark_deleted_by_uids(folder.id, uids.clone()).await?;
                        for (id, _, _) in rows {
                            let _ = events.send(SyncEvent::EnvelopeRemoved { id });
                        }

                        persist_folder_unread(account, stored.folder_id, store, events).await?;
                        emit_unread_counts(store, events).await?;
                        return Ok(());
                    }
                }

                // Fallback for missing Message-ID: if the UID is already gone
                // from the server, just hide the local row so it can't reappear.
                if state.client_mut().uid_is_present(stored.uid).await?
                    && let Err(err) = state.client_mut().uid_delete(stored.uid).await
                {
                    return Err(report_single_delete_failure(
                        id,
                        stored.folder_id,
                        err,
                        store,
                        events,
                    )
                    .await);
                }
            } else if let Err(err) = state.client_mut().uid_delete(stored.uid).await {
                return Err(
                    report_single_delete_failure(id, stored.folder_id, err, store, events).await,
                );
            }
            store.mark_deleted(id).await?;
        }
    }

    let _ = events.send(SyncEvent::EnvelopeRemoved { id });
    persist_folder_unread(account, stored.folder_id, store, events).await?;
    emit_unread_counts(store, events).await?;
    Ok(())
}

pub(super) async fn delete_draft_messages_batch(
    state: &mut WorkerImapState,
    account: &Account,
    folder: &Folder,
    messages: Vec<MessageLocator>,
    store: &StoreHandle,
    events: &flume::Sender<SyncEvent>,
) -> Result<()> {
    let (all_uids, _gone) =
        collect_draft_expunge_uids(state, folder, &messages, store, events).await?;
    let mut errors = Vec::new();
    // Rows leave the list only when the server deleted their chunk, or the
    // search after a failed chunk shows them gone; the rest stay listed.
    let mut gone = Vec::new();
    for (chunk_set, chunk_uids) in format_uid_set_chunks(&all_uids, 250)
        .iter()
        .zip(all_uids.chunks(250))
    {
        let Err(err) = state.client_mut().uid_delete_set(chunk_set).await else {
            gone.extend_from_slice(chunk_uids);
            continue;
        };
        if let Ok((_, still_present)) =
            mark_gone_chunk_uids(state, chunk_set, chunk_uids, folder.id, store).await
        {
            gone.extend(chunk_uids.iter().filter(|uid| !still_present.contains(uid)));
        }
        errors.push(err.to_string());
    }
    if !gone.is_empty() {
        store.mark_deleted_by_uids(folder.id, gone.clone()).await?;
        for (id, _, _) in store.messages_by_uids(folder.id, &gone).await? {
            let _ = events.send(SyncEvent::EnvelopeRemoved { id });
        }
    }
    persist_folder_unread(account, folder.id, store, events).await?;
    emit_unread_counts(store, events).await?;
    if !errors.is_empty() {
        return Err(Error::Imap(errors.join("; ")));
    }
    Ok(())
}

#[expect(clippy::too_many_lines)]
pub(super) async fn delete_messages(
    state: &mut WorkerImapState,
    account: &Account,
    ids: Vec<MessageId>,
    store: &StoreHandle,
    events: &flume::Sender<SyncEvent>,
) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let Some((folders, by_folder)) =
        load_delete_batch(account, &ids, "delete messages", store, events).await
    else {
        return Ok(());
    };
    let trash_plan = folders
        .iter()
        .find(|f| f.selectable && matches!(f.special, SpecialUse::Trash))
        .map(|f| DeletePlan::MoveToTrash {
            dest_imap_name: f.imap_name.clone(),
            trash_id: f.id,
        })
        .unwrap_or(DeletePlan::RemoveFromMailbox);
    let mut failures = DeleteFailures::default();

    for (folder_id, locators) in by_folder {
        let Some(folder) = folders.iter().find(|f| f.id == folder_id) else {
            failures.record("folder not found for message", locator_ids(&locators));
            continue;
        };
        if matches!(folder.special, SpecialUse::Drafts) {
            let ids = locator_ids(&locators);
            let result =
                delete_draft_messages_batch(state, account, folder, locators, store, events).await;
            failures.absorb(result, ids)?;
            continue;
        }

        // Per folder, not per command: an earlier folder's deletes can leave
        // this folder's rows as the only live copy.
        let with_copy = match store.live_copy_elsewhere_ids(&locator_ids(&locators)).await {
            Ok(with_copy) => with_copy,
            Err(err) => {
                failures.record(err, locator_ids(&locators));
                continue;
            }
        };
        let mut to_trash: Vec<&MessageLocator> = Vec::new();
        let mut to_expunge: Vec<&MessageLocator> = Vec::new();
        for locator in &locators {
            let has_other_copy = with_copy.contains(&locator.id);
            match plan_message_delete(&folders, folder, has_other_copy) {
                DeletePlan::MoveToTrash { .. } => to_trash.push(locator),
                DeletePlan::RemoveFromMailbox => to_expunge.push(locator),
            }
        }

        let groups = [
            (to_trash, trash_plan.clone()),
            (to_expunge, DeletePlan::RemoveFromMailbox),
        ];
        for (group, plan) in groups {
            if group.is_empty() {
                continue;
            }
            let uids = group.iter().map(|locator| locator.uid).collect();
            let result = apply_folder_uid_deletes_with_plan(
                state, account, folder, folder_id, uids, plan, &folders, store, events,
            )
            .await;
            failures.absorb(result, group.iter().map(|locator| locator.id))?;
        }
    }
    failures.report(events);
    Ok(())
}

pub(super) async fn mark_permanent_deleted_with_siblings(
    id: MessageId,
    store: &StoreHandle,
    events: &flume::Sender<SyncEvent>,
) -> Result<()> {
    store.mark_deleted(id).await?;
    let siblings = store.live_sibling_ids(id).await?;
    for sibling in siblings {
        store.mark_deleted(sibling).await?;
        let _ = events.send(SyncEvent::EnvelopeRemoved { id: sibling });
    }
    let _ = events.send(SyncEvent::EnvelopeRemoved { id });
    Ok(())
}

/// Every server copy of these drafts: all UIDs carrying each draft's Message-ID,
/// else its own UID while the server still has it. A draft with neither is
/// already gone; its row is hidden and its id returned as gone.
pub(super) async fn collect_draft_expunge_uids(
    state: &mut WorkerImapState,
    folder: &Folder,
    messages: &[MessageLocator],
    store: &StoreHandle,
    events: &flume::Sender<SyncEvent>,
) -> Result<(Vec<u32>, Vec<MessageId>)> {
    ensure_selected(state, &folder.imap_name).await?;
    let mut all_uids: Vec<u32> = Vec::new();
    let mut headerless: Vec<MessageLocator> = Vec::new();
    for locator in messages {
        let hdr = locator.message_id_hdr.as_deref().unwrap_or_default().trim();
        let found = if hdr.is_empty() {
            Vec::new()
        } else {
            let criteria = imap_header_message_id_search(hdr);
            state.client_mut().uid_search(&criteria).await?
        };
        if found.is_empty() {
            headerless.push(locator.clone());
        }
        all_uids.extend(found);
    }

    let present = present_uids(state, &headerless).await?;
    let mut gone_ids: Vec<MessageId> = Vec::new();
    for locator in headerless {
        if present.contains(&locator.uid) {
            all_uids.push(locator.uid);
        } else {
            store.mark_deleted(locator.id).await?;
            let _ = events.send(SyncEvent::EnvelopeRemoved { id: locator.id });
            gone_ids.push(locator.id);
        }
    }
    all_uids.sort_unstable();
    all_uids.dedup();
    Ok((all_uids, gone_ids))
}

pub(super) async fn finish_reconcile_permanent_gone(
    state: &mut WorkerImapState,
    account: &Account,
    id: MessageId,
    locator: &MessageLocator,
    folder: &Folder,
    permanent_plan: PermanentPlan,
    store: &StoreHandle,
    events: &flume::Sender<SyncEvent>,
) -> Result<()> {
    match permanent_plan {
        PermanentPlan::ExpungeHere => {
            store.mark_deleted(id).await?;
            let _ = events.send(SyncEvent::EnvelopeRemoved { id });
            persist_folder_unread(account, folder.id, store, events).await?;
            emit_unread_counts(store, events).await?;
        }
        PermanentPlan::PurgeViaTrash {
            trash_imap_name,
            trash_id,
        } => {
            ensure_selected(state, &trash_imap_name).await?;
            if let Ok(Some(dest_uid)) =
                resolve_moved_uid(state, locator.message_id_hdr.as_deref(), None).await
            {
                if let Err(err) = state.client_mut().uid_delete(dest_uid).await {
                    if is_recoverable_disconnect(&err) {
                        return Err(err);
                    }
                    let now = Utc::now();
                    let _ = store
                        .rehome_message(id, trash_id, dest_uid, Some(now))
                        .await;
                    let _ = events.send(SyncEvent::MessageDeleteFailed {
                        ids: vec![id],
                        reason: imap_error_text(&err),
                    });
                    persist_folder_unread(account, folder.id, store, events).await?;
                    persist_folder_unread(account, trash_id, store, events).await?;
                    emit_unread_counts(store, events).await?;
                    return Ok(());
                }
                mark_permanent_deleted_with_siblings(id, store, events).await?;
            } else {
                store.mark_deleted(id).await?;
                let _ = events.send(SyncEvent::EnvelopeRemoved { id });
            }
            persist_folder_unread(account, folder.id, store, events).await?;
            emit_unread_counts(store, events).await?;
        }
    }
    Ok(())
}

#[expect(clippy::too_many_lines)]
pub(super) async fn purge_messages_via_trash(
    state: &mut WorkerImapState,
    account: &Account,
    folder: &Folder,
    folder_id: FolderId,
    locators: &[MessageLocator],
    move_uids: Vec<u32>,
    trash_imap_name: &str,
    trash_id: FolderId,
    store: &StoreHandle,
    events: &flume::Sender<SyncEvent>,
) -> Result<()> {
    if locators.is_empty() {
        return Ok(());
    }
    let locator_ids: Vec<MessageId> = locators.iter().map(|locator| locator.id).collect();

    ensure_selected(state, &folder.imap_name).await?;
    let trash_uidnext_before = snapshot_mailbox_uidnext(state, trash_imap_name, None).await?;

    let mut unique = move_uids;
    unique.sort_unstable();
    unique.dedup();
    if !unique.is_empty() {
        for chunk_set in format_uid_set_chunks(&unique, 250) {
            if let Err(err) = state
                .client_mut()
                .uid_move_or_copy_delete_set(&chunk_set, trash_imap_name)
                .await
            {
                if is_recoverable_disconnect(&err) {
                    return Err(err);
                }
                if let Err(emit_err) = emit_folder_envelopes(store, folder_id, events).await {
                    warn!(
                        error = %emit_err,
                        "failed to restore folder list after permanent delete move"
                    );
                }
                let _ = events.send(SyncEvent::MessageDeleteFailed {
                    ids: locator_ids,
                    reason: err.to_string(),
                });
                return Ok(());
            }
        }
    }

    ensure_selected(state, trash_imap_name).await?;
    let records: Vec<(MessageId, u32, Option<String>)> = locators
        .iter()
        .map(|locator| (locator.id, locator.uid, locator.message_id_hdr.clone()))
        .collect();
    let dest_uids =
        resolve_dest_uids_for_trash_chunk(state, &records, trash_uidnext_before).await?;

    if let Some(uidnext_before) = trash_uidnext_before {
        let resolved: HashSet<u32> = dest_uids.values().copied().collect();
        let mut seen_hdrs: HashSet<String> = HashSet::new();
        for locator in locators {
            if let Some(hdr) = locator.message_id_hdr.as_deref().map(str::trim)
                && !hdr.is_empty()
                && seen_hdrs.insert(hdr.to_string())
            {
                let criteria = imap_header_message_id_search(hdr);
                match state.client_mut().uid_search(&criteria).await {
                    Ok(uids) => {
                        let leftover: Vec<u32> = uids
                            .into_iter()
                            .filter(|uid| *uid >= uidnext_before && !resolved.contains(uid))
                            .collect();
                        for chunk_set in format_uid_set_chunks(&leftover, 250) {
                            if let Err(err) = state.client_mut().uid_delete_set(&chunk_set).await {
                                if is_recoverable_disconnect(&err) {
                                    return Err(err);
                                }
                                // No local id exists for these extras; report against the
                                // locators sharing this Message-ID without rehoming.
                                let _ = events.send(SyncEvent::MessageDeleteFailed {
                                    ids: vec![locator.id],
                                    reason: imap_error_text(&err),
                                });
                                break;
                            }
                        }
                    }
                    Err(err) => {
                        if is_recoverable_disconnect(&err) {
                            return Err(err);
                        }
                    }
                }
            }
        }
    }

    let mut pairs: Vec<(MessageId, u32)> = Vec::new();
    for locator in locators {
        if let Some(dest_uid) = dest_uids.get(&locator.id) {
            pairs.push((locator.id, *dest_uid));
        } else {
            let _ = events.send(SyncEvent::MessageDeleteFailed {
                ids: vec![locator.id],
                reason: "moved to Trash but the Trash copy could not be found".to_string(),
            });
        }
    }

    if pairs.is_empty() {
        persist_folder_unread(account, folder_id, store, events).await?;
        persist_folder_unread(account, trash_id, store, events).await?;
        emit_unread_counts(store, events).await?;
        return Ok(());
    }

    let mut dest_only: Vec<u32> = pairs.iter().map(|(_, uid)| *uid).collect();
    dest_only.sort_unstable();
    dest_only.dedup();
    for (chunk_set, chunk_uids) in format_uid_set_chunks(&dest_only, 250)
        .iter()
        .zip(dest_only.chunks(250))
    {
        let chunk_uid_set: HashSet<u32> = chunk_uids.iter().copied().collect();
        let chunk_pairs: Vec<(MessageId, u32)> = pairs
            .iter()
            .filter(|(_, uid)| chunk_uid_set.contains(uid))
            .copied()
            .collect();
        if let Err(err) = state.client_mut().uid_delete_set(chunk_set).await {
            if is_recoverable_disconnect(&err) {
                return Err(err);
            }
            let now = Utc::now();
            for (id, dest_uid) in &chunk_pairs {
                let _ = store
                    .rehome_message(*id, trash_id, *dest_uid, Some(now))
                    .await;
            }
            let failed_ids: Vec<MessageId> = chunk_pairs.iter().map(|(id, _)| *id).collect();
            let _ = events.send(SyncEvent::MessageDeleteFailed {
                ids: failed_ids,
                reason: imap_error_text(&err),
            });
            continue;
        }
        for (id, _) in chunk_pairs {
            mark_permanent_deleted_with_siblings(id, store, events).await?;
        }
    }

    persist_folder_unread(account, folder_id, store, events).await?;
    persist_folder_unread(account, trash_id, store, events).await?;
    emit_unread_counts(store, events).await?;
    Ok(())
}

#[expect(clippy::too_many_lines)]
pub(super) async fn expunge_one_locator(
    state: &mut WorkerImapState,
    account: &Account,
    folder: &Folder,
    folder_id: FolderId,
    locator: MessageLocator,
    permanent_plan: PermanentPlan,
    folders: &[Folder],
    store: &StoreHandle,
    events: &flume::Sender<SyncEvent>,
) -> Result<()> {
    match permanent_plan {
        PermanentPlan::ExpungeHere => {
            if matches!(folder.special, SpecialUse::Drafts) {
                delete_draft_messages_batch(state, account, folder, vec![locator], store, events)
                    .await?;
            } else if let Err(err) = apply_folder_uid_deletes_with_plan(
                state,
                account,
                folder,
                folder_id,
                vec![locator.uid],
                DeletePlan::RemoveFromMailbox,
                folders,
                store,
                events,
            )
            .await
            {
                if is_recoverable_disconnect(&err) {
                    return Err(err);
                }
                let _ = events.send(SyncEvent::MessageDeleteFailed {
                    ids: vec![locator.id],
                    reason: err.to_string(),
                });
            }
        }
        PermanentPlan::PurgeViaTrash {
            trash_imap_name,
            trash_id,
        } => {
            let (move_uids, gone_ids) = if matches!(folder.special, SpecialUse::Drafts) {
                collect_draft_expunge_uids(
                    state,
                    folder,
                    std::slice::from_ref(&locator),
                    store,
                    events,
                )
                .await?
            } else {
                (vec![locator.uid], Vec::new())
            };
            if gone_ids.contains(&locator.id) {
                return Ok(());
            }
            purge_messages_via_trash(
                state,
                account,
                folder,
                folder_id,
                &[locator],
                move_uids,
                &trash_imap_name,
                trash_id,
                store,
                events,
            )
            .await?;
        }
    }
    Ok(())
}

#[expect(clippy::too_many_lines)]
pub(super) async fn expunge_messages(
    state: &mut WorkerImapState,
    account: &Account,
    ids: Vec<MessageId>,
    store: &StoreHandle,
    events: &flume::Sender<SyncEvent>,
) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let Some((folders, by_folder)) =
        load_delete_batch(account, &ids, "expunge messages", store, events).await
    else {
        return Ok(());
    };
    let mut failures = DeleteFailures::default();

    for (folder_id, locators) in by_folder {
        let Some(folder) = folders.iter().find(|f| f.id == folder_id) else {
            failures.record("folder not found for message", locator_ids(&locators));
            continue;
        };
        let drafts = matches!(folder.special, SpecialUse::Drafts);
        let ids = locator_ids(&locators);
        match plan_permanent_delete(account, &folders, folder) {
            PermanentPlan::ExpungeHere if drafts => {
                let result =
                    delete_draft_messages_batch(state, account, folder, locators, store, events)
                        .await;
                failures.absorb(result, ids)?;
            }
            PermanentPlan::ExpungeHere => {
                let uids = locators.iter().map(|locator| locator.uid).collect();
                let plan = DeletePlan::RemoveFromMailbox;
                let result = apply_folder_uid_deletes_with_plan(
                    state, account, folder, folder_id, uids, plan, &folders, store, events,
                )
                .await;
                failures.absorb(result, ids)?;
            }
            PermanentPlan::PurgeViaTrash {
                trash_imap_name,
                trash_id,
            } => {
                let collected = if drafts {
                    collect_draft_expunge_uids(state, folder, &locators, store, events).await
                } else {
                    Ok((
                        locators.iter().map(|locator| locator.uid).collect(),
                        Vec::new(),
                    ))
                };
                let Some((move_uids, gone_ids)) = failures.absorb(collected, ids.clone())? else {
                    continue;
                };
                let gone: HashSet<MessageId> = gone_ids.into_iter().collect();
                let active: Vec<MessageLocator> = locators
                    .into_iter()
                    .filter(|locator| !gone.contains(&locator.id))
                    .collect();
                if active.is_empty() {
                    persist_folder_unread(account, folder_id, store, events).await?;
                    emit_unread_counts(store, events).await?;
                    continue;
                }
                let result = purge_messages_via_trash(
                    state,
                    account,
                    folder,
                    folder_id,
                    &active,
                    move_uids,
                    &trash_imap_name,
                    trash_id,
                    store,
                    events,
                )
                .await;
                failures.absorb(result, ids)?;
            }
        }
    }
    failures.report(events);
    Ok(())
}

/// Permanent delete that first checks each message is still on the server:
/// a message already gone is only finished locally.
pub(super) async fn reconcile_expunge_messages(
    state: &mut WorkerImapState,
    account: &Account,
    ids: Vec<MessageId>,
    store: &StoreHandle,
    events: &flume::Sender<SyncEvent>,
) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let Some((folders, by_folder)) =
        load_delete_batch(account, &ids, "expunge messages", store, events).await
    else {
        return Ok(());
    };
    let mut failures = DeleteFailures::default();

    for (folder_id, locators) in by_folder {
        let Some(folder) = folders.iter().find(|f| f.id == folder_id) else {
            failures.record("folder not found for message", locator_ids(&locators));
            continue;
        };
        let permanent_plan = plan_permanent_delete(account, &folders, folder);
        let ids = locator_ids(&locators);
        let selected = ensure_selected(state, &folder.imap_name).await;
        if failures.absorb(selected, ids.clone())?.is_none() {
            continue;
        }
        let Some(present) = failures.absorb(present_uids(state, &locators).await, ids)? else {
            continue;
        };
        for locator in locators {
            let id = locator.id;
            let plan = permanent_plan.clone();
            // The previous message's finish may have selected Trash.
            let result = match ensure_selected(state, &folder.imap_name).await {
                Err(err) => Err(err),
                Ok(()) if present.contains(&locator.uid) => {
                    expunge_one_locator(
                        state, account, folder, folder_id, locator, plan, &folders, store, events,
                    )
                    .await
                }
                Ok(()) => {
                    finish_reconcile_permanent_gone(
                        state, account, id, &locator, folder, plan, store, events,
                    )
                    .await
                }
            };
            failures.absorb(result, [id])?;
        }
    }
    failures.report(events);
    Ok(())
}

pub(super) async fn finish_source_already_gone(
    state: &mut WorkerImapState,
    account: &Account,
    id: MessageId,
    locator: &MessageLocator,
    folder: &Folder,
    delete_plan: DeletePlan,
    store: &StoreHandle,
    events: &flume::Sender<SyncEvent>,
) -> Result<()> {
    match delete_plan {
        DeletePlan::MoveToTrash {
            dest_imap_name,
            trash_id,
        } => {
            let trash_uidnext = snapshot_mailbox_uidnext(state, &dest_imap_name, None)
                .await
                .unwrap_or_default();
            match ensure_selected(state, &dest_imap_name).await {
                Ok(()) => {
                    if let Ok(Some(dest_uid)) =
                        resolve_moved_uid(state, locator.message_id_hdr.as_deref(), trash_uidnext)
                            .await
                    {
                        match store
                            .rehome_message(id, trash_id, dest_uid, Some(Utc::now()))
                            .await
                        {
                            Ok(true) => {}
                            Ok(false) => {
                                store.mark_deleted(id).await?;
                            }
                            Err(err) => {
                                warn!(?err, "rehome_message failed after source UID gone");
                                store.mark_deleted(id).await?;
                            }
                        }
                    } else {
                        store.mark_deleted(id).await?;
                    }
                }
                Err(_) => {
                    store.mark_deleted(id).await?;
                }
            }
        }
        DeletePlan::RemoveFromMailbox => {
            store.mark_deleted(id).await?;
        }
    }

    let _ = events.send(SyncEvent::EnvelopeRemoved { id });
    if let Err(err) = persist_folder_unread(account, folder.id, store, events).await {
        warn!(?err, "persist_folder_unread failed after delete reconcile");
    }
    if let Err(err) = emit_unread_counts(store, events).await {
        warn!(?err, "emit_unread_counts failed after delete reconcile");
    }
    Ok(())
}

pub(super) fn reconcile_unconfirmed_ids(
    ids: &[MessageId],
    located: &HashSet<MessageId>,
    confirmed: &HashSet<MessageId>,
) -> Vec<MessageId> {
    ids.iter()
        .copied()
        .filter(|id| located.contains(id) && !confirmed.contains(id))
        .collect()
}

#[expect(clippy::too_many_lines)]
pub(super) async fn reconcile_delete_messages(
    state: &mut WorkerImapState,
    account: &Account,
    ids: Vec<MessageId>,
    store: &StoreHandle,
    events: &flume::Sender<SyncEvent>,
) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let Some((folders, by_folder)) =
        load_delete_batch(account, &ids, "reconcile delete messages", store, events).await
    else {
        return Ok(());
    };
    let located: HashSet<MessageId> = by_folder.values().flat_map(|l| locator_ids(l)).collect();
    let mut confirmed: HashSet<MessageId> = HashSet::new();
    let mut failures = DeleteFailures::default();
    // On a disconnect, report what is still unconfirmed before the queue retries.
    let abort = |err: Error, confirmed: &HashSet<MessageId>| {
        let _ = events.send(SyncEvent::MessageDeleteFailed {
            ids: reconcile_unconfirmed_ids(&ids, &located, confirmed),
            reason: err.to_string(),
        });
        err
    };

    for (folder_id, locators) in by_folder {
        let Some(folder) = folders.iter().find(|f| f.id == folder_id) else {
            failures.record("folder not found for message", locator_ids(&locators));
            continue;
        };
        // No SEARCH after a failed SELECT: it would hit the wrong mailbox or a dead link.
        let selected_present = async {
            ensure_selected(state, &folder.imap_name).await?;
            present_uids(state, &locators).await
        };
        let present = match selected_present.await {
            Ok(present) => present,
            Err(err) if is_recoverable_disconnect(&err) => return Err(abort(err, &confirmed)),
            Err(err) => {
                failures.record(err, locator_ids(&locators));
                continue;
            }
        };
        let is_drafts = matches!(folder.special, SpecialUse::Drafts);
        let with_copy = if is_drafts {
            HashSet::new()
        } else {
            match store.live_copy_elsewhere_ids(&locator_ids(&locators)).await {
                Ok(with_copy) => with_copy,
                Err(err) => {
                    failures.record(err, locator_ids(&locators));
                    continue;
                }
            }
        };

        for locator in locators {
            let delete_plan = if is_drafts {
                DeletePlan::RemoveFromMailbox
            } else {
                plan_message_delete(&folders, folder, with_copy.contains(&locator.id))
            };
            // The previous message's finish may have selected Trash.
            if let Err(err) = ensure_selected(state, &folder.imap_name).await {
                if is_recoverable_disconnect(&err) {
                    return Err(abort(err, &confirmed));
                }
                failures.record(err, [locator.id]);
                continue;
            }
            let id = locator.id;
            if !present.contains(&locator.uid) {
                // Already gone from the server: only the local follow-up is left,
                // so even a disconnect here is recorded rather than retried.
                let result = finish_source_already_gone(
                    state,
                    account,
                    id,
                    &locator,
                    folder,
                    delete_plan,
                    store,
                    events,
                )
                .await;
                match result {
                    Ok(()) => {
                        confirmed.insert(id);
                    }
                    Err(err) => failures.record(err, [id]),
                }
                continue;
            }
            let uids = vec![locator.uid];
            let result = apply_folder_uid_deletes_with_plan(
                state,
                account,
                folder,
                folder_id,
                uids,
                delete_plan,
                &folders,
                store,
                events,
            )
            .await;
            match result {
                Ok(_) => {
                    confirmed.insert(id);
                }
                Err(err) if is_recoverable_disconnect(&err) => {
                    return Err(abort(err, &confirmed));
                }
                Err(err) => failures.record(err, [locator.id]),
            }
        }
    }
    failures.report(events);
    Ok(())
}

pub(super) async fn undelete_message(
    state: &mut WorkerImapState,
    account: &Account,
    id: MessageId,
    dest: FolderId,
    store: &StoreHandle,
    events: &flume::Sender<SyncEvent>,
) -> Result<()> {
    let stored = load_message(store, id).await?;

    if stored.folder_id == dest {
        return Ok(());
    }

    let folders = store.list_folders(account.id).await?;
    let source_folder = folder_of(&folders, &stored)?;
    let dest_folder = folders
        .iter()
        .find(|f| f.id == dest)
        .ok_or_else(|| Error::Store("destination folder not found".to_string()))?;

    let dest_name = dest_folder.imap_name.clone();
    let dest_uidnext = snapshot_mailbox_uidnext(state, &dest_name, dest_folder.uidnext).await?;
    let source_folder_id = source_folder.id;

    if let Err(err) = uid_move_from_selected(
        state,
        source_folder,
        stored.uid,
        dest_folder,
        account,
        None,
        store,
        events,
    )
    .await
    {
        if let Err(emit_err) = emit_folder_envelopes(store, source_folder_id, events).await {
            warn!(error = %emit_err, "failed to restore folder list after undelete");
        }
        return Err(err);
    }

    ensure_selected(state, &dest_name).await?;
    let dest_uid = resolve_moved_uid(state, stored.message_id_hdr.as_deref(), dest_uidnext)
        .await?
        .ok_or_else(|| {
            Error::Imap("could not resolve destination UID after undelete MOVE".into())
        })?;
    let rehomed = store.rehome_message(id, dest, dest_uid, None).await?;
    if !rehomed {
        return Err(Error::Store(
            "could not rehome after undelete MOVE".to_string(),
        ));
    }

    let _ = events.send(SyncEvent::EnvelopeRemoved { id });
    select_folder(store, dest, list_mode(), events).await?;
    if matches!(dest_folder.special, SpecialUse::Inbox) {
        refresh_virtual_inboxes(store, events).await?;
    }
    if matches!(source_folder.special, SpecialUse::Trash) {
        select_folder(store, source_folder_id, list_mode(), events).await?;
    }

    persist_folder_unread(account, source_folder_id, store, events).await?;
    persist_folder_unread(account, dest, store, events).await?;
    emit_unread_counts(store, events).await?;
    Ok(())
}

pub(super) async fn mark_gone_chunk_uids(
    state: &mut WorkerImapState,
    chunk_set: &str,
    chunk_uids: &[u32],
    folder_id: FolderId,
    store: &StoreHandle,
) -> Result<(usize, HashSet<u32>)> {
    let still_present = state
        .client_mut()
        .uid_search(&format!("UID {chunk_set}"))
        .await?;
    let still_present_set: HashSet<u32> = still_present.into_iter().collect();
    let chunk_uids_set: HashSet<u32> = chunk_uids.iter().copied().collect();
    let gone: Vec<u32> = chunk_uids_set
        .difference(&still_present_set)
        .copied()
        .collect();
    let removed = if gone.is_empty() {
        0
    } else {
        store.mark_deleted_by_uids(folder_id, gone).await?
    };
    Ok((removed, still_present_set))
}

pub(super) async fn apply_folder_uid_deletes(
    state: &mut WorkerImapState,
    account: &Account,
    folder: &Folder,
    folder_id: FolderId,
    uids: Vec<u32>,
    store: &StoreHandle,
    events: &flume::Sender<SyncEvent>,
) -> Result<(usize, bool)> {
    let folders = store.list_folders(account.id).await?;
    let delete_plan = plan_message_delete(&folders, folder, false);
    apply_folder_uid_deletes_with_plan(
        state,
        account,
        folder,
        folder_id,
        uids,
        delete_plan,
        &folders,
        store,
        events,
    )
    .await
}

#[expect(clippy::too_many_lines)]
pub(super) async fn apply_folder_uid_deletes_with_plan(
    state: &mut WorkerImapState,
    account: &Account,
    folder: &Folder,
    folder_id: FolderId,
    uids: Vec<u32>,
    delete_plan: DeletePlan,
    folders: &[Folder],
    store: &StoreHandle,
    events: &flume::Sender<SyncEvent>,
) -> Result<(usize, bool)> {
    let trash_folder = folders
        .iter()
        .find(|f| f.selectable && matches!(f.special, SpecialUse::Trash))
        .cloned();
    let moved_to_trash = matches!(delete_plan, DeletePlan::MoveToTrash { .. });

    if uids.is_empty() {
        return Ok((0, moved_to_trash));
    }

    let mut trash_uidnext = if let Some(trash) = trash_folder.as_ref() {
        snapshot_mailbox_uidnext(state, &trash.imap_name, trash.uidnext).await?
    } else {
        None
    };

    let mut unique = uids;
    unique.sort_unstable();
    unique.dedup();
    let chunk_sets = format_uid_set_chunks(&unique, 250);
    let mut total_removed = 0usize;
    let mut errors: Vec<String> = Vec::new();

    for (chunk_set, chunk_uids) in chunk_sets.iter().zip(unique.chunks(250)) {
        ensure_selected(state, &folder.imap_name).await?;
        let delete_result = match &delete_plan {
            DeletePlan::MoveToTrash { dest_imap_name, .. } => {
                mark_read_for_trash(state, account, folder, chunk_uids, store, events).await;
                state
                    .client_mut()
                    .uid_move_or_copy_delete_set(chunk_set, dest_imap_name)
                    .await
            }
            DeletePlan::RemoveFromMailbox => state.client_mut().uid_delete_set(chunk_set).await,
        };

        if let Err(err) = delete_result {
            if is_recoverable_disconnect(&err) {
                return Err(err);
            }
            let (removed, still_present) = if let (Some(trash), DeletePlan::MoveToTrash { .. }) =
                (&trash_folder, &delete_plan)
            {
                finish_trash_move_chunk(
                    state,
                    store,
                    chunk_set,
                    chunk_uids,
                    folder_id,
                    trash,
                    trash_uidnext,
                )
                .await?
            } else {
                mark_gone_chunk_uids(state, chunk_set, chunk_uids, folder_id, store).await?
            };
            let _ = (removed, still_present);
            errors.push(imap_error_text(&err));
            continue;
        }

        let (removed, still_present) =
            if let (Some(trash), DeletePlan::MoveToTrash { .. }) = (&trash_folder, &delete_plan) {
                finish_trash_move_chunk(
                    state,
                    store,
                    chunk_set,
                    chunk_uids,
                    folder_id,
                    trash,
                    trash_uidnext,
                )
                .await?
            } else {
                mark_gone_chunk_uids(state, chunk_set, chunk_uids, folder_id, store).await?
            };
        if matches!(delete_plan, DeletePlan::MoveToTrash { .. })
            && let Some(trash) = trash_folder.as_ref()
        {
            trash_uidnext =
                snapshot_mailbox_uidnext(state, &trash.imap_name, trash_uidnext).await?;
        }
        if let DeletePlan::MoveToTrash { dest_imap_name, .. } = &delete_plan
            && removed == 0
            && still_present.len() == chunk_uids.len()
        {
            debug!(%dest_imap_name, "UID MOVE to Trash left all messages in the source folder");
            errors.push(format!(
                "UID MOVE {chunk_set} left all messages in the source folder"
            ));
            continue;
        }
        total_removed += removed;
    }

    replace_folder_envelopes_after_delete(account, folder, folder_id, store, events).await?;
    if let Some(trash) = trash_folder.as_ref() {
        refresh_trash_after_move(account, trash, store, events).await?;
    }
    emit_unread_counts(store, events).await?;
    if !errors.is_empty() {
        return Err(Error::Imap(errors.join("; ")));
    }
    Ok((total_removed, moved_to_trash))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::test_support::{account_with_imap_host, folder_named};
    use alcedo_core::{FolderId, MessageId, SpecialUse};
    use std::collections::{HashMap, HashSet};

    fn ids(n: usize) -> Vec<MessageId> {
        (1..=n as i64).map(MessageId).collect()
    }

    #[test]
    fn delete_failures_record_errors_and_abort_on_disconnect() {
        let ids = ids(3);
        let mut failures = DeleteFailures::default();
        let quota = Err::<(), _>(Error::Imap("NO quota exceeded".into()));
        assert!(matches!(failures.absorb(quota, [ids[0]]), Ok(None)));
        assert!(matches!(failures.absorb(Ok(7), [ids[1]]), Ok(Some(7))));
        let reset = Err::<(), _>(Error::Network("connection reset by peer".into()));
        assert!(failures.absorb(reset, [ids[2]]).is_err());
        assert_eq!(failures.failed, vec![ids[0]]);
        assert_eq!(failures.errors.len(), 1);
    }

    #[test]
    fn delete_failures_report_once_with_every_failed_id() {
        let ids = ids(2);
        let (tx, rx) = flume::unbounded();
        let mut failures = DeleteFailures::default();
        failures.record("folder not found for message", [ids[0]]);
        failures.record("NO busy", [ids[1]]);
        failures.report(&tx);
        match rx.try_recv() {
            Ok(SyncEvent::MessageDeleteFailed {
                ids: failed,
                reason,
            }) => {
                assert_eq!(failed, ids);
                assert_eq!(reason, "folder not found for message; NO busy");
            }
            other => panic!("expected MessageDeleteFailed, got {other:?}"),
        }
        assert!(rx.try_recv().is_err());
        DeleteFailures::default().report(&tx);
        assert!(rx.try_recv().is_err(), "nothing failed, nothing reported");
    }

    #[test]
    fn reconcile_unconfirmed_ids_skips_missing_locators_and_confirmed() {
        let ids = [MessageId(1), MessageId(2), MessageId(3)];
        let located = HashSet::from([MessageId(2), MessageId(3)]);
        let confirmed = HashSet::from([MessageId(2)]);
        assert_eq!(
            reconcile_unconfirmed_ids(&ids, &located, &confirmed),
            vec![MessageId(3)]
        );
    }

    #[test]
    fn assign_remaining_trash_dest_uids_pairs_by_source_uid() {
        let mut map = HashMap::new();
        assign_remaining_trash_dest_uids(
            &mut map,
            vec![(MessageId(2), 20), (MessageId(1), 10)],
            vec![102, 101],
        );
        assert_eq!(map.get(&MessageId(1)), Some(&101));
        assert_eq!(map.get(&MessageId(2)), Some(&102));
    }

    #[test]
    fn assign_remaining_trash_dest_uids_skips_when_available_shorter() {
        let mut map = HashMap::new();
        assign_remaining_trash_dest_uids(
            &mut map,
            vec![(MessageId(1), 10), (MessageId(2), 20)],
            vec![50],
        );
        assert_eq!(map.get(&MessageId(1)), Some(&50));
        assert!(!map.contains_key(&MessageId(2)));
    }

    #[test]
    fn plan_message_delete_moves_only_copy_to_trash() {
        let inbox = folder_named(1, SpecialUse::Inbox, "INBOX", true);
        let folders = vec![
            inbox.clone(),
            folder_named(2, SpecialUse::Trash, "Trash", true),
        ];
        assert!(matches!(
            plan_message_delete(&folders, &inbox, false),
            DeletePlan::MoveToTrash { dest_imap_name, trash_id: FolderId(2) }
                if dest_imap_name == "Trash"
        ));
    }

    #[test]
    fn plan_message_delete_expunges_drafts() {
        let drafts = folder_named(3, SpecialUse::Drafts, "Drafts", true);
        let folders = vec![
            drafts.clone(),
            folder_named(2, SpecialUse::Trash, "Trash", true),
        ];
        assert_eq!(
            plan_message_delete(&folders, &drafts, false),
            DeletePlan::RemoveFromMailbox
        );
    }

    #[test]
    fn plan_message_delete_expunges_copy_when_sibling_exists() {
        let projects = folder_named(3, SpecialUse::Other, "Projects", true);
        let folders = vec![
            folder_named(1, SpecialUse::Inbox, "INBOX", true),
            folder_named(2, SpecialUse::Trash, "Trash", true),
            projects.clone(),
        ];
        assert_eq!(
            plan_message_delete(&folders, &projects, true),
            DeletePlan::RemoveFromMailbox
        );
    }

    #[test]
    fn plan_message_delete_expunges_in_trash() {
        let trash = folder_named(2, SpecialUse::Trash, "Trash", true);
        let folders = vec![
            folder_named(1, SpecialUse::Inbox, "INBOX", true),
            trash.clone(),
        ];
        assert_eq!(
            plan_message_delete(&folders, &trash, false),
            DeletePlan::RemoveFromMailbox
        );
    }

    #[test]
    fn plan_permanent_delete_routes_by_host_and_folder() {
        let trash = folder_named(2, SpecialUse::Trash, "Trash", true);
        let inbox = folder_named(1, SpecialUse::Inbox, "INBOX", true);
        let drafts = folder_named(3, SpecialUse::Drafts, "Drafts", true);
        let junk = folder_named(4, SpecialUse::Junk, "Junk", true);
        let folders_with_trash = vec![inbox.clone(), trash.clone(), drafts.clone(), junk.clone()];
        let other_account = account_with_imap_host("imap.example.com");
        let gmail_account = account_with_imap_host("imap.gmail.com");

        assert_eq!(
            plan_permanent_delete(&other_account, &folders_with_trash, &inbox),
            PermanentPlan::ExpungeHere
        );
        assert_eq!(
            plan_permanent_delete(&other_account, &folders_with_trash, &trash),
            PermanentPlan::ExpungeHere
        );
        assert_eq!(
            plan_permanent_delete(&other_account, &folders_with_trash, &drafts),
            PermanentPlan::ExpungeHere
        );

        assert!(matches!(
            plan_permanent_delete(&gmail_account, &folders_with_trash, &inbox),
            PermanentPlan::PurgeViaTrash {
                trash_id: FolderId(2),
                trash_imap_name,
            } if trash_imap_name == "Trash"
        ));
        assert_eq!(
            plan_permanent_delete(&gmail_account, &folders_with_trash, &trash),
            PermanentPlan::ExpungeHere
        );
        assert_eq!(
            plan_permanent_delete(&gmail_account, &folders_with_trash, &junk),
            PermanentPlan::ExpungeHere
        );

        let gmail_inbox_no_trash = vec![inbox.clone(), drafts.clone(), junk.clone()];
        assert_eq!(
            plan_permanent_delete(&gmail_account, &gmail_inbox_no_trash, &inbox),
            PermanentPlan::ExpungeHere
        );
    }
}
