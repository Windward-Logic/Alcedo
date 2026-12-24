//! The messages being written: opening them, what is typed into them, when the
//! reader takes the place of the one in the main window, the ones in windows
//! of their own, and when they are discarded. The body arrives when the
//! editor saves it, not on every key.

use std::collections::{BTreeMap, HashMap};

use alcedo_core::compose_status::draft_status_subtitle;
use alcedo_core::{
    AccountId, AccountIdentity, CidInline, ComposeAttachment, ComposeDraft, ComposeFormat,
    ComposeInline, GroupId,
};
use alcedo_html::{
    cid_imgs_for_display, cid_imgs_for_send, convert_compose_format, html_to_plain_email,
    looks_like_markdown, sanitize_compose_html,
};
use alcedo_i18n::{ntr, tr, trf};
use sha2::{Digest, Sha256};

use super::asking::{self, Ask};
use super::composer_pgp::{self, PgpChoice};
use super::drafting::{self, DraftCopy, Drafting};
use super::replying::{Prepared, Threading};
use super::signing::{self, Signing};
use super::{AppState, Effect, IntentError, Outcome, extensions, notices, settings};
use crate::compose_attachments::{
    format_part_size, referenced_inline_cids_in_text, remove_markdown_inline_tokens,
    strip_cid_images,
};
use crate::compose_draft_store::sha256_hex;
use crate::compose_parts::{ComposeParts, MAX_PASTED_IMAGE_BYTES, is_risky};
use crate::compose_rules::{
    DraftContents, FormatSwitch, decode_format_overrides, encode_format_overrides,
    format_for_account, format_overrides_after_choice, format_switch, from_account_label,
    from_choices, from_identity_label, from_label, should_retarget_from,
};
use crate::contract::{
    AttachmentChipDto, BodyFormat, ComposerAccountDto, ComposerChange, ComposerDto, ComposerFocus,
    InlineImageDto, LabelPartDto, PatchKind, RecipientDto, RecipientField, RecipientFieldDto,
    RecipientPickerItemDto, RecipientPickerPageDto, RecipientPickerTab, RecipientSuggestionDto,
    RecipientSuggestionKind, ViewKey,
};
use crate::extension_rules::ComposerBodyChange;
use crate::mail_document::{PREVIEW_PATH_PREFIX, prepare_preview_document};
use crate::mailto::MailtoPrefill;
use crate::recipient_autocomplete::{RecipientSuggestion, recipient_suggestions};
use crate::recipient_picker::{PickerItem, PickerKind, picker_items};
use crate::recipients::{Recipient, add_recipients, group_members, read_recipients};
use crate::search_suggestions::split_matches;
use crate::send_privacy::{self, SendOptions};
use crate::signature_rules::{signed_body, visible_text};

/// Longest text taken from a recipient field to look suggestions up for, in
/// characters.
const MAX_SUGGEST_CHARS: usize = 200;
/// The most rows one picker request returns.
const MAX_PICKER_PAGE: u32 = 100;

#[derive(Debug, Default)]
pub(super) struct Composing {
    /// The message being written in the main window, over the reader.
    pub(super) composer: Option<Composer>,
    /// The messages being written in windows of their own, by id (GNOME's
    /// detached composers). One id is in one place only.
    windows: BTreeMap<u32, Composer>,
    /// The copies of the message being written, and what a crash left.
    pub(super) drafting: Drafting,
    identities: HashMap<AccountId, Vec<AccountIdentity>>,
    /// Each account's catch-all domains: addresses on them are the user's.
    catch_all: HashMap<AccountId, Vec<String>>,
    last_id: u32,
    /// The accounts' signatures and the snippets, as the engine told them.
    pub(super) signing: Signing,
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

    /// The message `id`, in the main window or in a window of its own.
    pub(super) fn get(&self, id: u32) -> Option<&Composer> {
        self.composer
            .as_ref()
            .filter(|composer| composer.id == id)
            .or_else(|| self.windows.get(&id))
    }

    pub(super) fn get_mut(&mut self, id: u32) -> Option<&mut Composer> {
        if self
            .composer
            .as_ref()
            .is_some_and(|composer| composer.id == id)
        {
            return self.composer.as_mut();
        }
        self.windows.get_mut(&id)
    }

    /// The message `id` to change, with the signatures it is signed from.
    pub(super) fn signing_mut(&mut self, id: u32) -> Option<(&mut Composer, &Signing)> {
        let composer = if self
            .composer
            .as_ref()
            .is_some_and(|composer| composer.id == id)
        {
            self.composer.as_mut()
        } else {
            self.windows.get_mut(&id)
        }?;
        Some((composer, &self.signing))
    }

    /// `id` is written in a window of its own.
    pub(super) fn is_window(&self, id: u32) -> bool {
        self.windows.contains_key(&id)
    }

    /// Every message being written, the main window's first.
    pub(super) fn all(&self) -> impl Iterator<Item = &Composer> {
        self.composer.iter().chain(self.windows.values())
    }

