//! Opening and saving the open message's attachments, as GNOME's reader
//! (`reader.rs` chips, Open, Save to File…, Save All…).
//!
//! **What this area decides** (no I/O): which attachment an action names
//! (only the open message's, by its hash; never a name or path from the
//! page), whether its type is risky (`risky-attachment-*`, GNOME's rule) and
//! not yet enabled this run, the question before a risky file, and what the
//! person is told when it ends. **What the desktop does** (the bridge's
//! attachment area): it keeps the files' bytes, checks them
//! (`prepare_save_items`) before every Open and Save, writes the private copy
//! or the saved file, opens the copy, and reports back with
//! [`AttachmentEvent::Done`].
//!
//! The order is GNOME's for each action, with one difference: the risky
//! question comes first for all three (GNOME checks a Save's bytes first), as
//! this area never sees the bytes; the check still runs before anything is
//! written.

use std::collections::HashSet;
use std::path::PathBuf;

use alcedo_core::{BodyAttachment, CidInline, MessageId, attachment_kind, raster_image_mime};
use alcedo_i18n::tr;

use super::PlatformCall;
use crate::attachment_chips::{
    attachment_details, chip_tooltip, risky_question, save_all_tooltip, save_all_visible,
};
use crate::attachment_save::{SaveError, SaveItem, SaveSummary, sanitize_filename};
use crate::contract::{AttachmentAction, AttachmentDto, PatchKind, SaveAllDto};
use crate::size_label::format_size;
use crate::state::asking::{self, Ask};
use crate::state::{AppState, Effect, IntentError, Outcome, notices};

/// One file of the open message, as this area names it to the desktop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRef {
    pub sha256: String,
    /// As the mail names it: the desktop cleans it before any use as a
    /// file name.
    pub name: String,
}

/// One file's bytes as they came with its message, and the type the mail
/// declared for it (what the check reads them by).
#[derive(Clone, PartialEq, Eq)]
pub struct FileBytes {
    pub sha256: String,
    pub mime: String,
    pub bytes: Vec<u8>,
}

/// Never the bytes: a failed test prints this.
impl std::fmt::Debug for FileBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FileBytes({}, {} bytes)", self.mime, self.bytes.len())
    }
}

impl From<CidInline> for FileBytes {
    fn from(part: CidInline) -> Self {
        Self {
            sha256: part.sha256,
            mime: part.mime,
            bytes: part.bytes,
        }
    }
}

/// What an Open or a Save ended in, for the person to hear.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachmentOutcome {
    /// The check refused the file: "Can’t open attachment".
    NotOpened(SaveError),
    /// The private copy could not be written, or this run has no folder
    /// for copies.
    CopyFailed,
    Saved,
    /// The check refused a file to save (still downloading, incomplete).
    NotSaved(SaveError),
    SaveFailed,
    SavedAll(SaveSummary),
}

/// What the desktop's attachment area tells itself while it works: a file
/// checked, a copy written, a dialog answered. They come back to it as
/// platform events because the work runs off its task; this area never
/// acts on them.
#[derive(Clone, PartialEq, Eq)]
pub enum DesktopFileEvent {
    /// Open's private copy is written, at `path`, inside the run's folder.
    Copied { path: PathBuf },
    /// The files of the Save or Save All `request` were checked: they
    /// passed, or the reason the first did not.
    Checked {
        request: u32,
        items: Result<Vec<SaveItem>, SaveError>,
    },
    /// The save dialog of `request` ended with a file to write, or none.
    SavePathChosen { request: u32, path: Option<PathBuf> },
    /// The folder dialog of `request` ended with a folder, or none.
    FolderChosen { request: u32, path: Option<PathBuf> },
}

