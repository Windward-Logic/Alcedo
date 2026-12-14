//! The desktop's side of opening and saving attachments (6.7a): it keeps
//! the open message's files' bytes, checks them before any Open or Save
//! (`prepare_save_items`: the hash and the type the mail declared), writes
//! the private copy or the saved file, and tells the state how it ended.
//! The state decides which files and whether to ask first
//! (`state::desktop::attachments_open`).
//!
//! Hashing and writing run on Tokio's blocking threads, never on the bridge
//! task; their results come back as [`DesktopFileEvent`]s. Never a file name
//! or path in a log: they name the person's files and folders.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use alcedo_app::attachment_save::{
    SaveError, SaveItem, prepare_save_items, sanitize_filename, write_file_atomic,
    write_items_to_dir,
};
use alcedo_app::attachments_temp::write_opened_copy;
use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::attachments_open::{
    AttachmentCall, AttachmentEvent, AttachmentOutcome, DesktopFileEvent, FileBytes, FileRef,
};
use chrono::{DateTime, Local};
use tokio::sync::mpsc::WeakUnboundedSender;

use super::to_state;
use crate::bridge::{Bridge, Host, Request};
use crate::platform::SavePurpose;

/// What the attachment area keeps. Owned by the bridge task alone; the
/// blocking threads get their own copies (the bytes behind an [`Arc`]).
#[derive(Default)]
pub(super) struct AttachmentsBridge {
    /// Where opened copies go: this run's own folder, private to the user
    /// (`local_files::opened_attachments_folder`). None: Open says it could
    /// not.
    folder: Option<PathBuf>,
    /// The open message's files, by hash; replaced with each message.
    kept: HashMap<String, Arc<FileBytes>>,
    /// Saves waiting on their check or their dialog, by request number.
    saves: HashMap<u32, SaveStep>,
    last_request: u32,
}

enum SaveStep {
    Checking(SaveKind),
    /// The files passed the check; the dialog is open.
    Choosing(Vec<SaveItem>),
}

#[derive(Clone, Copy)]
enum SaveKind {
    /// To a file the save dialog names.
    One,
    /// Into a folder the folder dialog names.
    All,
}

impl AttachmentsBridge {
    pub(super) fn new(folder: Option<PathBuf>) -> Self {
        Self {
            folder,
            ..Self::default()
        }
    }
}

pub(super) fn on_event<H: Host>(
    bridge: &mut Bridge<H>,
    event: AttachmentEvent,
    now: &DateTime<Local>,
) {
    match event {
        AttachmentEvent::Desktop(step) => on_step(bridge, step, now),
        AttachmentEvent::Done(_) => to_state(bridge, PlatformEvent::Attachment(event), now),
    }
}

pub(super) fn carry_out<H: Host>(bridge: &mut Bridge<H>, call: AttachmentCall) {
    let area = &mut bridge.desktop.attachments;
    match call {
        AttachmentCall::Keep { files, .. } => {
            tracing::debug!(count = files.len(), "keeping the open message's files");
            area.kept = files
                .into_iter()
                .map(|file| (file.sha256.clone(), Arc::new(file)))
                .collect();
        }
        AttachmentCall::Open { file } => {
            tracing::info!("opening an attachment with the system's app");
            let found = area.found(std::slice::from_ref(&file));
            let folder = area.folder.clone();
            let replies = bridge.replies.clone();
            tokio::task::spawn_blocking(move || {
                tell(&replies, copy_to_open(folder.as_deref(), &file, &found));
            });
        }
        AttachmentCall::Save { file } => start_save(bridge, vec![file], SaveKind::One),
        AttachmentCall::SaveAll { files } => start_save(bridge, files, SaveKind::All),
    }
}

impl AttachmentsBridge {
    /// The kept files among `files`.
    fn found(&self, files: &[FileRef]) -> HashMap<String, Arc<FileBytes>> {
        files
            .iter()
            .filter_map(|file| {
                let kept = self.kept.get(&file.sha256)?;
                Some((file.sha256.clone(), kept.clone()))
            })
            .collect()
    }

    fn next_request(&mut self) -> u32 {
        self.last_request = self.last_request.wrapping_add(1);
        self.last_request
    }
}

/// Check `files` off the bridge task, then go on in [`on_step`].
fn start_save<H: Host>(bridge: &mut Bridge<H>, files: Vec<FileRef>, kind: SaveKind) {
    let area = &mut bridge.desktop.attachments;
    let request = area.next_request();
    tracing::info!(request, count = files.len(), "checking attachments to save");
    let found = area.found(&files);
    area.saves.insert(request, SaveStep::Checking(kind));
    let replies = bridge.replies.clone();
    tokio::task::spawn_blocking(move || {
        let items = check(&files, &found);
        tell(
            &replies,
            AttachmentEvent::Desktop(DesktopFileEvent::Checked { request, items }),
        );
    });
}

fn on_step<H: Host>(bridge: &mut Bridge<H>, step: DesktopFileEvent, now: &DateTime<Local>) {
    match step {
        DesktopFileEvent::Copied { path } => open_copy(bridge, &path),
        DesktopFileEvent::Checked { request, items } => checked(bridge, request, items, now),
        DesktopFileEvent::SavePathChosen { request, path } => {
            chosen(bridge, request, path, SaveKind::One);
        }
        DesktopFileEvent::FolderChosen { request, path } => {
            chosen(bridge, request, path, SaveKind::All);
        }
    }
}

