//! The account page in the Preferences window (GNOME's account subpage). The
//! rules of its rows are in [`crate::account_settings_form`]; the front end
//! holds the typed text, the passwords included, until Save.
//!
//! - Save checks the rows with core's `AccountSettingsUpdate::validate_for_auth`
//!   and sends `UiCommand::UpdateAccount`. A refusal marks its row and says
//!   why in the window's toast. The engine's `AccountUpdated` puts the page
//!   back to the saved account (GNOME's `mark_account_saved`), passwords
//!   back to the placeholder; its `Error` for the account ends the wait.
//! - "Sign in again" is 4.4's browser sign-in. As in GNOME, the account then
//!   gets the page's rows as they are plus the new tokens.
//! - The photo: the system's file dialog, then the owner reads and crops the
//!   file off this task ([`Effect::PrepareAvatar`]); the page shows it at once
//!   and Save keeps it.
//! - The From addresses group ([`super::identities`]): its switch and
//!   catch-all row count as changes; Save sends them before the account
//!   update, as GNOME does. Its dialogs and the signature dialog
//!   ([`super::signature_dialog`]) sit over the page and go with it.

use std::collections::VecDeque;
use std::path::PathBuf;

use alcedo_core::{Account, AccountId, OAuthTokens, UiCommand};
use alcedo_i18n::tr;

use super::identities::{self, IdentityDialog};
use super::preferences::{self, Window};
use super::sign_in::{self, SignInFailure};
use super::signature_dialog::{self, SignatureDialog};
use super::{AppState, Effect, IntentError, Outcome, composing, notices};
use crate::account_settings_form::{
    AccountSettingsForm, SAVED_PASSWORD_MASK, TypedPasswords, settings_field_for_message,
};
use crate::account_validation::validation_text;
use crate::activity_log::{ActivityOutcome, KIND_ACCOUNT};
use crate::avatar_rules::AvatarRefusal;
use crate::contract::{
    AccountChipDto, AccountFormField, AccountPasswords, AccountSettingsChange, AccountSettingsDto,
    AccountSettingsLabels, FormSecret, LeaveAnswer, SettingsSecurityOptionDto, SignInPlace,
    SmtpSecurityChoice,
};
use crate::from_addresses::{FromAddressRows, from_addresses_detail};

/// Where the person was going when a changed page asked first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Leave {
    /// Back to the list of accounts.
    Back,
    /// The whole window.
    Close,
}

#[derive(Debug)]
pub(super) struct AccountPage {
    pub(super) id: u32,
    pub(super) account: AccountId,
    pub(super) form: AccountSettingsForm,
    revision: u32,
    resets: u32,
    error_field: Option<AccountFormField>,
    /// A save went to the engine and its answer has not come: the number it
    /// was sent under.
    saving: Option<u32>,
    /// Where to go once the engine has saved the account.
    leave_after_save: Option<Leave>,
    /// The "Sign in again" this page started, while it runs.
    sign_in: Option<u32>,
    /// Number of the last photo picked; the read of an earlier one is dropped.
    photo_pick: u32,
    /// See [`AccountSettingsDto::sign_in_focus`].
    sign_in_focus: u32,
    /// The From addresses group's switch and catch-all row.
    pub(super) from_rows: FromAddressRows,
    /// Number of the last "From address" dialog opened on this page.
    pub(super) last_dialog: u32,
    pub(super) identity_dialog: Option<IdentityDialog>,
    /// From-address changes sent to the engine whose answers have not come,
    /// by the number each was sent under. The engine answers in order, so a
    /// refusal belongs to whichever of these and the save was sent first.
    pub(super) awaiting_identity: VecDeque<u32>,
    /// Numbers what this page sends that the engine answers.
    last_sent: u32,
    pub(super) signature: Option<SignatureDialog>,
}

impl AccountPage {
    fn next_sent(&mut self) -> u32 {
        self.last_sent = self.last_sent.wrapping_add(1);
        self.last_sent
    }