/// Never the files' bytes, names or paths: a log line prints this.
impl std::fmt::Debug for DesktopFileEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Copied { .. } => f.write_str("Copied"),
            Self::Checked { request, items } => match items {
                Ok(items) => write!(f, "Checked({request}, {} passed)", items.len()),
                Err(_) => write!(f, "Checked({request}, refused)"),
            },
            Self::SavePathChosen { request, path } => {
                write!(f, "SavePathChosen({request}, {})", path.is_some())
            }
            Self::FolderChosen { request, path } => {
                write!(f, "FolderChosen({request}, {})", path.is_some())
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachmentEvent {
    /// The desktop's own steps (see [`DesktopFileEvent`]).
    Desktop(DesktopFileEvent),
    /// An Open or a Save ended.
    Done(AttachmentOutcome),
}

#[derive(Clone, PartialEq, Eq)]
pub enum AttachmentCall {
    /// The open message's files arrived with its body: keep their bytes
    /// (and declared types) for Open and Save, in place of the last
    /// message's. They never go to the page.
    Keep {
        message: MessageId,
        files: Vec<FileBytes>,
    },
    /// Check, copy privately and open with the system's app for its type.
    Open { file: FileRef },
    /// Check, then the save dialog, then write where it says.
    Save { file: FileRef },
    /// Check every file, then the folder dialog, then write them all there,
    /// never over a file that is there.
    SaveAll { files: Vec<FileRef> },
}

/// Never the bytes or names: a log line prints this.
impl std::fmt::Debug for AttachmentCall {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Keep { message, files } => write!(f, "Keep({message:?}, {})", files.len()),
            Self::Open { .. } => f.write_str("Open"),
            Self::Save { .. } => f.write_str("Save"),
            Self::SaveAll { files } => write!(f, "SaveAll({})", files.len()),
        }
    }
}

/// What the attachment area keeps.
#[derive(Debug, Default)]
pub(in crate::state) struct AttachmentsOpen {
    /// The files of the open message whose bytes came with its body.
    ready: Option<(MessageId, HashSet<String>)>,
    /// The risky files the person enabled this run, by hash (GNOME keeps
    /// them until the app quits).
    enabled: HashSet<String>,
}

/// The open message's body arrived with `cids`, its parts' bytes (the
/// engine sends every stored part, files included). Its files' bytes go to
/// the desktop ([`AttachmentCall::Keep`]); the rest come back for the
/// inline-image cache, with any picture among the files copied there too.
pub(in crate::state) fn body_arrived(
    state: &mut AppState,
    message: MessageId,
    cids: Vec<CidInline>,
    out: &mut Outcome,
) -> Vec<CidInline> {
    let Some(listed) = listed_attachments(state, message) else {
        return cids;
    };
    let file_hashes: HashSet<&str> = listed.iter().map(|file| file.sha256.as_str()).collect();
    let mut files = Vec::new();
    let mut inline = Vec::with_capacity(cids.len());
    for part in cids {
        if !file_hashes.contains(part.sha256.as_str()) {
            inline.push(part);
        } else if raster_image_mime(&part.bytes).is_some() {
            files.push(FileBytes::from(part.clone()));
            inline.push(part);
        } else {
            files.push(FileBytes::from(part));
        }
    }
    let ready: HashSet<String> = files.iter().map(|file| file.sha256.clone()).collect();
    state.desktop.attachments.ready = Some((message, ready));
    // Sent with no files too, so the last message's bytes are dropped.
    out.effects.push(Effect::Platform(PlatformCall::Attachment(
        AttachmentCall::Keep { message, files },
    )));
    inline
}

/// The open message's chips.
pub(in crate::state) fn attachment_dtos(state: &AppState) -> Vec<AttachmentDto> {
    let Some(reader) = state.reader.as_ref() else {
        return Vec::new();
    };
    let Some(body) = reader.body.as_ref() else {
        return Vec::new();
    };
    let lists = state.attachment_lists();
    body.attachments
        .iter()
        .map(|attachment| {
            let details = attachment_details(&attachment.filename, &format_size(attachment.size));
            let is_risky = needs_asking(state, &lists, attachment);
            let is_ready = is_ready(state, reader.id, &attachment.sha256);
            AttachmentDto {
                name: attachment.filename.clone(),
                mime: attachment.mime.clone(),
                size_label: format_size(attachment.size),
                sha256: attachment.sha256.clone(),
                kind: attachment_kind(&attachment.mime, &attachment.filename).into(),
                tooltip: is_ready.then(|| chip_tooltip(&attachment.filename, &details, is_risky)),
                details,
                is_risky,
                is_ready,
            }
        })
        .collect()
}

