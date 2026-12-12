//! The message being written: opening it, what is typed into it, when the
//! reader takes its place and when it is discarded. The body arrives when the
//! editor saves it, not on every key.

use std::collections::HashMap;

use alcedo_core::{AccountId, AccountIdentity, ComposeFormat};

use super::asking::{self, Ask};
use super::{AppState, IntentError, Outcome};
use crate::compose_rules::{
    DraftContents, decode_format_overrides, format_for_account, from_account_label, from_choices,
    from_label, should_retarget_from,
};
use crate::contract::{
    BodyFormat, ComposerAccountDto, ComposerChange, ComposerDto, PatchKind, ViewKey,
};

#[derive(Debug, Default)]
pub(super) struct Composing {
    composer: Option<Composer>,
    identities: HashMap<AccountId, Vec<AccountIdentity>>,
    /// The account of the last folder shown, which a new message from
    /// Everything starts in (GNOME's `last-account`, for this run).
    last_account: Option<AccountId>,
    last_id: u32,
}

impl Composing {
    /// The composer covers the reader.
    pub(super) fn is_shown(&self) -> bool {
        self.composer
            .as_ref()
            .is_some_and(|composer| composer.shown)
    }

    /// The composer on screen.
    pub(super) fn shown_id(&self) -> Option<u32> {
        self.composer
            .as_ref()
            .filter(|composer| composer.shown)
            .map(|composer| composer.id)
    }
}

#[derive(Debug)]
struct Composer {
    id: u32,
    account: AccountId,
    /// What the From field holds; read as an address when it is sent.
    from: String,
    to: String,
    cc: String,
    bcc: String,
    subject: String,
    body: String,
    format: ComposeFormat,
    shown: bool,
    /// See [`ComposerDto::focus_request`].
    focus_request: u32,
    /// See [`ComposerDto::revision`].
    revision: u32,
}

impl Composer {
    fn has_something_to_lose(&self) -> bool {
        let recipients = [&self.to, &self.cc, &self.bcc];
        DraftContents {
            has_recipients: recipients.iter().any(|field| !field.trim().is_empty()),
            subject: &self.subject,
            body: &self.body,
            has_files: false,
        }
        .has_something_to_lose()
    }

    fn add_recipient(&mut self, address: &str) {
        let typed = self.to.trim().trim_end_matches(',').trim_end();
        self.to = if typed.is_empty() {
            address.to_string()
        } else {
            format!("{typed}, {address}")
        };
        self.revision += 1;
    }
}

/// Start a new message, or go back to the one being written: what was written
/// is never thrown away. An empty one a mail had covered starts afresh, from
/// the account on screen now. `to` joins its recipients.
pub(super) fn compose(state: &mut AppState, to: Option<&str>, out: &mut Outcome) {
    let Some(account) = compose_account(state) else {
        return;
    };
    match state.composing.composer.as_ref() {
        // As in GNOME, Compose over an open composer moves its From to the
        // account on screen.
        Some(composer) if composer.shown => move_to_account(state, account),
        Some(composer) if composer.has_something_to_lose() => {}
        _ => open(state, account),
    }
    if let Some(composer) = state.composing.composer.as_mut() {
        composer.shown = true;
        composer.focus_request += 1;
        if let Some(address) = to {
            composer.add_recipient(address);
        }
    }
    patch(state, out);
}

fn open(state: &mut AppState, account: AccountId) {
    state.composing.last_id += 1;
    let format = starting_format(state, account);
    state.composing.composer = Some(Composer {
        id: state.composing.last_id,
        account,
        from: account_email(state, account),
        to: String::new(),
        cc: String::new(),
        bcc: String::new(),
        subject: String::new(),
        body: String::new(),
        format,
        shown: true,
        focus_request: 0,
        revision: 0,
    });
}

pub(super) fn edit(
    state: &mut AppState,
    id: u32,
    change: ComposerChange,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if let ComposerChange::Account { account } = change {
        known(state, id)?;
        if !state.accounts.iter().any(|known| known.id == account) {
            return Err(IntentError::UnknownAccount);
        }
        move_to_account(state, account);
        patch(state, out);
        return Ok(());
    }
    // The page holds what was typed already, so nothing is sent back.
    let composer = known(state, id)?;
    match change {
        ComposerChange::To { value } => composer.to = value,
        ComposerChange::Cc { value } => composer.cc = value,
        ComposerChange::Bcc { value } => composer.bcc = value,
        ComposerChange::Subject { value } => composer.subject = value,
        ComposerChange::From { value } => composer.from = value,
        ComposerChange::Account { .. } => {}
    }
    Ok(())
}

/// A body written as HTML is not taken for text, or the other way round: it
/// left the editor before the format changed.
pub(super) fn set_body(
    state: &mut AppState,
    id: u32,
    body: String,
    format: BodyFormat,
) -> Result<(), IntentError> {
    let composer = known(state, id)?;
    if (format == BodyFormat::Html) == (composer.format == ComposeFormat::Html) {
        composer.body = body;
    }
    Ok(())
}

/// Close the composer, after a question when it holds something.
pub(super) fn discard(state: &mut AppState, id: u32, out: &mut Outcome) -> Result<(), IntentError> {
    if known(state, id)?.has_something_to_lose() {
        asking::ask(state, Ask::DiscardDraft(id), out);
    } else {
        close(state, id, out);
    }
    Ok(())
}

