//! The folder pane's stacked layout beyond its trees (GNOME's
//! `mail/account_sections.rs`), and what the pane's saved lists keep.
//!
//! - The account headings follow `account-order` (GNOME's `order_accounts`);
//!   a heading dropped on another goes in front of it
//!   (`reorder_account_ids`), and the whole order is saved.
//! - "Hide Account" moves an account under "Hidden Accounts (n)"
//!   (`hidden-accounts`). Whether that area is open lasts for the run only,
//!   as in GNOME, and it closes when its last account is unhidden.
//! - Each account's "Folders" group opens and closes
//!   (`collapsed-personal-folders`); the group itself is built with the tree
//!   (`view_model`).
//! - The divider's drag ends in one width, clamped to GNOME's 180 to 560.
//! - A removed account leaves none of these lists, nor its folded folders
//!   (GNOME's `finish_account_removal`); a saved `last-account` that names no
//!   account the engine has is replaced by the first, as GNOME does at start.

use std::collections::HashSet;

use alcedo_core::AccountId;
use alcedo_i18n::tr;

use super::{AppState, IntentError, Outcome, composing, settings};
use crate::contract::{FolderPaneDto, HiddenAccountsDto, PatchKind};
use crate::folder_bar::{hidden_accounts_label, reorder_account_ids};
use crate::settings_rules::{FOLDER_PANE_WIDTH, clamp_folder_pane_width};
use crate::startup_selection::startup_account;

#[derive(Debug, Default)]
pub(super) struct FolderPane {
    /// The "Hidden Accounts (n)" area shows its accounts.
    hidden_open: bool,
    /// The engine has named every account it has: both engines send each
    /// `AccountAdded` before any other event at start.
    accounts_known: bool,
    /// What the page was last told, so that only a change is sent.
    pub(super) shown: Option<FolderPaneDto>,
}

impl AppState {
    pub(super) fn folder_pane_dto(&self) -> FolderPaneDto {
        let hidden: HashSet<AccountId> = self.settings.hidden_accounts.iter().copied().collect();
        let (tucked, shown): (Vec<AccountId>, Vec<AccountId>) = self
            .ordered_accounts()
            .into_iter()
            .map(|account| account.id)
            .partition(|id| hidden.contains(id));
        let expanded = self.folder_pane.hidden_open;
        let area = (!tucked.is_empty()).then(|| HiddenAccountsDto {
            label: hidden_accounts_label(tucked.len()),
            tooltip: if expanded {
                tr!("Collapse hidden accounts")
            } else {
                tr!("Show hidden accounts")
            },
            unread: tucked
                .iter()
                .filter_map(|id| self.unread.get(id))
                .fold(0, |sum: u32, (inbox, _)| sum.saturating_add(*inbox)),
            accounts: tucked,
            expanded,
        });
        FolderPaneDto {
            shown,
            hidden: area,
            min_width: *FOLDER_PANE_WIDTH.start(),
            max_width: *FOLDER_PANE_WIDTH.end(),
        }
    }
}

/// Send the pane if it changed: accounts added, removed, reordered or
/// hidden, the hidden area opened, or their unread count.
pub(super) fn refresh(state: &mut AppState, out: &mut Outcome) {
    let pane = state.folder_pane_dto();
    if state.folder_pane.shown.as_ref() != Some(&pane) {
        state.folder_pane.shown = Some(pane.clone());
        out.patch(PatchKind::FolderPane { pane });
    }
}

fn known_account(state: &AppState, account: AccountId) -> Result<(), IntentError> {
    state
        .accounts
        .iter()
        .any(|known| known.id == account)
        .then_some(())
        .ok_or(IntentError::UnknownAccount)
}

/// `Intent::ReorderAccount`: `account` goes in front of `before`.
pub(super) fn reorder(
    state: &mut AppState,
    account: AccountId,
    before: AccountId,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    known_account(state, account)?;
    known_account(state, before)?;
    let ids: Vec<AccountId> = state
        .ordered_accounts()
        .into_iter()
        .map(|known| known.id)
        .collect();
    // Dropped on itself: nothing moves.
    let Some(order) = reorder_account_ids(&ids, account, before) else {
        return Ok(());
    };
    state.settings.account_order = order;
    // Everything listed in account order is sent again; the switcher, the
    // pane, Preferences and the Rules dialog follow in `refresh_areas`.
    out.patch(PatchKind::Accounts {
        accounts: state.account_dtos(),
    });
    out.patch(PatchKind::Unread {
        unread: state.unread_dtos(),
    });
    out.patch(PatchKind::AuthRequired {
        notices: state.auth_dtos(),
    });
    composing::accounts_changed(state, out);
    settings::save(state, out);
    tracing::debug!(?account, ?before, "account order changed");
    Ok(())
}

