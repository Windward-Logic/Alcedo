//! The account page's From addresses group (GNOME's `refresh_identities_subpage`,
//! `open_add_identity_dialog` and the group's switch and catch-all row). The
//! rules are in [`crate::from_addresses`]; this decides when they apply.
//!
//! - The "From address" dialog adds an address or changes one. Its checks
//!   refuse in the window's toast and the dialog stays; otherwise the engine
//!   gets `UpsertIdentity` and the dialog goes at once, as in GNOME.
//! - Delete sends `DeleteIdentity` at once: GNOME asks nothing.
//! - The engine's answers (the account's From addresses, its envelope policy,
//!   its catch-all domains) are shown on the open page of that account.
//! - The engine refuses an address the account already has with an `Error`
//!   after the dialog has gone; while the page waits for that answer, the
//!   window's toast says it (the main window's toast is under the window).

use alcedo_core::{AccountId, IdentityId, SmtpEnvelopePolicy, UiCommand};
use alcedo_i18n::tr;
use uuid::Uuid;

use super::account_page::{self, AccountPage};
use super::{AppState, IntentError, Outcome, composing, preferences};
use crate::account_validation::validation_text;
use crate::contract::{FromAddressChange, FromAddressDto, IdentityDialogDto, IdentityDialogLabels};
use crate::from_addresses::identity_from_dialog;

/// The "From address" dialog, while it is open over a page.
#[derive(Debug)]
pub(super) struct IdentityDialog {
    id: u32,
    identity: IdentityId,
    /// An address the account has (Save), or a new one (Add).
    is_edit: bool,
    name: String,
    email: String,
}

/// The switch or the catch-all row changed on the page `page`.
pub(super) fn edit(
    state: &mut AppState,
    page: u32,
    change: FromAddressChange,
) -> Result<(), IntentError> {
    let rows = &mut account_page::page_mut(state, page)?.from_rows;
    match change {
        FromAddressChange::SameDomainSender { on } => rows.set_same_domain(on),
        FromAddressChange::CatchAllDomains { value } => rows.set_catch_all_text(value),
    }
    Ok(())
}

/// "Add Address", or a click on an address the account has.
pub(super) fn open(
    state: &mut AppState,
    page: u32,
    identity: Option<IdentityId>,
) -> Result<(), IntentError> {
    let account = account_page::page_mut(state, page)?.account;
    let existing = match identity {
        Some(id) => Some(
            composing::own_addresses(state, account)
                .0
                .iter()
                .find(|known| known.id == id)
                .cloned()
                .ok_or(IntentError::UnknownIdentity)?,
        ),
        None => None,
    };
    let open = account_page::page_mut(state, page)?;
    open.last_dialog = open.last_dialog.wrapping_add(1);
    tracing::info!(
        page,
        dialog = open.last_dialog,
        is_edit = existing.is_some(),
        "from address dialog opened"
    );
    open.identity_dialog = Some(IdentityDialog {
        id: open.last_dialog,
        identity: existing
            .as_ref()
            .map_or_else(|| IdentityId(Uuid::new_v4()), |known| known.id),
        is_edit: existing.is_some(),
        name: existing
            .as_ref()
            .map(|known| known.display_name.clone())
            .unwrap_or_default(),
        email: existing.map(|known| known.email).unwrap_or_default(),
    });
    Ok(())
}

/// Cancel, Escape or the close button.
pub(super) fn close(state: &mut AppState, page: u32) -> Result<(), IntentError> {
    if account_page::page_mut(state, page)?
        .identity_dialog
        .take()
        .is_some()
    {
        tracing::info!(page, "from address dialog closed");
    }
    Ok(())
}

