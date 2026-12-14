//! A launch from another program (task 6.6): this start's own command line,
//! a second start's (it hands its arguments here and quits), or the URLs
//! macOS hands over. Which items count is [`crate::launch_args`]'s rule; a
//! `mailto:` link that passes starts a message in the main window.
//!
//! A link waits until the page has asked for its first snapshot and the
//! engine has named every account (GNOME waits for its window and its
//! compose action), so a link on the first start is not taken for "no
//! account". Over a message being written that holds something, the same
//! question as a Reply asks first (Phase 3's choice; GNOME replaces it
//! silently). With no account, a toast says why nothing opened.

use alcedo_i18n::tr;

use crate::launch_args::{LaunchRequest, read_command_line, read_opened_urls};
use crate::mailto::MailtoPrefill;
use crate::state::asking::{self, Ask};
use crate::state::desktop::PlatformCall;
use crate::state::desktop::window_state::WindowCall;
use crate::state::{AppState, Effect, Outcome, composing, folder_pane, notices};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchEvent {
    /// This start's own command line, unchecked (its first item is the
    /// program).
    Started { args: Vec<String> },
    /// A second start's command line, unchecked (its first item is the
    /// program).
    SecondLaunch { args: Vec<String> },
    /// URLs macOS asked the app to open, unchecked.
    OpenedUrls { urls: Vec<String> },
}

/// What the launch area keeps.
#[derive(Debug, Default)]
pub(in crate::state) struct Launch {
    /// The page has asked for its first snapshot.
    is_page_ready: bool,
    /// A link that came before the page and the accounts were ready. One
    /// message is started, so a newer link takes its place.
    waiting: Option<MailtoPrefill>,
    /// The link the "Discard draft?" question on screen was asked for.
    asked: Option<MailtoPrefill>,
}

impl AppState {
    /// The page asked for its first snapshot: a link that came before it is
    /// taken now, so the snapshot shows its message.
    pub fn page_ready(&mut self) -> Outcome {
        let mut out = Outcome::default();
        self.desktop.launch.is_page_ready = true;
        start_waiting(self, &mut out);
        out
    }
}

pub(super) fn on_event(state: &mut AppState, event: LaunchEvent, out: &mut Outcome) {
    let (request, is_second) = match event {
        LaunchEvent::Started { args } => (read_command_line(&args), false),
        LaunchEvent::SecondLaunch { args } => (read_command_line(&args), true),
        LaunchEvent::OpenedUrls { urls } => (read_opened_urls(&urls), true),
    };
    let LaunchRequest { link, ignored } = request;
    // Counts only: the text is external input and can hold addresses.
    tracing::debug!(has_link = link.is_some(), ignored, is_second, "a launch");
    // Another start, with or without a link, brings the window forward
    // (GNOME's `activate`), from the tray or behind other windows.
    if is_second {
        out.effects
            .push(Effect::Platform(PlatformCall::Window(WindowCall::Present)));
    }
    if let Some(link) = link {
        state.desktop.launch.waiting = Some(link);
        start_waiting(state, out);
    }
}

/// A message to write that this app asked for itself (an unsubscribe by
/// `mailto:`): the same path as a link from another program, so a message
/// being written is asked about first and an app with no account says so.
pub(in crate::state) fn open_link(state: &mut AppState, link: MailtoPrefill, out: &mut Outcome) {
    state.desktop.launch.waiting = Some(link);
    start_waiting(state, out);
}

/// Every engine event: the first that is not an `AccountAdded` means every
/// account is known (`folder_pane`), and a waiting link may go.
pub(super) fn engine_event(state: &mut AppState, out: &mut Outcome) {
    if state.desktop.launch.waiting.is_some() {
        start_waiting(state, out);
    }
}

fn start_waiting(state: &mut AppState, out: &mut Outcome) {
    if !state.desktop.launch.is_page_ready || !folder_pane::accounts_known(state) {
        return;
    }
    let Some(link) = state.desktop.launch.waiting.take() else {
        return;
    };
    if state.accounts.is_empty() {
        tracing::info!("a mail link came with no account to write from");
        notices::say(state, tr!("Add an account to write a message."), out);
        return;
    }
    match composing::unfinished(state) {
        Some(composer) => {
            state.desktop.launch.asked = Some(link);
            asking::ask(state, Ask::ReplaceDraftForLink { composer }, out);
        }
        None => {
            composing::open_from_link(state, &link, out);
        }
    }
}

/// The question asked over `composer` for a link was answered.
pub(in crate::state) fn answered(
    state: &mut AppState,
    composer: u32,
    accept: bool,
    out: &mut Outcome,
) {
    let link = state.desktop.launch.asked.take();
    let Some(link) = link.filter(|_| accept) else {
        return;
    };
    composing::close(state, composer, out);
    composing::open_from_link(state, &link, out);
}
