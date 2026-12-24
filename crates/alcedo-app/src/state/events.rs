//! How engine events change the screen. The account, folder, list, body,
//! remote-image, status, draft-save, send, error, sign-in, identity,
//! envelope-policy, address-book and rules events are claimed; every other
//! event is logged by name and dropped.

use alcedo_core::{
    Account, AccountId, CidInline, FolderId, MessageId, MessageListMode, SyncEvent,
    looks_like_network_failure, normalize_sender_email, redact_url_userinfo,
    should_toast_sync_failure,
};
use alcedo_i18n::tr;
use chrono::{DateTime, TimeZone};

use super::deleting::{self, toasts_patch};
use super::reader::LoadedBody;
use super::reader_extras::{self, reactions, unsubscribe};
use super::{
    AppState, Effect, Outcome, account_page, adding_account, asking, columns, composing, contacts,
    conversations, desktop, drafting, extensions, folder_pane, folding, identities, invites,
    message_windows, notices, overlays, pgp_keys, raw_source, reader_pgp, replying, rules, sending,
    sign_in, signing,
};
use crate::activity_log::is_settled_status;
use crate::contract::{PatchKind, ViewKey};
use crate::mail_document::MailBody;
use crate::message_list::row::conversation_members_ordered;
use crate::sync_errors::{auth_required_toast, sync_error_toast};
use crate::variant_name::variant_name;