    /// The message `id` leaves the place it was written in.
    pub(super) fn take(&mut self, id: u32) -> Option<(Composer, Was)> {
        if let Some(composer) = self.composer.take_if(|composer| composer.id == id) {
            return Some((composer, Was::Inline));
        }
        self.windows
            .remove(&id)
            .map(|composer| (composer, Was::Window))
    }
}

/// Where a message being written was before it left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Was {
    Inline,
    Window,
}

/// Where a message being written is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// In the main window, over the reader.
    Inline,
    /// In a window of its own, named this while it has no subject.
    Window(WindowTitle),
}

/// GNOME's names for a composer window whose message has no subject.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WindowTitle {
    Compose,
    Reply,
    Forward,
}

impl WindowTitle {
    fn text(self) -> String {
        match self {
            WindowTitle::Compose => tr!("Compose"),
            WindowTitle::Reply => tr!("Reply"),
            WindowTitle::Forward => tr!("Forward"),
        }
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
    pub(super) account: AccountId,
    /// What the From field holds; read as an address when it is sent.
    pub(super) from: String,
    to: Recipients,
    cc: Recipients,
    bcc: Recipients,
    subject: String,
    pub(super) body: String,
    pub(super) format: ComposeFormat,
    pub(super) shown: bool,
    /// See [`ComposerDto::focus_request`].
    focus_request: u32,
    focus: ComposerFocus,
    /// Set for a reply or a forward: they stay with the account of the mail
    /// they answer, and carry its thread.
    threading: Option<Threading>,
    /// The sender this reply approves as a contact once it is sent.
    approve_contact: Option<String>,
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
    /// Where the message is saved: this computer, and the Drafts folder.
    pub(super) copy: DraftCopy,
    /// Reads of picked or dropped files that have not ended.
    pub(super) reads_pending: u32,
    /// See [`ComposerDto::inline_request`].
    pub(super) inline_request: u32,
    /// See [`ComposerDto::inline_images`].
    pub(super) inline_batch: Vec<InlineImageDto>,
    /// Whether the account's signature belongs in the message (GNOME's
    /// "Include signature"); on for every message that starts.
    pub(super) include_signature: bool,
    /// The body holds a signature that was put in by the rules, so a body of
    /// nothing else is not something to lose.
    pub(super) has_signature: bool,
    /// What the body shows when the signature is all it holds. Text typed
    /// anywhere else makes the body differ, even below the signature.
    pub(super) bare_signature: String,
    /// See [`ComposerDto::snippet_request`].
    pub(super) snippet_request: u32,
    /// See [`ComposerDto::snippet_text`].
    pub(super) snippet_text: String,
    /// See [`ComposerDto::close_request`].
    close_request: u32,
    /// The Sign and Encrypt switches as the user left them ([`composer_pgp`]).
    pub(super) pgp: PgpChoice,
}

impl Composer {
    /// The thread of the mail this one replies to or forwards; `None` for a
    /// new message.
    pub(super) fn thread(&self) -> Option<alcedo_core::ThreadId> {
        self.threading.as_ref().and_then(|t| t.thread)
    }

