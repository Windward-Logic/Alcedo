//! Window status bar: sync, folder, counts, and network.

use alcedo_i18n::tr;
use std::time::Duration;

use chrono::{DateTime, Utc};
use relm4::adw;
use relm4::gtk;
use relm4::gtk::gio;
use relm4::gtk::prelude::*;

use alcedo_app::network::{Connectivity, NetworkLevel};
pub use alcedo_app::status_text::{
    FolderStats, SelectionInfo, StatusFolder, format_folder, format_last_sync, format_selection,
    format_selection_info, format_stats, format_sync_activity_tooltip, format_sync_status,
    sync_is_busy,
};

/// Bottom status bar widgets.
#[derive(Clone)]
pub struct StatusBar {
    pub root: gtk::Box,
    sync_spinner: adw::Spinner,
    sync_label: gtk::Label,
    sync_btn: gtk::Button,
    folder_label: gtk::Label,
    stats_label: gtk::Label,
    selection_box: gtk::Box,
    selection_label: gtk::Label,
    last_sync_label: gtk::Label,
    network_icon: gtk::Image,
}

/// Build the main-window status bar.
pub fn build_status_bar() -> StatusBar {
    let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    root.add_css_class("alcedo-status-bar");
    root.add_css_class("toolbar");
    root.set_hexpand(true);

    let sync_spinner = adw::Spinner::builder()
        .tooltip_text(tr!("Syncing"))
        .visible(false)
        .build();
    crate::a11y::set_label(&sync_spinner, &tr!("Syncing"));
    sync_spinner.add_css_class("alcedo-sync-spinner");

    let sync_label = gtk::Label::builder()
        .css_classes(["caption", "dim-label"])
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(28)
        .build();

    let sync_inner = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    sync_inner.set_valign(gtk::Align::Center);
    sync_inner.append(&sync_spinner);
    sync_inner.append(&sync_label);
    let sync_btn = gtk::Button::builder()
        .css_classes(["flat", "alcedo-status-activity"])
        .has_frame(false)
        .focus_on_click(false)
        .tooltip_text(tr!("Activity log"))
        .action_name("win.activity-log")
        .child(&sync_inner)
        .build();

    let folder_label = gtk::Label::builder()
        .css_classes(["caption"])
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(32)
        .build();

    let stats_label = gtk::Label::builder()
        .css_classes(["caption", "dim-label"])
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .hexpand(true)
        .build();

    let selection_label = gtk::Label::builder()
        .css_classes(["caption", "dim-label"])
        .build();
    let selection_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    selection_box.set_visible(false);
    selection_box.append(&selection_label);
    selection_box.append(&separator());

    let last_sync_label = gtk::Label::builder()
        .css_classes(["caption", "dim-label"])
        .build();
    let network_icon = gtk::Image::from_icon_name("network-offline-symbolic");
    network_icon.set_pixel_size(12);

    let start = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    start.set_valign(gtk::Align::Center);
    start.set_hexpand(true);
    start.append(&sync_btn);
    start.append(&separator());
    let folder_icon = gtk::Image::from_icon_name("folder-symbolic");
    folder_icon.set_pixel_size(12);
    folder_icon.add_css_class("dim-label");
    start.append(&folder_icon);
    start.append(&folder_label);
    start.append(&separator());
    start.append(&stats_label);

    // Syncing is a list-header button; here the last sync is plain text.
    // The network state is an icon whose words live in its tooltip.
    let end = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    end.set_halign(gtk::Align::End);
    end.set_valign(gtk::Align::Center);
    end.append(&selection_box);
    end.append(&last_sync_label);
    end.append(&network_icon);

    root.append(&start);
    root.append(&end);

    let bar = StatusBar {
        root,
        sync_spinner,
        sync_label,
        sync_btn,
        folder_label,
        stats_label,
        selection_box,
        selection_label,
        last_sync_label,
        network_icon,
    };
    bar.apply_network(&gio::NetworkMonitor::default());
    bar
}

fn separator() -> gtk::Separator {
    let sep = gtk::Separator::new(gtk::Orientation::Vertical);
    sep.add_css_class("alcedo-status-sep");
    sep
}

impl StatusBar {
    /// Update the sync spinner and status text.
    pub fn set_sync(&self, raw: Option<&str>, busy: bool, account_email: Option<&str>) {
        self.sync_spinner.set_visible(busy);
        let status = format_sync_status(raw);
        self.sync_label.set_text(&status);
        self.sync_label.set_tooltip_text(Some(&status));
        self.sync_btn
            .set_tooltip_text(Some(&format_sync_activity_tooltip(account_email, raw)));
    }

