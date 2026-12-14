//! Messages open in a window of their own (GNOME's message window): one
//! reader per window, kept beside the main one in `AppState::window_readers`
//! and keyed by the message. Task 7.8 builds the window itself on this.

use alcedo_core::{Envelope, MessageId};
use chrono::{DateTime, TimeZone};

use super::reader::ReaderSlot;
use super::{AppState, IntentError, Outcome, raw_source};
use crate::contract::{MessageAction, MessageWindowDto, PatchKind};

/// Open or close the window of message `id` (task 7.8 builds the window
/// itself; a reader is already kept per message, see `open_reader`).
pub(super) fn act<Tz: TimeZone>(
    _state: &mut AppState,
    _id: MessageId,
    _action: MessageAction,
    _now: &DateTime<Tz>,
    _out: &mut Outcome,
) -> Result<(), IntentError> {
    Err(IntentError::NotYet {
        what: "message windows",
    })
}

impl AppState {
    /// The messages open in windows of their own, by message id.
    pub(super) fn message_window_dtos<Tz: TimeZone>(
        &self,
        now: &DateTime<Tz>,
    ) -> Vec<MessageWindowDto> {
        let mut ids: Vec<MessageId> = self.window_readers.keys().copied().collect();
        ids.sort_by_key(|id| id.0);
        ids.into_iter()
            .filter_map(|id| self.message_window_dto(id, now))
            .collect()
    }

    fn message_window_dto<Tz: TimeZone>(
        &self,
        id: MessageId,
        now: &DateTime<Tz>,
    ) -> Option<MessageWindowDto> {
        let reader = self.window_readers.get(&id)?;
        Some(MessageWindowDto {
            id,
            reader: self.reader_dto_for(reader.id, now),
            source_viewer: raw_source::window_dto(self, id),
            confirm: None,
        })
    }
}

/// A window reader's state changed: tell the page.
pub(super) fn window_changed<Tz: TimeZone>(
    state: &AppState,
    id: MessageId,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    out.patch(PatchKind::MessageWindow {
        id,
        window: state.message_window_dto(id, now).map(Box::new),
    });
}

/// Give `id` a reader of its own and ask the engine for its body. Nothing is
/// marked read: that is the main reader's rule.
#[cfg(test)]
pub(super) fn open_reader(state: &mut AppState, id: MessageId, out: &mut Outcome) {
    let Some(envelope) = state.list.find(id).cloned() else {
        return;
    };
    let mut reader = super::reader::OpenReader::new(id);
    reader.pinned = Some(envelope);
    state.window_readers.insert(id, reader);
    out.commands.push(alcedo_core::UiCommand::OpenMessage(id));
}

/// The engine changed `envelope` (read, starred, moved): a window showing it
/// keeps the new one, whether or not the list on screen has the message.
pub(super) fn envelope_updated<Tz: TimeZone>(
    state: &mut AppState,
    envelope: &Envelope,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    let id = envelope.id;
    let Some(reader) = state.window_readers.get_mut(&id) else {
        return;
    };
    reader.pinned = Some(envelope.clone());
    state.patch_slot(ReaderSlot::Window(id), now, out);
}