/// The open message's "Save all" button.
pub(in crate::state) fn save_all_dto(state: &AppState) -> SaveAllDto {
    let Some(reader) = state.reader.as_ref() else {
        return SaveAllDto::Hidden;
    };
    let Some(body) = reader.body.as_ref() else {
        return SaveAllDto::Hidden;
    };
    let count = body.attachments.len();
    if !save_all_visible(count) {
        return SaveAllDto::Hidden;
    }
    let all_ready = body
        .attachments
        .iter()
        .all(|attachment| is_ready(state, reader.id, &attachment.sha256));
    let tooltip = save_all_tooltip(all_ready, count);
    if all_ready {
        SaveAllDto::Ready { tooltip }
    } else {
        SaveAllDto::Loading { tooltip }
    }
}

pub(super) fn act(
    state: &mut AppState,
    action: AttachmentAction,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let message = match &action {
        AttachmentAction::Open { message, .. }
        | AttachmentAction::Save { message, .. }
        | AttachmentAction::SaveAll { message } => *message,
    };
    let listed = listed_attachments(state, message).ok_or(IntentError::UnknownMessage)?;
    let chosen: Vec<BodyAttachment> = match &action {
        AttachmentAction::Open { sha256, .. } | AttachmentAction::Save { sha256, .. } => {
            let file = listed
                .into_iter()
                .find(|attachment| &attachment.sha256 == sha256)
                .ok_or(IntentError::UnknownAttachment)?;
            vec![file]
        }
        // GNOME has no Save All for one file.
        AttachmentAction::SaveAll { .. } if !save_all_visible(listed.len()) => {
            return Err(IntentError::UnknownAttachment);
        }
        AttachmentAction::SaveAll { .. } => listed,
    };
    let refs: Vec<FileRef> = chosen.iter().map(file_ref).collect();
    let call = match action {
        AttachmentAction::Open { .. } => AttachmentCall::Open {
            file: refs[0].clone(),
        },
        AttachmentAction::Save { .. } => AttachmentCall::Save {
            file: refs[0].clone(),
        },
        AttachmentAction::SaveAll { .. } => AttachmentCall::SaveAll { files: refs },
    };
    // GNOME's chips do nothing before their bytes are here, and its Save All
    // says which file is still downloading.
    if let Some(waiting) = chosen
        .iter()
        .find(|attachment| !is_ready(state, message, &attachment.sha256))
    {
        let not_loaded = SaveError::NotLoaded {
            filename: waiting.filename.clone(),
        };
        let outcome = match call {
            AttachmentCall::Open { .. } => AttachmentOutcome::NotOpened(not_loaded),
            _ => AttachmentOutcome::NotSaved(not_loaded),
        };
        report(state, outcome, out);
        return Ok(());
    }
    let lists = state.attachment_lists();
    let risky: Vec<FileRef> = chosen
        .iter()
        .filter(|attachment| needs_asking(state, &lists, attachment))
        .map(file_ref)
        .collect();
    if risky.is_empty() {
        tracing::info!(call = ?call, "attachment action");
        out.effects
            .push(Effect::Platform(PlatformCall::Attachment(call)));
    } else {
        tracing::info!(risky = risky.len(), "asking before a risky attachment");
        asking::ask(
            state,
            Ask::RiskyAttachment {
                message,
                risky,
                then: call,
            },
            out,
        );
    }
    Ok(())
}

