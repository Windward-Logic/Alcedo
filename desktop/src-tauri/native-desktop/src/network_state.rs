//! The network state the Windows and macOS watchers report, and how each
//! system's own value reads. Plain rules, compiled on every system so they
//! are tested here too; the desktop app turns a [`Reach`] into its
//! `NetworkLevel` (GNOME's five states, the same names).

/// How far the network reaches, in GNOME's five states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    Online,
    /// Connected, but the internet is not reachable now.
    Limited,
    /// A sign-in page (captive portal) stands in the way.
    Portal,
    /// Only the local network.
    Local,
    Offline,
}

/// WinRT's `NetworkConnectivityLevel`, by its value in the Windows SDK:
/// 0 None, 1 LocalAccess, 2 ConstrainedInternetAccess (Microsoft's docs: a
/// captive portal), 3 InternetAccess. `None` for a value Windows added later.
pub fn reach_of_windows_level(level: i32) -> Option<Reach> {
    match level {
        0 => Some(Reach::Offline),
        1 => Some(Reach::Local),
        2 => Some(Reach::Portal),
        3 => Some(Reach::Online),
        _ => None,
    }
}

/// Network.framework's `nw_path_status_t`: 1 satisfied, 2 unsatisfied,
/// 3 satisfiable (not usable now, but a new connection may bring it up, as
/// an on-demand VPN does). `None` for 0 (invalid) and anything newer.
pub fn reach_of_path_status(status: i32) -> Option<Reach> {
    match status {
        1 => Some(Reach::Online),
        2 => Some(Reach::Offline),
        3 => Some(Reach::Limited),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_windows_level_has_its_state() {
        assert_eq!(reach_of_windows_level(0), Some(Reach::Offline));
        assert_eq!(reach_of_windows_level(1), Some(Reach::Local));
        assert_eq!(reach_of_windows_level(2), Some(Reach::Portal));
        assert_eq!(reach_of_windows_level(3), Some(Reach::Online));
        assert_eq!(reach_of_windows_level(4), None);
        assert_eq!(reach_of_windows_level(-1), None);
    }

    #[test]
    fn each_path_status_has_its_state() {
        assert_eq!(reach_of_path_status(1), Some(Reach::Online));
        assert_eq!(reach_of_path_status(2), Some(Reach::Offline));
        assert_eq!(reach_of_path_status(3), Some(Reach::Limited));
        assert_eq!(
            reach_of_path_status(0),
            None,
            "an invalid path says nothing"
        );
        assert_eq!(reach_of_path_status(4), None);
    }
}
