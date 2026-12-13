//! Opening and saving the open message's attachments (task 6.7a), as GNOME:
//! the integrity check first, a question for a risky type, a private copy to
//! open, and saves that never overwrite.

use std::path::PathBuf;

use crate::contract::AttachmentAction;
use crate::state::{AppState, IntentError, Outcome};

/// A dialog this area asked for ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachmentEvent {
    /// The save dialog `request` ended with a file to write, or none.
    SavePathChosen { request: u32, path: Option<PathBuf> },
    /// The folder dialog `request` ended with a folder, or none.
    FolderChosen { request: u32, path: Option<PathBuf> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachmentCall {
    /// Open this file (a private copy) with the system's app for its type.
    Open { path: PathBuf },
    /// Ask where to save one file, suggesting `suggested_name`.
    ChooseSavePath {
        request: u32,
        suggested_name: String,
    },
    /// Ask for a folder to save every file in.
    ChooseFolder { request: u32 },
}

/// What the attachment area keeps. Nothing until 6.7a.
#[derive(Debug, Default)]
pub(in crate::state) struct AttachmentsOpen;

pub(super) fn act(
    _state: &mut AppState,
    _action: AttachmentAction,
    _out: &mut Outcome,
) -> Result<(), IntentError> {
    Err(IntentError::NotYet {
        what: "opening and saving attachments",
    })
}

pub(super) fn on_event(_state: &mut AppState, event: AttachmentEvent, _out: &mut Outcome) {
    // Never the path: it can name the person's folders.
    let (request, chosen) = match &event {
        AttachmentEvent::SavePathChosen { request, path }
        | AttachmentEvent::FolderChosen { request, path } => (*request, path.is_some()),
    };
    tracing::debug!(
        request,
        chosen,
        "attachment dialog answer: not built yet (6.7a)"
    );
}