    /// A save goes to the engine.
    fn start_saving(&mut self) {
        self.saving = Some(self.next_sent());
    }

    /// A From-address change goes to the engine.
    pub(super) fn await_identity(&mut self) {
        let sent = self.next_sent();
        self.awaiting_identity.push_back(sent);
    }

    /// Rust wrote over rows the page holds as typed: they give way.
    pub(super) fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// Whether Save has something to send (GNOME's `subpage_is_dirty`).
    fn is_changed(&self, account: &Account) -> bool {
        self.form.is_changed(account) || self.from_rows.is_changed()
    }
}

/// Open the page of `account` (known) in the open window, and ask the
/// engine for the account's envelope policy, as GNOME does.
pub(super) fn open(state: &mut AppState, account: AccountId, out: &mut Outcome) {
    let Some(known) = state.accounts.iter().find(|known| known.id == account) else {
        return;
    };
    let form = AccountSettingsForm::from_account(known);
    let from_rows = FromAddressRows::new(composing::own_addresses(state, account).1);
    let prefs = &mut state.preferences;
    let Some(window) = prefs.window.as_mut() else {
        return;
    };
    prefs.last_page = prefs.last_page.wrapping_add(1);
    tracing::info!(page = prefs.last_page, account = ?account, "account page opened");
    window.page = Some(AccountPage {
        id: prefs.last_page,
        account,
        form,
        revision: 0,
        resets: 0,
        error_field: None,
        saving: None,
        leave_after_save: None,
        sign_in: None,
        photo_pick: 0,
        sign_in_focus: 0,
        from_rows,
        last_dialog: 0,
        identity_dialog: None,
        awaiting_identity: VecDeque::new(),
        last_sent: 0,
        signature: None,
    });
    out.commands
        .push(UiCommand::RefreshSmtpEnvelopePolicy { account });
}

/// Whether the open page holds changes (GNOME's `subpage_is_dirty`).
pub(super) fn is_changed(state: &AppState) -> bool {
    let Some(page) = page(state) else {
        return false;
    };
    state
        .accounts
        .iter()
        .find(|known| known.id == page.account)
        .is_some_and(|account| page.is_changed(account))
}

/// The page goes (back to the list); the sign-in it started stops.
pub(super) fn close(state: &mut AppState, out: &mut Outcome) {
    let Some(window) = state.preferences.window.as_mut() else {
        return;
    };
    let Some(page) = window.page.take() else {
        return;
    };
    window.question = None;
    tracing::info!(page = page.id, "account page closed");
    if let Some(running) = page.sign_in {
        sign_in::stop(state, running, out);
    }
}

/// A page whose account went (removed) goes with it.
pub(super) fn settle(state: &mut AppState, out: &mut Outcome) {
    let gone = page(state)
        .is_some_and(|page| !state.accounts.iter().any(|known| known.id == page.account));
    if gone {
        close(state, out);
    }
}

/// The back button, or Escape on the page.
pub(super) fn leave(state: &mut AppState, id: u32, out: &mut Outcome) -> Result<(), IntentError> {
    page_mut(state, id)?;
    preferences::leave(state, Leave::Back, out);
    preferences::refresh(state, out);
    Ok(())
}

pub(super) fn edit(
    state: &mut AppState,
    id: u32,
    change: AccountSettingsChange,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let (page, account) = page_and_account(state, id)?;
    if page.form.apply(account, change) {
        page.revision = page.revision.wrapping_add(1);
    }
    preferences::refresh(state, out);
    Ok(())
}

/// Save: core's check, then the engine.
pub(super) fn save(
    state: &mut AppState,
    id: u32,
    passwords: &AccountPasswords,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    page_mut(state, id)?;
    send_update(state, passwords, None, out);
    preferences::refresh(state, out);
    Ok(())
}

