//! The message being written: opening it, what is typed into it, when the
//! reader takes its place and when it is discarded. The body arrives when the
//! editor saves it, not on every key.

use std::collections::HashMap;

use alcedo_core::{AccountId, AccountIdentity, ComposeFormat, GroupId};
use alcedo_html::{
    cid_imgs_for_display, cid_imgs_for_send, convert_compose_format, html_to_plain_email,
    looks_like_markdown, sanitize_compose_html,
};
use alcedo_i18n::{ntr, trf};
use sha2::{Digest, Sha256};

use super::asking::{self, Ask};
use super::replying::{Prepared, Threading};
use super::{AppState, Effect, IntentError, Outcome, intents};
use crate::compose_attachments::{
    format_part_size, referenced_inline_cids_in_text, remove_markdown_inline_tokens,
    strip_cid_images,
};
use crate::compose_parts::{ComposeParts, MAX_PASTED_IMAGE_BYTES, is_risky};
use crate::compose_rules::{
    DraftContents, FormatSwitch, decode_format_overrides, encode_format_overrides,
    format_for_account, format_overrides_after_choice, format_switch, from_account_label,
    from_choices, from_label, should_retarget_from,
};
use crate::contract::{
    AttachmentChipDto, BodyFormat, ComposerAccountDto, ComposerChange, ComposerDto, ComposerFocus,
    InlineImageDto, LabelPartDto, PatchKind, RecipientDto, RecipientField, RecipientFieldDto,
    RecipientPickerItemDto, RecipientPickerPageDto, RecipientPickerTab, RecipientSuggestionDto,
    RecipientSuggestionKind, ViewKey,
};
use crate::mail_document::{PREVIEW_PATH_PREFIX, prepare_preview_document};
use crate::recipient_autocomplete::{RecipientSuggestion, recipient_suggestions};
use crate::recipient_picker::{PickerItem, PickerKind, picker_items};
use crate::recipients::{Recipient, add_recipients, group_members, read_recipients};
use crate::search_suggestions::split_matches;

/// Longest text taken from a recipient field to look suggestions up for, in
/// characters.
const MAX_SUGGEST_CHARS: usize = 200;
/// The most rows one picker request returns.
const MAX_PICKER_PAGE: u32 = 100;

#[derive(Debug, Default)]
pub(super) struct Composing {
    composer: Option<Composer>,
    identities: HashMap<AccountId, Vec<AccountIdentity>>,
    /// Each account's catch-all domains: addresses on them are the user's.
    catch_all: HashMap<AccountId, Vec<String>>,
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

/// One of To, Cc and Bcc: the chips, then what is typed after them.
#[derive(Debug, Default)]
struct Recipients {
    chips: Vec<Recipient>,
    /// Typed, not yet a chip; it is the page's copy of the text box.
    pending: String,
}

impl Recipients {
    fn is_empty(&self) -> bool {
        self.chips.is_empty() && self.pending.trim().is_empty()
    }

    /// What was typed becomes chips.
    fn commit(&mut self) {
        let typed = std::mem::take(&mut self.pending);
        add_recipients(&mut self.chips, read_recipients(&typed));
    }

