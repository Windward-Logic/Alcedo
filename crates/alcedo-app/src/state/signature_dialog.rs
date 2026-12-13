//! The signature dialog over the account page (GNOME's `signature_dialog.rs`):
//! the shared HTML editor, the plain-text preview under it, and Save. The
//! rules are in [`crate::signature_editor`]; this decides when they apply.
//!
//! - The dialog's number comes from the messages' numbers, so its editor page
//!   (`/compose/<number>`) is never the page of a message being written.
//! - The page sends the HTML as typed, when the HTML source is left, and with
//!   Save; Rust cleans it each time before keeping or showing it.
//! - Save sends `UpsertSignature` and the dialog goes at once, as in GNOME;
//!   a signature core refuses stays, and the dialog's own toast says why.
//! - "Insert image" asks the owner for one picture and to read it, as the
//!   composer's does ([`Effect::PickFiles`], [`Effect::ReadFiles`] with the
//!   dialog's number); [`super::attaching`] hands those answers here.

use std::path::PathBuf;

use alcedo_core::{AccountId, ComposeInline, UiCommand};
use alcedo_i18n::tr;

use super::account_page::{self, AccountPage};
use super::attaching::{inline_dto, paste_error_text, unread_text};
use super::{AppState, Effect, IntentError, Outcome, composing, preferences};
use crate::attachment_reader::FileRead;
use crate::compose_attachments::inline_image_client_warning;
use crate::compose_parts::{MAX_PASTED_IMAGE_BYTES, PasteError, inline_of, pasted_image};
use crate::contract::{DialogToastDto, InlineImageDto, SignatureDialogDto, SignatureDialogLabels};
use crate::signature_editor::SignatureDraft;

#[derive(Debug)]
pub(super) struct SignatureDialog {
    pub(super) id: u32,
    draft: SignatureDraft,
    /// Grows each time Rust gives the editor HTML to load.
    revision: u32,
    /// Grows each time pictures are ready to go in at the editor's caret.
    inline_request: u32,
    inline_batch: Vec<InlineImageDto>,
    toast: Option<DialogToastDto>,
}

impl SignatureDialog {
    /// Say `text` in the dialog's own toast; a new toast even with the same words.
    fn say(&mut self, text: String) {
        let number = self.toast.as_ref().map_or(1, |shown| shown.number + 1);
        self.toast = Some(DialogToastDto { number, text });
    }
}

/// The Signature row: open the dialog on the account's signature.
pub(super) fn open(state: &mut AppState, page: u32, out: &mut Outcome) -> Result<(), IntentError> {
    let account = account_page::page_mut(state, page)?.account;
    if account_page::page_mut(state, page)?.signature.is_some() {
        return Ok(());
    }
    let draft = SignatureDraft::open(account, state.composing.signing.signature_of(account));
    let pictures: Vec<_> = draft.pictures().iter().map(composing::cid_inline).collect();
    if !pictures.is_empty() {
        out.effects
            .push(Effect::StoreInlineImages { images: pictures });
    }
    let id = composing::new_editor_id(state);
    tracing::info!(page, dialog = id, "signature dialog opened");
    account_page::page_mut(state, page)?.signature = Some(SignatureDialog {
        id,
        draft,
        revision: 0,
        inline_request: 0,
        inline_batch: Vec::new(),
        toast: None,
    });
    Ok(())
}

/// What the editor holds now.
pub(super) fn typed(state: &mut AppState, dialog: u32, html: &str) -> Result<(), IntentError> {
    dialog_mut(state, dialog)?.draft.take_typed(html);
    Ok(())
}

/// The HTML source was left: what was written there, made safe, goes back
/// into the editor.
pub(super) fn source_left(
    state: &mut AppState,
    dialog: u32,
    html: &str,
) -> Result<(), IntentError> {
    let open = dialog_mut(state, dialog)?;
    open.draft.take_typed(html);
    open.revision = open.revision.wrapping_add(1);
    Ok(())
}

/// Save, with what the editor (or the source) holds at that moment.
pub(super) fn save(
    state: &mut AppState,
    dialog: u32,
    html: &str,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let open = dialog_mut(state, dialog)?;
    open.draft.take_typed(html);
    match open.draft.to_signature() {
        Err(message) => {
            tracing::info!(dialog, "signature refused before saving");
            open.say(message.to_string());
        }
        Ok(signature) => {
            tracing::info!(dialog, account = ?signature.account_id, "signature: saving");
            out.commands.push(UiCommand::UpsertSignature(signature));
            close_open(state);
        }
    }
    Ok(())
}

/// "Insert image": the system's file dialog, for pictures.
pub(super) fn insert_image(
    state: &mut AppState,
    dialog: u32,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    dialog_mut(state, dialog)?;
    out.effects.push(Effect::PickFiles {
        composer: dialog,
        images_only: true,
        extensions: state.attachment_lists().typical_inline_image_extensions,
    });
    Ok(())
}

/// Whether the number `id` is the open signature dialog's (an answer to its
/// file dialog or its read, not a message's).
pub(super) fn owns(state: &mut AppState, id: u32) -> bool {
    dialog_mut(state, id).is_ok()
}

