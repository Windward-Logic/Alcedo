//! How engine events change the screen. Phase 1 claims the account, folder,
//! list, body, remote-image, status, error and sign-in events; every other
//! event is logged by name and dropped.

use alcedo_core::{AccountId, CidInline, FolderId, MessageId, SyncEvent, normalize_sender_email};
use chrono::{DateTime, TimeZone};

use super::deleting::{self, toasts_patch};
use super::list::list_kind_matches_view;
use super::reader::LoadedBody;
use super::{AppState, Effect, Outcome, columns, folding, overlays};
use crate::contract::{PatchKind, ViewKey};
use crate::mail_document::MailBody;
use crate::variant_name::variant_name;

/// Raw status the sync worker sends when an account is up to date.
const IDLE_STATUS: &str = "IDLE";

pub(super) fn apply<Tz: TimeZone>(
    state: &mut AppState,
    event: SyncEvent,
    now: &DateTime<Tz>,
) -> Outcome {
    let mut out = Outcome::default();
    match event {
        SyncEvent::AccountAdded(account) | SyncEvent::AccountUpdated(account) => {
            match state.accounts.iter_mut().find(|a| a.id == account.id) {
                Some(slot) => *slot = account,
                None => state.accounts.push(account),
            }
            out.patch(PatchKind::Accounts {
                accounts: state.account_dtos(),
            });
            columns::names_changed(state, &mut out);
        }
        SyncEvent::AccountRemoved(account) => remove_account(state, account, now, &mut out),
        SyncEvent::FoldersUpdated { account, folders } => {
            let before: Vec<FolderId> = state
                .account_folders(account)
                .iter()
                .map(|f| f.id)
                .collect();
            state.folders.insert(account, folders);
            out.patch(PatchKind::FolderTree {
                tree: state.folder_tree_dto(account),
            });
            check_restored_folder(state, &mut out);
            folding::folders_updated(state, account, &before, now, &mut out);
            columns::names_changed(state, &mut out);
            redraw_folder_overlays(state, &mut out);
            out.patch(PatchKind::Status {
                status: state.status_dto(),
            });
        }
        SyncEvent::FolderDeleteFinished {
            folder,
            removed,
            moved_to_trash,
        } => folding::date_delete_finished(state, folder, removed, moved_to_trash, &mut out),
        SyncEvent::EnvelopesReplaced {
            mut envelopes,
            kind,
        } => {
            // Before the view check: a list for another view can still show
            // that a delete is done.
            deleting::confirm_from_replacement(state, kind, &envelopes, &mut out);
            state.removals.listed(&envelopes);
            if !list_kind_matches_view(state.view, kind) {
                return out;
            }
            // A folder's first answer can be empty while the engine fetches.
            if !envelopes.is_empty() || state.view == ViewKey::Everything {
                state.awaiting_list = None;
            }
            deleting::prepare_rows(state, &mut envelopes, None);
            let order = state.list_order();
            state.list.replace(envelopes, order);
            state.settle_list(now, &mut out);
        }
        SyncEvent::EnvelopesAppended {
            folder,
            mut envelopes,
        } => {
            // The engine sends the folder's whole list again, not only new mail.
            state.removals.listed(&envelopes);
            if !state.view_covers(folder) {
                return out;
            }
            deleting::confirm_from_folder(state, folder, &envelopes, &mut out);
            deleting::prepare_rows(state, &mut envelopes, Some(folder));
            if state.view == ViewKey::Everything {
                state.list.merge_folder(folder, envelopes);
            } else {
                state.awaiting_list = None;
                let order = state.list_order();
                state.list.replace(envelopes, order);
            }
            state.settle_list(now, &mut out);
        }
        SyncEvent::EnvelopeUpdated(envelope) => {
            let id = envelope.id;
            if !state.list.update(envelope) {
                return out;
            }
            out.patch(PatchKind::ListChanged {
                list: state.list_meta(),
            });
            out.patch(PatchKind::Status {
                status: state.status_dto(),
            });
            if state.reader.as_ref().is_some_and(|r| r.id == id) {
                out.patch(PatchKind::Reader {
                    reader: state.reader_dto(now),
                });
            }
        }
        SyncEvent::EnvelopeRemoved { id } => {
            if state.restoring.is_move_back(id) {
                return out;
            }
            deleting::confirm_removed(state, id, &mut out);
            let next = state.list.neighbour_of(id);
            let was_only = state.selection.single() == Some(id);
            let had_focus = state.selection.focus() == Some(id);
            if !state.list.remove(id) {
                return out;
            }
            if was_only && let Some(next) = next {
                state.selection.replace(&[next]);
            } else if had_focus {
                state.selection.set_focus(next);
            }
            // Not `settle_list`: as in GNOME, a removal never selects a row for
            // someone who cleared the selection, which would mark it read.
            state.drop_unlisted_selection();
            state.show_selection(now, &mut out);
        }
        SyncEvent::UnreadCounts {
            account,
            inbox,
            total,
        } => {
            state.unread.insert(account, (inbox, total));
            out.patch(PatchKind::Unread {
                unread: state.unread_dtos(),
            });
        }
        SyncEvent::BodyReady {
            id,
            html,
            text,
            cids,
            attachments,
            allow_remote_images,
            list_unsubscribe,
            attachments_pending,
            ..
        } => {
            let Some(reader) = state.reader.as_mut().filter(|reader| reader.id == id) else {
                // A prefetched body, or the user moved on.
                return out;
            };
            let mail = MailBody::new(html, text, &cid_pairs(&cids));
            reader.body = Some(LoadedBody {
                has_remote_images: mail.has_remote_images(),
                mail,
                attachments_pending: attachments_pending && attachments.is_empty(),
                attachments,
                unsubscribe_available: list_unsubscribe.is_some_and(|list| list.has_action()),
                engine_allows_remote: allow_remote_images,
                document: None,
            });
            if !cids.is_empty() {
                out.effects.push(Effect::StoreInlineImages { images: cids });
            }
            if mark_listed_attachments(state, id) {
                out.patch(PatchKind::ListChanged {
                    list: state.list_meta(),
                });
            }
            state.refresh_document(now, &mut out);
        }
        SyncEvent::RemoteImageSendersChanged { emails } => {
            state.remote_senders = emails
                .iter()
                .filter_map(|email| normalize_sender_email(email))
                .collect();
            state.refresh_document(now, &mut out);
        }
        SyncEvent::Status { account, text } => {
            if text.trim().eq_ignore_ascii_case(IDLE_STATUS) {
                state.last_sync = Some(now.to_utc());
                if state.auth_required.remove(&account).is_some() {
                    out.patch(PatchKind::AuthRequired {
                        notices: state.auth_dtos(),
                    });
                }
            }
            state.sync_status = Some(text);
            out.patch(PatchKind::Status {
                status: state.status_dto(),
            });
        }
        SyncEvent::Error { account, message } => {
            folding::engine_failed(state, account, &mut out);
            // An undo the engine could not do sends no list; stop holding its
            // rows so the next list decides.
            state.restoring.clear();
            if state.removals.move_failed() {
                out.patch(toasts_patch(state));
            }
            out.patch(PatchKind::Error { message });
        }
        SyncEvent::MessageDeleteFailed { ids, reason } => {
            deleting::delete_failed(state, &ids, &reason, &mut out);
        }
        SyncEvent::AuthRequired { account, message } => {
            state.auth_required.insert(account, message);
            out.patch(PatchKind::AuthRequired {
                notices: state.auth_dtos(),
            });
        }
        other => {
            tracing::debug!(
                event = variant_name(&other),
                "desktop: event not handled yet"
            );
        }
    }
    out
}

