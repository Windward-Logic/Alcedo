//! Short messages that are not the result of a delete or a move: an engine
//! error, an account that has to sign in again, a copy or a save that
//! finished. GNOME shows them in its toast overlay, one after the other; here
//! up to three are on screen at once, each for [`NOTICE_MS`].
//!
//! Ids come from [`Removals`](super::removals), which numbers the other
//! toasts, so no two toasts on screen share one.

use std::collections::VecDeque;

use super::deleting::toasts_patch;
use super::{AppState, Outcome};
use crate::contract::ToastDto;

/// How long a message stays, as for the other results.
const NOTICE_MS: u32 = 8_000;
/// More than this at once would cover the window: the oldest goes.
const SHOWN_AT_ONCE: usize = 3;

#[derive(Debug, Default)]
pub(super) struct Notices {
    shown: VecDeque<ToastDto>,
}

impl Notices {
    /// Show `text` under `id`. The same words already showing are replaced, so
    /// an error that repeats keeps one toast, with its time started again.
    fn say(&mut self, id: u32, text: String, window: Option<u32>) {
        self.shown
            .retain(|toast| toast.text != text || toast.window != window);
        self.shown.push_back(ToastDto {
            id,
            text,
            undo: false,
            undo_label: String::new(),
            timeout_ms: Some(NOTICE_MS),
            window,
        });
        while self.shown.len() > SHOWN_AT_ONCE {
            self.shown.pop_front();
        }
    }

    /// A toast timed out or was closed. Returns true when it was showing.
    pub fn dismiss(&mut self, id: u32) -> bool {
        let before = self.shown.len();
        self.shown.retain(|toast| toast.id != id);
        self.shown.len() != before
    }

    /// The window `composer` closed: its toasts go with it.
    fn forget_window(&mut self, composer: u32) -> bool {
        let before = self.shown.len();
        self.shown.retain(|toast| toast.window != Some(composer));
        self.shown.len() != before
    }

    fn toasts(&self) -> impl Iterator<Item = &ToastDto> {
        self.shown.iter()
    }
}

/// Show `text` as a toast in the main window.
pub(super) fn say(state: &mut AppState, text: String, out: &mut Outcome) {
    let id = state.removals.next_id();
    state.notices.say(id, text, None);
    out.patch(toasts_patch(state));
}

/// Show `text`, which is about the message `composer`, where that message is
/// written: in its own window when it has one, so the person sees why their
/// Send or their file did nothing.
pub(super) fn say_about(state: &mut AppState, composer: u32, text: String, out: &mut Outcome) {
    let id = state.removals.next_id();
    let window = state.composing.is_window(composer).then_some(composer);
    state.notices.say(id, text, window);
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
