//! Short messages that are not the result of a delete or a move: an engine
//! error, an account that has to sign in again, a copy or a save that
//! finished. GNOME shows them in its toast overlay, one after the other; here
//! up to three are on screen at once, each for [`NOTICE_MS`].
//!
//! Ids come from [`Removals`](super::removals), which numbers the other
//! toasts, so no two toasts on screen share one.

use std::collections::VecDeque;

use alcedo_core::{AccountId, MessageId};
use alcedo_i18n::tr;

use super::deleting::toasts_patch;
use super::{AppState, Outcome, desktop, extensions};
use crate::contract::{ToastDto, ViewKey};
use crate::extension_rules::{
    ExtToastButton, SentFacts, TOAST_BUTTON_LABEL_MAX_BYTES, TOAST_BUTTON_TEXT_MAX_BYTES,
    UndoToast, cut_to_bytes,
};
use crate::folder_bar::find_default_folder;

/// How long a message stays, as for the other results.
const NOTICE_MS: u32 = 8_000;
/// More than this at once would cover the window: the oldest goes.
const SHOWN_AT_ONCE: usize = 3;

/// What a message's button does. The page only says which toast was pressed.
/// A new button is a new variant here and an arm in [`press_action`].
#[derive(Clone, Debug, PartialEq)]
pub(super) enum ToastAction {
    /// "Open inbox" on "{email} added": show that account's Inbox.
    OpenInbox(AccountId),
    /// An extension's button on "Message sent".
    ExtensionSent {
        extension: &'static str,
        action: String,
        label: String,
        sent: SentFacts,
    },
    /// The Undo button of an extension's toast.
    ExtensionUndo {
        extension: &'static str,
        payload: serde_json::Value,
    },
    /// The button of an extension's own words on its toast. The payload goes
    /// back to that extension only.
    ExtensionButton {
        extension: &'static str,
        label: String,
        payload: serde_json::Value,
    },
}

impl ToastAction {
    /// The words on the second button; Undo is a button of its own.
    fn label(&self) -> Option<String> {
        match self {
            Self::OpenInbox(_) => Some(tr!("Open inbox")),
            Self::ExtensionSent { label, .. } | Self::ExtensionButton { label, .. } => {
                Some(label.clone())
            }
            Self::ExtensionUndo { .. } => None,
        }
    }

    fn is_undo(&self) -> bool {
        matches!(self, Self::ExtensionUndo { .. })
    }
}

/// The window a toast shows in, and a question an extension asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    Main,
    /// The window of a message being written.
    Composer(u32),
    /// The window of a mail being read.
    MessageWindow(MessageId),
}

#[derive(Debug)]
struct Notice {
    toast: ToastDto,
    action: Option<ToastAction>,
}

#[derive(Debug, Default)]
pub(super) struct Notices {
    shown: VecDeque<Notice>,
}

impl Notices {
    /// Show `text` under `id`. The same words already showing are replaced, so
    /// an error that repeats keeps one toast, with its time started again. A
    /// toast with an Undo stays beside one with the same words: each takes
    /// back its own.
    fn say(&mut self, id: u32, text: String, place: Place, action: Option<ToastAction>) {
        let (window, message_window) = match place {
            Place::Main => (None, None),
            Place::Composer(composer) => (Some(composer), None),
            Place::MessageWindow(message) => (None, Some(message)),
        };
        let is_undo = action.as_ref().is_some_and(ToastAction::is_undo);
        self.shown.retain(|notice| {
            is_undo
                || notice.action.as_ref().is_some_and(ToastAction::is_undo)
                || notice.toast.text != text
                || notice.toast.window != window
                || notice.toast.message_window != message_window
        });
        self.shown.push_back(Notice {
            toast: ToastDto {
                id,
                text,
                undo: is_undo,
                undo_label: if is_undo { tr!("Undo") } else { String::new() },
                action_label: action.as_ref().and_then(ToastAction::label),
                timeout_ms: Some(NOTICE_MS),
                window,
                message_window,
            },
            action,
        });
        while self.shown.len() > SHOWN_AT_ONCE {
            self.shown.pop_front();
        }
    }