/// The answer to "Save changes to …?".
pub(super) fn answer(
    state: &mut AppState,
    id: u32,
    answer: LeaveAnswer,
    passwords: &AccountPasswords,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    page_mut(state, id)?;
    let Some(leave) = preferences::take_leave_question(state) else {
        return Ok(());
    };
    match answer {
        LeaveAnswer::Cancel => {}
        LeaveAnswer::Discard => preferences::go(state, leave, out),
        LeaveAnswer::Save => send_update(state, passwords, Some(leave), out),
    }
    preferences::refresh(state, out);
    Ok(())
}

/// The Photo row: the system's file dialog.
pub(super) fn pick_photo(
    state: &mut AppState,
    id: u32,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    page_mut(state, id)?;
    tracing::info!(page = id, "asking for a photo");
    out.effects.push(Effect::PickAvatar { page: id });
    Ok(())
}

/// "Sign in again" for `account`, in the account page's place: the page of
/// that account owns it (its spinner, and its end). One already running
/// there is not stopped; the window says why (the main window when no
/// window is open).
pub(super) fn sign_in_again(
    state: &mut AppState,
    account: AccountId,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let started = sign_in::start_again(state, SignInPlace::AccountPage, account, out)?;
    let Some(sign_in) = started else {
        tracing::info!(account = ?account, "sign in again: one runs on the page already");
        if preferences::is_open(state) {
            preferences::toast(state, sign_in::already_running());
        } else {
            notices::say(state, sign_in::already_running(), out);
        }
        return Ok(());
    };
    let Some(page) = page_of_account(state, account) else {
        return Ok(());
    };
    page.sign_in = Some(sign_in);
    preferences::toast(state, tr!("Opening browser for sign-in…"));
    Ok(())
}

/// The password of `account`'s page takes the keyboard, when that page is
/// open (GNOME's `focus_open_account_password`).
pub(super) fn focus_password(state: &mut AppState, account: AccountId) {
    if let Some(page) = page_of_account(state, account) {
        page.sign_in_focus = page.sign_in_focus.wrapping_add(1);
    }
}

pub(super) fn owns_sign_in(state: &AppState, sign_in: u32) -> bool {
    page(state).is_some_and(|page| page.sign_in == Some(sign_in))
}

/// The page's "Sign in again" ended. Signed in: the account gets the page's
/// rows and the new tokens (GNOME's row). Otherwise the toast says why.
pub(super) fn sign_in_ended(
    state: &mut AppState,
    sign_in: u32,
    result: Result<OAuthTokens, SignInFailure>,
    out: &mut Outcome,
) {
    let Some(window) = state.preferences.window.as_mut() else {
        return;
    };
    let Some(page) = window
        .page
        .as_mut()
        .filter(|page| page.sign_in == Some(sign_in))
    else {
        return;
    };
    page.sign_in = None;
    let tokens = match result {
        Ok(tokens) => tokens,
        Err(failure) => {
            preferences::toast(state, sign_in::failure_text(failure));
            return;
        }
    };
    let Some(account) = state.accounts.iter().find(|known| known.id == page.account) else {
        return;
    };
    let mut update = page.form.update(account, TypedPasswords::default());
    update.oauth_tokens = Some(tokens);
    if let Err(message) = update.validate_for_auth(&account.auth) {
        page.error_field = settings_field_for_message(message);
        preferences::toast(state, validation_text(message));
        return;
    }
    tracing::info!(account = ?page.account, "account signed in again from its page");
    page.start_saving();
    out.commands.push(UiCommand::UpdateAccount {
        id: page.account,
        update,
    });
}

/// The engine saved `account` (GNOME's `AccountUpdated` handling): the log
/// says so, the window's toast too, and its page shows the saved account
/// and goes where Save was asked to go.
pub(super) fn account_updated(state: &mut AppState, account: &Account, out: &mut Outcome) {
    state.record_activity(
        KIND_ACCOUNT,
        ActivityOutcome::Success,
        tr!("Account saved"),
        &account.email,
        String::new(),
    );
    if !preferences::is_open(state) {
        return;
    }
    preferences::toast(state, tr!("Account saved"));
    let Some(page) = page_of_account(state, account.id) else {
        return;
    };
    page.form = AccountSettingsForm::from_account(account);
    page.revision = page.revision.wrapping_add(1);
    page.resets = page.resets.wrapping_add(1);
    page.error_field = None;
    page.saving = None;
    if let Some(leave) = page.leave_after_save.take() {
        preferences::go(state, leave, out);
    }
}