#[expect(clippy::too_many_lines)]
pub(super) fn apply<Tz: TimeZone>(
    state: &mut AppState,
    event: SyncEvent,
    now: &DateTime<Tz>,
) -> Outcome {
    let mut out = Outcome::default();
    folder_pane::engine_event(state, matches!(event, SyncEvent::AccountAdded(_)), &mut out);
    desktop::engine_event(state, &event, &mut out);
    match event {
        SyncEvent::IdentitiesUpdated {
            account,
            identities: list,
        } => {
            composing::identities_updated(state, account, list, &mut out);
        }
        SyncEvent::SmtpEnvelopePolicy { account, policy } => {
            identities::policy_updated(state, account, policy);
        }
        SyncEvent::AccountAdded(account) => {
            let (id, email) = (account.id, account.email.clone());
            account_known(state, account, &mut out);
            adding_account::account_added(state, id, &email, &mut out);
        }
        SyncEvent::AccountUpdated(account) => {
            let saved = account.clone();
            // Saved with a new password or new tokens: GNOME takes the
            // sign-in notice down at once. A refusal brings it back.
            sign_in_settled(state, saved.id, &mut out);
            account_known(state, account, &mut out);
            account_page::account_updated(state, &saved, &mut out);
        }
        SyncEvent::AccountRemoved(account) => {
            let email = state
                .accounts
                .iter()
                .find(|known| known.id == account)
                .map(|known| known.email.clone());
            remove_account(state, account, now, &mut out);
            rules::account_removed(state, account);
            pgp_keys::account_removed(state, account);
            sign_in::account_removed(state, account, &mut out);
            sending::account_removed(state, account, &mut out);
            composing::accounts_changed(state, &mut out);
            if state.accounts.is_empty() {
                out.patch(PatchKind::ListChanged {
                    list: state.list_meta(),
                });
            }
            // The engine also answers a remove of an account it no longer
            // has (a second Remove): that one is not said again.
            if let Some(email) = email {
                account_page::account_removed(state, &email, &mut out);
            }
        }
        // The search field and the recipient fields ask when they need them.
        SyncEvent::ContactsChanged { contacts, groups } => {
            contacts::contacts_changed(state, contacts, groups, &mut out);
            extensions::mail_changed(state, &mut out);
        }
        SyncEvent::RulesUpdated {
            account,
            rules: list,
            server_rules,
            preview,
        } => rules::rules_updated(state, account, list, server_rules, preview),
        SyncEvent::SentRecipientsChanged { addresses } => state.sent_recipients = addresses,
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
        SyncEvent::EnvelopesReplaced { envelopes, kind } => {
            let mode = MessageListMode::Flat;
            conversations::list_replaced(state, envelopes, kind, mode, now, &mut out);
        }
        SyncEvent::ConversationsReplaced {
            conversations,
            kind,
        } => {
            let envelopes = conversations
                .iter()
                .flat_map(|conversation| conversation_members_ordered(conversation).to_vec())
                .collect();
            let mode = MessageListMode::Conversation;
            conversations::list_replaced(state, envelopes, kind, mode, now, &mut out);
        }
        SyncEvent::EnvelopesAppended { folder, envelopes } => {
            conversations::folder_appended(state, folder, envelopes, now, &mut out);
        }
        SyncEvent::EnvelopeUpdated(envelope) => {
            let id = envelope.id;
            message_windows::envelope_updated(state, &envelope, now, &mut out);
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
            message_windows::messages_left(state, [&id], &mut out);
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
            extensions::mail_changed(state, &mut out);
        }
        SyncEvent::BodyReady {
            id,
            html,
            text,
            cids,
            attachments,
            allow_remote_images,
            list_unsubscribe,
            message_id_hdr,
            references_hdr,
            attachments_pending,
            pgp,
            ..
        } => {
            reader_extras::any_body_arrived(state, id, &html, &text, &mut out);
            if state.reader_of(id).is_none() {
                // A prefetched body, or the user moved on.
                return out;
            }
            invites::body_arrived(state, id, &attachments, &cids);
            let mail = MailBody::new(html, text, &cid_pairs(&cids));
            let mail = reader_extras::body_arrived(state, id, mail, &mut out);
            let body = LoadedBody {
                has_remote_images: mail.has_remote_images(),
                mail,
                attachments_pending: attachments_pending && attachments.is_empty(),
                attachments,
                list_unsubscribe: list_unsubscribe.filter(|list| list.has_action()),
                pgp,
                engine_allows_remote: allow_remote_images,
                message_id_header: message_id_hdr,
                references_header: references_hdr,
                document: None,
            };
            let mut readers: Vec<_> = state.readers_of_mut(id).collect();
            let last = readers.pop();
            for reader in readers {
                reader.body = Some(body.clone());
            }
            if let Some(reader) = last {
                reader.body = Some(body);
            }
            // The attachment bytes, the list's paperclip and a waiting reply
            // follow the main window's open message only.
            if state.open_id() == Some(id) {
                let cids = desktop::attachments_open::body_arrived(state, id, cids, &mut out);
                if !cids.is_empty() {
                    out.effects.push(Effect::StoreInlineImages { images: cids });
                }
                if mark_listed_attachments(state, id) {
                    out.patch(PatchKind::ListChanged {
                        list: state.list_meta(),
                    });
                }
            } else if !cids.is_empty() {
                out.effects.push(Effect::StoreInlineImages { images: cids });
            }
            state.refresh_document(now, &mut out);
            replying::body_arrived(state, id, now, &mut out);
        }
        SyncEvent::ImapDraftSaved {
            account,
            draft,
            replaced_newer,
            removed_missing,
            kept_newer,
            save_detail: _,
        } => {
            let notes = drafting::SaveNotes {
                kept_newer,
                replaced_newer,
                removed_missing,
            };
            state.imap_draft_saved(account, &draft, notes, &mut out);
        }
        SyncEvent::ImapDraftSaveFailed { message } => {
            state.imap_draft_save_failed(&message, &mut out);
        }
        SyncEvent::ImapDraftReady { message_id, draft } => {
            drafting::draft_ready(state, message_id, draft, &mut out);
        }
        SyncEvent::SendProgress {
            id: _,
            state: progress,
        } => {
            sending::progress(state, progress, &mut out);
        }
        SyncEvent::QueuedSendsRecovered(sends) => sending::recovered(state, sends, &mut out),
        SyncEvent::SignaturesUpdated { account, signature } => {
            signing::signature_updated(state, account, signature);
        }
        SyncEvent::SnippetsUpdated { snippets } => {
            signing::snippets_updated(state, snippets, &mut out);
        }
        SyncEvent::CatchAllDomainsUpdated { account, domains } => {
            composing::catch_all_updated(state, account, domains.clone());
            identities::domains_updated(state, account, domains);
        }
        SyncEvent::RemoteImageSendersChanged { emails } => {
            state.remote_senders = emails
                .iter()
                .filter_map(|email| normalize_sender_email(email))
                .collect();
            state.refresh_document(now, &mut out);
        }
        SyncEvent::Status { account, text } => account_status(state, account, text, now, &mut out),
        SyncEvent::Error { account, message } => {
            folding::engine_failed(state, account, &mut out);
            // An undo the engine could not do sends no list; stop holding its
            // rows so the next list decides. Another account's error says
            // nothing about them.
            release_held_rows(state, account);
            if state.removals.move_failed(account) {
                out.patch(toasts_patch(state));
            }
            contacts::engine_refused(state, account, &message, &mut out);
            rules::engine_refused(state, account, &message);
            engine_error(state, account, &message, &mut out);
        }
        SyncEvent::MessageDeleteFailed { ids, reason } => {
            deleting::delete_failed(state, &ids, &reason, &mut out);
        }
        SyncEvent::AuthRequired { account, message } => {
            let first_time = state
                .auth_required
                .insert(account, message.clone())
                .is_none();
            out.patch(PatchKind::AuthRequired {
                notices: state.auth_dtos(),
            });
            if first_time {
                sign_in_lost(state, account, &message, &mut out);
            }
        }
        SyncEvent::PgpState(keys) => pgp_keys::state_updated(state, keys, &mut out),
        SyncEvent::PgpPublicKey {
            account,
            armored,
            fingerprint,
        } => pgp_keys::public_key_ready(state, account, fingerprint, armored, &mut out),
        SyncEvent::PgpAutocryptOffer {
            message_id,
            email,
            fingerprint: _,
            armored,
        } => reader_pgp::autocrypt_offer(state, message_id, email, armored, &mut out),
        SyncEvent::RawMessageReady { id, raw } => raw_source::raw_ready(state, id, raw, &mut out),
        SyncEvent::UnsubscribeFinished { id, ok, message } => {
            unsubscribe::finished(state, id, ok, message, &mut out);
        }
        SyncEvent::ReactionsLoaded { target_id, people } => {
            reactions::loaded(state, target_id, people, &mut out);
        }
        SyncEvent::ReactionReceived {
            reaction_id,
            target_id,
            emoji,
            from_name,
            subject,
            notify,
        } => reactions::received(
            state,
            reactions::ReactionArrived {
                reaction: reaction_id,
                target: target_id,
                emoji,
                from_name,
                subject,
                notify,
            },
            &mut out,
        ),
        SyncEvent::ReactionOriginalReady {
            reaction_id,
            target_id,
            subject,
            text,
            html,
        } => {
            reactions::original_ready(state, reaction_id, target_id, subject, text, html, &mut out)
        }
        SyncEvent::Extension(message) => extensions::engine_event(state, message, &mut out),
        other => {
            tracing::debug!(
                event = variant_name(&other),
                "desktop: event not handled yet"
            );
        }
    }
    desktop::engine_event_done(state, now, &mut out);
    out
}