/// The question was answered with yes.
pub(super) fn close(state: &mut AppState, id: u32, out: &mut Outcome) {
    if state
        .composing
        .composer
        .take_if(|composer| composer.id == id)
        .is_some()
    {
        patch(state, out);
    }
}

/// The user chose mail to read: the reader takes the composer's place. What
/// was written stays for the next Compose.
pub(super) fn leave(state: &mut AppState, out: &mut Outcome) {
    let Some(composer) = state.composing.composer.as_mut().filter(|c| c.shown) else {
        return;
    };
    composer.shown = false;
    patch(state, out);
}

/// The user went from the view `left` to another. A composer on screen
/// follows the folder's account, as in GNOME.
pub(super) fn view_chosen(state: &mut AppState, left: ViewKey, out: &mut Outcome) {
    let chosen = account_of(state, state.view);
    if let Some(account) = chosen.or_else(|| account_of(state, left)) {
        state.composing.last_account = Some(account);
    }
    if let Some(account) = chosen
        && state.composing.is_shown()
    {
        move_to_account(state, account);
        patch(state, out);
    }
}

pub(super) fn identities_updated(
    state: &mut AppState,
    account: AccountId,
    identities: Vec<AccountIdentity>,
    out: &mut Outcome,
) {
    state.composing.identities.insert(account, identities);
    if state.composing.composer.is_some() {
        patch(state, out);
    }
}

/// Accounts were added, changed or removed. A message whose account went away
/// moves to another; with none left it cannot be kept.
pub(super) fn accounts_changed(state: &mut AppState, out: &mut Outcome) {
    let accounts = &state.accounts;
    state
        .composing
        .identities
        .retain(|id, _| accounts.iter().any(|account| account.id == *id));
    let Some(account) = state.composing.composer.as_ref().map(|c| c.account) else {
        return;
    };
    if !state.accounts.iter().any(|known| known.id == account) {
        match compose_account(state) {
            Some(next) => move_to_account(state, next),
            None => state.composing.composer = None,
        }
    }
    patch(state, out);
}

/// Unless the message is from `account` already, send it from there, with that
/// account's own address and format.
fn move_to_account(state: &mut AppState, account: AccountId) {
    let Some(current) = state.composing.composer.as_ref().map(|c| c.account) else {
        return;
    };
    // Replies and forwards (which stay put) arrive with task 3.6.
    if !should_retarget_from(current, account, false) {
        return;
    }
    let from = account_email(state, account);
    let format = starting_format(state, account);
    if let Some(composer) = state.composing.composer.as_mut() {
        composer.account = account;
        composer.from = from;
        composer.format = format;
        composer.revision += 1;
    }
}

fn known(state: &mut AppState, id: u32) -> Result<&mut Composer, IntentError> {
    state
        .composing
        .composer
        .as_mut()
        .filter(|composer| composer.id == id)
        .ok_or(IntentError::UnknownComposer)
}

/// The account a new message is from: the folder's on screen, else the last
/// folder's, else the first.
fn compose_account(state: &AppState) -> Option<AccountId> {
    account_of(state, state.view)
        .or(state.composing.last_account)
        .filter(|id| state.accounts.iter().any(|account| account.id == *id))
        .or_else(|| state.ordered_accounts().first().map(|account| account.id))
}

fn account_of(state: &AppState, view: ViewKey) -> Option<AccountId> {
    match view {
        ViewKey::Folder { id } => state.folder(id).map(|folder| folder.account_id),
        ViewKey::Everything | ViewKey::Search => None,
    }
}

fn account_email(state: &AppState, id: AccountId) -> String {
    state
        .accounts
        .iter()
        .find(|account| account.id == id)
        .map(|account| account.email.clone())
        .unwrap_or_default()
}

fn starting_format(state: &AppState, account: AccountId) -> ComposeFormat {
    let chosen = format_for_account(
        ComposeFormat::from_gsettings(&state.settings.compose_format),
        &decode_format_overrides(&state.settings.compose_format_by_account),
        account,
    );
    match chosen {
        // Until task 3.4 brings the HTML editor, such a message starts as text.
        ComposeFormat::Html => ComposeFormat::Plain,
        format => format,
    }
}

fn patch(state: &AppState, out: &mut Outcome) {
    out.patch(PatchKind::Composer {
        composer: state.composer_dto().map(Box::new),
    });
}

impl AppState {
    pub(super) fn composer_dto(&self) -> Option<ComposerDto> {
        let composer = self.composing.composer.as_ref()?;
        let account = self
            .accounts
            .iter()
            .find(|account| account.id == composer.account)?;
        let identities = self
            .composing
            .identities
            .get(&composer.account)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        Some(ComposerDto {
            id: composer.id,
            is_shown: composer.shown,
            focus_request: composer.focus_request,
            revision: composer.revision,
            accounts: self
                .ordered_accounts()
                .into_iter()
                .map(|account| ComposerAccountDto {
                    id: account.id,
                    label: from_account_label(account),
                })
                .collect(),
            account: composer.account,
            from: composer.from.clone(),
            from_choices: from_choices(identities)
                .iter()
                .map(|choice| from_label(choice, account, identities))
                .collect(),
            to: composer.to.clone(),
            cc: composer.cc.clone(),
            bcc: composer.bcc.clone(),
            subject: composer.subject.clone(),
            body: composer.body.clone(),
            format: composer.format.into(),
        })
    }
}