/// The engine removed the account `email` (GNOME's `AccountRemoved`
/// handling): the log says so, and so does the Preferences window's toast
/// when it is open, else the main window's. Its page has gone with it
/// ([`settle`]).
pub(super) fn account_removed(state: &mut AppState, email: &str, out: &mut Outcome) {
    state.record_activity(
        KIND_ACCOUNT,
        ActivityOutcome::Success,
        tr!("Account removed"),
        email,
        String::new(),
    );
    if preferences::is_open(state) {
        preferences::toast(state, tr!("Account removed"));
    } else {
        super::notices::say(state, tr!("Account removed"), out);
    }
}

/// The engine refused something for `account`. While its page waits for a
/// save, the wait ends there and the window says why: the main window's
/// toast is under the Preferences window.
pub(super) fn engine_refused(state: &mut AppState, account: Option<AccountId>, toast: &str) {
    let Some(account) = account else {
        return;
    };
    let Some(page) = page_of_account(state, account) else {
        return;
    };
    let is_identity_first = page
        .awaiting_identity
        .front()
        .is_some_and(|identity| page.saving.is_none_or(|save| *identity < save));
    if is_identity_first {
        // GNOME's dialog is gone already: the window says why.
        page.awaiting_identity.pop_front();
    } else if page.saving.take().is_some() {
        page.leave_after_save = None;
    } else {
        return;
    }
    preferences::toast(state, toast.to_string());
}

/// Build the update from the page and send it, or say why not.
fn send_update(
    state: &mut AppState,
    passwords: &AccountPasswords,
    leave: Option<Leave>,
    out: &mut Outcome,
) {
    let Some(window) = state.preferences.window.as_mut() else {
        return;
    };
    let Some(page) = window.page.as_mut() else {
        return;
    };
    let Some(account) = state.accounts.iter().find(|known| known.id == page.account) else {
        return;
    };
    // GNOME's Save is off while the sign-in runs and while nothing changed.
    if page.sign_in.is_some() || !page.is_changed(account) {
        return;
    }
    page.error_field = None;
    let typed = TypedPasswords {
        password: passwords.password.as_ref().map(FormSecret::expose),
        smtp_password: passwords.smtp_password.as_ref().map(FormSecret::expose),
    };
    let update = page.form.update(account, typed);
    if let Err(message) = update.validate_for_auth(&account.auth) {
        page.error_field = settings_field_for_message(message);
        page.leave_after_save = None;
        tracing::info!(account = ?page.account, "account settings refused before saving");
        preferences::toast(state, validation_text(message));
        return;
    }
    tracing::info!(account = ?page.account, "account settings: saving");
    page.start_saving();
    page.leave_after_save = leave;
    // GNOME sends the group's policy and domains first, then the account.
    out.commands
        .extend(page.from_rows.commands_for_save(page.account));
    out.commands.push(UiCommand::UpdateAccount {
        id: page.account,
        update,
    });
}

pub(super) fn page(state: &AppState) -> Option<&AccountPage> {
    state.preferences.window.as_ref()?.page.as_ref()
}

/// The open page, whichever it is.
pub(super) fn open_page_mut(state: &mut AppState) -> Option<&mut AccountPage> {
    state.preferences.window.as_mut()?.page.as_mut()
}

pub(super) fn page_mut(state: &mut AppState, id: u32) -> Result<&mut AccountPage, IntentError> {
    state
        .preferences
        .window
        .as_mut()
        .and_then(|window| window.page.as_mut())
        .filter(|page| page.id == id)
        .ok_or(IntentError::NoAccountPage)
}

pub(super) fn page_of_account(
    state: &mut AppState,
    account: AccountId,
) -> Option<&mut AccountPage> {
    state
        .preferences
        .window
        .as_mut()?
        .page
        .as_mut()
        .filter(|page| page.account == account)
}