/// An account the engine announced, new or changed.
fn account_known(state: &mut AppState, account: Account, out: &mut Outcome) {
    let is_first = state.accounts.is_empty();
    let id = account.id;
    let is_new = match state.accounts.iter_mut().find(|a| a.id == id) {
        Some(slot) => {
            *slot = account;
            false
        }
        None => {
            state.accounts.push(account);
            true
        }
    };
    out.patch(PatchKind::Accounts {
        accounts: state.account_dtos(),
    });
    // The folder pane shows every account, as GNOME's does, also one with no
    // folders yet (a login the server refused): its heading needs a tree.
    if is_new {
        out.patch(PatchKind::FolderTree {
            tree: state.folder_tree_dto(id),
        });
    }
    columns::names_changed(state, out);
    composing::accounts_changed(state, out);
    drafting::ask_about_recovered(state, out);
    sending::ask_about_queued(state, out);
    // Compose comes on with the first account; the toolbar only changes with
    // a list patch.
    if is_first {
        out.patch(PatchKind::ListChanged {
            list: state.list_meta(),
        });
    }
}

/// Stop holding the rows Undo restored in `account`, or in every account when
/// the error names none.
fn release_held_rows(state: &mut AppState, account: Option<AccountId>) {
    let Some(account) = account else {
        state.restoring.clear();
        return;
    };
    let theirs: Vec<MessageId> = state
        .restoring
        .ids()
        .filter(|id| {
            state
                .list
                .find(*id)
                .is_none_or(|envelope| envelope.account_id == account)
        })
        .collect();
    state.restoring.release(&theirs);
}

