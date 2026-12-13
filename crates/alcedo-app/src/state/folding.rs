//! Folder operations: what each folder command sends, what changes on screen
//! at once, and how the engine's answers move the view. It also keeps what the
//! folder lists are still awaited for.

use std::collections::HashSet;

use alcedo_core::{
    AccountId, Folder, FolderId, MessageId, UiCommand, folder_delimiter_for_parent,
    folder_is_mutable, join_mailbox_path,
};
use chrono::{DateTime, NaiveDate, TimeZone};

use super::deleting::toasts_patch;
use super::{AppState, IntentError, Outcome, intents, settings};
use crate::contract::{LastFolder, PatchKind, ViewKey};
use crate::folder_bar::find_default_folder;
use crate::folder_editor::{FolderEditorSubmit, parent_imap};
use crate::folder_text::{delete_before_done, delete_before_running};
use crate::startup_selection::resolve_startup_selection;

#[derive(Debug)]
struct DateDelete {
    folder: FolderId,
    account: AccountId,
    through: NaiveDate,
}

#[derive(Debug, Default)]
pub(super) struct FolderWork {
    /// The saved folder not yet seen in any folder list: account and path.
    /// While set, no row is selected on its own, so no mail is marked read in
    /// a view the user did not leave.
    pending_restore: Option<(AccountId, String)>,
    date_delete: Option<DateDelete>,
    /// A folder just created, to open once it is listed: account and path.
    created: Option<(AccountId, String)>,
    /// An account chosen in the picker whose folders have not arrived: its
    /// default folder opens when they do. Any view the person chooses first
    /// ends the wait.
    pub(super) pending_account: Option<AccountId>,
}

impl FolderWork {
    pub(super) fn restoring(pending_restore: Option<(AccountId, String)>) -> Self {
        Self {
            pending_restore,
            ..Self::default()
        }
    }

    pub(super) fn is_restore_pending(&self) -> bool {
        self.pending_restore.is_some()
    }

    /// The user chose a view; the saved one is no longer wanted.
    pub(super) fn end_restore(&mut self) {
        self.pending_restore = None;
        self.pending_account = None;
    }
}

impl AppState {
    pub(super) fn is_date_deleting(&self, folder: FolderId) -> bool {
        self.folder_work
            .date_delete
            .as_ref()
            .is_some_and(|pending| pending.folder == folder)
    }

    /// Only one date delete runs at a time, in any folder.
    pub(super) fn is_date_delete_running(&self) -> bool {
        self.folder_work.date_delete.is_some()
    }

    /// The saved form of `view`: a folder by account and path when its list
    /// has arrived.
    pub(super) fn last_folder_for(&self, view: ViewKey) -> LastFolder {
        match view {
            // A search is not reopened (`remember_view` skips it).
            ViewKey::Everything | ViewKey::Search => LastFolder::Everything,
            ViewKey::Folder { id } => match self.folder(id) {
                Some(folder) => LastFolder::Mailbox {
                    account: folder.account_id,
                    path: folder.imap_name.clone(),
                },
                None => LastFolder::Folder { id },
            },
        }
    }
}

/// Save the view on screen as the one to reopen, if it differs.
pub(super) fn remember_view(state: &mut AppState, out: &mut Outcome) {
    if state.view == ViewKey::Search {
        return;
    }
    let last = Some(state.last_folder_for(state.view));
    if state.settings.last_folder != last {
        state.settings.last_folder = last;
        settings::save(state, out);
    }
}

pub(super) fn create_folder(state: &mut AppState, submit: FolderEditorSubmit, out: &mut Outcome) {
    let folders = state.folders.get(&submit.account);
    let folders = folders.map(Vec::as_slice).unwrap_or(&[]);
    let delimiter = folder_delimiter_for_parent(folders, submit.parent);
    let path = join_mailbox_path(
        parent_imap(folders, submit.parent),
        &delimiter,
        &submit.name,
    );
    state.folder_work.created = Some((submit.account, path));
    out.commands.push(UiCommand::CreateFolder {
        account: submit.account,
        parent: submit.parent,
        name: submit.name,
    });
}

pub(super) fn delete_folder(state: &mut AppState, folder: FolderId, out: &mut Outcome) {
    if state.folder(folder).is_some_and(folder_is_mutable) {
        out.commands.push(UiCommand::DeleteFolder(folder));
    }
}

fn is_selectable(state: &AppState, folder: FolderId) -> bool {
    state.folder(folder).is_some_and(|folder| folder.selectable)
}

pub(super) fn empty_folder(state: &mut AppState, folder: FolderId, out: &mut Outcome) {
    if is_selectable(state, folder) && !state.is_date_deleting(folder) {
        out.commands.push(UiCommand::EmptyFolder(folder));
    }
}

