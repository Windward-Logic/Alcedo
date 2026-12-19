//! The unread count on the dock's icon on Linux: GNOME's Unity
//! `LauncherEntry` `Update` signal (`alcedo-ui/src/notifications.rs`,
//! `update_launcher`), with the desktop's own names (spike S7). Ubuntu's dock
//! and others read it; a shell that does not simply ignores it.
//!
//! The dock ties the signal to a launcher by its `.desktop` file name, so
//! the count shows only once a `email.alcedo.Desktop.desktop` file is installed
//! (Phase 8, or one made by hand) and the window carries the app id
//! (`set_prgname`, 6.2a).
//!
//! The "same as last time, send nothing" half of GNOME's rule lives in the
//! state (`state/desktop/attention.rs`); this file only sends. The request
//! for attention is the window's, so [`UnityBadge`] hands it on to the badge
//! it wraps.
//!
//! **Threads.** The signal goes out on the main thread, where the spike saw
//! it work and where GNOME sends it; the bridge never waits.

use gtk::glib::{self, prelude::ToVariant};
use tauri::AppHandle;

use crate::platform::Badge;
use crate::platform::choose::APP_ID;

const LAUNCHER_INTERFACE: &str = "com.canonical.Unity.LauncherEntry";

/// The signal's object path: the app id with dots turned to underscores.
fn launcher_path() -> String {
    format!(
        "/com/canonical/unity/launcherentry/{}",
        APP_ID.replace('.', "_")
    )
}

/// The launcher names docks match, as GNOME sends both.
fn launcher_uris() -> [String; 2] {
    [
        format!("application://{APP_ID}.desktop"),
        format!("application://{APP_ID}"),
    ]
}

/// The body Unity expects, `(sa{sv})`: the launcher's uri and its
/// properties. (A tuple of two plain variants would wrap the dictionary as
/// `(sv)`, which no dock reads.)
fn update_body(uri: &str, unread: u32, urgent: bool) -> glib::Variant {
    let properties = glib::VariantDict::new(None);
    properties.insert("count", i64::from(unread));
    properties.insert("count-visible", unread > 0);
    properties.insert("urgent", urgent);
    glib::Variant::tuple_from_iter([uri.to_variant(), properties.end()])
}

/// Where the signal goes: the session bus in a real run, a recording fake in
/// the tests (no test may send a signal on the owner's bus).
trait LauncherBus: Send + Sync + 'static {
    /// `Err` carries a short reason, never anything about the mail.
    fn emit_update(&self, path: &str, body: &glib::Variant) -> Result<(), String>;
}

struct SessionBus;

impl LauncherBus for SessionBus {
    fn emit_update(&self, path: &str, body: &glib::Variant) -> Result<(), String> {
        let bus =
            gtk::gio::bus_get_sync(gtk::gio::BusType::Session, None::<&gtk::gio::Cancellable>)
                .map_err(|err| format!("no session bus: {err}"))?;
        bus.emit_signal(None, path, LAUNCHER_INTERFACE, "Update", Some(body))
            .map_err(|err| err.to_string())
    }
}

/// One `Update` per launcher name. A refusal is logged at debug and does not
/// stop the next.
fn announce(bus: &impl LauncherBus, unread: u32, urgent: bool) {
    let path = launcher_path();
    for uri in launcher_uris() {
        if let Err(reason) = bus.emit_update(&path, &update_body(&uri, unread, urgent)) {
            tracing::debug!(%reason, "failed to update the dock's unread count");
        }
    }
}

/// The Linux badge: the dock's count by the Unity signal, and whatever the
/// window system does for attention through `window_side`.
pub struct UnityBadge {
    app: AppHandle,
    window_side: Box<dyn Badge>,
}

impl UnityBadge {
    pub fn new(app: AppHandle, window_side: Box<dyn Badge>) -> Self {
        Self { app, window_side }
    }
}

impl Badge for UnityBadge {
    fn set(&mut self, unread: u32, urgent: bool) {
        let queued = self
            .app
            .run_on_main_thread(move || announce(&SessionBus, unread, urgent));
        if let Err(err) = queued {
            tracing::debug!(%err, "the app is closing");
        }
        self.window_side.set(unread, urgent);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// What a recording bus heard: the path and the body.
    #[derive(Default)]
    struct Recording(Mutex<Vec<(String, glib::Variant)>>);

    impl LauncherBus for Recording {
        fn emit_update(&self, path: &str, body: &glib::Variant) -> Result<(), String> {
            self.0.lock().unwrap().push((path.into(), body.clone()));
            Ok(())
        }
    }

    fn property<T: glib::variant::FromVariant>(body: &glib::Variant, name: &str) -> Option<T> {
        glib::VariantDict::new(Some(&body.child_value(1)))
            .lookup::<T>(name)
            .ok()
            .flatten()
    }

    fn sent(unread: u32, urgent: bool) -> Vec<(String, glib::Variant)> {
        let bus = Recording::default();
        announce(&bus, unread, urgent);
        bus.0.into_inner().unwrap()
    }

    #[test]
    fn the_signal_names_the_desktop_file_and_its_path_as_the_spike_saw_it() {
        let heard = sent(5, true);
        let uris: Vec<String> = heard
            .iter()
            .map(|(_, body)| body.child_value(0).get::<String>().unwrap())
            .collect();
        assert_eq!(
            uris,
            [
                "application://email.alcedo.Desktop.desktop",
                "application://email.alcedo.Desktop"
            ]
        );
        for (path, _) in &heard {
            assert_eq!(
                path,
                "/com/canonical/unity/launcherentry/email_alcedo_Desktop"
            );
        }
    }

    #[test]
    fn the_body_is_a_uri_and_a_dictionary_not_a_wrapped_variant() {
        for (_, body) in sent(5, true) {
            assert_eq!(body.type_().as_str(), "(sa{sv})");
        }
    }

    #[test]
    fn a_count_shows_and_urgency_follows_the_request() {
        let (_, body) = &sent(5, true)[0];
        assert_eq!(property::<i64>(body, "count"), Some(5));
        assert_eq!(property::<bool>(body, "count-visible"), Some(true));
        assert_eq!(property::<bool>(body, "urgent"), Some(true));
    }

    #[test]
    fn zero_hides_the_count() {
        let (_, body) = &sent(0, false)[0];
        assert_eq!(property::<i64>(body, "count"), Some(0));
        assert_eq!(property::<bool>(body, "count-visible"), Some(false));
        assert_eq!(property::<bool>(body, "urgent"), Some(false));
    }

    #[test]
    fn a_refused_signal_does_not_stop_the_next_one() {
        struct Refusing(Mutex<u32>);
        impl LauncherBus for Refusing {
            fn emit_update(&self, _: &str, _: &glib::Variant) -> Result<(), String> {
                *self.0.lock().unwrap() += 1;
                Err("no bus".into())
            }
        }
        let bus = Refusing(Mutex::new(0));
        announce(&bus, 1, false);
        assert_eq!(*bus.0.lock().unwrap(), 2);
    }
}
