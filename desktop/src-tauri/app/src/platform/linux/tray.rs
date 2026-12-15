//! The tray icon on Linux: GNOME's StatusNotifierItem, shared through
//! `alcedo_app::tray` (spike S4). Clicks go to the bridge as platform events,
//! the twin of GNOME's hop to its main loop.
//!
//! **Threads.** ksni's blocking calls run on its own Tokio runtime and panic
//! inside another, and the seam is called from the bridge's Tokio task. So
//! one plain thread, started at the first [`Tray::start`], owns the running
//! item and does the calls in the order the bridge sent them; the bridge
//! never waits on it. The thread ends when the bridge (and with it the
//! sender) goes, taking the item off the bus.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::tray::{TrayEvent, TrayLabels};
use alcedo_app::tray::{AlcedoTray, OnTrayClick, TrayHandle, TrayLook, TrayPixmap};
use tauri::AppHandle;

use crate::platform::choose::APP_ID;
use crate::platform::{PlatformSink, Tray};

/// What the tray thread is asked, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Command {
    Start { labels: TrayLabels, unread: u32 },
    SetUnread(u32),
    Stop,
}

/// What the tray thread drives: the ksni item in a real run, a recording
/// fake in the tests (no test may put a tray on the session bus).
trait TrayDriver: Send + 'static {
    type Running;
    /// `None` when the bus refused it.
    fn start(&mut self, labels: TrayLabels, unread: u32) -> Option<Self::Running>;
    fn set_unread(&mut self, running: &Self::Running, unread: u32);
    fn stop(&mut self, running: Self::Running);
}

/// The tray thread: one command at a time, until the bridge is gone.
fn run_commands<D: TrayDriver>(mut driver: D, commands: Receiver<Command>) {
    let mut running = None;
    for command in commands {
        match command {
            Command::Start { labels, unread } => match &running {
                Some(item) => driver.set_unread(item, unread),
                None => running = driver.start(labels, unread),
            },
            Command::SetUnread(unread) => {
                if let Some(item) = &running {
                    driver.set_unread(item, unread);
                }
            }
            Command::Stop => {
                if let Some(item) = running.take() {
                    driver.stop(item);
                }
            }
        }
    }
    if let Some(item) = running.take() {
        driver.stop(item);
    }
}

/// The tray seam over a thread running a [`TrayDriver`].
struct Threaded<D: TrayDriver> {
    /// Until the thread starts.
    driver: Option<D>,
    commands: Option<Sender<Command>>,
}

impl<D: TrayDriver> Threaded<D> {
    fn new(driver: D) -> Self {
        Self {
            driver: Some(driver),
            commands: None,
        }
    }

    fn send(&mut self, command: Command) {
        if self.commands.is_none()
            && let Some(driver) = self.driver.take()
        {
            self.commands = spawn_thread(driver);
        }
        let Some(commands) = &self.commands else {
            return;
        };
        if commands.send(command).is_err() {
            tracing::warn!("the tray thread ended; no tray icon");
            self.commands = None;
        }
    }
}

fn spawn_thread<D: TrayDriver>(driver: D) -> Option<Sender<Command>> {
    let (commands, received) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("tray".into())
        .spawn(move || run_commands(driver, received));
    match spawned {
        Ok(_) => Some(commands),
        Err(err) => {
            tracing::warn!(%err, "the tray thread could not start; no tray icon");
            None
        }
    }
}

impl<D: TrayDriver> Tray for Threaded<D> {
    fn start(&mut self, labels: &TrayLabels, unread: u32) {
        self.send(Command::Start {
            labels: labels.clone(),
            unread,
        });
    }

    fn set_unread(&mut self, unread: u32) {
        self.send(Command::SetUnread(unread));
    }

    fn stop(&mut self) {
        // Nothing to take away before the first start.
        if self.commands.is_some() {
            self.send(Command::Stop);
        }
    }
}

/// The real driver: the shared ksni item, on the session bus.
struct Ksni {
    look: TrayLook,
    on_click: OnTrayClick,
}

impl TrayDriver for Ksni {
    type Running = TrayHandle;

    fn start(&mut self, labels: TrayLabels, unread: u32) -> Option<TrayHandle> {
        let tray = AlcedoTray::new(self.look.clone(), labels, unread, self.on_click.clone());
        alcedo_app::tray::spawn(tray)
    }

    fn set_unread(&mut self, running: &TrayHandle, unread: u32) {
        running.set_unread(unread);
    }

    fn stop(&mut self, running: TrayHandle) {
        running.stop();
    }
}

/// The real Linux tray. Clicks reach the bridge through `events`.
pub struct KsniTray(Threaded<Ksni>);

impl KsniTray {
    pub fn new(app: &AppHandle, events: PlatformSink) -> Self {
        let look = TrayLook {
            id: APP_ID.into(),
            // The Linux packages install this name into the icon theme
            // (hicolor/256x256 and scalable); a plain `cargo run` has no
            // such icon, so the tray falls back to the pictures below.
            icon_name: APP_ID.into(),
            icon_theme_path: String::new(),
            pixmaps: app
                .default_window_icon()
                .and_then(|icon| pixmap(icon.width(), icon.height(), icon.rgba()))
                .into_iter()
                .collect(),
        };
        let on_click: OnTrayClick = Arc::new(move |click: TrayEvent| {
            tracing::debug!(?click, "tray click");
            events(PlatformEvent::Tray(click));
        });
        Self(Threaded::new(Ksni { look, on_click }))
    }
}