    fn dto(&self) -> RecipientFieldDto {
        RecipientFieldDto {
            chips: self.chips.iter().map(recipient_dto).collect(),
            pending: self.pending.clone(),
        }
    }
}

fn recipient_dto(recipient: &Recipient) -> RecipientDto {
    RecipientDto {
        text: recipient.text.clone(),
        label: recipient.label(),
        tooltip: recipient
            .address
            .as_ref()
            .filter(|address| address.chip_tooltip().is_some())
            .map(|address| address.formatted()),
        is_valid: recipient.is_valid(),
    }
}

#[derive(Debug)]
pub(super) struct Composer {
    pub(super) id: u32,
    account: AccountId,
    /// What the From field holds; read as an address when it is sent.
    from: String,
    to: Recipients,
    cc: Recipients,
    bcc: Recipients,
    subject: String,
    pub(super) body: String,
    pub(super) format: ComposeFormat,
    shown: bool,
    /// See [`ComposerDto::focus_request`].
    focus_request: u32,
    focus: ComposerFocus,
    /// Set for a reply or a forward: they stay with the account of the mail
    /// they answer, and carry its thread.
    threading: Option<Threading>,
    /// See [`ComposerDto::revision`].
    revision: u32,
    /// See [`ComposerDto::pending_revision`].
    pending_revision: u32,
    /// See [`ComposerDto::body_revision`].
    body_revision: u32,
    /// The Markdown preview's address, while it is shown.
    preview_url: Option<String>,
    /// A plain body that looks like Markdown may be previewed.
    looks_like_markdown: bool,
    /// The files and pictures the message carries. Their bytes never leave Rust.
    pub(super) parts: ComposeParts,
    /// Reads of picked or dropped files that have not ended.
    pub(super) reads_pending: u32,
    /// See [`ComposerDto::inline_request`].
    pub(super) inline_request: u32,
    /// See [`ComposerDto::inline_images`].
    pub(super) inline_batch: Vec<InlineImageDto>,
}

impl Composer {
    fn has_something_to_lose(&self) -> bool {
        let recipients = [&self.to, &self.cc, &self.bcc];
        // An HTML body the editor has touched keeps empty blocks with its own
        // spacing in them; only its words count.
        let text;
        let body = if self.format == ComposeFormat::Html {
            text = html_to_plain_email(&self.body);
            &text
        } else {
            &self.body
        };
        DraftContents {
            has_recipients: recipients.iter().any(|field| !field.is_empty()),
            subject: &self.subject,
            body,
            has_files: self.parts.has_parts() || self.reads_pending > 0,
        }
        .has_something_to_lose()
    }

    /// Rewrite the body in `format`, as GNOME converts it, and have the page
    /// load it. A body bound for the HTML editor is made safe first.
    fn convert_to(&mut self, format: ComposeFormat) {
        // Pictures shown in the body have no place in another format: they
        // become attachments, as in GNOME, and their links leave the body.
        let shown = referenced_inline_cids_in_text(self.format, &self.body);
        let moved = self.parts.drain_to_attachments(&shown);
        let converted = convert_compose_format(self.format, format, &self.body);
        let converted = match format {
            ComposeFormat::Html => strip_cid_images(&converted),
            _ => remove_markdown_inline_tokens(&converted, &moved),
        };
        self.body = if format == ComposeFormat::Html {
            sanitize_compose_html(&converted)
        } else {
            converted
        };
        self.format = format;
        self.preview_url = None;
        self.body_revision += 1;
        self.note_markdown_look();
    }

    /// Returns whether the preview button should now show or hide.
    fn note_markdown_look(&mut self) -> bool {
        let looks = self.format == ComposeFormat::Plain && looks_like_markdown(&self.body);
        std::mem::replace(&mut self.looks_like_markdown, looks) != looks
    }

    /// The body as the editor is given it: pictures shown by address.
    fn body_for_page(&self) -> String {
        if self.format == ComposeFormat::Html {
            cid_imgs_for_display(&self.body, self.parts.shas())
        } else {
            self.body.clone()
        }
    }

    fn can_preview(&self) -> bool {
        self.format == ComposeFormat::Markdown || self.looks_like_markdown
    }

    fn recipients_mut(&mut self, field: RecipientField) -> &mut Recipients {
        match field {
            RecipientField::To => &mut self.to,
            RecipientField::Cc => &mut self.cc,
            RecipientField::Bcc => &mut self.bcc,
        }
    }

