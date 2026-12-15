//! The bridge's side of the desktop's OS areas: [`Request::Platform`] events
//! in, [`Effect::Platform`] calls out to the [`crate::platform`] seams. One
//! file per area, each with what it keeps on this side, so a task changes its
//! own file; this one only routes.
//!
//! [`Request::Platform`]: super::Request::Platform
//! [`Effect::Platform`]: alcedo_app::state::Effect::Platform

mod attachments;
mod attention;
mod launch;
mod network;
mod notify;
pub(super) mod raw_source;
mod tray;
mod window;

use std::path::PathBuf;

use alcedo_app::state::desktop::{PlatformCall, PlatformEvent};
use chrono::{DateTime, Local};

use super::{Bridge, Host};

/// What each area keeps on the bridge's side, owned by the bridge task.
#[derive(Default)]
pub(super) struct DesktopBridge {
    window: window::WindowBridge,
    attachments: attachments::AttachmentsBridge,
}

impl DesktopBridge {
    /// `opened_attachments`: where this run writes the copies it opens.
    pub(super) fn new(opened_attachments: Option<PathBuf>) -> Self {
        Self {
            attachments: attachments::AttachmentsBridge::new(opened_attachments),
            ..Self::default()
        }
    }
}

pub(super) fn on_event<H: Host>(
    bridge: &mut Bridge<H>,
    event: PlatformEvent,
    now: &DateTime<Local>,
) {
    match event {
        PlatformEvent::Tray(event) => tray::on_event(bridge, event, now),
        PlatformEvent::Notification(event) => notify::on_event(bridge, event, now),
        PlatformEvent::Launch(event) => launch::on_event(bridge, event, now),
        PlatformEvent::Attachment(event) => attachments::on_event(bridge, event, now),
        PlatformEvent::Network(event) => network::on_event(bridge, event, now),
        PlatformEvent::Window(event) => window::on_event(bridge, event, now),
    }
}

pub(super) fn carry_out<H: Host>(bridge: &mut Bridge<H>, call: PlatformCall) {
    match call {
        PlatformCall::Tray(call) => tray::carry_out(bridge, call),
        PlatformCall::Notify(call) => notify::carry_out(bridge, call),
        PlatformCall::Attention(call) => attention::carry_out(bridge, call),
        PlatformCall::Attachment(call) => attachments::carry_out(bridge, call),
        PlatformCall::Window(call) => window::carry_out(bridge, call),
    }
}

/// Once, as the bridge starts and before the first screen: what the areas
/// read from the system then.
pub(super) fn started<H: Host>(bridge: &mut Bridge<H>) {
    let now = (bridge.clock)();
    network::started(bridge, &now);
}

/// Before the app exits: what the areas keep for the next start.
pub(super) fn flush<H: Host>(bridge: &mut Bridge<H>) {
    window::flush(bridge);
}

/// Hand an OS event to the state and do what it asks.
fn to_state<H: Host>(bridge: &mut Bridge<H>, event: PlatformEvent, now: &DateTime<Local>) {
    let outcome = bridge.state.platform_event(event, now);
    bridge.carry_out(outcome);
}
