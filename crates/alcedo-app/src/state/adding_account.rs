//! The add-account dialog while it is open (GNOME's `add_account.rs` and
//! `MailMsg::{AddAccount, CloseAddAccount, SubmitAddAccount}`). The rules of
//! its rows are in [`crate::account_form`]; the front end holds the typed
//! text, the passwords included, until Add.
//!
//! - A password account goes to the engine at once and the dialog closes, as
//!   GNOME's does: a refused login comes later from the engine, as the
//!   account's sign-in notice and toast.
//! - Google and Microsoft run 4.4's browser sign-in first; the dialog waits
//!   with a spinner, closes when the account is signed in, and shows why not
//!   otherwise. Closing the dialog stops that sign-in.
//! - Refusals show in the dialog's own toast and mark their row, as GNOME's
//!   `apply_validation_error` does. Each refusal is a new toast, even with
//!   the same words.

use alcedo_core::{AccountId, OAuthProvider, UiCommand};
use alcedo_i18n::{tr, trf};

use super::notices::{self, ToastAction};
use super::{AppState, IntentError, Outcome, sign_in};
use crate::account_form::{
    AddAccountRules, field_for_message, is_server_field, password_draft, provider_options,
    security_options,
};
use crate::account_validation::validation_text;
use crate::activity_log::{ActivityOutcome, KIND_ACCOUNT};
use crate::contract::{
    AccountForm, AccountFormChange, AccountFormField, AddAccountDto, AddAccountLabels,
    DialogToastDto, PatchKind, ProviderOptionDto, SecurityOptionDto,
};

#[derive(Debug, Default)]
pub(super) struct AddingAccount {
    /// Number of the last dialog opened.
    last: u32,
    dialog: Option<Dialog>,
    /// The address of the account Add gave the engine, until the engine
    /// announces it (GNOME's `pending_account_add_email`): only then is
    /// "… added" said, not for every account announced at start.
    pending_email: Option<String>,
    /// The dialog as last sent, so an edit that changes nothing on screen
    /// sends nothing.
    shown: Option<AddAccountDto>,
}

#[derive(Debug)]
struct Dialog {
    id: u32,
    revision: u32,
    rules: AddAccountRules,
    /// The browser sign-in this dialog's Add started, while it runs.
    sign_in: Option<u32>,
    error_field: Option<AccountFormField>,
    toast: Option<DialogToastDto>,
}

/// "Add Account…": the dialog opens fresh, or stays as it is when open.
pub(super) fn open(state: &mut AppState, out: &mut Outcome) {
    let adding = &mut state.adding_account;
    if adding.dialog.is_none() {
        adding.last = adding.last.wrapping_add(1);
        adding.dialog = Some(Dialog {
            id: adding.last,
            revision: 0,
            rules: AddAccountRules::default(),
            sign_in: None,
            error_field: None,
            toast: None,
        });
    }
    show(state, out);
}

pub(super) fn edit(
    state: &mut AppState,
    id: u32,
    change: AccountFormChange,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let dialog = dialog_mut(state, id)?;
    if dialog.rules.apply(change) {
        dialog.revision = dialog.revision.wrapping_add(1);
    }
    show(state, out);
    Ok(())
}

/// Add: GNOME's checks, then the engine (a password account) or the browser
/// (Google, Microsoft).
pub(super) fn submit(
    state: &mut AppState,
    id: u32,
    form: AccountForm,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let dialog = dialog_mut(state, id)?;
    // Add is off while its sign-in runs; a press that still comes says why.
    if dialog.sign_in.is_some() {
        toast(dialog, sign_in::already_running());
        show(state, out);
        return Ok(());
    }
    dialog.error_field = None;
    match form.provider.browser_sign_in() {
        Some(provider) => start_sign_in(state, provider, &form, out),
        None => match password_draft(&form) {
            Ok(draft) => {
                tracing::info!("add account: a password account goes to the engine");
                state.adding_account.pending_email = Some(draft.email.clone());
                out.commands.push(UiCommand::AddAccount(draft));
                state.adding_account.dialog = None;
            }
            Err(message) => refuse(state, message),
        },
    }
    show(state, out);
    Ok(())
}

fn start_sign_in(
    state: &mut AppState,
    provider: OAuthProvider,
    form: &AccountForm,
    out: &mut Outcome,
) {
    let draft = match sign_in::new_account_draft(provider, &form.email, &form.name) {
        Ok(draft) => draft,
        Err(message) => {
            refuse(state, message);
            return;
        }
    };
    let started = sign_in::begin_new_account(state, provider, draft, out);
    if let Some(dialog) = state.adding_account.dialog.as_mut() {
        match started {
            Some(started) => {
                dialog.sign_in = Some(started);
                toast(dialog, tr!("Opening browser for sign-in…"));
            }
            // `Intent::SignIn` runs one in this place without the dialog.
            None => toast(dialog, sign_in::already_running()),
        }
    }
}

/// Cancel, Escape or the close button. A dialog already gone (closed by a
/// sign-in that ended at the same moment) is left as it is.
pub(super) fn close(state: &mut AppState, id: u32, out: &mut Outcome) {
    let Some(dialog) = state
        .adding_account
        .dialog
        .take_if(|dialog| dialog.id == id)
    else {
        return;
    };
    if let Some(running) = dialog.sign_in {
        sign_in::stop(state, running, out);
    }
    show(state, out);
}