    /// A toast timed out or was closed. Returns true when it was showing.
    pub fn dismiss(&mut self, id: u32) -> bool {
        let before = self.shown.len();
        self.shown.retain(|notice| notice.toast.id != id);
        self.shown.len() != before
    }

    /// The window `composer` closed: its toasts go with it.
    fn forget_window(&mut self, composer: u32) -> bool {
        let before = self.shown.len();
        self.shown
            .retain(|notice| notice.toast.window != Some(composer));
        self.shown.len() != before
    }

    /// The window of `message` closed: its toasts go with it.
    fn forget_message_window(&mut self, message: MessageId) -> bool {
        let before = self.shown.len();
        self.shown
            .retain(|notice| notice.toast.message_window != Some(message));
        self.shown.len() != before
    }

    /// The button of toast `id` that is its Undo (`is_undo`) or its other one.
    /// It is used up: the toast goes with it, and says where it was.
    fn take_action(&mut self, id: u32, is_undo: bool) -> Option<(ToastAction, Place)> {
        let at = self.shown.iter().position(|notice| {
            notice.toast.id == id
                && notice
                    .action
                    .as_ref()
                    .is_some_and(|action| action.is_undo() == is_undo)
        })?;
        let Notice { toast, action } = self.shown.remove(at)?;
        let place = match (toast.window, toast.message_window) {
            (Some(composer), _) => Place::Composer(composer),
            (None, Some(message)) => Place::MessageWindow(message),
            (None, None) => Place::Main,
        };
        Some((action?, place))
    }

    fn toasts(&self) -> impl Iterator<Item = &ToastDto> {
        self.shown.iter().map(|notice| &notice.toast)
    }
}

/// Show `text` as a toast in the main window.
///
/// With the main window closed (only a pop-out or a message window is open)
/// a toast for it has nowhere to show and is dropped, as in GNOME. Rebuilt
/// later, the window would otherwise show something long past.
pub(super) fn say(state: &mut AppState, text: String, out: &mut Outcome) {
    say_at(state, text, Place::Main, None, out);
}

/// Show `text` in the window `place`, with the button of `action`. A window
/// that has closed since leaves it to the main one, which drops it when it is
/// closed too.
fn say_at(
    state: &mut AppState,
    text: String,
    place: Place,
    action: Option<ToastAction>,
    out: &mut Outcome,
) {
    let place = match place {
        Place::Composer(composer) if state.composing.is_window(composer) => place,
        Place::MessageWindow(message) if state.window_readers.contains_key(&message) => place,
        _ if desktop::window_state::is_open(state) => Place::Main,
        _ => {
            tracing::debug!("a toast for the closed main window was dropped");
            return;
        }
    };
    let id = state.removals.next_id();
    state.notices.say(id, text, place, action);
    out.patch(toasts_patch(state));
}

/// Show what an extension asked for in the window `place`: plain words, with
/// its Undo, or with a button of its own.
pub(super) fn say_extension(
    state: &mut AppState,
    extension: &'static str,
    toast: Option<String>,
    undo: Option<UndoToast>,
    button: Option<ExtToastButton>,
    place: Place,
    out: &mut Outcome,
) {
    if let Some(text) = toast {
        say_at(state, text, place, None, out);
    }
    if let Some(UndoToast { text, payload }) = undo {
        let action = ToastAction::ExtensionUndo { extension, payload };
        say_at(state, text, place, Some(action), out);
    }
    if let Some(button) = button {
        say_button(state, extension, button, place, out);
    }
}

/// An extension's toast with its own button. Its words are the extension's:
/// a user name in an address is taken out and both are cut, so a long label
/// cannot crowd the toast. With no label left it is a plain toast.
fn say_button(
    state: &mut AppState,
    extension: &'static str,
    button: ExtToastButton,
    place: Place,
    out: &mut Outcome,
) {
    let ExtToastButton {
        text,
        label,
        payload,
    } = button;
    let text = cut_to_bytes(
        &alcedo_core::redact_url_userinfo(&text),
        TOAST_BUTTON_TEXT_MAX_BYTES,
    );
    let label = cut_to_bytes(label.trim(), TOAST_BUTTON_LABEL_MAX_BYTES);
    if label.is_empty() {
        say_at(state, text, place, None, out);
        return;
    }
    let action = ToastAction::ExtensionButton {
        extension,
        label,
        payload,
    };
    say_at(state, text, place, Some(action), out);
}