/// Open the private copy, if it is one: in this run's folder.
fn open_copy<H: Host>(bridge: &mut Bridge<H>, path: &Path) {
    let area = &bridge.desktop.attachments;
    if area.folder.is_none() || path.parent() != area.folder.as_deref() {
        tracing::warn!("an opened copy was not in this run's folder; not opened");
        return;
    }
    bridge.platform.opener.open(path);
}

/// The check of `request` ended: ask where its files go, or say why not.
fn checked<H: Host>(
    bridge: &mut Bridge<H>,
    request: u32,
    items: Result<Vec<SaveItem>, SaveError>,
    now: &DateTime<Local>,
) {
    let area = &mut bridge.desktop.attachments;
    let Some(SaveStep::Checking(kind)) = area.saves.remove(&request) else {
        tracing::debug!(request, "a check for no waiting save");
        return;
    };
    let items = match items {
        Ok(items) => items,
        Err(err) => {
            tracing::info!(request, "attachments not saved: the check refused one");
            let done = AttachmentEvent::Done(AttachmentOutcome::NotSaved(err));
            to_state(bridge, PlatformEvent::Attachment(done), now);
            return;
        }
    };
    let suggested = items
        .first()
        .map(|item| sanitize_filename(&item.filename, "attachment"));
    area.saves.insert(request, SaveStep::Choosing(items));
    let replies = bridge.replies.clone();
    let answer = move |step: DesktopFileEvent| tell(&replies, AttachmentEvent::Desktop(step));
    let dialog = &mut bridge.platform.save_dialog;
    match (kind, suggested) {
        (SaveKind::One, Some(name)) => {
            tracing::info!(request, "asking where to save an attachment");
            dialog.choose_file(
                SavePurpose::Attachment,
                &name,
                Box::new(move |path| answer(DesktopFileEvent::SavePathChosen { request, path })),
            );
        }
        (SaveKind::All, _) => {
            tracing::info!(request, "asking where to save every attachment");
            dialog.choose_folder(Box::new(move |path| {
                answer(DesktopFileEvent::FolderChosen { request, path })
            }));
        }
        (SaveKind::One, None) => {
            bridge.desktop.attachments.saves.remove(&request);
        }
    }
}

/// The dialog of `request` ended: write there, or nothing if it was closed.
fn chosen<H: Host>(bridge: &mut Bridge<H>, request: u32, path: Option<PathBuf>, kind: SaveKind) {
    let Some(SaveStep::Choosing(items)) = bridge.desktop.attachments.saves.remove(&request) else {
        tracing::debug!(request, "a dialog's answer for no waiting save");
        return;
    };
    let Some(path) = path else {
        tracing::info!(request, "save dialog closed; nothing saved");
        return;
    };
    let replies = bridge.replies.clone();
    tokio::task::spawn_blocking(move || {
        let outcome = match kind {
            SaveKind::One => save_one(&path, &items),
            SaveKind::All => AttachmentOutcome::SavedAll(write_items_to_dir(&path, &items)),
        };
        tracing::info!(request, ok = !is_failure(&outcome), "attachments written");
        tell(&replies, AttachmentEvent::Done(outcome));
    });
}

/// The check, by hash and declared type, of the kept files named.
fn check(
    files: &[FileRef],
    found: &HashMap<String, Arc<FileBytes>>,
) -> Result<Vec<SaveItem>, SaveError> {
    let requested: Vec<(String, String)> = files
        .iter()
        .map(|file| (file.sha256.clone(), file.name.clone()))
        .collect();
    prepare_save_items(&requested, |sha256| {
        let file = found.get(sha256)?;
        Some((file.bytes.clone(), file.mime.clone()))
    })
}

/// Check `file`, then write its private copy into `folder`.
fn copy_to_open(
    folder: Option<&Path>,
    file: &FileRef,
    found: &HashMap<String, Arc<FileBytes>>,
) -> AttachmentEvent {
    let item = match check(std::slice::from_ref(file), found) {
        Ok(mut items) => items.remove(0),
        Err(err) => {
            tracing::info!("attachment not opened: the check refused it");
            return AttachmentEvent::Done(AttachmentOutcome::NotOpened(err));
        }
    };
    let Some(folder) = folder else {
        tracing::warn!("no folder for opened attachments this run");
        return AttachmentEvent::Done(AttachmentOutcome::CopyFailed);
    };
    match write_opened_copy(folder, &item.sha256, &item.filename, &item.bytes) {
        Ok(path) => AttachmentEvent::Desktop(DesktopFileEvent::Copied { path }),
        Err(err) => {
            tracing::warn!(kind = ?err.kind(), "could not write an opened attachment's copy");
            AttachmentEvent::Done(AttachmentOutcome::CopyFailed)
        }
    }
}

fn save_one(path: &Path, items: &[SaveItem]) -> AttachmentOutcome {
    let Some(item) = items.first() else {
        return AttachmentOutcome::SaveFailed;
    };
    match write_file_atomic(path, &item.bytes) {
        Ok(()) => AttachmentOutcome::Saved,
        Err(err) => {
            tracing::warn!(kind = ?err.kind(), "failed to save attachment");
            AttachmentOutcome::SaveFailed
        }
    }
}

fn is_failure(outcome: &AttachmentOutcome) -> bool {
    match outcome {
        AttachmentOutcome::Saved => false,
        AttachmentOutcome::SavedAll(summary) => summary.saved < summary.total,
        _ => true,
    }
}

fn tell(replies: &WeakUnboundedSender<Request>, event: AttachmentEvent) {
    if let Some(replies) = replies.upgrade() {
        let _ = replies.send(Request::Platform(PlatformEvent::Attachment(event)));
    }
}