    /// "Compose to …": the address joins the chips in To.
    fn add_recipient(&mut self, address: &str) {
        add_recipients(&mut self.to.chips, read_recipients(address));
    }
}

/// An HTML body as the editor holds it shows its pictures by address
/// (`alcedo-cid://<sha256>` with a `data-cid`); what Rust keeps, and sends,
/// names them `cid:`, as GNOME does. Other formats are kept as they are.
fn body_as_kept(format: ComposeFormat, body: String) -> String {
    if format == ComposeFormat::Html {
        cid_imgs_for_send(&body)
    } else {
        body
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
        Some(composer) if composer.shown => follow_account(state, account),
        Some(composer) if composer.has_something_to_lose() => {}
        _ => open(state, account),
    }
    if let Some(composer) = state.composing.composer.as_mut() {
        composer.shown = true;
        composer.focus = ComposerFocus::To;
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
        to: Recipients::default(),
        cc: Recipients::default(),
        bcc: Recipients::default(),
        subject: String::new(),
        body: String::new(),
        format,
        shown: true,
        focus_request: 0,
        focus: ComposerFocus::To,
        threading: None,
        revision: 0,
        pending_revision: 0,
        body_revision: 0,
        preview_url: None,
        looks_like_markdown: false,
        parts: ComposeParts::default(),
        reads_pending: 0,
        inline_request: 0,
        inline_batch: Vec::new(),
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
        retarget(state, account);
        patch(state, out);
        return Ok(());
    }
    // The page holds what was typed already, so nothing is sent back.
    let composer = known(state, id)?;
    match change {
        ComposerChange::To { value } => composer.to.pending = value,
        ComposerChange::Cc { value } => composer.cc.pending = value,
        ComposerChange::Bcc { value } => composer.bcc.pending = value,
        ComposerChange::Subject { value } => composer.subject = value,
        ComposerChange::From { value } => composer.from = value,
        ComposerChange::Account { .. } => {}
    }
    Ok(())
}

/// What is typed in a recipient field becomes chips.
pub(super) fn commit_recipients(
    state: &mut AppState,
    id: u32,
    field: RecipientField,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    known(state, id)?.recipients_mut(field).commit();
    patch(state, out);
    Ok(())
}

/// The addresses in `text` (a picked suggestion, a pasted list) become chips,
/// in place of what was typed.
pub(super) fn add_recipients_from_text(
    state: &mut AppState,
    id: u32,
    field: RecipientField,
    text: &str,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let recipients = known(state, id)?.recipients_mut(field);
    recipients.pending.clear();
    add_recipients(&mut recipients.chips, read_recipients(text));
    patch(state, out);
    Ok(())
}

/// The members of a contact group become chips, in place of what was typed.
pub(super) fn add_group(
    state: &mut AppState,
    id: u32,
    field: RecipientField,
    group: GroupId,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    known(state, id)?;
    let members = state
        .groups
        .iter()
        .find(|known| known.id == group && !known.is_system)
        .map(|group| group_members(group, &state.contacts))
        .ok_or(IntentError::UnknownGroup)?;
    let recipients = known(state, id)?.recipients_mut(field);
    recipients.pending.clear();
    add_recipients(
        &mut recipients.chips,
        members.into_iter().map(Recipient::from_address),
    );
    patch(state, out);
    Ok(())
}

/// Take away the chip named `text`. One that is gone already (an old click)
/// changes nothing.
pub(super) fn remove_recipient(
    state: &mut AppState,
    id: u32,
    field: RecipientField,
    text: &str,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let chips = &mut known(state, id)?.recipients_mut(field).chips;
    let Some(at) = chips.iter().position(|chip| chip.text == text) else {
        return Ok(());
    };
    chips.remove(at);
    patch(state, out);
    Ok(())
}

/// Take the chip named `text` back into the text box. What was typed there
/// becomes chips first, so nothing is lost.
pub(super) fn edit_recipient(
    state: &mut AppState,
    id: u32,
    field: RecipientField,
    text: &str,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let composer = known(state, id)?;
    let recipients = composer.recipients_mut(field);
    recipients.commit();
    let Some(at) = recipients.chips.iter().position(|chip| chip.text == text) else {
        patch(state, out);
        return Ok(());
    };
    recipients.pending = recipients.chips.remove(at).text;
    composer.pending_revision += 1;
    patch(state, out);
    Ok(())
}

/// A body written as HTML is not taken for text, or the other way round: it
/// left the editor before the format changed. Nothing goes back to the page,
/// unless plain text starts or stops looking like Markdown (the preview
/// button follows that).
pub(super) fn set_body(
    state: &mut AppState,
    id: u32,
    body: String,
    format: BodyFormat,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let composer = known(state, id)?;
    if (format == BodyFormat::Html) != (composer.format == ComposeFormat::Html) {
        return Ok(());
    }
    composer.body = body_as_kept(composer.format, body);
    // Pictures the body stopped mentioning are kept for an undo, not sent.
    let shown = referenced_inline_cids_in_text(composer.format, &composer.body);
    composer.parts.park(&shown);
    if composer.note_markdown_look() {
        patch(state, out);
    }
    Ok(())
}

/// The user picked `format` with `body` in the editor, written in the format
/// the message has now. A switch that would drop formatting is asked about
/// first; any other converts the body at once.
pub(super) fn choose_format(
    state: &mut AppState,
    id: u32,
    format: ComposeFormat,
    body: String,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let composer = known(state, id)?;
    // An HTML body may come straight from the source view, so it is made safe
    // here as when the source view is left; a switch that is then cancelled
    // keeps the safe one.
    composer.body = if composer.format == ComposeFormat::Html {
        sanitize_compose_html(&cid_imgs_for_send(&body))
    } else {
        body
    };
    match format_switch(composer.format, format, &composer.body) {
        FormatSwitch::Keep => {}
        FormatSwitch::AskFirst => {
            asking::ask(
                state,
                Ask::SwitchFormat {
                    composer: id,
                    format,
                },
                out,
            );
        }
        FormatSwitch::Convert => switch_format(state, id, format, out),
    }
    Ok(())
}

/// Convert the message to `format` and remember that format for its account,
/// as GNOME does. A message closed since the question was asked stays closed.
pub(super) fn switch_format(
    state: &mut AppState,
    id: u32,
    format: ComposeFormat,
    out: &mut Outcome,
) {
    let Ok(composer) = known(state, id) else {
        return;
    };
    composer.convert_to(format);
    let account = composer.account;
    let overrides = format_overrides_after_choice(
        ComposeFormat::from_gsettings(&state.settings.compose_format),
        decode_format_overrides(&state.settings.compose_format_by_account),
        account,
        format,
    );
    state.settings.compose_format_by_account = encode_format_overrides(&overrides);
    intents::save_settings(state, out);
    patch(state, out);
}

/// The HTML source view was left: what it holds is made safe and goes back
/// into the editor, as GNOME does. Source for a message no longer in HTML
/// (it left the page before a switch) is dropped.
pub(super) fn set_html_source(
    state: &mut AppState,
    id: u32,
    html: &str,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let composer = known(state, id)?;
    if composer.format != ComposeFormat::Html {
        return Ok(());
    }
    composer.body = sanitize_compose_html(&cid_imgs_for_send(html));
    composer.body_revision += 1;
    patch(state, out);
    Ok(())
}

/// Show the body rendered from Markdown, or go back to writing. The body to
/// render arrived just before, as on every pause in typing.
pub(super) fn show_preview(
    state: &mut AppState,
    id: u32,
    shown: bool,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let look = state.preview_look();
    let origin = state.config.mail_origin.clone();
    let composer = known(state, id)?;
    if !shown || !composer.can_preview() {
        composer.preview_url = None;
        patch(state, out);
        return Ok(());
    }
    let document = prepare_preview_document(&composer.body, &look);
    let key = preview_key(id, &document.html);
    composer.preview_url = Some(format!("{origin}{PREVIEW_PATH_PREFIX}{id}?k={key}"));
    out.effects.push(Effect::StorePreview {
        composer: id,
        key,
        document,
    });
    patch(state, out);
    Ok(())
}

/// The preview's address changes with what it shows, so the frame loads it
/// afresh.
fn preview_key(id: u32, html: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(id.to_le_bytes());
    hash.update(html.as_bytes());
    hash.finalize()[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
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
        follow_account(state, account);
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

/// The domains of `account` on which every address is the user's.
pub(super) fn catch_all_updated(state: &mut AppState, account: AccountId, domains: Vec<String>) {
    state.composing.catch_all.insert(account, domains);
}

/// The addresses that are the user's on `account`, besides its own: its
/// identities and its catch-all domains.
pub(super) fn own_addresses(
    state: &AppState,
    account: AccountId,
) -> (&[AccountIdentity], &[String]) {
    let identities = state.composing.identities.get(&account);
    let catch_all = state.composing.catch_all.get(&account);
    (
        identities.map(Vec::as_slice).unwrap_or(&[]),
        catch_all.map(Vec::as_slice).unwrap_or(&[]),
    )
}

/// The message being written, when it holds something that Discard would ask
/// about.
pub(super) fn unfinished(state: &AppState) -> Option<u32> {
    state
        .composing
        .composer
        .as_ref()
        .filter(|composer| composer.has_something_to_lose())
        .map(|composer| composer.id)
}

/// How the message being written is tied to the mail it answers; `None` for a
/// new message.
#[cfg(test)]
pub(super) fn threading_of_open(state: &AppState) -> Option<&Threading> {
    state.composing.composer.as_ref()?.threading.as_ref()
}

/// Start a reply or a forward in place of the message being written. The one
/// being written was asked about before, if it held something.
pub(super) fn open_prepared(state: &mut AppState, prepared: Prepared, out: &mut Outcome) {
    open(state, prepared.account);
    let Some(composer) = state.composing.composer.as_mut() else {
        return;
    };
    composer.from = prepared.from;
    for (field, emails) in [
        (&mut composer.to, prepared.to),
        (&mut composer.cc, prepared.cc),
    ] {
        add_recipients(
            &mut field.chips,
            emails
                .into_iter()
                .map(|email| Recipient::from_address(alcedo_core::Address { name: None, email })),
        );
    }
    composer.subject = prepared.text.subject;
    composer.body = prepared.text.body_text;
    composer.format = prepared.format;
    composer.threading = Some(prepared.threading);
    composer.focus = prepared.focus;
    composer.focus_request += 1;
    composer.note_markdown_look();
    patch(state, out);
}

/// Accounts were added, changed or removed. A message whose account went away
/// moves to another; with none left it cannot be kept.
pub(super) fn accounts_changed(state: &mut AppState, out: &mut Outcome) {
    let accounts = &state.accounts;
    state
        .composing
        .identities
        .retain(|id, _| accounts.iter().any(|account| account.id == *id));
    state
        .composing
        .catch_all
        .retain(|id, _| accounts.iter().any(|account| account.id == *id));
    let Some(account) = state.composing.composer.as_ref().map(|c| c.account) else {
        return;
    };
    if !state.accounts.iter().any(|known| known.id == account) {
        match compose_account(state) {
            Some(next) => retarget(state, next),
            None => state.composing.composer = None,
        }
    }
    patch(state, out);
}

/// The folder on screen changed account: a new message follows it, a reply or
/// a forward stays with the account of the mail it answers.
fn follow_account(state: &mut AppState, account: AccountId) {
    let Some(composer) = state.composing.composer.as_ref() else {
        return;
    };
    if should_retarget_from(composer.account, account, composer.threading.is_some()) {
        retarget(state, account);
    }
}

/// Unless the message is from `account` already, send it from there, with that
/// account's own address and format. The body is converted as GNOME does,
/// except that formatting HTML cannot carry elsewhere is kept, in HTML: a
/// question because a folder was opened would surprise.
fn retarget(state: &mut AppState, account: AccountId) {
    let Some(current) = state.composing.composer.as_ref().map(|c| c.account) else {
        return;
    };
    if current == account {
        return;
    }
    let from = account_email(state, account);
    let format = starting_format(state, account);
    if let Some(composer) = state.composing.composer.as_mut() {
        composer.account = account;
        composer.from = from;
        composer.revision += 1;
        if format_switch(composer.format, format, &composer.body) == FormatSwitch::Convert {
            composer.convert_to(format);
        }
    }
}

pub(super) fn known(state: &mut AppState, id: u32) -> Result<&mut Composer, IntentError> {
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
    format_for_account(
        ComposeFormat::from_gsettings(&state.settings.compose_format),
        &decode_format_overrides(&state.settings.compose_format_by_account),
        account,
    )
}

pub(super) fn patch(state: &AppState, out: &mut Outcome) {
    out.patch(PatchKind::Composer {
        composer: state.composer_dto().map(Box::new),
    });
}

impl AppState {
    /// What a recipient field offers for the `text` typed in it.
    pub fn recipient_suggestions(&self, text: &str) -> Vec<RecipientSuggestionDto> {
        let text = text.trim();
        if text.chars().count() > MAX_SUGGEST_CHARS {
            return Vec::new();
        }
        recipient_suggestions(text, &self.contacts, &self.groups, &self.sent_recipients)
            .into_iter()
            .map(|suggestion| {
                let label = suggestion.plain_label();
                let parts = split_matches(&label, text)
                    .into_iter()
                    .map(|(part, matched)| LabelPartDto {
                        text: part.to_string(),
                        matched,
                    })
                    .collect();
                match suggestion {
                    RecipientSuggestion::Group { id, members, .. } => RecipientSuggestionDto {
                        label: parts,
                        subtitle: Some(ntr!("{n} member", "{n} members", members)),
                        kind: RecipientSuggestionKind::Group { group: id },
                    },
                    RecipientSuggestion::Person { email, title } => RecipientSuggestionDto {
                        label: parts,
                        subtitle: None,
                        kind: RecipientSuggestionKind::Person {
                            text: person_text(title, email),
                        },
                    },
                }
            })
            .collect()
    }

    /// A window of the recipient picker's list for `tab` and `query`: rows
    /// `offset..offset + limit`. O(contacts + groups + sent) per call.
    pub fn recipient_picker_page(
        &self,
        tab: RecipientPickerTab,
        query: &str,
        offset: u32,
        limit: u32,
    ) -> RecipientPickerPageDto {
        let query = query.trim();
        if query.chars().count() > MAX_SUGGEST_CHARS {
            return RecipientPickerPageDto {
                items: Vec::new(),
                total: 0,
            };
        }
        let kind = match tab {
            RecipientPickerTab::All => PickerKind::All,
            RecipientPickerTab::Contacts => PickerKind::Contacts,
            RecipientPickerTab::Sent => PickerKind::Sent,
        };
        let listed = picker_items(
            &self.contacts,
            &self.groups,
            &self.sent_recipients,
            query,
            kind,
        );
        let items = listed
            .iter()
            .skip(offset as usize)
            .take(limit.min(MAX_PICKER_PAGE) as usize)
            .map(|item| match item {
                PickerItem::Group { id, name, members } => RecipientPickerItemDto {
                    title: name.clone(),
                    subtitle: ntr!("{n} member", "{n} members", *members),
                    kind: RecipientSuggestionKind::Group { group: *id },
                },
                PickerItem::Person {
                    email,
                    title,
                    subtitle,
                    from_sent,
                } => RecipientPickerItemDto {
                    title: title.clone(),
                    subtitle: if *from_sent && tab == RecipientPickerTab::All {
                        // TRANSLATORS: {details} describes an address; "Sent" means it came from sent mail.
                        trf!("{details} · Sent", details = subtitle)
                    } else {
                        subtitle.clone()
                    },
                    kind: RecipientSuggestionKind::Person {
                        text: person_text(title.clone(), email.clone()),
                    },
                },
            })
            .collect();
        RecipientPickerPageDto {
            items,
            total: u32::try_from(listed.len()).unwrap_or(u32::MAX),
        }
    }

    pub(super) fn composer_dto(&self) -> Option<ComposerDto> {
        let composer = self.composing.composer.as_ref()?;
        let account = self
            .accounts
            .iter()
            .find(|account| account.id == composer.account)?;
        let lists = self.attachment_lists();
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
            focus: composer.focus,
            revision: composer.revision,
            pending_revision: composer.pending_revision,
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
            to: composer.to.dto(),
            cc: composer.cc.dto(),
            bcc: composer.bcc.dto(),
            subject: composer.subject.clone(),
            body: composer.body_for_page(),
            format: composer.format.into(),
            body_revision: composer.body_revision,
            editor_url: format!("{}/compose/{}", self.config.mail_origin, composer.id),
            preview_url: composer.preview_url.clone(),
            can_preview: composer.can_preview(),
            attachments: composer
                .parts
                .attachments()
                .iter()
                .map(|attached| AttachmentChipDto {
                    id: attached.id,
                    name: attached.part.filename.clone(),
                    size_label: format_part_size(attached.part.bytes.len() as u64),
                    is_risky: is_risky(&lists, &attached.part.filename, &attached.part.bytes),
                })
                .collect(),
            is_reading_files: composer.reads_pending > 0,
            inline_request: composer.inline_request,
            inline_images: composer.inline_batch.clone(),
            max_pasted_image_bytes: MAX_PASTED_IMAGE_BYTES as u64,
        })
    }
}

/// The text a chip is made from: `Name <address>`, or the bare address when
/// the name only repeats it.
fn person_text(title: String, email: String) -> String {
    alcedo_core::Address {
        name: Some(title).filter(|name| !name.eq_ignore_ascii_case(&email)),
        email,
    }
    .formatted()
}