    pub(super) fn has_something_to_lose(&self) -> bool {
        let recipients = [&self.to, &self.cc, &self.bcc];
        // An HTML body the editor has touched keeps empty blocks with its own
        // spacing in them; only its words count.
        let text;
        // A new message that holds only its signature is untouched: as
        // GNOME's autosave already treats it, and the other mail programs.
        let body =
            if self.has_signature && visible_text(&self.body, self.format) == self.bare_signature {
                ""
            } else if self.format == ComposeFormat::Html {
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

    /// Whether the signature is the last thing in the body, so that taking it
    /// out (which cuts from it to the end) loses nothing the person wrote.
    /// Words or pictures typed below it, or a quote, make this false.
    pub(super) fn signature_is_last(&self) -> bool {
        if !self.has_signature {
            return false;
        }
        let stripped = signed_body(&self.body, self.format, None, false);
        let Some(tail) = self.body.strip_prefix(stripped.as_str()) else {
            return false;
        };
        visible_text(tail, self.format) == self.bare_signature
    }

    /// The signature the rules put in goes out of the body; the user's text
    /// stays. `signing::resign` follows, which also sees to its pictures and
    /// to `has_signature`.
    pub(super) fn take_out_signature(&mut self) {
        if !self.has_signature {
            return;
        }
        let stripped = signed_body(&self.body, self.format, None, false);
        if stripped != self.body {
            self.set_signed_body(stripped);
        }
    }

    /// The rules gave the body another signature: the page loads the new body.
    pub(super) fn set_signed_body(&mut self, body: String) {
        self.body = body;
        self.body_revision += 1;
        self.note_markdown_look();
    }

    /// The address of the first recipient in To, chip or typed: what a
    /// snippet's placeholders are filled from.
    pub(super) fn first_recipient_email(&self) -> Option<String> {
        self.to
            .chips
            .iter()
            .find_map(|chip| chip.address.as_ref().map(|address| address.email.clone()))
            .or_else(|| {
                read_recipients(&self.to.pending)
                    .into_iter()
                    .find_map(|chip| chip.address.map(|address| address.email))
            })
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
        Some(composer) if composer.shown => follow_account(state, account, out),
        Some(composer) if composer.has_something_to_lose() => {}
        _ => {
            open(state, account, out);
            if let Some(id) = state.composing.composer.as_ref().map(|c| c.id) {
                signing::resign(state, id, out);
            }
        }
    }
    if let Some(composer) = state.composing.composer.as_mut() {
        composer.shown = true;
        composer.focus = ComposerFocus::To;
        composer.focus_request += 1;
        if let Some(address) = to {
            composer.add_recipient(address);
        }
    }
    patch_inline(state, out);
}

/// A message another program asked for with a `mailto:` link (6.6): new, in
/// the main window in place of the one there (the caller asked first when
/// that held something), from the account a new message is from, and filled
/// from the link. Its text is plain text, written in the account's format
/// before the signature goes in. `false` with no account to write from.
pub(super) fn open_from_link(
    state: &mut AppState,
    link: &MailtoPrefill,
    out: &mut Outcome,
) -> bool {
    let Some(account) = compose_account(state) else {
        return false;
    };
    open(state, account, out);
    let Some(composer) = state.composing.composer.as_mut() else {
        return false;
    };
    for (field, written) in [
        (&mut composer.to, &link.to),
        (&mut composer.cc, &link.cc),
        (&mut composer.bcc, &link.bcc),
    ] {
        add_recipients(&mut field.chips, read_recipients(written));
    }
    composer.subject = link.subject.clone();
    let format = composer.format;
    composer.format = ComposeFormat::Plain;
    composer.body = link.body.clone();
    composer.convert_to(format);
    composer.shown = true;
    composer.focus = if composer.to.is_empty() {
        ComposerFocus::To
    } else {
        ComposerFocus::Body
    };
    composer.focus_request += 1;
    let id = composer.id;
    signing::resign(state, id, out);
    patch_inline(state, out);
    changed(state, id, out);
    true
}

/// A message with nothing in it, from `account`, numbered for the page.
fn blank(state: &mut AppState, account: AccountId) -> Composer {
    state.composing.last_id += 1;
    let format = starting_format(state, account);
    Composer {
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
        approve_contact: None,
        revision: 0,
        pending_revision: 0,
        body_revision: 0,
        preview_url: None,
        looks_like_markdown: false,
        parts: ComposeParts::default(),
        copy: DraftCopy::default(),
        reads_pending: 0,
        inline_request: 0,
        inline_batch: Vec::new(),
        include_signature: true,
        has_signature: false,
        bare_signature: String::new(),
        snippet_request: 0,
        snippet_text: String::new(),
        close_request: 0,
        pgp: composer_pgp::starting(state, account),
    }
}

/// `composer`, which left the screen to be sent, is being written again at
/// `place`, as it was. The main window's place must be free. Its pictures are
/// given to the page again, in case they were dropped since.
pub(super) fn reopen(
    state: &mut AppState,
    mut composer: Composer,
    place: Place,
    out: &mut Outcome,
) {
    composer.show_again();
    let pictures: Vec<CidInline> = composer
        .parts
        .live_inlines()
        .into_iter()
        .map(cid_inline)
        .collect();
    if !pictures.is_empty() {
        out.effects
            .push(Effect::StoreInlineImages { images: pictures });
    }
    let id = show(state, composer, place, out);
    // The file on this computer was removed when it was queued.
    changed(state, id, out);
}

/// `composer` is shown at `place`: in the main window, in place of what was
/// there (which the caller has dealt with), or in a new window.
fn show(state: &mut AppState, composer: Composer, place: Place, out: &mut Outcome) -> u32 {
    let id = composer.id;
    match place {
        Place::Inline => {
            state.composing.composer = Some(composer);
            patch_inline(state, out);
        }
        Place::Window(title) => open_window(state, composer, title, out),
    }
    id
}

/// A window of its own for `composer`, named after its subject, else
/// `title` (as GNOME names it once, when it opens).
fn open_window(
    state: &mut AppState,
    mut composer: Composer,
    title: WindowTitle,
    out: &mut Outcome,
) {
    composer.shown = true;
    let id = composer.id;
    let title = if composer.subject.is_empty() {
        title.text()
    } else {
        composer.subject.clone()
    };
    state.composing.windows.insert(id, composer);
    patch(state, id, out);
    out.effects.push(Effect::ShowComposerWindow {
        composer: id,
        title,
    });
}

/// Open in New Window: the message being written in the main window moves to
/// a window of its own, as it is; the reader takes its place. One already in
/// a window is brought forward.
pub(super) fn pop_out(state: &mut AppState, id: u32, out: &mut Outcome) -> Result<(), IntentError> {
    if let Some(composer) = state.composing.windows.get(&id) {
        let title = composer.subject.clone();
        out.effects.push(Effect::ShowComposerWindow {
            composer: id,
            title,
        });
        return Ok(());
    }
    let composer = state
        .composing
        .composer
        .take_if(|composer| composer.id == id)
        .ok_or(IntentError::UnknownComposer)?;
    patch_inline(state, out);
    open_window(state, composer, WindowTitle::Compose, out);
    Ok(())
}

impl AppState {
    /// The person closed the window of the composer `id` (its close button,
    /// or the window manager).
    pub fn composer_window_closing(&mut self, id: u32) -> Outcome {
        let mut out = Outcome::default();
        window_closing(self, id, &mut out);
        out
    }
}

/// The window of `id` is being closed. Its page is asked to go through
/// Discard, as its button does, so what was just typed is kept or asked
/// about first. A window with no message behind it closes at once.
pub(super) fn window_closing(state: &mut AppState, id: u32, out: &mut Outcome) {
    let Some(composer) = state.composing.windows.get_mut(&id) else {
        out.effects
            .push(Effect::CloseComposerWindow { composer: id });
        return;
    };
    composer.close_request += 1;
    patch(state, id, out);
}

/// The window of `id`, whose message has left it, closes; its question goes
/// with it.
pub(super) fn close_window(state: &mut AppState, id: u32, out: &mut Outcome) {
    asking::forget_window(state, id);
    notices::forget_window(state, id, out);
    out.patch(PatchKind::ComposerWindow { id, composer: None });
    out.effects
        .push(Effect::CloseComposerWindow { composer: id });
}

/// Start a new message, in place of one that holds nothing. A copy of the old
/// one in the Drafts folder, left from when it held something, goes with it.
fn open(state: &mut AppState, account: AccountId, out: &mut Outcome) {
    let fresh = blank(state, account);
    if let Some(old) = state.composing.composer.replace(fresh) {
        drafting::delete_copies(&old, out);
    }
}

/// The message in `draft` being written at `place`; in the main window, in
/// place of what was there (which the caller has dealt with). Its pictures
/// are stored for the editor to show. `None` when the account is not one of
/// ours.
#[expect(clippy::too_many_lines)]
pub(super) fn open_from_draft(
    state: &mut AppState,
    draft: ComposeDraft,
    place: Place,
    out: &mut Outcome,
) -> Option<u32> {
    if !state
        .accounts
        .iter()
        .any(|account| account.id == draft.account_id)
    {
        return None;
    }
    let mut composer = blank(state, draft.account_id);
    let identities = state
        .composing
        .identities
        .get(&draft.account_id)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    composer.from = match (&draft.custom_from, draft.identity_id) {
        (Some(custom), _) => custom.clone(),
        (None, Some(id)) => identities
            .iter()
            .find(|identity| identity.id == id)
            .map(from_identity_label)
            .unwrap_or_else(|| composer.from.clone()),
        (None, None) => composer.from.clone(),
    };
    for (field, written) in [
        (&mut composer.to, &draft.to),
        (&mut composer.cc, &draft.cc),
        (&mut composer.bcc, &draft.bcc),
    ] {
        add_recipients(
            &mut field.chips,
            written.iter().flat_map(|text| read_recipients(text)),
        );
    }
    composer.subject = draft.subject;
    composer.format = draft.format;
    composer.body = if draft.format == ComposeFormat::Html {
        sanitize_compose_html(&draft.body_text)
    } else {
        draft.body_text
    };
    // A signature already in the body is the rules' to swap; none is added.
    composer.has_signature =
        signed_body(&composer.body, composer.format, None, false) != composer.body;
    if draft.in_reply_to.is_some() || draft.references.is_some() || draft.thread_id.is_some() {
        composer.threading = Some(Threading {
            in_reply_to: draft.in_reply_to,
            references: draft.references,
            thread: draft.thread_id,
        });
    }
    for attachment in draft.attachments {
        composer.parts.attach(attachment);
    }
    let shown = referenced_inline_cids_in_text(composer.format, &composer.body);
    let (kept, _overflow) = composer.parts.add_inlines(draft.inlines, &shown);
    if !kept.is_empty() {
        composer.inline_request += 1;
        composer.inline_batch = kept.iter().map(inline_dto).collect();
        out.effects.push(Effect::StoreInlineImages {
            images: kept.iter().map(cid_inline).collect(),
        });
    }
    composer.copy = DraftCopy::of_saved(draft.imap_draft, composer.account);
    composer.pgp = PgpChoice {
        sign: draft.sign,
        encrypt: draft.encrypt,
    };
    composer.focus = ComposerFocus::Body;
    composer.focus_request += 1;
    composer.note_markdown_look();
    Some(show(state, composer, place, out))
}

fn inline_dto(picture: &ComposeInline) -> InlineImageDto {
    InlineImageDto {
        content_id: picture.content_id.clone(),
        name: picture.filename.clone(),
        sha256: sha256_hex(&picture.bytes),
    }
}

pub(super) fn cid_inline(picture: &ComposeInline) -> CidInline {
    CidInline {
        sha256: sha256_hex(&picture.bytes),
        mime: picture.mime.clone(),
        bytes: picture.bytes.clone(),
        cid: Some(picture.content_id.clone()),
    }
}

/// The message as the engine and the local file take it. `with_bytes` false
/// leaves the bytes of files and pictures out: the local file keeps them apart.
pub(super) fn draft_of(state: &AppState, id: u32, with_bytes: bool) -> Option<ComposeDraft> {
    let composer = state.composing.get(id)?;
    draft_from(state, composer, with_bytes)
}

/// [`draft_of`] for a message that is not the one on screen (one held before
/// sending). A message whose account is gone keeps its From text as typed.
#[expect(clippy::too_many_lines)]
pub(super) fn draft_from(
    state: &AppState,
    composer: &Composer,
    with_bytes: bool,
) -> Option<ComposeDraft> {
    let account = state
        .accounts
        .iter()
        .find(|account| account.id == composer.account);
    let identities = state
        .composing
        .identities
        .get(&composer.account)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let (identity_id, custom_from) = match account {
        Some(account) => composer.identity_for_from(account, identities),
        None => composer.typed_from(),
    };
    let (sign, encrypt) = composer_pgp::effective(state, composer);
    let strings = |field: &Recipients| -> Vec<String> {
        let typed = field.pending.trim();
        field
            .chips
            .iter()
            .map(|chip| chip.text.clone())
            .chain((!typed.is_empty()).then(|| typed.to_string()))
            .collect()
    };
    let bytes = |bytes: &[u8]| {
        if with_bytes {
            bytes.to_vec()
        } else {
            Vec::new()
        }
    };
    let options = SendOptions::from_settings(&state.settings);
    Some(ComposeDraft {
        account_id: composer.account,
        to: strings(&composer.to),
        cc: strings(&composer.cc),
        bcc: strings(&composer.bcc),
        subject: composer.subject.clone(),
        body_text: composer.body.clone(),
        format: composer.format,
        request_mdn: options.request_mdn,
        tracking_pixel_url: options.tracking_pixel_url,
        attachments: composer
            .parts
            .attachments()
            .iter()
            .map(|attached| ComposeAttachment {
                filename: attached.part.filename.clone(),
                mime: attached.part.mime.clone(),
                bytes: bytes(&attached.part.bytes),
            })
            .collect(),
        inlines: composer
            .parts
            .live_inlines()
            .into_iter()
            .map(|picture| ComposeInline {
                content_id: picture.content_id.clone(),
                filename: picture.filename.clone(),
                mime: picture.mime.clone(),
                bytes: bytes(&picture.bytes),
            })
            .collect(),
        collect_outgoing_contacts: options.collect_outgoing_contacts,
        in_reply_to: composer
            .threading
            .as_ref()
            .and_then(|t| t.in_reply_to.clone()),
        references: composer
            .threading
            .as_ref()
            .and_then(|t| t.references.clone()),
        thread_id: composer.threading.as_ref().and_then(|t| t.thread),
        approve_contact_email: composer.approve_contact.clone(),
        sign,
        encrypt,
        autocrypt_header: None,
        identity_id,
        custom_from,
        imap_draft: composer.copy.imap.clone(),
        reaction_emoji: None,
    })
}

impl Composer {
    /// What is typed after the chips of To, Cc and Bcc becomes chips, as
    /// before a send. Returns whether anything was typed.
    pub(super) fn commit_typed_recipients(&mut self) -> bool {
        let mut typed = false;
        for field in [&mut self.to, &mut self.cc, &mut self.bcc] {
            if !field.pending.trim().is_empty() {
                typed = true;
            }
            field.commit();
        }
        if typed {
            self.pending_revision += 1;
        }
        typed
    }

    pub(super) fn has_recipients(&self) -> bool {
        [&self.to, &self.cc, &self.bcc]
            .iter()
            .any(|field| !field.chips.is_empty())
    }

    /// What the chips of To, Cc and Bcc say, for the keys they need.
    pub(super) fn recipient_texts(&self) -> Vec<String> {
        [&self.to, &self.cc, &self.bcc]
            .into_iter()
            .flat_map(|field| &field.chips)
            .map(|chip| chip.text.clone())
            .collect()
    }

    /// The first chip that is not an email address, as it was typed.
    pub(super) fn first_invalid_recipient(&self) -> Option<&str> {
        [&self.to, &self.cc, &self.bcc]
            .into_iter()
            .flat_map(|field| &field.chips)
            .find(|chip| !chip.is_valid())
            .map(|chip| chip.text.as_str())
    }

    pub(super) fn subject(&self) -> &str {
        &self.subject
    }

    /// Back on screen after a send was taken back or refused: shown, with
    /// the keyboard in the body.
    pub(super) fn show_again(&mut self) {
        self.shown = true;
        self.focus = ComposerFocus::Body;
        self.focus_request += 1;
    }

    /// The From field as typed, for a message whose account is gone.
    fn typed_from(&self) -> (Option<alcedo_core::IdentityId>, Option<String>) {
        let text = self.from.trim();
        (None, (!text.is_empty()).then(|| text.to_string()))
    }

    /// What the From field holds, as the engine names it: one of the account's
    /// identities, or an address typed in.
    fn identity_for_from(
        &self,
        account: &alcedo_core::Account,
        identities: &[AccountIdentity],
    ) -> (Option<alcedo_core::IdentityId>, Option<String>) {
        let text = self.from.trim();
        if text.is_empty() {
            return (None, None);
        }
        for choice in from_choices(identities) {
            if from_label(&choice, account, identities).eq_ignore_ascii_case(text) {
                return match choice {
                    alcedo_core::ComposeFromChoice::Identity(id) => (Some(id), None),
                    _ => (None, None),
                };
            }
        }
        (None, Some(text.to_string()))
    }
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
        retarget(state, id, account, out);
        patch(state, id, out);
        changed(state, id, out);
        return Ok(());
    }
    // The switches' own answer: Rust may keep Encrypt off, so the page is told.
    if matches!(
        change,
        ComposerChange::Sign { .. } | ComposerChange::Encrypt { .. }
    ) {
        return composer_pgp::set(state, id, &change, out);
    }
    let composer = known(state, id)?;
    match change {
        ComposerChange::To { value } => composer.to.pending = value,
        ComposerChange::Cc { value } => composer.cc.pending = value,
        ComposerChange::Bcc { value } => composer.bcc.pending = value,
        ComposerChange::Subject { value } => composer.subject = value,
        ComposerChange::From { value } => composer.from = value,
        ComposerChange::Account { .. }
        | ComposerChange::Sign { .. }
        | ComposerChange::Encrypt { .. } => {}
    }
    changed(state, id, out);
    Ok(())
}

/// What is in the message changed: the copies of it are made again once the
/// typing pauses.
pub(super) fn changed(state: &AppState, id: u32, out: &mut Outcome) {
    drafting::changed(state, id, out);
}

/// What is typed in a recipient field becomes chips.
pub(super) fn commit_recipients(
    state: &mut AppState,
    id: u32,
    field: RecipientField,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    known(state, id)?.recipients_mut(field).commit();
    patch(state, id, out);
    changed(state, id, out);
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
    patch(state, id, out);
    changed(state, id, out);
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
    patch(state, id, out);
    changed(state, id, out);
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
    patch(state, id, out);
    changed(state, id, out);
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
        patch(state, id, out);
        return Ok(());
    };
    recipients.pending = recipients.chips.remove(at).text;
    composer.pending_revision += 1;
    patch(state, id, out);
    changed(state, id, out);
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
        patch(state, id, out);
    }
    changed(state, id, out);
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
    // The signature goes before the text is converted, so that it is found
    // again afterwards and is not carried over as plain words.
    let account = composer.account;
    // Only when it is the last thing: below it, the cut would take words or
    // pictures with it. Then the signature is converted as words, as GNOME
    // does, and is no longer one.
    if composer.signature_is_last() {
        composer.take_out_signature();
        composer.convert_to(format);
        signing::resign(state, id, out);
    } else {
        composer.convert_to(format);
        composer.has_signature = false;
        composer.bare_signature = String::new();
    }
    let overrides = format_overrides_after_choice(
        ComposeFormat::from(state.settings.compose_format),
        decode_format_overrides(&state.settings.compose_format_by_account),
        account,
        format,
    );
    state.settings.compose_format_by_account = encode_format_overrides(&overrides);
    settings::save(state, out);
    patch(state, id, out);
    changed(state, id, out);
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
    patch(state, id, out);
    changed(state, id, out);
    Ok(())
}

