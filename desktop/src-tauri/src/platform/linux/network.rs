//! The network state on Linux: GIO's default network monitor, as the GNOME
//! app reads it. Its back end is NetworkManager on the system bus, which the
//! e2e sandbox does not replace, so an e2e run sees the host's real network
//! (spike S8) and fixes its state with `ALCEDO_E2E_NETWORK` instead.
//!
//! **Threads.** The monitor is made, and `network-changed` arrives, on the
//! GTK main thread (GIO sends the signal on the thread-default main context
//! of the thread that made it; `real::build` runs there). The bridge task
//! reads the last state through [`LastLevel`].

use alcedo_app::network::{Connectivity, NetworkLevel};
use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::network::NetworkEvent;
use gtk::gio;
use gtk::prelude::*;

use crate::platform::network::LastLevel;
use crate::platform::{NetworkMonitor, PlatformSink};

pub struct GioNetwork {
    last: LastLevel,
}

impl GioNetwork {
    /// On the GTK main thread only. The default monitor is GIO's own and
    /// lives as long as the process, so the handler stays connected with
    /// nothing kept here.
    pub fn new(events: PlatformSink) -> Self {
        let monitor = gio::NetworkMonitor::default();
        let last = LastLevel::default();
        last.remember(level_of(&monitor));
        let seen = last.clone();
        monitor.connect_network_changed(move |monitor, _available| {
            let level = level_of(monitor);
            if seen.remember(level) {
                events(PlatformEvent::Network(NetworkEvent::Changed { level }));
            }
        });
        Self { last }
    }
}

impl NetworkMonitor for GioNetwork {
    fn current(&self) -> Option<NetworkLevel> {
        self.last.get()
    }
}

fn level_of(monitor: &gio::NetworkMonitor) -> NetworkLevel {
    NetworkLevel::from_monitor(
        monitor.is_network_available(),
        connectivity(monitor.connectivity()),
    )
}

/// GIO's reach, as the shared rule names it (`None`: a value GIO added later).
fn connectivity(connectivity: gio::NetworkConnectivity) -> Option<Connectivity> {
    match connectivity {
        gio::NetworkConnectivity::Local => Some(Connectivity::Local),
        gio::NetworkConnectivity::Limited => Some(Connectivity::Limited),
        gio::NetworkConnectivity::Portal => Some(Connectivity::Portal),
        gio::NetworkConnectivity::Full => Some(Connectivity::Full),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_gio_reach_is_named() {
        use gio::NetworkConnectivity as Gio;
        assert_eq!(connectivity(Gio::Local), Some(Connectivity::Local));
        assert_eq!(connectivity(Gio::Limited), Some(Connectivity::Limited));
        assert_eq!(connectivity(Gio::Portal), Some(Connectivity::Portal));
        assert_eq!(connectivity(Gio::Full), Some(Connectivity::Full));
        assert_eq!(connectivity(Gio::__Unknown(9)), None);
    }
}
