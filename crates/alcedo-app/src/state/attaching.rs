//! Files and pictures added to the message being written: picked in the
//! system's dialog, dropped on the window or pasted from the clipboard. The
//! state does no I/O: it asks its owner to show the dialog and to read the
//! files ([`Effect::PickFiles`], [`Effect::ReadFiles`]) and takes the answers
//! back ([`AppState::files_picked`], [`AppState::files_read`]). Bytes stay in
//! Rust: the page is told names, sizes and which pictures to show.

use std::path::{Path, PathBuf};

use alcedo_core::{
    AttachmentLists, CidInline, ComposeFormat, ComposeInline, attachment_size_warning,
};
use alcedo_i18n::{ntr, tr, trf};

use super::{AppState, Effect, IntentError, Outcome, composing, notices, signature_dialog};
use crate::attachment_reader::{FailedRead, FileRead, ReadFailure};
use crate::compose_attachments::{
    format_part_size, inline_image_client_warning, looks_like_inline_image,
    referenced_inline_cids_in_text, split_dropped_paths,
};
use crate::compose_parts::{
    MAX_FILE_BYTES, MAX_FILES_AT_ONCE, MAX_PASTED_IMAGE_BYTES, PasteError, attachment_of,
    inline_of, is_risky, pasted_image, sha256_of,
};
use crate::contract::InlineImageDto;

/// The "Attach files" and "Insert image" buttons: show the file dialog.
pub(super) fn ask_for_files(
    state: &mut AppState,
    id: u32,
    images_only: bool,
) -> Result<Effect, IntentError> {
    composing::known(state, id)?;
    Ok(Effect::PickFiles {
        composer: id,
        images_only,
        extensions: state.attachment_lists().typical_inline_image_extensions,
    })
}

/// Files dropped on the composer. Pictures dropped on a body that can show
/// them go inline; everything else is attached.
pub(super) fn attach_dropped(
    state: &mut AppState,
    id: u32,
    paths: Vec<String>,
    over_body: bool,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let format = composing::known(state, id)?.format;
    let paths = limited(
        state,
        id,
        paths.into_iter().map(PathBuf::from).collect(),
        out,
    );
    let lists = state.attachment_lists();
    let (pictures, files) =
        split_dropped_paths(paths, over_body && can_show_images(format), |path| {
            file_name_of(path).is_some_and(|name| looks_like_inline_image(name, &lists))
        });
    queue_reads(state, id, pictures, true, out);
    queue_reads(state, id, files, false, out);
    composing::patch(state, id, out);
    Ok(())
}

/// The page found a clipboard picture over the limit and did not send it.
pub(super) fn paste_too_large(
    state: &mut AppState,
    id: u32,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if signature_dialog::owns(state, id) {
        return signature_dialog::paste_too_large(state, id, out);
    }
    composing::known(state, id)?;
    notices::say_about(state, id, paste_error_text(PasteError::TooLarge), out);
    Ok(())
}

/// Take a file away; one that is gone already changes nothing.
pub(super) fn remove(
    state: &mut AppState,
    id: u32,
    attachment: u32,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if composing::known(state, id)?.parts.remove(attachment) {
        composing::patch(state, id, out);
        composing::changed(state, id, out);
    }
    Ok(())
}

impl AppState {
    /// The answer to [`Effect::PickFiles`]: nothing when the dialog was
    /// closed, else the files are read.
    pub fn files_picked(
        &mut self,
        composer: u32,
        paths: Vec<PathBuf>,
        images_only: bool,
    ) -> Outcome {
        let mut out = Outcome::default();
        if signature_dialog::owns(self, composer) {
            signature_dialog::pictures_picked(self, composer, paths, &mut out);
            return out;
        }
        if composing::known(self, composer).is_err() {
            return out;
        }
        let paths = limited(self, composer, paths, &mut out);
        queue_reads(self, composer, paths, images_only, &mut out);
        composing::patch(self, composer, &mut out);
        out
    }

