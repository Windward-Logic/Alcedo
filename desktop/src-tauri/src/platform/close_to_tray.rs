//! Close to tray's half that cannot wait for the state: whether the main
//! window's close button stops the close. GNOME sets GTK's `hide-on-close`
//! together with starting or stopping the tray (`apply_close_to_tray`); here
//! [`WithHideOnClose`] does the same around any tray back end, and the close
//! handler (`main_window_events.rs`) reads [`HidesOnClose`] on the main
//! thread, where the close must be stopped at once. The state then answers
//! the close with "hide" (`state/desktop/tray.rs`).
//!
//! **Ownership.** The flag is written by the bridge task (through the tray
//! seam) and read by the main thread; it is a single bool, so a relaxed
//! atomic is enough. The two can disagree for the moment between a setting
//! change and its tray call: a close in that moment is stopped but not
//! answered, and the next click closes.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use alcedo_app::state::desktop::tray::TrayLabels;

use super::Tray;

/// Whether closing the main window hides it; off until the tray starts.
#[derive(Clone, Debug, Default)]
pub struct HidesOnClose(Arc<AtomicBool>);

impl HidesOnClose {
    pub fn is_on(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    fn set(&self, on: bool) {
        self.0.store(on, Ordering::Relaxed);
    }
}

/// A tray back end whose start and stop also switch [`HidesOnClose`], as
/// GNOME does: with or without a tray watcher, the window hides.
pub struct WithHideOnClose {
    tray: Box<dyn Tray>,
    hides_on_close: HidesOnClose,
}

impl WithHideOnClose {
    pub fn new(tray: Box<dyn Tray>, hides_on_close: HidesOnClose) -> Self {
        Self {
            tray,
            hides_on_close,
        }
    }
}

impl Tray for WithHideOnClose {
    fn start(&mut self, labels: &TrayLabels, unread: u32) {
        self.hides_on_close.set(true);
        self.tray.start(labels, unread);
    }

    fn set_unread(&mut self, unread: u32) {
        self.tray.set_unread(unread);
    }

    fn stop(&mut self) {
        self.hides_on_close.set(false);
        self.tray.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::fakes::{Call, Recording};

    #[test]
    fn the_close_button_hides_exactly_while_the_tray_is_on() {
        let recording = Recording::default();
        let flag = HidesOnClose::default();
        let mut tray = WithHideOnClose::new(recording.seam(), flag.clone());
        let labels = TrayLabels {
            show: "Show Alcedo".into(),
            quit: "Quit".into(),
        };
        assert!(!flag.is_on(), "off before the tray starts");

        tray.start(&labels, 2);
        assert!(flag.is_on());
        tray.set_unread(5);
        assert!(flag.is_on());
        tray.stop();
        assert!(!flag.is_on());

        assert_eq!(
            recording.calls(),
            [
                Call::TrayStarted { labels, unread: 2 },
                Call::TrayUnread { unread: 5 },
                Call::TrayStopped,
            ],
            "the tray itself hears every call"
        );
    }
}
