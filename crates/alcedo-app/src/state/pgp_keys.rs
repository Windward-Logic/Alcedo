//! The account page's OpenPGP group (GNOME's `account_settings.rs` OpenPGP
//! rows and their dialogs), and "Use key" on an Autocrypt offer.
//!
//! - **Passphrases** arrive once, inside a `FormSecret` of the intent, and go
//!   straight into `UiCommand::PgpGenerate` / `PgpImport` as a `SecretText`.
//!   Nothing here keeps one. Continue with an empty passphrase, or two that
//!   differ, keeps the dialog open with Rust's reason (GNOME closes it and
//!   does nothing, which reads as success).
//! - **The key file** is picked and read by Rust ([`Effect::PickKeyFile`],
//!   [`crate::key_file`]); its text is held here, redacted, until the import
//!   dialog answers. Cancel, a later pick, leaving the page, closing the
//!   window or removing the account drops it ([`settle`]).
//! - Generate and Import are refused while the account has a key (GNOME
//!   hides both rows then), so a stale page cannot replace a key.
//! - **Export** goes to the clipboard with GNOME's toast "Public key copied
//!   ({fingerprint})" (decisions 1, 2). A public key is public.
//! - **Remove** asks GNOME's "Remove OpenPGP key?" first.
//! - **Autocrypt** (decision 6): the offered key is kept by message; the page
//!   sends only the message id, and "Use key" sends `PgpAcceptPeer`. Offers
//!   of the same address go with it, as in GNOME, so a second "Use key" sends
//!   nothing.
//! - **Errors:** a key command marks its account; the engine's next error for
//!   it (not a network one) is said in the Preferences window's toast too,
//!   since the main window's is under it.

use std::collections::{HashMap, HashSet};

use alcedo_core::{
    AccountId, MessageId, PgpAccountState, SecretText, UiCommand, format_fingerprint_display,
    looks_like_network_failure,
};
use alcedo_i18n::{tr, trf};

use super::account_page;
use super::composer_pgp;
use super::preferences::{self, Question};
use super::reader_extras::readers_changed;
use super::{AppState, Effect, IntentError, Outcome, notices};
use crate::contract::{
    AccountPgpDto, AccountPgpLabels, ConfirmDto, FormSecret, PassphraseDialogDto, PassphraseKind,
    PgpAction, RemoveAnswer,
};
use crate::key_file::KeyFileRefusal;

/// What the OpenPGP group keeps between intents.
#[derive(Debug, Default)]
pub(super) struct PgpKeys {
    /// The engine's word on each account's keys, as last sent.
    by_account: HashMap<AccountId, PgpAccountState>,
    /// Accounts a key command was sent for and not yet answered.
    waiting: HashSet<AccountId>,
    /// Number of the last passphrase dialog opened.
    last_dialog: u32,
    dialog: Option<PassphraseDialog>,
    /// Number of the last key file asked for; only its read is taken.
    last_pick: u32,
    /// The page the last key file dialog stands over, and its pick.
    picking: Option<(u32, u32)>,
    /// Keys offered through Autocrypt, by the message that carried them.
    offers: HashMap<MessageId, AutocryptOffer>,
}

impl PgpKeys {
    /// Whether a passphrase dialog is open (and, for an import, holds a key).
    #[cfg(test)]
    pub(super) fn has_dialog(&self) -> bool {
        self.dialog.is_some()
    }
}

#[derive(Debug)]
struct PassphraseDialog {
    id: u32,
    page: u32,
    account: AccountId,
    kind: DialogKind,
    error: Option<DialogError>,
}