    /// The answer to [`Effect::ReadFiles`]. A message closed or replaced since
    /// the files were asked for takes nothing.
    pub fn files_read(&mut self, composer: u32, inline: bool, files: Vec<FileRead>) -> Outcome {
        let mut out = Outcome::default();
        if signature_dialog::owns(self, composer) {
            signature_dialog::pictures_read(self, composer, files, &mut out);
            return out;
        }
        let Ok(message) = composing::known(self, composer) else {
            return out;
        };
        message.reads_pending = message.reads_pending.saturating_sub(1);
        let wants_inline = inline && can_show_images(message.format);
        let (mut pictures, mut to_attach) = (Vec::new(), Vec::new());
        for file in files {
            match file {
                Ok(file) if wants_inline => match inline_of(file.name, file.bytes) {
                    Ok(picture) => pictures.push(picture),
                    Err((name, bytes)) => to_attach.push((name, bytes)),
                },
                Ok(file) => to_attach.push((file.name, file.bytes)),
                Err(failed) => notices::say_about(self, composer, unread_text(&failed), &mut out),
            }
        }
        place_pictures(self, composer, pictures, &mut to_attach, &mut out);
        attach_files(self, composer, to_attach, &mut out);
        composing::patch(self, composer, &mut out);
        composing::changed(self, composer, &mut out);
        out
    }

    /// A picture from the clipboard, as the page sent it: raw bytes, nothing
    /// said about them is believed.
    pub fn paste_image(&mut self, composer: u32, bytes: Vec<u8>) -> Result<Outcome, IntentError> {
        // The signature dialog's number is no message's; its editor takes the
        // picture by the same road.
        if signature_dialog::owns(self, composer) {
            let mut out = Outcome::default();
            signature_dialog::picture_pasted(self, composer, bytes, &mut out)?;
            return Ok(out);
        }
        let format = composing::known(self, composer)?.format;
        let mut out = Outcome::default();
        match pasted_image(bytes) {
            Ok(picture) if can_show_images(format) => {
                place_pictures(self, composer, vec![picture], &mut Vec::new(), &mut out);
            }
            Ok(picture) => attach_files(
                self,
                composer,
                vec![(picture.filename, picture.bytes)],
                &mut out,
            ),
            Err(why) => notices::say_about(self, composer, paste_error_text(why), &mut out),
        }
        composing::patch(self, composer, &mut out);
        composing::changed(self, composer, &mut out);
        Ok(out)
    }

    /// The lists in settings, as the rules take them.
    pub(super) fn attachment_lists(&self) -> AttachmentLists {
        AttachmentLists {
            risky_extensions: self.settings.risky_attachment_extensions.clone(),
            risky_mime_types: self.settings.risky_attachment_mime_types.clone(),
            typical_inline_image_extensions: self.settings.typical_inline_image_extensions.clone(),
        }
    }
}

/// HTML shows pictures in the editor and Markdown through a `cid:` link;
/// plain text has no place for them.
fn can_show_images(format: ComposeFormat) -> bool {
    format != ComposeFormat::Plain
}

fn file_name_of(path: &Path) -> Option<&str> {
    path.file_name().and_then(|name| name.to_str())
}

/// At most [`MAX_FILES_AT_ONCE`] paths; the person is told when some are left out.
fn limited(
    state: &mut AppState,
    id: u32,
    mut paths: Vec<PathBuf>,
    out: &mut Outcome,
) -> Vec<PathBuf> {
    if paths.len() > MAX_FILES_AT_ONCE {
        paths.truncate(MAX_FILES_AT_ONCE);
        let text = trf!("Too many files at once (max {n})", n = MAX_FILES_AT_ONCE);
        notices::say_about(state, id, text, out);
    }
    paths
}

/// Ask for `paths` to be read, and count the read so a send can wait for it.
fn queue_reads(
    state: &mut AppState,
    id: u32,
    paths: Vec<PathBuf>,
    inline: bool,
    out: &mut Outcome,
) {
    if paths.is_empty() {
        return;
    }
    if let Ok(composer) = composing::known(state, id) {
        composer.reads_pending += 1;
    }
    out.effects.push(Effect::ReadFiles {
        composer: id,
        inline,
        paths,
    });
}

