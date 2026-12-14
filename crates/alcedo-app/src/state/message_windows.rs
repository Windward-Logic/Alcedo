//! Messages open in a window of their own (GNOME's message window): one
//! reader per window, kept beside the main one in `AppState::window_readers`
//! and keyed by the message. Task 7.8 builds the window itself on this.

use alcedo_core::{Envelope, MessageId};
use chrono::{DateTime, TimeZone};

use super::reader::ReaderSlot;
use super::{AppState, Outcome};

/// A window reader's state changed: nothing tells the page yet.
pub(super) fn window_changed<Tz: TimeZone>(
    _state: &AppState,
    _id: MessageId,
    _now: &DateTime<Tz>,
    _out: &mut Outcome,
) {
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