/// Show `text`, which is about the mail `message`, in that mail's window
/// when it has one (GNOME's message window has a toast overlay of its own),
/// else in the main window.
pub(super) fn say_for_message(
    state: &mut AppState,
    message: MessageId,
    text: String,
    out: &mut Outcome,
) {
    say_at(state, text, Place::MessageWindow(message), None, out);
}

/// The window of the mail `message` closed: its toasts go with it.
pub(super) fn forget_message_window(state: &mut AppState, message: MessageId, out: &mut Outcome) {
    if state.notices.forget_message_window(message) {
        out.patch(toasts_patch(state));
    }
}

/// Show `text` in the main window with a button that does `action`.
pub(super) fn say_with_action(
    state: &mut AppState,
    text: String,
    action: ToastAction,
    out: &mut Outcome,
) {
    say_at(state, text, Place::Main, Some(action), out);
}

/// Show `text` with a button that does `action`, where the mail `message` is
/// shown when there is one, else in the main window.
pub(super) fn say_with_action_for(
    state: &mut AppState,
    message: Option<MessageId>,
    text: String,
    action: ToastAction,
    out: &mut Outcome,
) {
    let place = message.map_or(Place::Main, Place::MessageWindow);
    say_at(state, text, place, Some(action), out);
}

/// The button of toast `id` was pressed. The toast closes, as a libadwaita
/// toast does, and the view to show is returned. A toast that is gone, or one
/// with no button, gives nothing; so does an account with no folder yet.
pub(super) fn press_action(state: &mut AppState, id: u32, out: &mut Outcome) -> Option<ViewKey> {
    let (action, place) = state.notices.take_action(id, false)?;
    out.patch(toasts_patch(state));
    match action {
        ToastAction::OpenInbox(account) => {
            let folders = state.folders.get(&account)?;
            find_default_folder(folders).map(|id| ViewKey::Folder { id })
        }
        ToastAction::ExtensionSent {
            extension,
            action,
            sent,
            ..
        } => {
            extensions::run_sent_toast_action(state, extension, &action, &sent, place, out);
            None
        }
        ToastAction::ExtensionButton {
            extension, payload, ..
        } => {
            extensions::toast_button_pressed(state, extension, payload, place, out);
            None
        }
        // Undo has a button of its own: see [`press_undo`].
        ToastAction::ExtensionUndo { .. } => None,
    }
}

/// Undo on toast `id`, when it is an extension's. False when it is not.
pub(super) fn press_undo(state: &mut AppState, id: u32, out: &mut Outcome) -> bool {
    let Some((action, place)) = state.notices.take_action(id, true) else {
        return false;
    };
    out.patch(toasts_patch(state));
    if let ToastAction::ExtensionUndo { extension, payload } = action {
        extensions::undo(state, extension, payload, place, out);
    }
    true
}

/// Show `text`, which is about the message `composer`, where that message is
/// written: in its own window when it has one, so the person sees why their
/// Send or their file did nothing.
pub(super) fn say_about(state: &mut AppState, composer: u32, text: String, out: &mut Outcome) {
    let id = state.removals.next_id();
    let window = state.composing.is_window(composer).then_some(composer);
    let place = window.map_or(Place::Main, Place::Composer);
    state.notices.say(id, text, place, None);
    out.patch(toasts_patch(state));
}

/// The window of `composer` closed: no page would time its toasts out.
pub(super) fn forget_window(state: &mut AppState, composer: u32, out: &mut Outcome) {
    if state.notices.forget_window(composer) {
        out.patch(toasts_patch(state));
    }
}

impl AppState {
    /// Every toast on screen: the delete or move result with its Undo first,
    /// then the send under way, then the messages.
    pub(super) fn toasts(&self) -> Vec<ToastDto> {
        let mut toasts = self.removals.toasts();
        toasts.extend(self.sending.toast().cloned());
        toasts.extend(self.notices.toasts().cloned());
        toasts
    }
}