/// The file dialog of `dialog` ended: the first picture is read, as GNOME
/// takes one. Nothing when it was closed.
pub(super) fn pictures_picked(
    state: &mut AppState,
    dialog: u32,
    paths: Vec<PathBuf>,
    out: &mut Outcome,
) {
    if dialog_mut(state, dialog).is_err() {
        return;
    }
    let Some(first) = paths.into_iter().next() else {
        return;
    };
    out.effects.push(Effect::ReadFiles {
        composer: dialog,
        inline: true,
        paths: vec![first],
    });
}

/// The picture of `dialog` was read: it goes in at the editor's caret, or
/// the dialog's toast says why not.
pub(super) fn pictures_read(
    state: &mut AppState,
    dialog: u32,
    files: Vec<FileRead>,
    out: &mut Outcome,
) {
    let mut pictures = Vec::new();
    let mut refusals = Vec::new();
    for file in files {
        match file {
            Ok(file) => match inline_of(file.name, file.bytes) {
                Ok(picture) => pictures.push(picture),
                Err(_) => refusals.push(tr!("Could not read file")),
            },
            Err(failed) => refusals.push(unread_text(&failed)),
        }
    }
    take_pictures(state, dialog, pictures, refusals, out);
}

/// A picture pasted into the editor: the composer's raw-body path, with the
/// same size bound and the same check of what the bytes are
/// ([`pasted_image`]). The dialog's toast says why a picture is refused.
pub(super) fn picture_pasted(
    state: &mut AppState,
    dialog: u32,
    bytes: Vec<u8>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    dialog_mut(state, dialog)?;
    match pasted_image(bytes) {
        Ok(picture) => take_pictures(state, dialog, vec![picture], Vec::new(), out),
        Err(why) => take_pictures(state, dialog, Vec::new(), vec![paste_error_text(why)], out),
    }
    Ok(())
}

/// The page found a clipboard picture over the limit and did not send it.
pub(super) fn paste_too_large(
    state: &mut AppState,
    dialog: u32,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    dialog_mut(state, dialog)?;
    take_pictures(
        state,
        dialog,
        Vec::new(),
        vec![paste_error_text(PasteError::TooLarge)],
        out,
    );
    Ok(())
}

/// Put `pictures` in the dialog (at most ten in a signature), say each of
/// `refusals` in its toast, and send the dialog again.
fn take_pictures(
    state: &mut AppState,
    dialog: u32,
    pictures: Vec<ComposeInline>,
    refusals: Vec<String>,
    out: &mut Outcome,
) {
    let lists = state.attachment_lists();
    let Ok(open) = dialog_mut(state, dialog) else {
        return;
    };
    for refusal in refusals {
        open.say(refusal);
    }
    let (accepted, left_out) = open.draft.add_pictures(pictures);
    if left_out {
        open.say(tr!("Too many inline images (max 10)"));
    }
    if let Some(warning) = accepted
        .iter()
        .find_map(|picture| inline_image_client_warning(&picture.filename, &lists))
    {
        open.say(warning);
    }
    if !accepted.is_empty() {
        tracing::info!(
            dialog,
            pictures = accepted.len(),
            "signature pictures ready"
        );
        open.inline_request = open.inline_request.wrapping_add(1);
        open.inline_batch = accepted.iter().map(inline_dto).collect();
        out.effects.push(Effect::StoreInlineImages {
            images: accepted.iter().map(composing::cid_inline).collect(),
        });
    }
    // A paste is no intent, so nothing else sends the dialog again.
    preferences::refresh(state, out);
}

/// Cancel, Escape or the close button.
pub(super) fn close(state: &mut AppState, dialog: u32) -> Result<(), IntentError> {
    dialog_mut(state, dialog)?;
    close_open(state);
    Ok(())
}

fn close_open(state: &mut AppState) {
    if let Some(page) = account_page::open_page_mut(state)
        && let Some(dialog) = page.signature.take()
    {
        tracing::info!(dialog = dialog.id, "signature dialog closed");
    }
}

fn dialog_mut(state: &mut AppState, dialog: u32) -> Result<&mut SignatureDialog, IntentError> {
    account_page::open_page_mut(state)
        .and_then(|page| page.signature.as_mut())
        .filter(|open| open.id == dialog)
        .ok_or(IntentError::NoSignatureDialog)
}

/// The account `account`'s signature row: its first line, or "None".
pub(super) fn row_summary(state: &AppState, account: AccountId) -> String {
    state
        .composing
        .signing
        .signature_of(account)
        .and_then(crate::signature_rules::row_summary)
        .unwrap_or_else(|| tr!("None"))
}

impl AppState {
    pub(super) fn signature_dialog_dto(&self, page: &AccountPage) -> Option<SignatureDialogDto> {
        let dialog = page.signature.as_ref()?;
        Some(SignatureDialogDto {
            id: dialog.id,
            editor_url: format!("{}/compose/{}", self.config.mail_origin, dialog.id),
            revision: dialog.revision,
            html: dialog.draft.html_for_editor(),
            preview: dialog.draft.plain_preview(),
            inline_request: dialog.inline_request,
            inline_images: dialog.inline_batch.clone(),
            max_pasted_image_bytes: MAX_PASTED_IMAGE_BYTES as u64,
            toast: dialog.toast.clone(),
            labels: SignatureDialogLabels {
                title: tr!("Signature"),
                cancel: tr!("Cancel"),
                save: tr!("Save"),
                close: tr!("Close"),
                plain_text_mail: tr!("Plain text mail"),
                preview: tr!("Plain text mail preview"),
            },
        })
    }
}