/// `Intent::SetAccountHidden`: "Hide Account" or "Unhide Account".
pub(super) fn set_hidden(
    state: &mut AppState,
    account: AccountId,
    hidden: bool,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    known_account(state, account)?;
    let list = &mut state.settings.hidden_accounts;
    if list.contains(&account) == hidden {
        return Ok(());
    }
    if hidden {
        list.push(account);
    } else {
        list.retain(|id| *id != account);
    }
    if list.is_empty() {
        state.folder_pane.hidden_open = false;
    }
    settings::save(state, out);
    tracing::debug!(?account, hidden, "account hidden or shown");
    Ok(())
}

/// `Intent::ToggleHiddenAccounts`. With no hidden account there is no area,
/// so a late click does nothing.
pub(super) fn toggle_hidden_area(state: &mut AppState) {
    if !state.settings.hidden_accounts.is_empty() {
        state.folder_pane.hidden_open = !state.folder_pane.hidden_open;
    }
}

/// `Intent::TogglePersonalFolders`: the account's "Folders" group.
pub(super) fn toggle_personal_folders(
    state: &mut AppState,
    account: AccountId,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    known_account(state, account)?;
    let list = &mut state.settings.collapsed_personal_folders;
    if list.contains(&account) {
        list.retain(|id| *id != account);
    } else {
        list.push(account);
    }
    out.patch(PatchKind::FolderTree {
        tree: state.folder_tree_dto(account),
    });
    settings::save(state, out);
    Ok(())
}

/// `Intent::SetFolderPaneWidth`: the divider's drag ended. Past the edge is
/// clamped, not refused; the same width saves nothing.
pub(super) fn set_width(state: &mut AppState, width: u32, out: &mut Outcome) {
    let width = clamp_folder_pane_width(i64::from(width));
    if state.settings.folder_pane_width == width {
        return;
    }
    state.settings.folder_pane_width = width;
    settings::send(state, out);
    settings::save(state, out);
}

/// Take a removed account out of the pane's saved lists. True when one
/// changed; the caller saves.
pub(super) fn forget_account(state: &mut AppState, account: AccountId) -> bool {
    let settings = &mut state.settings;
    let before = (
        settings.account_order.len(),
        settings.hidden_accounts.len(),
        settings.collapsed_accounts.len(),
        settings.collapsed_personal_folders.len(),
        settings.collapsed_folders.len(),
    );
    settings.account_order.retain(|id| *id != account);
    settings.hidden_accounts.retain(|id| *id != account);
    settings.collapsed_accounts.retain(|id| *id != account);
    settings
        .collapsed_personal_folders
        .retain(|id| *id != account);
    settings
        .collapsed_folders
        .retain(|folder| folder.account != account);
    if settings.hidden_accounts.is_empty() {
        state.folder_pane.hidden_open = false;
    }
    let settings = &state.settings;
    before
        != (
            settings.account_order.len(),
            settings.hidden_accounts.len(),
            settings.collapsed_accounts.len(),
            settings.collapsed_personal_folders.len(),
            settings.collapsed_folders.len(),
        )
}

/// Whether the engine has named every account it has (see [`engine_event`]).
pub(super) fn accounts_known(state: &AppState) -> bool {
    state.folder_pane.accounts_known
}

/// Called with every engine event; the first that is not an `AccountAdded`
/// means every account is known. A saved `last-account` that names none of
/// them then becomes the first, as GNOME's start does (`startup_account`).
pub(super) fn engine_event(state: &mut AppState, is_account_added: bool, out: &mut Outcome) {
    if is_account_added || state.folder_pane.accounts_known {
        return;
    }
    state.folder_pane.accounts_known = true;
    let ids: Vec<AccountId> = state
        .ordered_accounts()
        .into_iter()
        .map(|known| known.id)
        .collect();
    let saved = state.settings.last_account;
    // With no account at all, GNOME keeps trusting the saved one.
    if ids.is_empty() || saved.is_none_or(|saved| ids.contains(&saved)) {
        return;
    }
    state.settings.last_account = startup_account(saved, &ids);
    settings::save(state, out);
    tracing::debug!("the saved account is gone; the first one is chosen");
}
