//! GNOME's StatusNotifierItem tray (ksni), shared with the desktop app.
//!
//! **Threads.** ksni calls the [`AlcedoTray`] methods on its own thread, so
//! a click only calls [`OnTrayClick`]; the caller hops to wherever it acts
//! (GNOME: the GTK main loop; the desktop: its bridge). [`spawn`],
//! [`TrayHandle::set_unread`] and [`TrayHandle::stop`] block on ksni's own
//! runtime: call them from a plain thread (GNOME's main thread, the
//! desktop's tray thread), never from inside a Tokio runtime.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ksni::blocking::TrayMethods as _;
use ksni::menu::StandardItem;
use ksni::{OfflineReason, Tray};

use super::{TrayEvent, TrayLabels, overlay_icon_name, title};

/// Where the tray's clicks go; called on ksni's thread.
pub type OnTrayClick = Arc<dyn Fn(TrayEvent) + Send + Sync>;

/// One picture of the icon: ARGB32, network byte order, row by row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayPixmap {
    pub width: i32,
    pub height: i32,
    pub argb32: Vec<u8>,
}

/// How the app's tray icon looks, from the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayLook {
    /// The item's id (the app's id).
    pub id: String,
    /// The icon's theme name, tried before the pictures.
    pub icon_name: String,
    /// An extra folder to look the name up in; empty for none.
    pub icon_theme_path: String,
    pub pixmaps: Vec<TrayPixmap>,
}

/// The tray item: its look, its menu's words, the unread count, and where
/// clicks go.
pub struct AlcedoTray {
    look: TrayLook,
    labels: TrayLabels,
    unread: u32,
    on_click: OnTrayClick,
    has_warned_watcher_offline: AtomicBool,
}

impl AlcedoTray {
    pub fn new(look: TrayLook, labels: TrayLabels, unread: u32, on_click: OnTrayClick) -> Self {
        Self {
            look,
            labels,
            unread,
            on_click,
            has_warned_watcher_offline: AtomicBool::new(false),
        }
    }

    fn menu_item(label: &str, event: TrayEvent) -> ksni::MenuItem<Self> {
        StandardItem {
            label: label.to_owned(),
            activate: Box::new(move |tray: &mut Self| (tray.on_click)(event)),
            ..Default::default()
        }
        .into()
    }
}

impl Tray for AlcedoTray {
    fn id(&self) -> String {
        self.look.id.clone()
    }

    fn title(&self) -> String {
        title(self.unread)
    }

    fn icon_name(&self) -> String {
        self.look.icon_name.clone()
    }

    fn icon_theme_path(&self) -> String {
        self.look.icon_theme_path.clone()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.look
            .pixmaps
            .iter()
            .map(|pixmap| ksni::Icon {
                width: pixmap.width,
                height: pixmap.height,
                data: pixmap.argb32.clone(),
            })
            .collect()
    }

    fn overlay_icon_name(&self) -> String {
        overlay_icon_name(self.unread).into()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        (self.on_click)(TrayEvent::Activate);
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        vec![
            Self::menu_item(&self.labels.show, TrayEvent::ShowWindow),
            Self::menu_item(&self.labels.quit, TrayEvent::Quit),
        ]
    }

    fn watcher_offline(&self, reason: OfflineReason) -> bool {
        if !self
            .has_warned_watcher_offline
            .swap(true, Ordering::Relaxed)
        {
            tracing::info!(
                ?reason,
                "StatusNotifier watcher unavailable; tray icon may not appear"
            );
        }
        true
    }
}

/// A running tray item.
pub struct TrayHandle(ksni::blocking::Handle<AlcedoTray>);

impl TrayHandle {
    pub fn set_unread(&self, unread: u32) {
        self.0.update(|tray| tray.unread = unread);
    }

    /// Take the item off the bus; returns once it is gone.
    pub fn stop(self) {
        self.0.shutdown().wait();
    }
}