/// One date delete runs at a time, as in GNOME; its toast stays until the
/// engine answers.
pub(super) fn delete_before(
    state: &mut AppState,
    folder: FolderId,
    through: NaiveDate,
    out: &mut Outcome,
) {
    let Some(account) = state
        .folder(folder)
        .filter(|folder| folder.selectable)
        .map(|folder| folder.account_id)
    else {
        return;
    };
    if state.is_date_delete_running() {
        return;
    }
    state.folder_work.date_delete = Some(DateDelete {
        folder,
        account,
        through,
    });
    state.removals.running(delete_before_running(through));
    out.patch(toasts_patch(state));
    out.commands
        .push(UiCommand::DeleteFolderOnOrBefore { folder, through });
}

pub(super) fn date_delete_finished(
    state: &mut AppState,
    folder: FolderId,
    removed: usize,
    moved_to_trash: bool,
    out: &mut Outcome,
) {
    let Some(pending) = state
        .folder_work
        .date_delete
        .take_if(|pending| pending.folder == folder)
    else {
        return;
    };
    state
        .removals
        .finished(delete_before_done(pending.through, removed, moved_to_trash));
    out.patch(toasts_patch(state));
}

/// An engine error ends the waits it may be about: one for its account, or
/// every wait when it names none.
pub(super) fn engine_failed(state: &mut AppState, account: Option<AccountId>, out: &mut Outcome) {
    let about = |owner: AccountId| account.is_none_or(|account| account == owner);
    if state
        .folder_work
        .date_delete
        .as_ref()
        .is_some_and(|pending| about(pending.account))
    {
        end_date_delete(state, out);
    }
    if state
        .folder_work
        .created
        .as_ref()
        .is_some_and(|(owner, _)| about(*owner))
    {
        state.folder_work.created = None;
    }
}

/// Stop waiting for the date delete and take its toast down.
fn end_date_delete(state: &mut AppState, out: &mut Outcome) {
    state.folder_work.date_delete = None;
    state.removals.running_ended();
    out.patch(toasts_patch(state));
}

/// The folders to mark read in `view`: itself, or every inbox.
fn folders_of(state: &AppState, view: ViewKey) -> Vec<FolderId> {
    match view {
        ViewKey::Everything => state.inbox_folders().map(|folder| folder.id).collect(),
        ViewKey::Folder { id } => state
            .folder(id)
            .filter(|folder| folder.selectable)
            .map(|folder| folder.id)
            .into_iter()
            .collect(),
        ViewKey::Search => Vec::new(),
    }
}

/// Mark everything in `view` read. The badges and rows change at once, as in
/// GNOME; the engine's lists and counts follow.
pub(super) fn mark_read<Tz: TimeZone>(
    state: &mut AppState,
    view: ViewKey,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    let ids: HashSet<FolderId> = folders_of(state, view).into_iter().collect();
    let mut accounts = Vec::new();
    for folder in state.folders.values_mut().flatten() {
        if ids.contains(&folder.id) && folder.unread > 0 {
            folder.unread = 0;
            accounts.push(folder.account_id);
        }
    }
    for account in accounts {
        out.patch(PatchKind::FolderTree {
            tree: state.folder_tree_dto(account),
        });
    }
    let unseen: Vec<MessageId> = state
        .list
        .messages()
        .filter(|envelope| !envelope.seen && ids.contains(&envelope.folder_id))
        .map(|envelope| envelope.id)
        .collect();
    if !unseen.is_empty() {
        for id in &unseen {
            state.list.edit(*id, |envelope| envelope.seen = true);
        }
        out.patch(PatchKind::ListChanged {
            list: state.list_meta(),
        });
        out.patch(PatchKind::Reader {
            reader: state.reader_dto(now),
        });
        out.patch(PatchKind::Status {
            status: state.status_dto(),
        });
    }
    let mut ids: Vec<FolderId> = ids.into_iter().collect();
    ids.sort_by_key(|id| id.0);
    out.commands
        .extend(ids.into_iter().map(UiCommand::MarkFolderRead));
}

/// Ask the server for new mail: the folder, or every account.
pub(super) fn sync_view(state: &AppState, view: ViewKey, out: &mut Outcome) {
    match view {
        ViewKey::Folder { id } => out.commands.push(UiCommand::SyncFolder(id)),
        ViewKey::Search => {}
        ViewKey::Everything => out.commands.extend(
            state
                .accounts
                .iter()
                .map(|account| UiCommand::RefreshAccount(account.id)),
        ),
    }
}