    /// Update the current-folder label.
    pub fn set_folder(&self, folder: &StatusFolder) {
        let text = format_folder(folder);
        self.folder_label.set_text(&text);
        self.folder_label.set_tooltip_text(Some(&text));
    }

    /// Update message counts for the current view.
    pub fn set_stats(&self, stats: FolderStats) {
        let text = format_stats(stats);
        self.stats_label.set_text(&text);
        self.stats_label.set_tooltip_text(Some(&text));
    }

    /// Update selection summary for the current list selection.
    pub fn set_selection(&self, info: Option<SelectionInfo>) {
        match info.and_then(format_selection_info) {
            Some(text) => {
                self.selection_label.set_text(&text);
                self.selection_box.set_visible(true);
            }
            None => {
                self.selection_label.set_text("");
                self.selection_box.set_visible(false);
            }
        }
    }

    /// Update relative last-sync time.
    pub fn set_last_sync(&self, at: Option<DateTime<Utc>>, now: DateTime<Utc>) {
        let text = match at {
            Some(at) => format_last_sync(at, now),
            None => tr!("Never synced"),
        };
        self.last_sync_label.set_text(&text);
    }

    /// Apply GIO network monitor state.
    pub fn apply_network(&self, monitor: &gio::NetworkMonitor) {
        let (icon, text) = format_network(monitor.is_network_available(), monitor.connectivity());
        self.network_icon.set_icon_name(Some(icon));
        crate::a11y::label_icon_control(&self.network_icon, text);
    }
}

/// Minimum time the sync icon and last-sync caption stay animating.
pub const MIN_SYNC_ANIMATION: Duration = Duration::from_secs(1);

/// True when the worker is busy or the minimum animation window is still open.
pub fn sync_chrome_busy(raw: Option<&str>, anim_hold: bool) -> bool {
    anim_hold || sync_is_busy(raw)
}

/// Icon name and caption for network connectivity (the shared
/// [`NetworkLevel`] rule; the icon names are GNOME's own).
pub fn format_network(
    available: bool,
    connectivity: gio::NetworkConnectivity,
) -> (&'static str, &'static str) {
    let level = NetworkLevel::from_monitor(available, gio_connectivity(connectivity));
    (network_icon_name(level), level.caption())
}

/// GIO's reach, as the shared rule names it (`None`: a value GIO added later).
fn gio_connectivity(connectivity: gio::NetworkConnectivity) -> Option<Connectivity> {
    match connectivity {
        gio::NetworkConnectivity::Local => Some(Connectivity::Local),
        gio::NetworkConnectivity::Limited => Some(Connectivity::Limited),
        gio::NetworkConnectivity::Portal => Some(Connectivity::Portal),
        gio::NetworkConnectivity::Full => Some(Connectivity::Full),
        _ => None,
    }
}

fn network_icon_name(level: NetworkLevel) -> &'static str {
    match level {
        NetworkLevel::Online => "network-transmit-receive-symbolic",
        NetworkLevel::Limited => "network-error-symbolic",
        NetworkLevel::Portal => "network-cellular-acquiring-symbolic",
        NetworkLevel::Local | NetworkLevel::Offline => "network-offline-symbolic",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_gio_state_gets_gnomes_icon_and_caption() {
        use gio::NetworkConnectivity as Gio;
        assert_eq!(
            format_network(true, Gio::Full),
            ("network-transmit-receive-symbolic", "Online")
        );
        assert_eq!(
            format_network(true, Gio::Limited),
            ("network-error-symbolic", "Limited")
        );
        assert_eq!(
            format_network(true, Gio::Portal),
            ("network-cellular-acquiring-symbolic", "Captive portal")
        );
        assert_eq!(
            format_network(true, Gio::Local),
            ("network-offline-symbolic", "Local only")
        );
        assert_eq!(
            format_network(true, Gio::__Unknown(9)),
            ("network-offline-symbolic", "Offline")
        );
        assert_eq!(
            format_network(false, Gio::Full),
            ("network-offline-symbolic", "Offline")
        );
    }

    #[test]
    fn sync_chrome_stays_busy_during_the_animation_hold() {
        assert!(sync_chrome_busy(Some("IDLE"), true));
        assert!(!sync_chrome_busy(Some("IDLE"), false));
        assert!(sync_chrome_busy(Some("Connecting…"), false));
        assert_eq!(MIN_SYNC_ANIMATION.as_secs(), 1);
    }
}
