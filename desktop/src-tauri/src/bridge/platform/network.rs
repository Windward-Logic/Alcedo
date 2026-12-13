//! The network monitor's changes (task 6.8).

use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::network::NetworkEvent;
use chrono::{DateTime, Local};

use super::to_state;
use crate::bridge::{Bridge, Host};

pub(super) fn on_event<H: Host>(
    bridge: &mut Bridge<H>,
    event: NetworkEvent,
    now: &DateTime<Local>,
) {
    to_state(bridge, PlatformEvent::Network(event), now);
}