/// Open the saved folder once its list is in; give up when the account sent
/// its folders without it, or is gone. Giving up stays on "Everything" and
/// keeps the saved folder, as GNOME does, so one that comes back is reopened;
/// only a gone account is forgotten.
fn try_restore<Tz: TimeZone>(state: &mut AppState, now: &DateTime<Tz>, out: &mut Outcome) {
    let Some((account, path)) = state.folder_work.pending_restore.clone() else {
        return;
    };
    let ids: Vec<AccountId> = state.accounts.iter().map(|account| account.id).collect();
    let saved = LastFolder::Mailbox { account, path };
    let resolved =
        resolve_startup_selection(&saved, state.settings.last_account, &ids, &state.folders);
    if resolved.pending_restore.is_some() {
        return;
    }
    state.folder_work.pending_restore = None;
    if resolved.view != state.view {
        intents::switch_view(state, resolved.view, out);
        return;
    }
    state.settle_list(now, out);
    if !ids.contains(&account) {
        remember_view(state, out);
    }
}

/// The folder to show after the one on screen left its account's list.
fn replacement_for(folders: &[Folder]) -> ViewKey {
    find_default_folder(folders).map_or(ViewKey::Everything, |id| ViewKey::Folder { id })
}

/// The account's folders arrived, replacing `before`.
pub(super) fn folders_updated<Tz: TimeZone>(
    state: &mut AppState,
    account: AccountId,
    before: &[FolderId],
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    try_restore(state, now, out);
    super::account_picker::folders_arrived(state, account, out);
    let listed = state.folders.get(&account);
    let listed = listed.map(Vec::as_slice).unwrap_or(&[]);
    let created = state
        .folder_work
        .created
        .as_ref()
        .and_then(|(owner, path)| {
            listed
                .iter()
                .find(|folder| *owner == account && folder.imap_name == *path)
                .map(|folder| (folder.id, folder.selectable))
        });
    let gone = matches!(state.view, ViewKey::Folder { id }
        if before.contains(&id) && !listed.iter().any(|folder| folder.id == id));
    let fallback = gone.then(|| replacement_for(listed));
    if let Some((id, selectable)) = created {
        state.folder_work.created = None;
        if selectable {
            intents::switch_view(state, ViewKey::Folder { id }, out);
            remember_view(state, out);
            return;
        }
    }
    if let Some(view) = fallback {
        intents::switch_view(state, view, out);
        remember_view(state, out);
        return;
    }
    // A rename on this device or another leaves the id and changes the path.
    // The id form of older settings is replaced here too.
    if matches!(state.view, ViewKey::Folder { id } if listed.iter().any(|f| f.id == id))
        && state.restoring_folder.is_none()
        && !state.folder_work.is_restore_pending()
    {
        remember_view(state, out);
    }
}

/// The account was removed: stop waiting for anything of it.
pub(super) fn account_removed<Tz: TimeZone>(
    state: &mut AppState,
    account: AccountId,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    // The engine will not answer for an account it no longer has.
    engine_failed(state, Some(account), out);
    // GNOME's `finish_account_removal` forgets the chosen account with it.
    if state.settings.last_account == Some(account) {
        state.settings.last_account = None;
        settings::save(state, out);
    }
    if state
        .folder_work
        .pending_restore
        .as_ref()
        .is_some_and(|(owner, _)| *owner == account)
    {
        state.folder_work.pending_restore = None;
        state.settle_list(now, out);
        remember_view(state, out);
    }
}

/// The folder pane's account actions (account order, hidden accounts, the
/// "Folders" group, the divider) answer this until 5.11b builds them.
const PANE_NOT_YET: IntentError = IntentError::NotYet {
    what: "this folder pane action",
};

/// An account header dropped in front of `before`.
pub(super) fn reorder_account(
    _state: &mut AppState,
    _account: AccountId,
    _before: AccountId,
    _out: &mut Outcome,
) -> Result<(), IntentError> {
    Err(PANE_NOT_YET)
}

/// "Hide Account" or "Unhide Account".
pub(super) fn set_account_hidden(
    _state: &mut AppState,
    _account: AccountId,
    _hidden: bool,
    _out: &mut Outcome,
) -> Result<(), IntentError> {
    Err(PANE_NOT_YET)
}

/// The "Hidden Accounts (n)" area opens or closes.
pub(super) fn toggle_hidden_accounts(
    _state: &mut AppState,
    _out: &mut Outcome,
) -> Result<(), IntentError> {
    Err(PANE_NOT_YET)
}

/// The account's "Folders" group opens or closes.
pub(super) fn toggle_personal_folders(
    _state: &mut AppState,
    _account: AccountId,
    _out: &mut Outcome,
) -> Result<(), IntentError> {
    Err(PANE_NOT_YET)
}

/// The divider's drag ended at `width`.
pub(super) fn set_pane_width(
    _state: &mut AppState,
    _width: u32,
    _out: &mut Outcome,
) -> Result<(), IntentError> {
    Err(PANE_NOT_YET)
}