/// The extension `extension` puts a body of its making in place of the
/// message's. The message keeps its format: an HTML
/// body is made safe as the HTML source view's is, text is taken as it is.
/// The editor loads it, as GNOME's `apply_body` does (leaving the preview), and
/// the copy that outlives a crash follows. Pictures it no longer shows are kept
/// for an undo, as when they are typed away. One for a composer that is gone
/// is let go.
pub(super) fn set_body_from_extension(
    state: &mut AppState,
    extension: &str,
    change: ComposerBodyChange,
    out: &mut Outcome,
) {
    let ComposerBodyChange { composer: id, body } = change;
    let Ok(composer) = known(state, id) else {
        tracing::warn!(
            extension,
            composer = id,
            "a body for a composer that is gone let go"
        );
        return;
    };
    composer.body = if composer.format == ComposeFormat::Html {
        sanitize_compose_html(&cid_imgs_for_send(&body))
    } else {
        body
    };
    let shown = referenced_inline_cids_in_text(composer.format, &composer.body);
    composer.parts.park(&shown);
    composer.preview_url = None;
    composer.body_revision += 1;
    composer.note_markdown_look();
    tracing::info!(extension, composer = id, "an extension replaced the body");
    patch(state, id, out);
    changed(state, id, out);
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
        patch(state, id, out);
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
    patch(state, id, out);
    Ok(())
}