/// The page `id` and its saved account, borrowed apart.
fn page_and_account(
    state: &mut AppState,
    id: u32,
) -> Result<(&mut AccountPage, &Account), IntentError> {
    let AppState {
        preferences,
        accounts,
        ..
    } = state;
    let page = preferences
        .window
        .as_mut()
        .and_then(|window: &mut Window| window.page.as_mut())
        .filter(|page| page.id == id)
        .ok_or(IntentError::NoAccountPage)?;
    let account = accounts
        .iter()
        .find(|known| known.id == page.account)
        .ok_or(IntentError::UnknownAccount)?;
    Ok((page, account))
}

impl AppState {
    /// The file dialog of the page `page` ended with `path`: read and crop it
    /// off this task. Nothing when that page has gone.
    pub fn set_avatar_from_path(&mut self, page: u32, path: PathBuf) -> Outcome {
        let mut out = Outcome::default();
        let Ok(open) = page_mut(self, page) else {
            return out;
        };
        open.photo_pick = open.photo_pick.wrapping_add(1);
        tracing::info!(page, "a photo was picked");
        out.effects.push(Effect::PrepareAvatar {
            page,
            pick: open.photo_pick,
            path,
        });
        out
    }

    /// The picture of the pick `pick` on the page `page`, read and cropped, or
    /// why not. A page that went, or a later pick, takes nothing.
    pub fn avatar_prepared(
        &mut self,
        page: u32,
        pick: u32,
        result: Result<Vec<u8>, AvatarRefusal>,
    ) -> Outcome {
        let mut out = Outcome::default();
        let Ok(open) = page_mut(self, page) else {
            return out;
        };
        if open.photo_pick != pick {
            return out;
        }
        match result {
            Ok(photo) => {
                tracing::info!(page, bytes = photo.len(), "photo ready");
                open.form.set_photo(photo);
            }
            Err(refusal) => {
                tracing::info!(page, ?refusal, "photo refused");
                preferences::toast(self, refusal.text());
            }
        }
        preferences::refresh(self, &mut out);
        out
    }

    pub(super) fn account_settings_dto(&self, page: &AccountPage) -> Option<AccountSettingsDto> {
        let account = self
            .accounts
            .iter()
            .find(|known| known.id == page.account)?;
        let form = &page.form;
        Some(AccountSettingsDto {
            id: page.id,
            account: account.id,
            revision: page.revision,
            resets: page.resets,
            title: account.label().to_string(),
            labels: labels(form, account),
            hero_name: form.hero_name(),
            hero_email: form.email().trim().to_string(),
            hero_chip: AccountChipDto {
                text: form.hero_chip(),
                accent: form.accent().to_string(),
                photo_url: self.photo_url(account.id, form.photo(), true),
            },
            display_name: form.display_name().to_string(),
            email: form.email().to_string(),
            sender_name: form.sender_name().to_string(),
            chip: form.chip().to_string(),
            accent: form.accent().to_string(),
            has_photo: !form.photo().is_empty(),
            sign_in_method: sign_in_method(account),
            is_browser_sign_in: !form.is_password(),
            hosts_editable: form.hosts_editable(),
            imap_host: form.imap_host().to_string(),
            imap_port: form.imap_port(),
            smtp_host: form.smtp_host().to_string(),
            smtp_port: form.smtp_port(),
            smtp_security: form.smtp_security(),
            split_credentials: form.split_credentials(),
            username: form.username().to_string(),
            smtp_username: form.smtp_username().to_string(),
            password_changed: form.password_changed(),
            smtp_password_changed: form.smtp_password_changed(),
            signing_in: page.sign_in.is_some(),
            sign_in_focus: page.sign_in_focus,
            can_save: page.sign_in.is_none() && page.is_changed(account),
            error_field: page.error_field,
            signature: signature_dialog::row_summary(self, account.id),
            same_domain_sender: page.from_rows.same_domain(),
            catch_all: page.from_rows.catch_all_text().to_string(),
            from_addresses: self.extra_from_address_dtos(page),
            identity_dialog: identities::dialog_dto(page),
            signature_dialog: self.signature_dialog_dto(page),
        })
    }
}

