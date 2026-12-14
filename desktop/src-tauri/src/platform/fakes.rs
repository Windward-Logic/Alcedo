//! Recording fakes of every seam: what the tests use, and, where
//! [`super::choose`] says so, an e2e run. They touch nothing outside this
//! process and keep every call, across seams, in the order it came.
//!
//! **Ownership.** The log is shared by the fakes (the bridge task's) and
//! whoever reads it (a test); each call holds its lock for one push.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use alcedo_app::contract::ThemeName;
use alcedo_app::state::desktop::network::NetworkLevel;
use alcedo_app::state::desktop::notifying::NotificationRequest;
use alcedo_app::state::desktop::tray::TrayLabels;

use super::{
    Badge, Clipboard, FileOpener, MainWindow, NetworkMonitor, Notifier, NotifierCapabilities,
    PathChosen, Platform, SaveDialog, SavePurpose, Tray,
};

/// One call a fake heard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    TrayStarted {
        labels: TrayLabels,
        unread: u32,
    },
    TrayUnread {
        unread: u32,
    },
    TrayStopped,
    Notified(NotificationRequest),
    Withdrawn {
        notification: u32,
    },
    WithdrewAll,
    Opened(PathBuf),
    AskedForFile {
        purpose: SavePurpose,
        suggested_name: String,
    },
    AskedForFolder,
    Copied(String),
    Badge {
        unread: u32,
        urgent: bool,
    },
    Presented,
    Rebuilt,
    Hidden,
    FrameTheme(Option<ThemeName>),
}

/// The shared, ordered log of every fake made from it.
#[derive(Clone, Default)]
pub struct Recording {
    calls: Arc<Mutex<Vec<Call>>>,
}

impl Recording {
    /// Every seam, recording into this log.
    #[allow(dead_code, reason = "the tests use it; e2e runs from 6.2b")]
    pub fn platform(&self) -> Platform {
        let fake = || Box::new(Fake(self.clone()));
        Platform {
            tray: fake(),
            notifier: fake(),
            opener: fake(),
            save_dialog: fake(),
            clipboard: fake(),
            badge: fake(),
            network: fake(),
            main_window: fake(),
        }
    }

    /// One recording seam, for a run that takes only some fakes.
    pub fn seam(&self) -> Box<Fake> {
        Box::new(Fake(self.clone()))
    }

    /// The calls so far, oldest first.
    #[allow(dead_code, reason = "the tests read it; e2e logs from 6.2b")]
    pub fn calls(&self) -> Vec<Call> {
        self.lock().clone()
    }

    fn push(&self, call: Call) {
        self.lock().push(call);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Call>> {
        // A panic under the lock leaves a whole log behind.
        self.calls.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A fake of every seam. Dialogs answer "closed" at once; it never has the
/// keyboard and knows no network state.
pub struct Fake(Recording);

impl Tray for Fake {
    fn start(&mut self, labels: &TrayLabels, unread: u32) {
        self.0.push(Call::TrayStarted {
            labels: labels.clone(),
            unread,
        });
    }
    fn set_unread(&mut self, unread: u32) {
        self.0.push(Call::TrayUnread { unread });
    }
    fn stop(&mut self) {
        self.0.push(Call::TrayStopped);
    }
}

impl Notifier for Fake {
    fn show(&mut self, notification: &NotificationRequest) {
        self.0.push(Call::Notified(notification.clone()));
    }
    fn withdraw(&mut self, notification: u32) {
        self.0.push(Call::Withdrawn { notification });
    }
    fn withdraw_all(&mut self) {
        self.0.push(Call::WithdrewAll);
    }
    fn capabilities(&self) -> NotifierCapabilities {
        NotifierCapabilities {
            shows_buttons: true,
            shows_body: true,
        }
    }
}

impl FileOpener for Fake {
    fn open(&mut self, path: &Path) {
        self.0.push(Call::Opened(path.to_path_buf()));
    }
}

impl SaveDialog for Fake {
    fn choose_file(&mut self, purpose: SavePurpose, suggested_name: &str, done: PathChosen) {
        self.0.push(Call::AskedForFile {
            purpose,
            suggested_name: suggested_name.to_owned(),
        });
        done(None);
    }
    fn choose_folder(&mut self, done: PathChosen) {
        self.0.push(Call::AskedForFolder);
        done(None);
    }
}

impl Clipboard for Fake {
    fn copy_text(&mut self, text: &str) {
        self.0.push(Call::Copied(text.to_owned()));
    }
}

impl Badge for Fake {
    fn set(&mut self, unread: u32, urgent: bool) {
        self.0.push(Call::Badge { unread, urgent });
    }
}

impl NetworkMonitor for Fake {
    fn current(&self) -> Option<NetworkLevel> {
        None
    }
}

/// A network monitor that knows one state from the start and never hears a
/// change (as an e2e run's `ALCEDO_E2E_NETWORK`).
#[cfg(test)]
pub struct KnownNetwork(pub NetworkLevel);

#[cfg(test)]
impl NetworkMonitor for KnownNetwork {
    fn current(&self) -> Option<NetworkLevel> {
        Some(self.0)
    }
}

impl MainWindow for Fake {
    fn present(&mut self) {
        self.0.push(Call::Presented);
    }
    fn hide(&mut self) {
        self.0.push(Call::Hidden);
    }
    fn rebuild(&mut self) {
        self.0.push(Call::Rebuilt);
    }
    fn set_frame_theme(&mut self, theme: Option<ThemeName>) {
        self.0.push(Call::FrameTheme(theme));
    }
    fn is_attended(&self) -> bool {
        false
    }
}
