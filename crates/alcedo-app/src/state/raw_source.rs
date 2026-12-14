//! The "Message Source" dialog (Phase 7, tasks 7.4 and 7.7): View Source,
//! Save to File… and the `/raw/<id>` address the dialog's frame loads, as
//! GNOME's `source_viewer.rs` and `mail/reader.rs` (`request_raw_message`).
//!
//! **The bytes stay in Rust.** They come from the engine
//! (`FetchRawMessage` → `RawMessageReady`) and are kept here only while a
//! viewer shows them; the desktop's protocol serves them from here as
//! `text/plain` under the viewer's own key, and the page gets the address
//! only. Closing the viewer drops the bytes and the key, so the address
//! answers nothing after. A Save asked from the ⋮ menu writes the bytes the
//! engine sends and keeps none, and never gets a key.
//!
//! **The key** is made from the run's secret key (the one on photo
//! addresses), the message and a count of viewers opened, so a mail cannot
//! guess it and each viewer has its own.
//!
//! **When the dialog opens:** once the bytes are here, as in GNOME (which
//! opens it from `RawMessageReady`). An engine that cannot fetch them says
//! so through its error, and no dialog waits forever.

use std::collections::HashMap;
use std::sync::Arc;

use alcedo_core::{MessageId, UiCommand};
use alcedo_i18n::tr;
use sha2::{Digest, Sha256};

use super::reader_extras::{envelope_of_message, now};
use super::{AppState, Effect, IntentError, Outcome, message_windows};
use crate::attachment_save::suggested_eml_filename;
use crate::contract::{MessageAction, PatchKind, ReaderOptionDto, SourceViewerDto};

/// Hex characters of a viewer's key, as a mail document's.
const VIEWER_KEY_HEX_LEN: usize = 32;

/// A message's source as the server keeps it. Shared, not copied, between
/// the viewer and a save. Its `Debug` shows the length only: it is mail.
#[derive(Clone, PartialEq, Eq)]
pub struct RawBytes(Arc<[u8]>);

impl RawBytes {
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl From<Vec<u8>> for RawBytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self(bytes.into())
    }
}

impl std::fmt::Debug for RawBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RawBytes({} bytes)", self.0.len())
    }
}

/// The open viewers and the sources asked for.
#[derive(Debug, Default)]
pub(super) struct RawSource {
    /// The viewer over the main window.
    main: Option<Viewer>,
    /// The viewers over message windows, by the window's message.
    windows: HashMap<MessageId, Viewer>,
    /// Sources asked of the engine, by message, and what waits for them.
    waiting: HashMap<MessageId, Waiting>,
    /// Viewers opened this run; each one's key differs.
    opened: u64,
}

#[derive(Debug)]
struct Viewer {
    message: MessageId,
    key: String,
    bytes: RawBytes,
}

/// What a source on its way is for.
#[derive(Debug, Default)]
struct Waiting {
    view: bool,
    save: bool,
}

/// Where a viewer opens: over the message's own window when it has one, as
/// GNOME's `dialog_parent_for_message`, else over the main window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Main,
    Window(MessageId),
}

fn place_of(state: &AppState, id: MessageId) -> Place {
    if state.window_readers.contains_key(&id) {
        Place::Window(id)
    } else {
        Place::Main
    }
}

pub(super) fn act(
    state: &mut AppState,
    id: MessageId,
    action: MessageAction,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    match action {
        MessageAction::ViewSource => view(state, id, out),
        MessageAction::SaveSource => save(state, id, out),
        MessageAction::CloseSource => {
            close(state, id, out);
            Ok(())
        }
        _ => Err(IntentError::UnknownAction),
    }
}

/// ⋮ → View Source: the viewer opens now when a viewer holds the bytes,
/// else once the engine sends them.
fn view(state: &mut AppState, id: MessageId, out: &mut Outcome) -> Result<(), IntentError> {
    if state.reader_of(id).is_none() {
        return Err(IntentError::UnknownMessage);
    }
    if let Some(bytes) = held_bytes(state, id) {
        open_viewer(state, id, bytes, out);
        return Ok(());
    }
    ask_engine(state, id, out).view = true;
    Ok(())
}

/// "Save to File…", in the viewer or the ⋮ menu: the save dialog, then the
/// bytes as they came, under the subject's name.
fn save(state: &mut AppState, id: MessageId, out: &mut Outcome) -> Result<(), IntentError> {
    if let Some(bytes) = held_bytes(state, id) {
        ask_where_to_save(state, id, bytes, out);
        return Ok(());
    }
    if state.reader_of(id).is_none() {
        return Err(IntentError::UnknownMessage);
    }
    ask_engine(state, id, out).save = true;
    Ok(())
}

/// The viewer of message `id` closes: its bytes and key go, so `/raw/` no
/// longer answers for it. A viewer already closed is nothing to do.
fn close(state: &mut AppState, id: MessageId, out: &mut Outcome) {
    if state.raw_source.windows.remove(&id).is_some() {
        message_windows::window_changed(state, id, &now(state), out);
        return;
    }
    let main = &mut state.raw_source.main;
    if main.take_if(|viewer| viewer.message == id).is_some() {
        out.patch(PatchKind::SourceViewer { viewer: None });
    }
}

/// The window of message `id` closed: a viewer over it goes with it, bytes
/// and key, so its `/raw/` address answers nothing (decision 9).
pub(super) fn window_closed(state: &mut AppState, id: MessageId) {
    if state.raw_source.windows.remove(&id).is_some() {
        tracing::debug!(
            message = id.0,
            "a message source viewer closed with its window"
        );
    }
}

