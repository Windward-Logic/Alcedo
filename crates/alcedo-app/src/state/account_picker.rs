//! The folder pane's account switcher (GNOME's picker layout).
//!
//! - Whether the pane uses it is `uses_stacked_accounts`' answer, shared with
//!   GNOME: one account always uses the picker, whatever
//!   `folder-pane-accounts` says.
//! - The current account is `last-account` while it is known, else the first
//!   (GNOME's `selected_account` and `startup_account`). Choosing a folder
//!   keeps it up to date (`composing::view_chosen`), so the pane never shows
//!   the tree of an account the person has left.
//! - Choosing an account writes `last-account` and opens that account's
//!   default folder, as GNOME's `SelectAccount` does, with its two other
//!   branches: a search stays on screen, and an account whose folders have not
//!   arrived is opened when they do.

use alcedo_core::AccountId;

use super::{AppState, IntentError, Outcome, composing, settings};
use crate::contract::{AccountPickerDto, PatchKind, SwitcherCaptionDto, ViewKey};
use crate::folder_bar::{account_switcher_status, find_default_folder, uses_stacked_accounts};
use crate::startup_selection::startup_account;

/// What the page was last told, so that only a change is sent.
#[derive(Debug, Default)]
pub(super) struct ShownPicker(pub(super) Option<AccountPickerDto>);

impl AppState {
    /// The switcher, or `None` when the pane stacks its accounts.
    pub(super) fn account_picker_dto(&self) -> Option<AccountPickerDto> {
        let accounts = self.ordered_accounts();
        if uses_stacked_accounts(self.settings.folder_pane_accounts, accounts.len()) {
            return None;
        }
        let ids: Vec<AccountId> = accounts.iter().map(|account| account.id).collect();
        // `startup_account` trusts `last-account` while no account is known;
        // with none known there is no current account.
        let current = startup_account(self.settings.last_account, &ids)
            .filter(|account| ids.contains(account));
        let caption = account_switcher_status(&self.accounts, current, &self.auth_required);
        Some(AccountPickerDto {
            current,
            caption: caption.map(|caption| SwitcherCaptionDto {
                text: caption.text,
                needs_attention: caption.needs_attention,
            }),
        })
    }
}

/// Send the switcher if it changed: the layout, the current account, or the
/// caption (accounts added or removed, a sign-in problem).
pub(super) fn refresh(state: &mut AppState, out: &mut Outcome) {
    let picker = state.account_picker_dto();
    if state.shown_picker.0 != picker {
        state.shown_picker.0 = picker.clone();
        out.patch(PatchKind::AccountPicker { picker });
    }
}

/// `Intent::ChooseAccount`.
pub(super) fn choose(
    state: &mut AppState,
    account: AccountId,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if !state.accounts.iter().any(|known| known.id == account) {
        return Err(IntentError::UnknownAccount);
    }
    state.folder_work.pending_account = None;
    state.settings.last_account = Some(account);
    let default_folder = (state.view != ViewKey::Search)
        .then(|| find_default_folder(state.account_folders(account)))
        .flatten();
    match default_folder {
        Some(folder) => open_folder(state, folder, out),
        None => {
            // The view stays (a search, or folders still to come); a message
            // being written follows the account all the same.
            if state.view != ViewKey::Search {
                state.folder_work.pending_account = Some(account);
            }
            composing::account_chosen(state, account, out);
        }
    }
    settings::save(state, out);
    tracing::debug!(?account, "account chosen");
    Ok(())
}

/// The account's folders arrived: open its default folder if that was asked
/// for before they were here.
pub(super) fn folders_arrived(state: &mut AppState, account: AccountId, out: &mut Outcome) {
    if state.folder_work.pending_account != Some(account) {
        return;
    }
    if state.view == ViewKey::Search {
        state.folder_work.pending_account = None;
        return;
    }
    let Some(folder) = find_default_folder(state.account_folders(account)) else {
        return;
    };
    state.folder_work.pending_account = None;
    open_folder(state, folder, out);
    settings::save(state, out);
}

/// Show `folder` as if it was chosen in the pane; the caller saves.
fn open_folder(state: &mut AppState, folder: alcedo_core::FolderId, out: &mut Outcome) {
    let view = ViewKey::Folder { id: folder };
    let left = state.view;
    super::intents::switch_view(state, view, out);
    composing::view_chosen(state, left, out);
    state.settings.last_folder = Some(state.last_folder_for(view));
}
