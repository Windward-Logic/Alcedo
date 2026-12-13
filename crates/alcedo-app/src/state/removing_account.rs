//! "Remove Account" on the account page (GNOME's `account_settings.rs`
//! remove row and its `adw::AlertDialog`): the question "Remove account?",
//! then `UiCommand::RemoveAccount`. The page stays until the engine answers
//! `AccountRemoved`; then it goes with the account ([`account_page::settle`])
//! and the window says "Account removed" ([`account_page::account_removed`]).
//! What else follows the account (the folder pane, the list, composers, a
//! send in its delay, a sign-in) is in `events.rs`.

use alcedo_core::UiCommand;
use alcedo_i18n::{tr, trf};

use super::account_page::{self, page_mut};
use super::preferences::{self, Question};
use super::{AppState, IntentError, Outcome};
use crate::contract::{ConfirmDto, RemoveAnswer};

/// The Remove Account row of the page `page`: ask first, as GNOME does.
pub(super) fn ask(state: &mut AppState, page: u32, out: &mut Outcome) -> Result<(), IntentError> {
    page_mut(state, page)?;
    if preferences::ask(state, Question::RemoveAccount) {
        tracing::info!(page, "asking before removing the account");
    }
    preferences::refresh(state, out);
    Ok(())
}

/// The answer to "Remove account?" on the page `page`. Remove sends the
/// engine the removal; Cancel (or Escape) leaves everything as it was.
pub(super) fn answer(
    state: &mut AppState,
    page: u32,
    answer: RemoveAnswer,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let account = page_mut(state, page)?.account;
    if !preferences::take_remove_question(state) {
        return Ok(());
    }
    if answer == RemoveAnswer::Remove {
        tracing::info!(page, account = ?account, "removing the account");
        out.commands.push(UiCommand::RemoveAccount(account));
    }
    preferences::refresh(state, out);
    Ok(())
}

impl AppState {
    /// GNOME's question, with its words and its red Remove.
    pub(super) fn remove_question(&self, id: u32) -> Option<ConfirmDto> {
        let page = account_page::page(self)?;
        let account = self.accounts.iter().find(|a| a.id == page.account)?;
        Some(ConfirmDto {
            id,
            title: tr!("Remove account?"),
            body: trf!(
                "Mail for {email} will be deleted from this computer. The mailbox on the server is not deleted.",
                email = account.email
            ),
            accept_label: tr!("Remove"),
            cancel_label: tr!("Cancel"),
            other_label: None,
            date: None,
            detail: None,
            is_destructive: true,
        })
    }
}
