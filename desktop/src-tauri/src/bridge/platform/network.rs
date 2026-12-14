//! The network monitor (task 6.8): its state at start, then its changes.

use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::network::NetworkEvent;
use chrono::{DateTime, Local};

use super::to_state;
use crate::bridge::{Bridge, Host};

/// The state the system reports now, read once at start: a monitor sends
/// only changes (the e2e override, `ALCEDO_E2E_NETWORK`, sends none).
pub(super) fn started<H: Host>(bridge: &mut Bridge<H>, now: &DateTime<Local>) {
    let Some(level) = bridge.platform.network.current() else {
        tracing::debug!("network state not known at start");
        return;
    };
    to_state(
        bridge,
        PlatformEvent::Network(NetworkEvent::Changed { level }),
        now,
    );
}

pub(super) fn on_event<H: Host>(
    bridge: &mut Bridge<H>,
    event: NetworkEvent,
    now: &DateTime<Local>,
) {
    to_state(bridge, PlatformEvent::Network(event), now);
}