/// Render every shown Markdown preview again, in the look now in effect
/// (GNOME's `apply_font_size` reloads its preview).
pub(super) fn refresh_previews(state: &mut AppState, out: &mut Outcome) {
    let shown: Vec<u32> = state
        .composing
        .composer
        .iter()
        .chain(state.composing.windows.values())
        .filter(|composer| composer.preview_url.is_some())
        .map(|composer| composer.id)
        .collect();
    for id in shown {
        if let Err(error) = show_preview(state, id, true, out) {
            tracing::warn!(composer = id, ?error, "preview not rendered again");
        }
    }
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

/// The question was answered with yes. A window of its own closes with it.
pub(super) fn close(state: &mut AppState, id: u32, out: &mut Outcome) {
    let Some((composer, was)) = state.composing.take(id) else {
        return;
    };
    drafting::delete_copies(&composer, out);
    match was {
        Was::Inline => patch_inline(state, out),
        Was::Window => close_window(state, id, out),
    }
}

/// The user chose mail to read: the reader takes the composer's place. What
/// was written stays for the next Compose.
pub(super) fn leave(state: &mut AppState, out: &mut Outcome) {
    let Some(composer) = state.composing.composer.as_mut().filter(|c| c.shown) else {
        return;
    };
    composer.shown = false;
    patch_inline(state, out);
}

/// The user went from the view `left` to another. A composer on screen
/// follows the folder's account, as in GNOME.
pub(super) fn view_chosen(state: &mut AppState, left: ViewKey, out: &mut Outcome) {
    let chosen = account_of(state, state.view);
    // Saved with the view by the caller (GNOME's `persist_selected_account`).
    if let Some(account) = chosen.or_else(|| account_of(state, left)) {
        state.settings.last_account = Some(account);
    }
    if let Some(account) = chosen {
        account_chosen(state, account, out);
    }
}

/// A composer on screen follows the account the person chose.
pub(super) fn account_chosen(state: &mut AppState, account: AccountId, out: &mut Outcome) {
    if state.composing.is_shown() {
        follow_account(state, account, out);
        patch_inline(state, out);
    }
}

pub(super) fn identities_updated(
    state: &mut AppState,
    account: AccountId,
    identities: Vec<AccountIdentity>,
    out: &mut Outcome,
) {
    state.composing.identities.insert(account, identities);
    patch_every(state, out);
}

/// A new number from the messages' numbers, for an editor page that is not a
/// message's (the signature dialog's), so the two never share a page.
pub(super) fn new_editor_id(state: &mut AppState) -> u32 {
    state.composing.last_id += 1;
    state.composing.last_id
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

/// Start a reply or a forward at `place`; in the main window, in place of the
/// message being written there, which was asked about before if it held
/// something.
pub(super) fn open_prepared(
    state: &mut AppState,
    prepared: Prepared,
    place: Place,
    out: &mut Outcome,
) {
    let mut composer = blank(state, prepared.account);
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
    composer.approve_contact = prepared.approve_contact;
    composer.focus = prepared.focus;
    composer.focus_request += 1;
    composer.has_signature = prepared.has_signature;
    signing::hold_pictures(&mut composer, prepared.text.inlines, out);
    composer.note_markdown_look();
    if place == Place::Inline
        && let Some(old) = state.composing.composer.take()
    {
        drafting::delete_copies(&old, out);
    }
    let id = show(state, composer, place, out);
    changed(state, id, out);
}

/// Accounts were added, changed or removed. A message whose account went away
/// moves to another. With none left it stays, open, on the account it was
/// written for (GNOME's `refresh_all_composer_from`): its file is kept, it
/// cannot be sent or saved to a Drafts folder, and it moves to the next
/// account added.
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
    signing::accounts_changed(state);
    let orphans: Vec<u32> = state
        .composing
        .all()
        .filter(|composer| {
            !state
                .accounts
                .iter()
                .any(|known| known.id == composer.account)
        })
        .map(|composer| composer.id)
        .collect();
    let Some(next) = compose_account(state) else {
        if !orphans.is_empty() {
            tracing::info!(
                messages = orphans.len(),
                "no account left: the messages being written stay open"
            );
        }
        patch_every(state, out);
        return;
    };
    for id in orphans {
        retarget(state, id, next, out);
    }
    patch_every(state, out);
}

/// The folder on screen changed account: a new message follows it, a reply or
/// a forward stays with the account of the mail it answers.
fn follow_account(state: &mut AppState, account: AccountId, out: &mut Outcome) {
    let Some(composer) = state.composing.composer.as_ref() else {
        return;
    };
    if should_retarget_from(composer.account, account, composer.threading.is_some()) {
        retarget(state, composer.id, account, out);
    }
}

/// Unless the message is from `account` already, send it from there, with that
/// account's own address and format. The body is converted as GNOME does,
/// except that formatting HTML cannot carry elsewhere is kept, in HTML: a
/// question because a folder was opened would surprise.
fn retarget(state: &mut AppState, id: u32, account: AccountId, out: &mut Outcome) {
    let Some(current) = state.composing.get(id).map(|c| c.account) else {
        return;
    };
    if current == account {
        return;
    }
    let from = account_email(state, account);
    let format = starting_format(state, account);
    let signs = composer_pgp::signs_by_default(state, account);
    if let Some(composer) = state.composing.get_mut(id) {
        // The copy in the old account's Drafts folder is retired; the next
        // save starts one in the new account.
        drafting::retire_copy(composer, account, out);
        composer.account = account;
        composer.from = from;
        composer.revision += 1;
        // GNOME's `bind_composer_from_choice`: a Sign the user turned on stays on.
        composer.pgp.sign |= signs;
        // The old signature goes before the body is converted, so that it is
        // found, and not carried over as text; the new one comes after.
        composer.take_out_signature();
        if format_switch(composer.format, format, &composer.body) == FormatSwitch::Convert {
            composer.convert_to(format);
        }
        signing::resign(state, id, out);
        changed(state, id, out);
    }
}

pub(super) fn known(state: &mut AppState, id: u32) -> Result<&mut Composer, IntentError> {
    state
        .composing
        .get_mut(id)
        .ok_or(IntentError::UnknownComposer)
}

/// The account a new message is from: the folder's on screen, else the last
/// folder's, else the first.
/// Whether a new message has an account to be written from.
pub(super) fn can_compose(state: &AppState) -> bool {
    compose_account(state).is_some()
}

fn compose_account(state: &AppState) -> Option<AccountId> {
    account_of(state, state.view)
        .or(state.settings.last_account)
        .filter(|id| state.accounts.iter().any(|account| account.id == *id))
        .or_else(|| state.ordered_accounts().first().map(|account| account.id))
}

/// The account chosen last: the shown folder's, else that of the last folder
/// shown (GNOME's `selected_account`, which Everything keeps), saved as
/// `last-account` so it outlasts a restart.
pub(super) fn chosen_account(state: &AppState) -> Option<AccountId> {
    account_of(state, state.view).or(state.settings.last_account)
}

/// The account of the folder `view` shows; `None` for Everything and search.
pub(super) fn account_of(state: &AppState, view: ViewKey) -> Option<AccountId> {
    match view {
        ViewKey::Folder { id } => state.folder(id).map(|folder| folder.account_id),
        ViewKey::Everything | ViewKey::Search | ViewKey::Extension { .. } => None,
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
        ComposeFormat::from(state.settings.compose_format),
        &decode_format_overrides(&state.settings.compose_format_by_account),
        account,
    )
}

/// The message `id` changed: its window is told, or the main window when it
/// is written there.
pub(super) fn patch(state: &AppState, id: u32, out: &mut Outcome) {
    match state.composing.windows.get(&id) {
        Some(composer) => out.patch(PatchKind::ComposerWindow {
            id,
            composer: state.composer_dto_of(composer).map(Box::new),
        }),
        None => patch_inline(state, out),
    }
}

/// The main window's message changed, or left.
pub(super) fn patch_inline(state: &AppState, out: &mut Outcome) {
    out.patch(PatchKind::Composer {
        composer: state.composer_dto().map(Box::new),
    });
}

/// Something every message shows changed (an account, the snippets).
pub(super) fn patch_every(state: &AppState, out: &mut Outcome) {
    if state.composing.composer.is_some() {
        patch_inline(state, out);
    }
    for id in state.composing.windows.keys() {
        patch(state, *id, out);
    }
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

    /// The message being written in the main window.
    pub(super) fn composer_dto(&self) -> Option<ComposerDto> {
        self.composer_dto_of(self.composing.composer.as_ref()?)
    }

    /// The messages being written in windows of their own.
    pub(super) fn window_dtos(&self) -> Vec<ComposerDto> {
        self.composing
            .windows
            .values()
            .filter_map(|composer| self.composer_dto_of(composer))
            .collect()
    }

    /// A message whose account is gone (the last one was removed) is drawn
    /// too, with no From choices.
    #[expect(clippy::too_many_lines)]
    fn composer_dto_of(&self, composer: &Composer) -> Option<ComposerDto> {
        let account = self
            .accounts
            .iter()
            .find(|account| account.id == composer.account);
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
            from_choices: account.map_or_else(Vec::new, |account| {
                from_choices(identities)
                    .iter()
                    .map(|choice| from_label(choice, account, identities))
                    .collect()
            }),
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
            status: draft_status_subtitle(composer.copy.status).to_string(),
            is_reading_files: composer.reads_pending > 0,
            inline_request: composer.inline_request,
            inline_images: composer.inline_batch.clone(),
            max_pasted_image_bytes: MAX_PASTED_IMAGE_BYTES as u64,
            include_signature: composer.include_signature,
            snippets: self.composing.signing.menu(),
            offers_snippet_search: self.composing.signing.offers_search(),
            snippet_request: composer.snippet_request,
            snippet_text: composer.snippet_text.clone(),
            disclosure: send_privacy::disclosure(
                self.settings.request_mdn,
                self.settings.insert_tracking_pixel,
            ),
            close_request: composer.close_request,
            confirm: self.window_confirm_dto(composer.id).map(Box::new),
            pgp: composer_pgp::dto(self, composer),
            send_menu: extensions::send_menu_items(self),
            tools: extensions::composer_tool_dtos(self),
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