/// The engine sent the message's raw bytes: open the viewer or save them, as
/// was asked. Bytes nobody waits for, or of a message no reader shows any
/// more, are dropped.
pub(super) fn raw_ready(state: &mut AppState, id: MessageId, raw: Vec<u8>, out: &mut Outcome) {
    let Some(waiting) = state.raw_source.waiting.remove(&id) else {
        tracing::debug!(message = id.0, "a message source nobody waits for; dropped");
        return;
    };
    if state.reader_of(id).is_none() {
        tracing::debug!(
            message = id.0,
            "a message source for a closed reader; dropped"
        );
        return;
    }
    let bytes = RawBytes::from(raw);
    if waiting.save {
        ask_where_to_save(state, id, bytes.clone(), out);
    }
    if waiting.view {
        open_viewer(state, id, bytes, out);
    }
}

/// Ask the engine for the source of `id`. Asked again on each press: a
/// fetch that failed says so only through the engine's error, so a press
/// must be able to try again. The answers after the first find nobody
/// waiting and are dropped.
fn ask_engine<'a>(state: &'a mut AppState, id: MessageId, out: &mut Outcome) -> &'a mut Waiting {
    tracing::debug!(message = id.0, "asking the engine for a message's source");
    out.commands.push(UiCommand::FetchRawMessage(id));
    state.raw_source.waiting.entry(id).or_default()
}

/// The bytes of `id` a viewer holds.
fn held_bytes(state: &AppState, id: MessageId) -> Option<RawBytes> {
    let area = &state.raw_source;
    area.windows
        .get(&id)
        .or(area.main.as_ref().filter(|viewer| viewer.message == id))
        .map(|viewer| viewer.bytes.clone())
}

fn open_viewer(state: &mut AppState, id: MessageId, bytes: RawBytes, out: &mut Outcome) {
    let area = &mut state.raw_source;
    area.opened += 1;
    let viewer = Viewer {
        message: id,
        key: viewer_key(state.config.avatar_key.as_str(), id, area.opened),
        bytes,
    };
    tracing::debug!(message = id.0, "opening the message source viewer");
    match place_of(state, id) {
        Place::Window(window) => {
            state.raw_source.windows.insert(window, viewer);
            message_windows::window_changed(state, window, &now(state), out);
        }
        Place::Main => {
            // One viewer over the main window: a new one takes the place
            // (and the bytes and key) of the last.
            state.raw_source.main = Some(viewer);
            out.patch(PatchKind::SourceViewer { viewer: dto(state) });
        }
    }
}

fn ask_where_to_save(state: &AppState, id: MessageId, bytes: RawBytes, out: &mut Outcome) {
    let file_name = envelope_of_message(state, id)
        .map(|envelope| suggested_eml_filename(&envelope.subject))
        .unwrap_or_else(|| "message.eml".to_string());
    tracing::debug!(message = id.0, "asking where to save a message's source");
    out.effects.push(Effect::SaveRawSource { file_name, bytes });
}

/// A viewer's key: the run's secret key, the message and the viewer's
/// number, hashed, so no one without the run's key can name the address.
fn viewer_key(run_key: &str, id: MessageId, opened: u64) -> String {
    let mut hash = Sha256::new();
    hash.update(b"alcedo raw source\0");
    hash.update(run_key.as_bytes());
    hash.update(id.0.to_le_bytes());
    hash.update(opened.to_le_bytes());
    hash.finalize()[..VIEWER_KEY_HEX_LEN / 2]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The viewer open over the main window.
pub(super) fn dto(state: &AppState) -> Option<Box<SourceViewerDto>> {
    let viewer = state.raw_source.main.as_ref()?;
    Some(Box::new(viewer_dto(state, viewer)))
}

/// The viewer open over message `id`'s own window.
pub(super) fn window_dto(state: &AppState, id: MessageId) -> Option<Box<SourceViewerDto>> {
    let viewer = state.raw_source.windows.get(&id)?;
    Some(Box::new(viewer_dto(state, viewer)))
}

fn viewer_dto(state: &AppState, viewer: &Viewer) -> SourceViewerDto {
    SourceViewerDto {
        message: viewer.message,
        title: tr!("Message Source"),
        close_label: tr!("Close"),
        save_label: tr!("Save to File…"),
        frame_url: Some(format!(
            "{}/raw/{}?k={}",
            state.config.mail_origin, viewer.message.0, viewer.key
        )),
        can_save: true,
    }
}

/// The ⋮ "Message Options" menu's items for message `id` (GNOME's, without
/// "Show Original Colors": the desktop rewrites no colours yet).
pub(super) fn options(_state: &AppState, _id: MessageId) -> Vec<ReaderOptionDto> {
    vec![
        ReaderOptionDto {
            label: tr!("View Source"),
            is_enabled: true,
            action: MessageAction::ViewSource,
        },
        ReaderOptionDto {
            label: tr!("Save to File…"),
            is_enabled: true,
            action: MessageAction::SaveSource,
        },
    ]
}

impl AppState {
    /// The sources an open viewer of `message` shows, each with the key its
    /// address carries. The protocol compares the key it is given with each.
    pub fn raw_sources(&self, message: MessageId) -> Vec<(&str, &[u8])> {
        let area = &self.raw_source;
        area.main
            .iter()
            .filter(|viewer| viewer.message == message)
            .chain(area.windows.get(&message))
            .map(|viewer| (viewer.key.as_str(), viewer.bytes.as_bytes()))
            .collect()
    }
}