/// "Enable" in the risky question: its files are enabled for this run
/// (their chips lose the warning), then what asked is done, as GNOME.
/// Cancel does nothing, and so does an answer that comes after `message`
/// was left: the person was no longer looking at those files.
pub(in crate::state) fn enable_and_go_on(
    state: &mut AppState,
    message: MessageId,
    risky: Vec<FileRef>,
    then: AttachmentCall,
    out: &mut Outcome,
) {
    if listed_attachments(state, message).is_none() {
        tracing::info!("risky question answered after its message was left; nothing done");
        return;
    }
    let enabled = &mut state.desktop.attachments.enabled;
    enabled.extend(risky.into_iter().map(|file| file.sha256));
    tracing::info!(call = ?then, "risky attachment enabled");
    out.effects
        .push(Effect::Platform(PlatformCall::Attachment(then)));
    let now = state.utc_now().with_timezone(&state.zone);
    out.patch(PatchKind::Reader {
        reader: state.reader_dto(&now),
    });
}

/// The risky question's words, while the message it is about is open.
pub(in crate::state) fn risky_question_text(
    state: &AppState,
    message: MessageId,
    risky: &[FileRef],
) -> Option<crate::folder_text::QuestionText> {
    state
        .reader
        .as_ref()
        .filter(|reader| reader.id == message)?;
    let names: Vec<&str> = risky.iter().map(|file| file.name.as_str()).collect();
    let question = risky_question(&names);
    Some(crate::folder_text::QuestionText {
        title: question.heading,
        body: question.body,
        accept_label: tr!("Enable"),
    })
}

pub(super) fn on_event(state: &mut AppState, event: AttachmentEvent, out: &mut Outcome) {
    match event {
        AttachmentEvent::Done(outcome) => report(state, outcome, out),
        AttachmentEvent::Desktop(step) => {
            tracing::debug!(step = ?step, "a desktop step reached the state; nothing to do");
        }
    }
}

/// Tell the person how an Open or a Save ended, with GNOME's words: a
/// refused Open is a question with one button, the rest are toasts.
fn report(state: &mut AppState, outcome: AttachmentOutcome, out: &mut Outcome) {
    let text = match outcome {
        AttachmentOutcome::NotOpened(err) => {
            asking::ask(
                state,
                Ask::CantOpenAttachment {
                    body: err.user_message(),
                },
                out,
            );
            return;
        }
        AttachmentOutcome::CopyFailed => tr!("Could not open attachment"),
        AttachmentOutcome::Saved => tr!("Attachment saved"),
        AttachmentOutcome::NotSaved(err) => err.user_message(),
        AttachmentOutcome::SaveFailed => tr!("Could not save attachment"),
        AttachmentOutcome::SavedAll(summary) => summary.user_message(),
    };
    notices::say(state, text, out);
}

/// The attachments of `message`, when it is the open one and its body is
/// here.
fn listed_attachments(state: &AppState, message: MessageId) -> Option<Vec<BodyAttachment>> {
    let reader = state
        .reader
        .as_ref()
        .filter(|reader| reader.id == message)?;
    Some(reader.body.as_ref()?.attachments.clone())
}

fn is_ready(state: &AppState, message: MessageId, sha256: &str) -> bool {
    state
        .desktop
        .attachments
        .ready
        .as_ref()
        .is_some_and(|(open, ready)| *open == message && ready.contains(sha256))
}

/// GNOME's rule (the name and the declared type on the risky lists), read
/// also on the name the file is saved or opened under: cleaning drops
/// invisible characters, which could otherwise hide a type the lists name
/// (`report.ex\u{200B}e` is saved as `report.exe`).
fn needs_asking(
    state: &AppState,
    lists: &alcedo_core::AttachmentLists,
    attachment: &BodyAttachment,
) -> bool {
    if state
        .desktop
        .attachments
        .enabled
        .contains(&attachment.sha256)
    {
        return false;
    }
    let cleaned = sanitize_filename(&attachment.filename, "attachment");
    lists.attachment_is_risky(&attachment.filename, &attachment.mime, None)
        || lists.extension_is_risky(&cleaned)
}

fn file_ref(attachment: &BodyAttachment) -> FileRef {
    FileRef {
        sha256: attachment.sha256.clone(),
        name: attachment.filename.clone(),
    }
}