/// A menu or dialog open on the folders must show what is there now.
fn redraw_folder_overlays(state: &AppState, out: &mut Outcome) {
    if state.overlays.folder_menu_target().is_some() {
        out.patch(overlays::menu_patch(state));
    }
    if state.overlays.editor.is_some() {
        out.patch(PatchKind::FolderEditor {
            editor: state.folder_editor_dto(),
        });
    }
    if state.overlays.question.is_some() {
        out.patch(PatchKind::Confirm {
            confirm: state.confirm_dto(),
        });
    }
}

/// The folder reopened from settings may be gone. Once every account has
/// sent its folders and none has it, show "Everything" instead of an empty,
/// unnamed list (GNOME's `resolve_startup_selection` falls back the same way).
/// An account with no folders at all never sends a list, so the check then
/// waits; one click still recovers.
fn check_restored_folder(state: &mut AppState, out: &mut Outcome) {
    let Some(id) = state.restoring_folder else {
        return;
    };
    if state.folder(id).is_some() {
        state.restoring_folder = None;
        return;
    }
    let all_known = !state.accounts.is_empty()
        && state
            .accounts
            .iter()
            .all(|account| state.folders.contains_key(&account.id));
    if all_known {
        state.restoring_folder = None;
        tracing::debug!("the reopened folder no longer exists; showing Everything");
        super::intents::switch_view(state, ViewKey::Everything, out);
    }
}

fn cid_pairs(cids: &[CidInline]) -> Vec<(Option<String>, String)> {
    cids.iter()
        .map(|inline| (inline.cid.clone(), inline.sha256.clone()))
        .collect()
}

/// The body showed attachments the list row did not know about (GNOME's
/// `set_listed_has_attachments`). Returns true when the row changed.
fn mark_listed_attachments(state: &mut AppState, id: MessageId) -> bool {
    let has_files = state
        .reader
        .as_ref()
        .and_then(|reader| reader.body.as_ref())
        .is_some_and(|body| !body.attachments.is_empty() || body.attachments_pending);
    let row_knows = state.list.find(id).is_some_and(|e| e.has_attachments);
    has_files
        && !row_knows
        && state
            .list
            .edit(id, |envelope| envelope.has_attachments = true)
}

fn remove_account<Tz: TimeZone>(
    state: &mut AppState,
    account: AccountId,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    let folder_ids: Vec<_> = state
        .folders
        .remove(&account)
        .unwrap_or_default()
        .into_iter()
        .map(|folder| folder.id)
        .collect();
    state.accounts.retain(|a| a.id != account);
    state.unread.remove(&account);
    let had_notice = state.auth_required.remove(&account).is_some();
    out.patch(PatchKind::Accounts {
        accounts: state.account_dtos(),
    });
    out.patch(PatchKind::FolderTreeRemoved { account });
    out.patch(PatchKind::Unread {
        unread: state.unread_dtos(),
    });
    if had_notice {
        out.patch(PatchKind::AuthRequired {
            notices: state.auth_dtos(),
        });
    }
    match state.view {
        ViewKey::Folder { id } if folder_ids.contains(&id) => {
            super::intents::switch_view(state, ViewKey::Everything, out);
            folding::remember_view(state, out);
        }
        _ => {
            state.list.retain(|envelope| envelope.account_id != account);
            state.settle_list(now, out);
        }
    }
    folding::account_removed(state, account, now, out);
    redraw_folder_overlays(state, out);
}