/// The browser sign-in `sign_in` ended. Returns false when it was not this
/// dialog's, which then shows nothing of it. Signed in: the engine was given
/// the account and the dialog closes. Otherwise the dialog says why.
pub(super) fn sign_in_ended(
    state: &mut AppState,
    sign_in: u32,
    ended: Result<String, String>,
    out: &mut Outcome,
) -> bool {
    let adding = &mut state.adding_account;
    let Some(dialog) = adding
        .dialog
        .as_mut()
        .filter(|dialog| dialog.sign_in == Some(sign_in))
    else {
        return false;
    };
    dialog.sign_in = None;
    match ended {
        Ok(email) => {
            adding.dialog = None;
            adding.pending_email = Some(email);
        }
        Err(message) => toast(dialog, message),
    }
    show(state, out);
    true
}

/// The engine announced an account. When it is the one Add gave it, and
/// another account is there too, say so, with the "Open inbox" button
/// (GNOME's `show_account_added_toast`).
pub(super) fn account_added(
    state: &mut AppState,
    account: AccountId,
    email: &str,
    out: &mut Outcome,
) {
    let is_pending = state
        .adding_account
        .pending_email
        .as_deref()
        .is_some_and(|pending| pending.eq_ignore_ascii_case(email));
    if !is_pending {
        return;
    }
    state.adding_account.pending_email = None;
    if state.accounts.len() < 2 {
        return;
    }
    let title = trf!("{email} added", email = email);
    state.record_activity(
        KIND_ACCOUNT,
        ActivityOutcome::Success,
        title.clone(),
        "",
        String::new(),
    );
    notices::say_with_action(state, title, ToastAction::OpenInbox(account), out);
}

/// A check refused the form: the toast says why and the row is marked.
fn refuse(state: &mut AppState, message: &str) {
    let Some(dialog) = state.adding_account.dialog.as_mut() else {
        return;
    };
    let field = field_for_message(message);
    if field.is_some_and(is_server_field) {
        dialog.rules.show_servers();
    }
    dialog.error_field = field;
    toast(dialog, validation_text(message));
}

fn toast(dialog: &mut Dialog, text: String) {
    let number = dialog.toast.as_ref().map_or(1, |shown| shown.number + 1);
    dialog.toast = Some(DialogToastDto { number, text });
}

fn dialog_mut(state: &mut AppState, id: u32) -> Result<&mut Dialog, IntentError> {
    state
        .adding_account
        .dialog
        .as_mut()
        .filter(|dialog| dialog.id == id)
        .ok_or(IntentError::NoAddAccountDialog)
}

fn show(state: &mut AppState, out: &mut Outcome) {
    let dto = state.add_account_dto();
    if state.adding_account.shown == dto {
        return;
    }
    state.adding_account.shown = dto.clone();
    out.patch(PatchKind::AddAccount {
        dialog: dto.map(Box::new),
    });
}

impl AppState {
    pub(super) fn add_account_dto(&self) -> Option<AddAccountDto> {
        let dialog = self.adding_account.dialog.as_ref()?;
        let rules = &dialog.rules;
        Some(AddAccountDto {
            id: dialog.id,
            revision: dialog.revision,
            labels: labels(rules),
            provider: rules.provider(),
            providers: provider_options()
                .into_iter()
                .map(|(provider, label)| ProviderOptionDto { provider, label })
                .collect(),
            is_browser_sign_in: rules.is_browser_sign_in(),
            split_credentials: rules.split_credentials(),
            servers_expanded: rules.servers_expanded(),
            imap_host: rules.imap_host().to_string(),
            imap_port: rules.imap_port(),
            smtp_host: rules.smtp_host().to_string(),
            smtp_port: rules.smtp_port(),
            smtp_security: rules.smtp_security(),
            securities: security_options()
                .into_iter()
                .map(|(security, label)| SecurityOptionDto { security, label })
                .collect(),
            can_add: rules.can_add() && dialog.sign_in.is_none(),
            waiting_for_browser: dialog.sign_in.is_some(),
            error_field: dialog.error_field,
            toast: dialog.toast.clone(),
        })
    }
}

/// GNOME's words for the dialog; the user name and password rows' titles
/// follow the provider and "Different SMTP sign-in".
fn labels(rules: &AddAccountRules) -> AddAccountLabels {
    AddAccountLabels {
        title: tr!("Add Account"),
        cancel: tr!("Cancel"),
        add: tr!("Add"),
        close: tr!("Close"),
        email: tr!("Email"),
        name: tr!("Account name"),
        provider: tr!("Provider"),
        username: rules.username_label(),
        password: rules.password_label(),
        show_password: tr!("Show Password"),
        split: tr!("Different SMTP sign-in"),
        split_detail: tr!("Use a separate username and password for outgoing mail."),
        smtp_username: tr!("SMTP username"),
        smtp_password: rules.smtp_password_label(),
        servers: tr!("Server Settings"),
        servers_detail: tr!("Filled in from your email address when Alcedo recognizes it."),
        imap_host: tr!("IMAP host"),
        imap_port: tr!("IMAP port"),
        smtp_host: tr!("SMTP host"),
        smtp_port: tr!("SMTP port"),
        smtp_security: tr!("SMTP security"),
        browser: tr!("Browser sign-in"),
        browser_detail: tr!("Click Add to open your browser and complete sign-in."),
        waiting: tr!("Waiting for browser…"),
    }
}
