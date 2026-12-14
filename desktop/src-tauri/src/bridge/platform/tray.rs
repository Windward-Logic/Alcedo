//! The tray icon's clicks in, its calls out (task 6.3).

use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::tray::{TrayCall, TrayEvent};
use chrono::{DateTime, Local};

use super::to_state;
use crate::bridge::{Bridge, Host};

pub(super) fn on_event<H: Host>(bridge: &mut Bridge<H>, event: TrayEvent, now: &DateTime<Local>) {
    if event == TrayEvent::Quit {
        // What the bridge still holds (the window size) is saved before the
        // state ends the app, whatever the way out does after.
        super::flush(bridge);
    }
    to_state(bridge, PlatformEvent::Tray(event), now);
}

pub(super) fn carry_out<H: Host>(bridge: &mut Bridge<H>, call: TrayCall) {
    let tray = &mut bridge.platform.tray;
    match call {
        TrayCall::Start { labels, unread } => {
            tracing::info!(unread, "showing the tray icon");
            tray.start(&labels, unread);
        }
        TrayCall::SetUnread { unread } => tray.set_unread(unread),
        TrayCall::Stop => {
            tracing::info!("taking the tray icon away");
            tray.stop();
        }
    }
}