/// Put `tray` on the session bus, as GNOME always has: it waits for a
/// watcher that is not there yet (GNOME without the AppIndicator extension),
/// and in a Flatpak it owns no bus name of its own. `None` when the bus
/// refused it (logged).
pub fn spawn(tray: AlcedoTray) -> Option<TrayHandle> {
    let disable_dbus_name = std::env::var("FLATPAK_ID").is_ok();
    match tray
        .assume_sni_available(true)
        .disable_dbus_name(disable_dbus_name)
        .spawn()
    {
        Ok(handle) => Some(TrayHandle(handle)),
        Err(error) => {
            tracing::warn!(%error, "failed to start system tray");
            None
        }
    }
}

/// The item's methods called as ksni would, without putting it on any bus.
#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    fn look() -> TrayLook {
        TrayLook {
            id: "dev.alcedo.Test".into(),
            icon_name: "dev.alcedo.Test".into(),
            icon_theme_path: "/icons".into(),
            pixmaps: vec![TrayPixmap {
                width: 1,
                height: 1,
                argb32: vec![255, 1, 2, 3],
            }],
        }
    }

    fn labels() -> TrayLabels {
        TrayLabels {
            show: "Show it".into(),
            quit: "Leave".into(),
        }
    }

    /// A tray that records its clicks.
    fn recording_tray(unread: u32) -> (AlcedoTray, Arc<Mutex<Vec<TrayEvent>>>) {
        let clicks = Arc::new(Mutex::new(Vec::new()));
        let heard = clicks.clone();
        let on_click: OnTrayClick = Arc::new(move |event| heard.lock().unwrap().push(event));
        (AlcedoTray::new(look(), labels(), unread, on_click), clicks)
    }

    fn label_of(item: &ksni::MenuItem<AlcedoTray>) -> &str {
        match item {
            ksni::MenuItem::Standard(item) => &item.label,
            _ => panic!("only plain items"),
        }
    }

    #[test]
    fn the_item_shows_the_apps_look_and_the_unread_count() {
        let (mut tray, _) = recording_tray(0);
        assert_eq!(tray.id(), "dev.alcedo.Test");
        assert_eq!(tray.icon_name(), "dev.alcedo.Test");
        assert_eq!(tray.icon_theme_path(), "/icons");
        let pixmaps = tray.icon_pixmap();
        assert_eq!(
            (pixmaps[0].width, pixmaps[0].height, pixmaps[0].data.clone()),
            (1, 1, vec![255, 1, 2, 3])
        );
        assert_eq!(
            (tray.title(), tray.overlay_icon_name()),
            ("Alcedo".into(), String::new())
        );
        tray.unread = 4;
        assert_eq!(tray.title(), "Alcedo (4 unread)");
        assert_eq!(tray.overlay_icon_name(), "mail-unread-symbolic");
    }

    #[test]
    fn each_click_reports_what_was_clicked() {
        let (mut tray, clicks) = recording_tray(2);
        tray.activate(10, 20);
        let menu = tray.menu();
        assert_eq!(
            menu.iter().map(label_of).collect::<Vec<_>>(),
            ["Show it", "Leave"]
        );
        for item in &menu {
            if let ksni::MenuItem::Standard(item) = item {
                (item.activate)(&mut tray);
            }
        }
        assert_eq!(
            *clicks.lock().unwrap(),
            [TrayEvent::Activate, TrayEvent::ShowWindow, TrayEvent::Quit]
        );
    }

    #[test]
    fn a_missing_watcher_keeps_the_item_waiting() {
        let (tray, _) = recording_tray(0);
        // GNOME without the AppIndicator extension: keep waiting, say so once.
        assert!(tray.watcher_offline(OfflineReason::No));
        assert!(tray.watcher_offline(OfflineReason::No));
        assert!(tray.has_warned_watcher_offline.load(Ordering::Relaxed));
    }
}
