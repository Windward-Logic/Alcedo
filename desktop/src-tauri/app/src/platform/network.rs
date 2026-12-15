//! What every network back end shares: the last state it heard, kept for
//! the bridge's [`NetworkMonitor::current`], and the Windows and macOS back
//! end over `native-desktop`.
//!
//! **Ownership.** The system's thread (GTK's main thread on Linux, a pool
//! thread on Windows, the monitor's queue on macOS) writes [`LastLevel`];
//! the bridge task reads it. Each holds the lock for one read or write.

use std::sync::{Arc, Mutex, PoisonError};

use alcedo_app::network::NetworkLevel;
use native_desktop::network_state::Reach;

#[cfg(any(windows, target_os = "macos"))]
use super::{NetworkMonitor, PlatformSink};

/// The state a back end last heard; `None` until it hears one.
#[derive(Clone, Default)]
pub struct LastLevel(Arc<Mutex<Option<NetworkLevel>>>);

impl LastLevel {
    pub fn get(&self) -> Option<NetworkLevel> {
        *self.lock()
    }

    /// Keep `level`; whether it differs from the one kept before. Systems
    /// repeat their signal for changes that leave the state as it was (a
    /// new address, a second connection), so only a real change goes on.
    pub fn remember(&self, level: NetworkLevel) -> bool {
        let mut kept = self.lock();
        let changed = *kept != Some(level);
        *kept = Some(level);
        changed
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<NetworkLevel>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// `native-desktop`'s state, by the same five names.
#[cfg_attr(
    not(any(windows, target_os = "macos")),
    allow(dead_code, reason = "Windows and macOS only; tested everywhere")
)]
fn level_of(reach: Reach) -> NetworkLevel {
    match reach {
        Reach::Online => NetworkLevel::Online,
        Reach::Limited => NetworkLevel::Limited,
        Reach::Portal => NetworkLevel::Portal,
        Reach::Local => NetworkLevel::Local,
        Reach::Offline => NetworkLevel::Offline,
    }
}

/// The network state on Windows and macOS. Written, not compiled here: no
/// cross check reaches the desktop crate (only `native-desktop`, whose half
/// is checked for both systems). Read from docs/source, not run.
#[cfg(any(windows, target_os = "macos"))]
pub struct NativeNetwork {
    last: LastLevel,
    /// Stops hearing changes when dropped (with the platform, at exit).
    #[cfg(windows)]
    _watch: Option<native_desktop::network_windows::NetworkWatch>,
}

#[cfg(any(windows, target_os = "macos"))]
fn heard(last: &LastLevel, events: &PlatformSink, reach: Option<Reach>) {
    use alcedo_app::state::desktop::PlatformEvent;
    use alcedo_app::state::desktop::network::NetworkEvent;

    let Some(level) = reach.map(level_of) else {
        tracing::debug!("a network state this app does not know");
        return;
    };
    if last.remember(level) {
        events(PlatformEvent::Network(NetworkEvent::Changed { level }));
    }
}

#[cfg(windows)]
impl NativeNetwork {
    pub fn new(events: PlatformSink) -> Self {
        let last = LastLevel::default();
        if let Some(level) = native_desktop::network_windows::current().map(level_of) {
            last.remember(level);
        }
        let watch = {
            let last = last.clone();
            native_desktop::network_windows::NetworkWatch::start(move |reach| {
                heard(&last, &events, reach)
            })
        };
        let watch = match watch {
            Ok(watch) => Some(watch),
            Err(err) => {
                tracing::warn!(%err, "network changes cannot be heard");
                None
            }
        };
        Self {
            last,
            _watch: watch,
        }
    }
}

#[cfg(target_os = "macos")]
impl NativeNetwork {
    /// The monitor reports the state at start on its own queue, soon after
    /// this returns; until then the state is unknown (counts as up).
    pub fn new(events: PlatformSink) -> Self {
        let last = LastLevel::default();
        {
            let last = last.clone();
            native_desktop::network_macos::watch(move |reach| heard(&last, &events, reach));
        }
        Self { last }
    }
}

#[cfg(any(windows, target_os = "macos"))]
impl NetworkMonitor for NativeNetwork {
    fn current(&self) -> Option<NetworkLevel> {
        self.last.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_new_state_counts_as_a_change() {
        let last = LastLevel::default();
        assert_eq!(last.get(), None);
        assert!(last.remember(NetworkLevel::Online), "the first");
        assert!(!last.remember(NetworkLevel::Online), "the same again");
        assert!(last.remember(NetworkLevel::Offline));
        assert_eq!(last.get(), Some(NetworkLevel::Offline));
    }

    #[test]
    fn each_native_state_keeps_its_name() {
        assert_eq!(level_of(Reach::Online), NetworkLevel::Online);
        assert_eq!(level_of(Reach::Limited), NetworkLevel::Limited);
        assert_eq!(level_of(Reach::Portal), NetworkLevel::Portal);
        assert_eq!(level_of(Reach::Local), NetworkLevel::Local);
        assert_eq!(level_of(Reach::Offline), NetworkLevel::Offline);
    }
}