/// Add (or Save) in the dialog `dialog` of the page `page`.
pub(super) fn save(
    state: &mut AppState,
    page: u32,
    dialog: u32,
    name: &str,
    email: &str,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let open = account_page::page_mut(state, page)?;
    let identity = open
        .identity_dialog
        .as_ref()
        .filter(|open| open.id == dialog)
        .ok_or(IntentError::NoIdentityDialog)?
        .identity;
    let account_id = open.account;
    let account = state
        .accounts
        .iter()
        .find(|known| known.id == account_id)
        .ok_or(IntentError::UnknownAccount)?;
    match identity_from_dialog(account, identity, name, email) {
        Err(message) => {
            tracing::info!(page, dialog, "from address refused before saving");
            preferences::toast(state, validation_text(message));
        }
        Ok(identity) => {
            tracing::info!(page, dialog, account = ?account_id, "from address: saving");
            let open = account_page::page_mut(state, page)?;
            open.identity_dialog = None;
            open.awaiting_identity = true;
            out.commands.push(UiCommand::UpsertIdentity(identity));
        }
    }
    Ok(())
}

/// The delete button of an address: gone at once, as in GNOME.
pub(super) fn delete(
    state: &mut AppState,
    page: u32,
    identity: IdentityId,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let account = account_page::page_mut(state, page)?.account;
    let known = composing::own_addresses(state, account)
        .0
        .iter()
        .any(|existing| existing.id == identity);
    if !known {
        return Err(IntentError::UnknownIdentity);
    }
    tracing::info!(page, account = ?account, "from address: deleting");
    out.commands
        .push(UiCommand::DeleteIdentity { id: identity });
    Ok(())
}

/// The engine sent the From addresses of `account`: an add or change the
/// page waited for has been saved.
pub(super) fn identities_updated(state: &mut AppState, account: AccountId) {
    if let Some(page) = account_page::page_of_account(state, account) {
        page.awaiting_identity = false;
    }
}

/// The engine said the envelope policy of `account`.
pub(super) fn policy_updated(state: &mut AppState, account: AccountId, policy: SmtpEnvelopePolicy) {
    if let Some(page) = account_page::page_of_account(state, account) {
        page.from_rows.policy_arrived(policy);
        page.bump_revision();
    }
}

/// The engine said the catch-all domains of `account`.
pub(super) fn domains_updated(state: &mut AppState, account: AccountId, domains: Vec<String>) {
    if let Some(page) = account_page::page_of_account(state, account) {
        page.from_rows.domains_arrived(domains);
        page.bump_revision();
    }
}

/// The engine refused something for `account` while its page waited for an
/// address to be saved: the window's toast says why. True when it did.
pub(super) fn engine_refused(state: &mut AppState, account: AccountId, toast: &str) -> bool {
    let Some(page) = account_page::page_of_account(state, account) else {
        return false;
    };
    if !std::mem::take(&mut page.awaiting_identity) {
        return false;
    }
    preferences::toast(state, toast.to_string());
    true
}

impl AppState {
    /// The page's From addresses, in the engine's order.
    pub(super) fn extra_from_address_dtos(&self, page: &AccountPage) -> Vec<FromAddressDto> {
        composing::own_addresses(self, page.account)
            .0
            .iter()
            .map(|identity| FromAddressDto {
                identity: identity.id,
                email: identity.email.clone(),
                name: identity.display_name.trim().to_string(),
                label: alcedo_i18n::trf!("From address {email}", email = identity.email),
            })
            .collect()
    }
}

pub(super) fn dialog_dto(page: &AccountPage) -> Option<IdentityDialogDto> {
    let dialog = page.identity_dialog.as_ref()?;
    Some(IdentityDialogDto {
        id: dialog.id,
        is_edit: dialog.is_edit,
        name: dialog.name.clone(),
        email: dialog.email.clone(),
        labels: IdentityDialogLabels {
            title: tr!("From address"),
            name: tr!("Name"),
            email: tr!("Email"),
            cancel: tr!("Cancel"),
            accept: if dialog.is_edit {
                tr!("Save")
            } else {
                tr!("Add")
            },
            close: tr!("Close"),
        },
    })
}