fn sign_in_method(account: &Account) -> String {
    use alcedo_core::{AuthMethod, OAuthProvider};
    match account.auth {
        AuthMethod::OAuth2 {
            provider: OAuthProvider::Google,
        } => tr!("Google (browser sign-in)"),
        AuthMethod::OAuth2 {
            provider: OAuthProvider::Microsoft,
        } => tr!("Microsoft (browser sign-in)"),
        AuthMethod::Password => tr!("Username and password (already saved)"),
    }
}

/// GNOME's words for the page; the user name and password rows' titles
/// follow "Different SMTP sign-in".
fn labels(form: &AccountSettingsForm, account: &Account) -> AccountSettingsLabels {
    AccountSettingsLabels {
        identity: tr!("Identity"),
        identity_detail: tr!(
            "Account name is only a label inside Alcedo. Email is the mailbox address and the default From. Your name is what people see when you react. Leave Chip blank to use initials from the account name."
        ),
        display_name: tr!("Account name"),
        email: tr!("Email"),
        sender_name: tr!("Your name"),
        chip: tr!("Chip"),
        background: tr!("Background"),
        background_detail: tr!("Color behind the chip initials"),
        chip_color: tr!("Chip color"),
        custom_color: tr!("Custom color"),
        photo: tr!("Photo"),
        photo_detail: if form.photo().is_empty() {
            tr!("None")
        } else {
            tr!("Cropped to a circle")
        },
        remove_photo: tr!("Remove photo"),
        sign_in_method: tr!("Sign-in method"),
        incoming: tr!("Incoming mail"),
        imap_host: tr!("IMAP host"),
        imap_port: tr!("IMAP port"),
        outgoing: tr!("Outgoing mail"),
        smtp_host: tr!("SMTP host"),
        smtp_port: tr!("SMTP port"),
        smtp_security: tr!("SMTP security"),
        smtp_security_detail: tr!(
            "SSL/TLS (port 465) or STARTTLS (port 587). Unencrypted SMTP is not supported."
        ),
        // GNOME's settings page names them plainly (the add dialog adds
        // "(recommended)").
        securities: vec![
            SettingsSecurityOptionDto {
                security: SmtpSecurityChoice::ImplicitTls,
                label: "SSL/TLS".into(),
            },
            SettingsSecurityOptionDto {
                security: SmtpSecurityChoice::Starttls,
                label: "STARTTLS".into(),
            },
        ],
        authentication: tr!("Authentication"),
        authentication_detail: form.authentication_detail(),
        split: tr!("Different SMTP sign-in"),
        split_detail: tr!("Use a separate username and password for outgoing mail."),
        username: form.username_label(),
        password: form.password_label(),
        smtp_username: tr!("SMTP username"),
        smtp_password: tr!("SMTP password"),
        show_password: tr!("Show Password"),
        password_mask: SAVED_PASSWORD_MASK.to_string(),
        sign_in_again: tr!("Sign in again"),
        sign_in_again_detail: tr!("Opens the browser to refresh this account."),
        save: tr!("Save"),
        signature: tr!("Signature"),
        edit: tr!("Edit"),
        from_addresses: tr!("From addresses"),
        from_addresses_detail: from_addresses_detail(&account.auth),
        same_domain_sender: tr!("Send from the saved address itself"),
        same_domain_sender_detail: tr!(
            "When you send from a saved address on this account’s domain, the mail server also treats that address as the sender, and failed-delivery notices come back to it. Turn off if your provider rejects those messages. Press Save to apply."
        ),
        catch_all: tr!("Catch-all domains (comma separated)"),
        catch_all_tooltip: tr!(
            "Every address on these domains is yours. Replies use the address the mail was sent to."
        ),
        add_address: tr!("Add Address"),
        delete: tr!("Delete"),
        remove_account: tr!("Remove Account"),
    }
}
