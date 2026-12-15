//! A second launch's arguments and macOS's opened URLs (task 6.6).

use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::launch::LaunchEvent;
use chrono::{DateTime, Local};

use super::to_state;
use crate::bridge::{Bridge, Host};

pub(super) fn on_event<H: Host>(bridge: &mut Bridge<H>, event: LaunchEvent, now: &DateTime<Local>) {
    to_state(bridge, PlatformEvent::Launch(event), now);
}