#[derive(Debug)]
enum DialogKind {
    Generate,
    /// The secret key read from the picked file, until Import or Cancel.
    Import {
        key: SecretText,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DialogError {
    Empty,
    Mismatch,
}

impl DialogError {
    fn text(self) -> String {
        match self {
            Self::Empty => tr!("Enter a passphrase."),
            Self::Mismatch => tr!("The passphrases do not match."),
        }
    }
}

/// A key a message's sender offered. The key is public; it stays in Rust
/// all the same, so the page only ever sends the message id.
#[derive(Debug)]
struct AutocryptOffer {
    account: AccountId,
    email: String,
    armored: String,
}

pub(super) fn act(
    state: &mut AppState,
    page: u32,
    action: PgpAction,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let account = account_page::page_mut(state, page)?.account;
    let on = Row { page, account };
    match action {
        PgpAction::AskGenerate => open_dialog(state, page, account, DialogKind::Generate),
        PgpAction::Generate {
            dialog,
            passphrase,
            confirm,
        } => generate(state, on, dialog, passphrase, &confirm, out)?,
        PgpAction::PickKeyFile => pick_key_file(state, on, out),
        PgpAction::Import { dialog, passphrase } => import(state, on, dialog, passphrase, out)?,
        PgpAction::CancelDialog { dialog } => {
            if dialog_mut(state, page, dialog).is_ok() {
                tracing::info!(page, "passphrase dialog cancelled");
                state.pgp_keys.dialog = None;
            }
        }
        PgpAction::Export => {
            if has_key(state, account) {
                tracing::info!(page, account = ?account, "exporting the public key");
                send(state, account, UiCommand::PgpExportPublic { account }, out);
            }
        }
        PgpAction::SetSignOutgoing { on: enabled } => set_sign_outgoing(state, on, enabled, out),
        PgpAction::AskRemove => {
            if has_key(state, account) && preferences::ask(state, Question::RemovePgpKey) {
                tracing::info!(page, "asking before removing the OpenPGP key");
            }
        }
        PgpAction::AnswerRemove { question, answer } => {
            if preferences::take_question(state, question, Question::RemovePgpKey)
                && answer == RemoveAnswer::Remove
            {
                tracing::info!(page, account = ?account, "removing the OpenPGP key");
                send(state, account, UiCommand::PgpDeleteKey { account }, out);
            }
        }
    }
    Ok(())
}

/// The account page a row was used on, and its account.
#[derive(Clone, Copy)]
struct Row {
    page: u32,
    account: AccountId,
}

/// Continue in the Generate dialog: the pair checked, then the command.
fn generate(
    state: &mut AppState,
    on: Row,
    dialog: u32,
    passphrase: FormSecret,
    confirm: &FormSecret,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let open = dialog_mut(state, on.page, dialog)?;
    if !matches!(open.kind, DialogKind::Generate) {
        return Err(IntentError::NoPassphraseDialog);
    }
    let refusal = if passphrase.is_empty() {
        Some(DialogError::Empty)
    } else if passphrase != *confirm {
        Some(DialogError::Mismatch)
    } else {
        None
    };
    if let Some(refusal) = refusal {
        tracing::info!(
            page = on.page,
            ?refusal,
            "new OpenPGP key: passphrase refused"
        );
        open.error = Some(refusal);
        return Ok(());
    }
    state.pgp_keys.dialog = None;
    if has_key(state, on.account) {
        return Ok(());
    }
    tracing::info!(page = on.page, account = ?on.account, "generating an OpenPGP key");
    let command = UiCommand::PgpGenerate {
        account: on.account,
        passphrase: passphrase.into_secret(),
    };
    send(state, on.account, command, out);
    Ok(())
}

/// The Import key row: the system's file dialog, then Rust reads the file.
fn pick_key_file(state: &mut AppState, on: Row, out: &mut Outcome) {
    if has_key(state, on.account) {
        return;
    }
    let keys = &mut state.pgp_keys;
    keys.last_pick = keys.last_pick.wrapping_add(1);
    keys.picking = Some((on.page, keys.last_pick));
    tracing::info!(page = on.page, "asking which OpenPGP key file to import");
    out.effects.push(Effect::PickKeyFile {
        page: on.page,
        pick: keys.last_pick,
    });
}

/// Continue in the Import dialog: the held key and the passphrase go to the
/// engine; blank means the key is not encrypted (GNOME).
fn import(
    state: &mut AppState,
    on: Row,
    dialog: u32,
    passphrase: FormSecret,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    dialog_mut(state, on.page, dialog)?;
    let Some(PassphraseDialog {
        kind: DialogKind::Import { key },
        ..
    }) = state.pgp_keys.dialog.take()
    else {
        return Err(IntentError::NoPassphraseDialog);
    };
    if has_key(state, on.account) {
        return Ok(());
    }
    let passphrase = (!passphrase.is_empty()).then(|| passphrase.into_secret());
    tracing::info!(
        page = on.page,
        account = ?on.account,
        encrypted = passphrase.is_some(),
        "importing an OpenPGP key"
    );
    let command = UiCommand::PgpImport {
        account: on.account,
        armored: key,
        passphrase,
    };
    send(state, on.account, command, out);
    Ok(())
}

/// The Sign outgoing mail switch: only with a key (GNOME greys it out
/// without one). The switch shows the new value at once.
fn set_sign_outgoing(state: &mut AppState, on: Row, enabled: bool, out: &mut Outcome) {
    let Some(keys) = state
        .pgp_keys
        .by_account
        .get_mut(&on.account)
        .filter(|keys| keys.own.is_some() && keys.sign_outgoing != enabled)
    else {
        return;
    };
    keys.sign_outgoing = enabled;
    tracing::info!(page = on.page, account = ?on.account, enabled, "sign outgoing mail");
    let command = UiCommand::PgpSetSignOutgoing {
        account: on.account,
        enabled,
    };
    send(state, on.account, command, out);
}

/// Open the passphrase dialog over `page`, in place of any other.
fn open_dialog(state: &mut AppState, page: u32, account: AccountId, kind: DialogKind) {
    if has_key(state, account) {
        return;
    }
    let keys = &mut state.pgp_keys;
    keys.last_dialog = keys.last_dialog.wrapping_add(1);
    tracing::info!(page, dialog = keys.last_dialog, "passphrase dialog opened");
    keys.dialog = Some(PassphraseDialog {
        id: keys.last_dialog,
        page,
        account,
        kind,
        error: None,
    });
}

/// The open dialog `dialog` over `page`.
fn dialog_mut(
    state: &mut AppState,
    page: u32,
    dialog: u32,
) -> Result<&mut PassphraseDialog, IntentError> {
    state
        .pgp_keys
        .dialog
        .as_mut()
        .filter(|open| open.id == dialog && open.page == page)
        .ok_or(IntentError::NoPassphraseDialog)
}

fn has_key(state: &AppState, account: AccountId) -> bool {
    state
        .pgp_keys
        .by_account
        .get(&account)
        .is_some_and(|keys| keys.own.is_some())
}

/// Send a key command for `account`; its error, if one comes, is its answer.
fn send(state: &mut AppState, account: AccountId, command: UiCommand, out: &mut Outcome) {
    state.pgp_keys.waiting.insert(account);
    out.commands.push(command);
}

/// After every event and intent: a dialog or a pick whose page has gone
/// (back, the window closed, the account removed) goes with it, and so does
/// a key read for it.
pub(super) fn settle(state: &mut AppState) {
    let open_page = account_page::page(state).map(|page| page.id);
    let keys = &mut state.pgp_keys;
    if keys
        .dialog
        .as_ref()
        .is_some_and(|dialog| Some(dialog.page) != open_page)
    {
        tracing::debug!("passphrase dialog closed with its page");
        keys.dialog = None;
    }
    if keys
        .picking
        .is_some_and(|(page, _)| Some(page) != open_page)
    {
        keys.picking = None;
    }
}

/// The group's rows for `account`'s page.
pub(super) fn account_dto(state: &AppState, account: AccountId) -> Option<Box<AccountPgpDto>> {
    let page = account_page::page(state).filter(|page| page.account == account)?;
    let keys = state.pgp_keys.by_account.get(&account);
    let own = keys.and_then(|keys| keys.own.as_ref());
    let has_key = own.is_some();
    let dialog = state
        .pgp_keys
        .dialog
        .as_ref()
        .filter(|dialog| dialog.page == page.id && dialog.account == account)
        .map(dialog_dto);
    let remove_question = match state.preferences.window.as_ref()?.question {
        Some((id, Question::RemovePgpKey)) => Some(remove_question(id)),
        _ => None,
    };
    Some(Box::new(AccountPgpDto {
        labels: labels(),
        has_key,
        key_subtitle: own.map_or_else(
            || tr!("No key configured for this account"),
            |own| {
                trf!(
                    "Fingerprint {fingerprint}",
                    fingerprint = format_fingerprint_display(&own.fingerprint)
                )
            },
        ),
        sign_outgoing: keys.is_some_and(|keys| keys.sign_outgoing),
        can_sign_outgoing: has_key,
        can_generate: !has_key,
        can_export: has_key,
        can_remove: has_key,
        dialog,
        remove_question,
    }))
}

fn labels() -> AccountPgpLabels {
    AccountPgpLabels {
        title: tr!("OpenPGP"),
        description: tr!("Sign and encrypt mail with OpenPGP."),
        key_title: tr!("OpenPGP key"),
        sign_title: tr!("Sign outgoing mail"),
        sign_subtitle: tr!("Attach an OpenPGP signature to messages you send"),
        generate_title: tr!("Generate key"),
        generate_subtitle: tr!("Create a new OpenPGP key for this account"),
        import_title: tr!("Import key"),
        import_subtitle: tr!("Import an existing secret key from a file"),
        export_title: tr!("Export public key"),
        export_subtitle: tr!("Copy your public key to the clipboard"),
        remove_title: tr!("Remove OpenPGP key"),
    }
}

/// GNOME's two dialogs (`prompt_pgp_passphrase`,
/// `prompt_pgp_import_passphrase`): labels and Rust's reason, never a value.
fn dialog_dto(dialog: &PassphraseDialog) -> PassphraseDialogDto {
    let error = dialog.error.map(DialogError::text);
    match dialog.kind {
        DialogKind::Generate => PassphraseDialogDto {
            id: dialog.id,
            kind: PassphraseKind::Generate,
            title: tr!("Choose a passphrase"),
            body: tr!("Use a strong passphrase. Alcedo stores it in your system keyring."),
            passphrase_label: tr!("Passphrase"),
            confirm_label: Some(tr!("Confirm passphrase")),
            accept_label: tr!("Continue"),
            cancel_label: tr!("Cancel"),
            error,
        },
        DialogKind::Import { .. } => PassphraseDialogDto {
            id: dialog.id,
            kind: PassphraseKind::Import,
            title: tr!("Import OpenPGP key"),
            body: tr!("Leave the passphrase blank if the key is not encrypted."),
            passphrase_label: tr!("Passphrase"),
            confirm_label: None,
            accept_label: tr!("Import"),
            cancel_label: tr!("Cancel"),
            error,
        },
    }
}

/// GNOME's question, with its red Remove; Cancel is the default.
fn remove_question(id: u32) -> ConfirmDto {
    ConfirmDto {
        id,
        title: tr!("Remove OpenPGP key?"),
        body: tr!("The secret key will be deleted from this device. Sent mail is not affected."),
        accept_label: tr!("Remove"),
        cancel_label: tr!("Cancel"),
        other_label: None,
        date: None,
        detail: None,
        is_destructive: true,
    }
}

impl AppState {
    /// The key file of the pick `pick` on the page `page` was read, or why
    /// not. A page that went, or a later pick, takes nothing; a key is held,
    /// redacted, until the import dialog answers.
    pub fn pgp_key_file_read(
        &mut self,
        page: u32,
        pick: u32,
        read: Result<SecretText, KeyFileRefusal>,
    ) -> Outcome {
        let mut out = Outcome::default();
        if self.pgp_keys.picking != Some((page, pick)) {
            return out;
        }
        self.pgp_keys.picking = None;
        let Ok(account) = account_page::page_mut(self, page).map(|open| open.account) else {
            return out;
        };
        match read {
            Ok(key) => {
                tracing::info!(page, bytes = key.expose().len(), "OpenPGP key file read");
                open_dialog(self, page, account, DialogKind::Import { key });
            }
            Err(refusal) => {
                tracing::info!(page, ?refusal, "OpenPGP key file refused");
                preferences::toast(self, refusal.text());
            }
        }
        self.refresh_areas(&mut out);
        out
    }
}

/// The engine's word on an account's keys and sign switch.
pub(super) fn state_updated(state: &mut AppState, keys: PgpAccountState, out: &mut Outcome) {
    let account = keys.account_id;
    state.pgp_keys.waiting.remove(&account);
    state.pgp_keys.by_account.insert(account, keys);
    composer_pgp::keys_changed(state, account, out);
}

/// The engine's word on `account`'s keys, as last sent.
pub(super) fn account_keys(state: &AppState, account: AccountId) -> Option<&PgpAccountState> {
    state.pgp_keys.by_account.get(&account)
}

/// The account's public key is ready: to the clipboard, with GNOME's toast.
/// The key is not logged; the bridge logs only its length.
pub(super) fn public_key_ready(
    state: &mut AppState,
    account: AccountId,
    fingerprint: String,
    armored: String,
    out: &mut Outcome,
) {
    state.pgp_keys.waiting.remove(&account);
    tracing::info!(account = ?account, "public key to the clipboard");
    out.effects.push(Effect::CopyText { text: armored });
    let text = trf!(
        "Public key copied ({fingerprint})",
        fingerprint = format_fingerprint_display(&fingerprint)
    );
    if preferences::is_open(state) {
        preferences::toast(state, text);
    } else {
        notices::say(state, text, out);
    }
}

/// The engine sent `message` (shown as `toast`) for `account`. When a key
/// command waits for it and it is not the network, it is that command's
/// answer: the Preferences window says it too.
pub(super) fn engine_refused(
    state: &mut AppState,
    account: Option<AccountId>,
    message: &str,
    toast: &str,
) {
    let Some(account) = account else {
        return;
    };
    if looks_like_network_failure(message) || !state.pgp_keys.waiting.remove(&account) {
        return;
    }
    tracing::info!(account = ?account, "the engine refused a key command");
    preferences::toast(state, toast.to_string());
}

/// The account went: what was kept for it goes too.
pub(super) fn account_removed(state: &mut AppState, account: AccountId) {
    let keys = &mut state.pgp_keys;
    keys.by_account.remove(&account);
    keys.waiting.remove(&account);
    keys.offers.retain(|_, offer| offer.account != account);
}

/// A message's sender offered a key through Autocrypt. Kept by message, for
/// the account of the message; a message not known here is dropped (GNOME).
pub(super) fn keep_autocrypt_offer(
    state: &mut AppState,
    message: MessageId,
    email: String,
    armored: String,
) {
    let account = state
        .list
        .find(message)
        .or_else(|| {
            state
                .reader
                .iter()
                .chain(state.window_readers.values())
                .filter(|reader| reader.id == message)
                .find_map(|reader| reader.pinned.as_ref())
        })
        .map(|envelope| envelope.account_id);
    let Some(account) = account else {
        tracing::debug!("an Autocrypt offer for a message not on screen dropped");
        return;
    };
    state.pgp_keys.offers.insert(
        message,
        AutocryptOffer {
            account,
            email,
            armored,
        },
    );
}

/// The address the sender of `message` offered a key for, while the offer
/// stands (the reader's banner says it).
pub(super) fn offer_email(state: &AppState, message: MessageId) -> Option<&str> {
    state
        .pgp_keys
        .offers
        .get(&message)
        .map(|offer| offer.email.as_str())
}

/// "Use key" on the offer of `message`: the engine adds the key. Offers of
/// the same address for the same account go with it (another account's offer
/// stays: that account has not taken the key); a second press finds none and sends nothing.
/// Every reader that showed one of those offers is drawn again.
pub(super) fn accept_autocrypt(state: &mut AppState, message: MessageId, out: &mut Outcome) {
    let Some(offer) = state.pgp_keys.offers.remove(&message) else {
        return;
    };
    let mut gone: Vec<MessageId> = state
        .pgp_keys
        .offers
        .iter()
        .filter(|(_, other)| other.account == offer.account && other.email == offer.email)
        .map(|(id, _)| *id)
        .collect();
    gone.push(message);
    state
        .pgp_keys
        .offers
        .retain(|_, other| other.account != offer.account || other.email != offer.email);
    for id in gone {
        readers_changed(state, id, out);
    }
    tracing::info!(account = ?offer.account, "using a key offered through Autocrypt");
    send(
        state,
        offer.account,
        UiCommand::PgpAcceptPeer {
            account: offer.account,
            email: offer.email,
            armored: offer.armored,
        },
        out,
    );
}
