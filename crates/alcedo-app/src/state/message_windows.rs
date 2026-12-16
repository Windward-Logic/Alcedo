//! Messages open in a window of their own (GNOME's message window): one
//! reader per window, kept beside the main one in `AppState::window_readers`
//! and keyed by the message. The window's toasts, question and source dialog
//! are its own (decision 13), and it closes when its message leaves the
//! store (decision 12).

use alcedo_core::{Envelope, MessageId};
use alcedo_i18n::tr;
use chrono::{DateTime, TimeZone};

use super::composing::{self, Place, WindowTitle};
use super::reader::{OpenReader, ReaderSlot};
use super::replying::{self, Reply};
use super::{
    AppState, Effect, IntentError, Outcome, asking, drafting, extensions, notices, raw_source,
};
use crate::contract::{
    ActionIcon, MessageAction, MessageButtonDto, MessageWindowDto, PatchKind, ReplyMode,
};

/// A message window's own actions: open (or bring forward) and close it, and
/// its toolbar. Every other message action goes to its own area.
pub(super) fn act<Tz: TimeZone>(
    state: &mut AppState,
    id: MessageId,
    action: MessageAction,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    match action {
        MessageAction::OpenWindow => open(state, id, now, out),
        MessageAction::CloseWindow => {
            close(state, id, out);
            Ok(())
        }
        MessageAction::Compose => compose(state, id, out),
        MessageAction::Reply { mode } => {
            let place = Place::Window(WindowTitle::Reply);
            replying::start(state, id, Reply::To(mode.into()), place, now, out)
        }
        MessageAction::Forward => {
            let place = Place::Window(WindowTitle::Forward);
            replying::start(state, id, Reply::Forward, place, now, out)
        }
        _ => Err(IntentError::UnknownAction),
    }
}

/// Enter or a double click on a row: the message in a window of its own, or
/// that window brought forward. The message is read now, as in GNOME. A draft
/// is not read but written, so it opens nothing here. A row of an extension's
/// view is its extension's first.
fn open<Tz: TimeZone>(
    state: &mut AppState,
    id: MessageId,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if extensions::activate_in_view(state, id, out) {
        return Ok(());
    }
    if !state.window_readers.contains_key(&id) {
        if state.list.find(id).is_none() {
            return Err(IntentError::UnknownMessage);
        }
        if drafting::is_draft_row(state, id) {
            return Ok(());
        }
        if state.mark_seen(id, out) {
            out.patch(PatchKind::ListChanged {
                list: state.list_meta(),
            });
            out.patch(PatchKind::Status {
                status: state.status_dto(),
            });
        }
        open_reader(state, id, out);
        window_changed(state, id, now, out);
    }
    let title = title_of(state, id);
    out.effects
        .push(Effect::ShowMessageWindow { message: id, title });
    Ok(())
}

/// The toolbar's "Compose": a new message in a window of its own. The main
/// window may be closed, so it is never drawn there.
fn compose(state: &mut AppState, _id: MessageId, out: &mut Outcome) -> Result<(), IntentError> {
    composing::compose(state, None, out);
    let composer = state
        .composing
        .composer
        .as_ref()
        .map(|composer| composer.id);
    match composer {
        Some(composer) => composing::pop_out(state, composer, out),
        None => Ok(()),
    }
}

fn title_of(state: &AppState, id: MessageId) -> String {
    super::reader_extras::envelope_of_message(state, id)
        .map_or_else(|| "Alcedo".to_owned(), Envelope::display_subject)
}

/// The person closed the window, or its message left: its reader, question,
/// toasts and source dialog go, and the window with them. Nothing is asked.
fn close(state: &mut AppState, id: MessageId, out: &mut Outcome) {
    if state.window_readers.remove(&id).is_none() {
        out.effects.push(Effect::CloseMessageWindow { message: id });
        return;
    }
    asking::forget_message_window(state, id);
    notices::forget_message_window(state, id, out);
    raw_source::window_closed(state, id);
    out.patch(PatchKind::MessageWindow { id, window: None });
    out.effects.push(Effect::CloseMessageWindow { message: id });
}

/// The messages `ids` left the store or their folder (deleted, moved,
/// removed by the server): a window showing one closes.
pub(super) fn messages_left<'a>(
    state: &mut AppState,
    ids: impl IntoIterator<Item = &'a MessageId>,
    out: &mut Outcome,
) {
    for id in ids {
        if state.window_readers.contains_key(id) {
            tracing::debug!("a message window closes: its message left");
            close(state, *id, out);
        }
    }
}

/// The window's close button: Rust closes it, as it opened it.
pub(super) fn closing(state: &mut AppState, id: MessageId, out: &mut Outcome) {
    close(state, id, out);
}

/// Tell the page the window of `id` changed (its question came or went).
pub(super) fn changed(state: &AppState, id: MessageId, out: &mut Outcome) {
    let now = super::reader_extras::now(state);
    window_changed(state, id, &now, out);
}

impl AppState {
    /// The person closed the window of the mail `id` (its close button, or
    /// the window manager).
    pub fn message_window_closing(&mut self, id: MessageId) -> Outcome {
        let mut out = Outcome::default();
        closing(self, id, &mut out);
        out
    }

    /// GNOME's message window header: Compose, Reply, Reply All, Reply to
    /// List (only for a mailing list's mail) and Forward.
    fn message_toolbar(&self, id: MessageId) -> Vec<MessageButtonDto> {
        let can_compose = composing::can_compose(self);
        let can_reply_list = super::reader_extras::envelope_of_message(self, id)
            .is_some_and(|envelope| envelope.routing_headers().list_post.is_some());
        let button = |action, label: String, icon, enabled| MessageButtonDto {
            action,
            label,
            icon,
            enabled,
        };
        let mut buttons = vec![
            button(
                MessageAction::Compose,
                tr!("Compose"),
                ActionIcon::NewMessage,
                can_compose,
            ),
            button(
                MessageAction::Reply {
                    mode: ReplyMode::Sender,
                },
                tr!("Reply"),
                ActionIcon::Reply,
                true,
            ),
            button(
                MessageAction::Reply {
                    mode: ReplyMode::All,
                },
                tr!("Reply All"),
                ActionIcon::ReplyAll,
                true,
            ),
        ];
        if can_reply_list {
            buttons.push(button(
                MessageAction::Reply {
                    mode: ReplyMode::List,
                },
                tr!("Reply to List"),
                ActionIcon::Reply,
                true,
            ));
        }
        buttons.push(button(
            MessageAction::Forward,
            tr!("Forward"),
            ActionIcon::Forward,
            true,
        ));
        buttons
    }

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
            confirm: self.message_window_confirm_dto(id),
            toolbar: self.message_toolbar(id),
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

/// Give `id` a reader of its own and ask the engine for its body.
pub(super) fn open_reader(state: &mut AppState, id: MessageId, out: &mut Outcome) {
    let Some(envelope) = state.list.find(id).cloned() else {
        return;
    };
    let mut reader = OpenReader::new(id);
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
