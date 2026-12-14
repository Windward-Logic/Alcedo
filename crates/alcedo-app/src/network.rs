//! The network state as the status bar shows it, shared by the GNOME and
//! desktop apps (GNOME's `format_network`, moved here in Phase 6).
//!
//! Each app asks its own system (GIO on Linux, WinRT on Windows,
//! Network.framework on macOS) and turns the answer into a
//! [`NetworkLevel`]; the caption and whether the network counts as up for
//! the sync-error toast follow from the level alone.

use alcedo_i18n::trs;

/// GNOME's five network states, one icon each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkLevel {
    Online,
    /// Connected, but the internet is not fully reachable.
    Limited,
    /// A sign-in page (captive portal) stands in the way.
    Portal,
    /// Only the local network.
    Local,
    Offline,
}

/// How far a network that is there reaches (GIO's `GNetworkConnectivity`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connectivity {
    Local,
    Limited,
    Portal,
    Full,
}

impl NetworkLevel {
    /// GNOME's rule: no network is Offline whatever the reach says, and a
    /// reach the system did not name (`None`) is Offline too.
    pub fn from_monitor(available: bool, connectivity: Option<Connectivity>) -> Self {
        if !available {
            return Self::Offline;
        }
        match connectivity {
            Some(Connectivity::Full) => Self::Online,
            Some(Connectivity::Limited) => Self::Limited,
            Some(Connectivity::Portal) => Self::Portal,
            Some(Connectivity::Local) => Self::Local,
            None => Self::Offline,
        }
    }

    /// The icon's tooltip and accessible name, in the user's language.
    pub fn caption(self) -> &'static str {
        match self {
            Self::Online => trs!("Online"),
            Self::Limited => trs!("Limited"),
            Self::Portal => trs!("Captive portal"),
            Self::Local => trs!("Local only"),
            Self::Offline => trs!("Offline"),
        }
    }

    /// Whether the system reports a network at all, as GIO's
    /// `is_network_available` does: every state but Offline. The sync-error
    /// toast rule (`should_toast_sync_failure`) takes this.
    pub fn is_available(self) -> bool {
        self != Self::Offline
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_network_is_offline_whatever_the_reach() {
        for reach in [
            Some(Connectivity::Full),
            Some(Connectivity::Limited),
            Some(Connectivity::Portal),
            Some(Connectivity::Local),
            None,
        ] {
            assert_eq!(
                NetworkLevel::from_monitor(false, reach),
                NetworkLevel::Offline
            );
        }
    }

    #[test]
    fn each_reach_has_its_own_state() {
        let level = |reach| NetworkLevel::from_monitor(true, Some(reach));
        assert_eq!(level(Connectivity::Full), NetworkLevel::Online);
        assert_eq!(level(Connectivity::Limited), NetworkLevel::Limited);
        assert_eq!(level(Connectivity::Portal), NetworkLevel::Portal);
        assert_eq!(level(Connectivity::Local), NetworkLevel::Local);
    }

    #[test]
    fn a_reach_the_system_did_not_name_is_offline() {
        assert_eq!(
            NetworkLevel::from_monitor(true, None),
            NetworkLevel::Offline
        );
    }

    #[test]
    fn captions_are_gnomes_words() {
        assert_eq!(NetworkLevel::Online.caption(), "Online");
        assert_eq!(NetworkLevel::Limited.caption(), "Limited");
        assert_eq!(NetworkLevel::Portal.caption(), "Captive portal");
        assert_eq!(NetworkLevel::Local.caption(), "Local only");
        assert_eq!(NetworkLevel::Offline.caption(), "Offline");
    }

    #[test]
    fn only_offline_counts_as_no_network() {
        assert!(NetworkLevel::Online.is_available());
        assert!(NetworkLevel::Limited.is_available());
        assert!(NetworkLevel::Portal.is_available());
        assert!(NetworkLevel::Local.is_available());
        assert!(!NetworkLevel::Offline.is_available());
    }
}