impl Tray for KsniTray {
    fn start(&mut self, labels: &TrayLabels, unread: u32) {
        self.0.start(labels, unread);
    }

    fn set_unread(&mut self, unread: u32) {
        self.0.set_unread(unread);
    }

    fn stop(&mut self) {
        self.0.stop();
    }
}

/// The app's icon as a tray picture: RGBA rows become ARGB32 in network
/// byte order (GNOME's `pixbuf_to_argb`). `None` when the sizes do not fit
/// the bytes.
fn pixmap(width: u32, height: u32, rgba: &[u8]) -> Option<TrayPixmap> {
    let pixels = usize::try_from(u64::from(width) * u64::from(height)).ok()?;
    if rgba.len() != pixels.checked_mul(4)? {
        tracing::debug!(width, height, "the app icon does not match its size");
        return None;
    }
    let argb32 = rgba
        .chunks_exact(4)
        .flat_map(|px| [px[3], px[0], px[1], px[2]])
        .collect();
    Some(TrayPixmap {
        width: i32::try_from(width).ok()?,
        height: i32::try_from(height).ok()?,
        argb32,
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// What the fake driver was asked, sent to the test as it happens.
    #[derive(Debug, PartialEq, Eq)]
    enum Driven {
        Started { unread: u32, item: u32 },
        Unread { unread: u32, item: u32 },
        Stopped { item: u32 },
    }

    struct FakeDriver {
        driven: Sender<Driven>,
        next_item: u32,
    }

    impl TrayDriver for FakeDriver {
        type Running = u32;

        fn start(&mut self, _labels: TrayLabels, unread: u32) -> Option<u32> {
            self.next_item += 1;
            let item = self.next_item;
            self.driven.send(Driven::Started { unread, item }).unwrap();
            Some(item)
        }

        fn set_unread(&mut self, item: &u32, unread: u32) {
            self.driven
                .send(Driven::Unread {
                    unread,
                    item: *item,
                })
                .unwrap();
        }

        fn stop(&mut self, item: u32) {
            self.driven.send(Driven::Stopped { item }).unwrap();
        }
    }

    fn labels() -> TrayLabels {
        TrayLabels {
            show: "Show Alcedo".into(),
            quit: "Quit".into(),
        }
    }

    fn threaded() -> (Threaded<FakeDriver>, Receiver<Driven>) {
        let (driven, heard) = mpsc::channel();
        let tray = Threaded::new(FakeDriver {
            driven,
            next_item: 0,
        });
        (tray, heard)
    }

    fn next(heard: &Receiver<Driven>) -> Driven {
        heard
            .recv_timeout(Duration::from_secs(5))
            .expect("the tray thread answers")
    }

    #[test]
    fn the_tray_thread_does_the_calls_in_order_and_starts_again() {
        let (mut tray, heard) = threaded();
        tray.set_unread(9);
        tray.start(&labels(), 2);
        tray.set_unread(3);
        tray.stop();
        tray.set_unread(4);
        tray.start(&labels(), 5);
        assert_eq!(next(&heard), Driven::Started { unread: 2, item: 1 });
        assert_eq!(next(&heard), Driven::Unread { unread: 3, item: 1 });
        assert_eq!(next(&heard), Driven::Stopped { item: 1 });
        assert_eq!(next(&heard), Driven::Started { unread: 5, item: 2 });
        drop(tray);
        // The bridge is gone: the icon goes with it.
        assert_eq!(next(&heard), Driven::Stopped { item: 2 });
        assert!(heard.recv_timeout(Duration::from_millis(100)).is_err());
    }

    #[test]
    fn nothing_runs_before_the_first_start() {
        let (mut tray, heard) = threaded();
        tray.stop();
        assert!(tray.commands.is_none(), "no thread for a tray never shown");
        drop(tray);
        assert!(heard.recv_timeout(Duration::from_millis(100)).is_err());
    }

    #[test]
    fn a_second_start_only_updates_the_count() {
        let (mut tray, heard) = threaded();
        tray.start(&labels(), 1);
        tray.start(&labels(), 6);
        assert_eq!(next(&heard), Driven::Started { unread: 1, item: 1 });
        assert_eq!(next(&heard), Driven::Unread { unread: 6, item: 1 });
    }

    #[test]
    fn the_app_icon_becomes_argb_in_network_order() {
        let rgba = [10, 20, 30, 255, 1, 2, 3, 0];
        assert_eq!(
            pixmap(2, 1, &rgba),
            Some(TrayPixmap {
                width: 2,
                height: 1,
                argb32: vec![255, 10, 20, 30, 0, 1, 2, 3],
            })
        );
        assert_eq!(pixmap(3, 1, &rgba), None, "sizes that do not fit");
    }
}
