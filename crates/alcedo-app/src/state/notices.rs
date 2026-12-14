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
use super::{AppState, Outcome, desktop};
use crate::contract::{ToastDto, ViewKey};
use crate::folder_bar::find_default_folder;

/// How long a message stays, as for the other results.
const NOTICE_MS: u32 = 8_000;
/// More than this at once would cover the window: the oldest goes.
const SHOWN_AT_ONCE: usize = 3;

/// What a message's button does. The page only says which toast was pressed.
/// A new button is a new variant here and an arm in [`press_action`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ToastAction {
    /// "Open inbox" on "{email} added": show that account's Inbox.
    OpenInbox(AccountId),
}

impl ToastAction {
    fn label(self) -> String {
        match self {
            Self::OpenInbox(_) => tr!("Open inbox"),
        }
    }
}

/// The window a toast shows in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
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
    /// an error that repeats keeps one toast, with its time started again.
    fn say(&mut self, id: u32, text: String, place: Place, action: Option<ToastAction>) {
        let (window, message_window) = match place {
            Place::Main => (None, None),
            Place::Composer(composer) => (Some(composer), None),
            Place::MessageWindow(message) => (None, Some(message)),
        };
        self.shown.retain(|notice| {
            notice.toast.text != text
                || notice.toast.window != window
                || notice.toast.message_window != message_window
        });
        self.shown.push_back(Notice {
            toast: ToastDto {
                id,
                text,
                undo: false,
                undo_label: String::new(),
                action_label: action.map(ToastAction::label),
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

    /// The button of toast `id`, which is used up: the toast goes with it.
    fn take_action(&mut self, id: u32) -> Option<ToastAction> {
        let at = self
            .shown
            .iter()
            .position(|notice| notice.toast.id == id && notice.action.is_some())?;
        self.shown.remove(at)?.action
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
    if !desktop::window_state::is_open(state) {
        tracing::debug!("a toast for the closed main window was dropped");
        return;
    }
    let id = state.removals.next_id();
    state.notices.say(id, text, Place::Main, None);
    out.patch(toasts_patch(state));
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
    if !state.window_readers.contains_key(&message) {
        return say(state, text, out);
    }
    let id = state.removals.next_id();
    state
        .notices
        .say(id, text, Place::MessageWindow(message), None);
    out.patch(toasts_patch(state));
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
    if !desktop::window_state::is_open(state) {
        return;
    }
    let id = state.removals.next_id();
    state.notices.say(id, text, Place::Main, Some(action));
    out.patch(toasts_patch(state));
}

/// The button of toast `id` was pressed. The toast closes, as a libadwaita
/// toast does, and the view to show is returned. A toast that is gone, or one
/// with no button, gives nothing; so does an account with no folder yet.
pub(super) fn press_action(state: &mut AppState, id: u32, out: &mut Outcome) -> Option<ViewKey> {
    let action = state.notices.take_action(id)?;
    out.patch(toasts_patch(state));
    match action {
        ToastAction::OpenInbox(account) => {
            let folders = state.folders.get(&account)?;
            find_default_folder(folders).map(|id| ViewKey::Folder { id })
        }
    }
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