/// An account's sync status. Every account's status is written to the log; the
/// bar follows the one the folder on screen belongs to, or all with
/// Everything. A finished sync ends the account's sign-in notice and its
/// network outage, and, on the bar, is the last sync.
fn account_status<Tz: TimeZone>(
    state: &mut AppState,
    account: AccountId,
    text: String,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    let settled = is_settled_status(&text);
    if settled {
        state.network_error_toasted.remove(&Some(account));
        sign_in_settled(state, account, out);
    }
    state.record_account_status(account, &text);
    if !state.status_follows(account) {
        return;
    }
    if settled {
        state.last_sync = Some(now.to_utc());
    }
    state.sync_status = Some(text);
    out.patch(PatchKind::Status {
        status: state.status_dto(),
    });
}

/// An error the engine reported: always in the log, and in a toast unless it is
/// a network failure that is not worth one (see `should_toast_sync_failure`).
/// The error shows once and goes with its toast; nothing stays on screen.
fn engine_error(
    state: &mut AppState,
    account: Option<AccountId>,
    message: &str,
    out: &mut Outcome,
) {
    let email = account
        .and_then(|id| state.accounts.iter().find(|a| a.id == id))
        .map(|a| a.email.clone());
    let toast = sync_error_toast(email.as_deref(), message);
    account_page::engine_refused(state, account, message, &toast);
    pgp_keys::engine_refused(state, account, message, &toast);
    let title = redact_url_userinfo(message);
    state.record_sync_failure(account, &title, message);
    let elapsed = state.utc_now() - state.started_at.unwrap_or_else(|| state.utc_now());
    let already = state.network_error_toasted.contains(&account);
    let network_up = desktop::network_is_up(state);
    let worth_a_toast = should_toast_sync_failure(
        message,
        network_up,
        elapsed.to_std().unwrap_or_default(),
        already,
    );
    if !desktop::take_command_mark(state, account) && !worth_a_toast {
        return;
    }
    if looks_like_network_failure(message) {
        state.network_error_toasted.insert(account);
    }
    notices::say(state, toast, out);
}

/// An account that has to sign in again: a toast and a line in the log.
fn sign_in_lost(state: &mut AppState, account: AccountId, message: &str, out: &mut Outcome) {
    let email = state
        .accounts
        .iter()
        .find(|a| a.id == account)
        .map_or_else(|| tr!("Account"), |a| a.email.clone());
    let toast = auth_required_toast(&email, message);
    state.record_sync_failure(Some(account), &toast, message);
    notices::say(state, toast, out);
}

/// `account` no longer has to sign in again: its notice goes.
fn sign_in_settled(state: &mut AppState, account: AccountId, out: &mut Outcome) {
    if state.auth_required.remove(&account).is_some() {
        out.patch(PatchKind::AuthRequired {
            notices: state.auth_dtos(),
        });
    }
}

/// A menu or dialog open on the folders must show what is there now.
fn redraw_folder_overlays(state: &mut AppState, out: &mut Outcome) {
    if state.overlays.folder_menu_target().is_some() {
        out.patch(overlays::menu_patch(state));
    }
    if state.overlays.editor.is_some() {
        out.patch(PatchKind::FolderEditor {
            editor: state.folder_editor_dto(),
        });
    }
    asking::redraw(state, out);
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
    // Its mail left the store: a window showing one closes (decision 12).
    let windows_of_account: Vec<_> = state
        .window_readers
        .iter()
        .filter(|(_, reader)| {
            reader
                .pinned
                .as_ref()
                .is_some_and(|envelope| envelope.account_id == account)
        })
        .map(|(id, _)| *id)
        .collect();
    message_windows::messages_left(state, &windows_of_account, out);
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
    // The view goes where GNOME goes, to Everything, when it was one of the
    // account's folders, or a search begun in one.
    let showed_the_account = match state.view {
        ViewKey::Folder { id } => folder_ids.contains(&id),
        ViewKey::Search => matches!(
            state.search_origin(),
            Some(ViewKey::Folder { id }) if folder_ids.contains(&id)
        ),
        // The extension changes its own list (its rules hear of the account).
        ViewKey::Everything | ViewKey::Extension { .. } => false,
    };
    if showed_the_account {
        super::intents::switch_view(state, ViewKey::Everything, out);
        folding::remember_view(state, out);
    } else {
        state.list.retain(|envelope| envelope.account_id != account);
        state.settle_list(now, out);
    }
    folding::account_removed(state, account, now, out);
    if state.removals.account_removed(account) {
        out.patch(toasts_patch(state));
    }
    redraw_folder_overlays(state, out);
}
