//! The network state on Windows (WinRT `NetworkInformation`).
//!
//! Read from docs/source, not run: only `cargo check` for
//! `x86_64-pc-windows-gnu` reaches it on the build machine. The internet
//! connection profile's connectivity level gives the state; with no such
//! profile Windows has no network. `NetworkStatusChanged` calls back on a
//! thread of the system's pool, for every change to any connection, so the
//! caller drops repeats.

use windows::Networking::Connectivity::{NetworkInformation, NetworkStatusChangedEventHandler};

use crate::network_state::{Reach, reach_of_windows_level};

/// The state now. No internet profile (Windows answers with none) is Offline;
/// a level this code does not know is `None`.
pub fn current() -> Option<Reach> {
    let Ok(profile) = NetworkInformation::GetInternetConnectionProfile() else {
        return Some(Reach::Offline);
    };
    let level = profile.GetNetworkConnectivityLevel().ok()?;
    reach_of_windows_level(level.0)
}

/// Hears every network change until dropped.
pub struct NetworkWatch {
    token: i64,
}

impl NetworkWatch {
    /// `changed` gets the state after each change, on a pool thread.
    pub fn start(changed: impl Fn(Option<Reach>) + Send + 'static) -> windows::core::Result<Self> {
        let handler = NetworkStatusChangedEventHandler::new(move |_| {
            changed(current());
            Ok(())
        });
        let token = NetworkInformation::NetworkStatusChanged(&handler)?;
        Ok(Self { token })
    }
}

impl Drop for NetworkWatch {
    fn drop(&mut self) {
        let _ = NetworkInformation::RemoveNetworkStatusChanged(self.token);
    }
}
