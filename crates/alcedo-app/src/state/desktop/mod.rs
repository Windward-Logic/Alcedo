//! The desktop's own OS surfaces (Phase 6): the tray, the unread badge and
//! attention, new-mail notifications, a second launch and `mailto:`,
//! attachments opened and saved, the network state and the main window.
//!
//! Each area is one file that owns its share of [`AppState`] (a field of
//! [`Desktop`]), the OS events it takes ([`PlatformEvent`]) and the calls it
//! asks the desktop to make ([`PlatformCall`], as [`Effect::Platform`]).
//! This file only routes, so a task changes its own area file. Until its task
//! fills it, an area logs at debug what reached it and changes nothing; the
//! attachment intent answers [`IntentError::NotYet`].
//!
//! Every event comes from the desktop's own code (a tray click, a
//! notification button, a second launch, the network monitor, the main
//! window), never from the webview.

pub mod attachments_open;
pub mod attention;
pub mod launch;
pub mod network;
pub mod notifying;
pub mod tray;
pub mod window_state;

use alcedo_core::{AccountId, SyncEvent};
use chrono::{DateTime, TimeZone};

use super::{AppState, IntentError, Outcome};
use crate::contract::AttachmentAction;

/// Each area's share of the state, owned by [`AppState`].
#[derive(Debug, Default)]
#[allow(
    dead_code,
    reason = "an area reads its part once its task builds it; until then most hold nothing"
)]
pub(super) struct Desktop {
    tray: tray::TrayArea,
    attention: attention::Attention,
    notifying: notifying::Notifying,
    launch: launch::Launch,
    attachments: attachments_open::AttachmentsOpen,
    network: network::Network,
    window: window_state::WindowState,
}

/// Something the operating system told the desktop app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlatformEvent {
    Tray(tray::TrayEvent),
    Notification(notifying::NotificationEvent),
    Launch(launch::LaunchEvent),
    /// A save or folder dialog asked for an attachment ended.
    Attachment(attachments_open::AttachmentEvent),
    Network(network::NetworkEvent),
    Window(window_state::MainWindowEvent),
}

/// Something the state asks of the operating system, through the desktop's
/// platform seams.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlatformCall {
    Tray(tray::TrayCall),
    Notify(notifying::NotifyCall),
    Attention(attention::AttentionCall),
    Attachment(attachments_open::AttachmentCall),
    Window(window_state::WindowCall),
}

pub(super) fn platform_event(state: &mut AppState, event: PlatformEvent, out: &mut Outcome) {
    match event {
        PlatformEvent::Tray(event) => tray::on_event(state, event, out),
        PlatformEvent::Notification(event) => notifying::on_event(state, event, out),
        PlatformEvent::Launch(event) => launch::on_event(state, event, out),
        PlatformEvent::Attachment(event) => attachments_open::on_event(state, event, out),
        PlatformEvent::Network(event) => network::on_event(state, event, out),
        PlatformEvent::Window(event) => window_state::on_event(state, event, out),
    }
}

/// Every engine event, before the screen takes it: the areas that watch the
/// mail (new mail for notifications) look at it here.
pub(super) fn engine_event(state: &mut AppState, event: &SyncEvent, out: &mut Outcome) {
    notifying::engine_event(state, event, out);
    launch::engine_event(state, out);
}

/// After the screen took an engine event (one that changed nothing else
/// returns early and skips this): a click on a notification waiting for its
/// message looks in the list that arrived.
pub(super) fn engine_event_done<Tz: TimeZone>(
    state: &mut AppState,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    notifying::engine_event_done(state, now, out);
}

/// After every event and intent: the areas that follow what the screen
/// shows (the unread count on the tray and the badge) send what changed.
pub(super) fn refresh(state: &mut AppState, out: &mut Outcome) {
    notifying::refresh(state, out);
    tray::refresh(state, out);
    attention::refresh(state, out);
    network::refresh(state, out);
}

pub(super) fn attachment_intent(
    state: &mut AppState,
    action: AttachmentAction,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    attachments_open::act(state, action, out)
}

/// Whether the network counts as up when an engine error comes
/// (`should_toast_sync_failure`).
pub(super) fn network_is_up(state: &AppState) -> bool {
    network::is_up(state)
}

/// Whether an engine error for `account` answers a command the person just
/// sent, so it toasts whatever the filter says (Phase 5 finding 9). Uses the
/// mark up.
pub(super) fn take_command_mark(state: &mut AppState, account: Option<AccountId>) -> bool {
    network::take_command_mark(state, account)
}