/// Show `pictures` in the body, up to the limit; the rest go in `overflow`
/// to be attached.
fn place_pictures(
    state: &mut AppState,
    id: u32,
    pictures: Vec<ComposeInline>,
    overflow: &mut Vec<(String, Vec<u8>)>,
    out: &mut Outcome,
) {
    if pictures.is_empty() {
        return;
    }
    let lists = state.attachment_lists();
    let Ok(composer) = composing::known(state, id) else {
        return;
    };
    let mentioned = referenced_inline_cids_in_text(composer.format, &composer.body);
    let (accepted, left_over) = composer.parts.add_inlines(pictures, &mentioned);
    let any_left_over = !left_over.is_empty();
    overflow.extend(
        left_over
            .into_iter()
            .map(|picture| (picture.filename, picture.bytes)),
    );
    if !accepted.is_empty() {
        composer.inline_request += 1;
        composer.inline_batch = accepted.iter().map(inline_dto).collect();
        out.effects.push(Effect::StoreInlineImages {
            images: accepted.iter().map(cid_inline).collect(),
        });
    }
    if any_left_over {
        notices::say_about(
            state,
            id,
            tr!("Too many inline images (max 10); the rest were attached"),
            out,
        );
    }
    if let Some(warning) = accepted
        .iter()
        .find_map(|picture| inline_image_client_warning(&picture.filename, &lists))
    {
        notices::say_about(state, id, warning, out);
    }
    warn_if_over_size(state, id, out);
}

/// Attach files, and warn about the kinds some mail programs block.
fn attach_files(state: &mut AppState, id: u32, files: Vec<(String, Vec<u8>)>, out: &mut Outcome) {
    if files.is_empty() {
        return;
    }
    let lists = state.attachment_lists();
    let Ok(composer) = composing::known(state, id) else {
        return;
    };
    let mut risky = Vec::new();
    for (name, bytes) in files {
        if is_risky(&lists, &name, &bytes) {
            risky.push(name.clone());
        }
        composer.parts.attach(attachment_of(name, bytes));
    }
    match risky.as_slice() {
        [] => {}
        [name] => {
            let text = trf!(
                "{filename} is a type of file that some mail programs block or warn about",
                filename = name
            );
            notices::say_about(state, id, text, out);
        }
        many => {
            let text = ntr!(
                "{n} file is a type that some mail programs block or warn about",
                "{n} files are a type that some mail programs block or warn about",
                many.len()
            );
            notices::say_about(state, id, text, out);
        }
    }
    warn_if_over_size(state, id, out);
}

/// The server has the last word on size, so going over the usual limit only warns.
fn warn_if_over_size(state: &mut AppState, id: u32, out: &mut Outcome) {
    let Ok(composer) = composing::known(state, id) else {
        return;
    };
    if let Some(text) = attachment_size_warning(composer.parts.total_bytes(), None) {
        notices::say_about(state, id, text, out);
    }
}

pub(super) fn inline_dto(picture: &ComposeInline) -> InlineImageDto {
    InlineImageDto {
        content_id: picture.content_id.clone(),
        name: picture.filename.clone(),
        sha256: sha256_of(&picture.bytes),
    }
}

/// The picture as the `/cid/<sha256>` address serves it to the editor.
fn cid_inline(picture: &ComposeInline) -> CidInline {
    CidInline {
        sha256: sha256_of(&picture.bytes),
        mime: picture.mime.clone(),
        bytes: picture.bytes.clone(),
        cid: Some(picture.content_id.clone()),
    }
}

pub(super) fn unread_text(failed: &FailedRead) -> String {
    match (failed.why, failed.name.is_empty()) {
        (ReadFailure::TooLarge, false) => trf!(
            "{filename} is too large to attach (the limit is {limit})",
            filename = failed.name,
            limit = format_part_size(MAX_FILE_BYTES)
        ),
        _ => tr!("Could not read file"),
    }
}

pub(super) fn paste_error_text(why: PasteError) -> String {
    match why {
        PasteError::TooLarge => trf!(
            "That image is too large to paste (the limit is {limit})",
            limit = format_part_size(MAX_PASTED_IMAGE_BYTES as u64)
        ),
        PasteError::Empty | PasteError::NotAnImage => tr!("Could not paste that image"),
    }
}
