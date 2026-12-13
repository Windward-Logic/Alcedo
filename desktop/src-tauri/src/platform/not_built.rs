//! The real back end of a seam whose task has not built it yet: it does
//! nothing, and says so once, at debug.

use std::path::Path;

use alcedo_app::state::desktop::network::NetworkLevel;
use alcedo_app::state::desktop::notifying::NotificationRequest;
use alcedo_app::state::desktop::tray::TrayLabels;

use super::{Badge, FileOpener, NetworkMonitor, Notifier, NotifierCapabilities, Tray};

pub struct NotBuilt {
    /// The surface, and the task that builds it.
    what: &'static str,
    task: &'static str,
    has_said_so: bool,
}

impl NotBuilt {
    pub fn new(what: &'static str, task: &'static str) -> Self {
        Self {
            what,
            task,
            has_said_so: false,
        }
    }

    fn say_once(&mut self) {
        if !self.has_said_so {
            self.has_said_so = true;
            tracing::debug!(what = self.what, task = self.task, "not built yet");
        }
    }
}

impl Tray for NotBuilt {
    fn start(&mut self, _labels: &TrayLabels, _unread: u32) {
        self.say_once();
    }
    fn set_unread(&mut self, _unread: u32) {
        self.say_once();
    }
    fn stop(&mut self) {
        self.say_once();
    }
}

impl Notifier for NotBuilt {
    fn show(&mut self, _notification: &NotificationRequest) {
        self.say_once();
    }
    fn withdraw(&mut self, _notification: u32) {
        self.say_once();
    }
    fn withdraw_all(&mut self) {
        self.say_once();
    }
    fn capabilities(&self) -> NotifierCapabilities {
        NotifierCapabilities::default()
    }
}

impl FileOpener for NotBuilt {
    fn open(&mut self, _path: &Path) {
        self.say_once();
    }
}

impl Badge for NotBuilt {
    fn set(&mut self, _unread: u32, _urgent: bool) {
        self.say_once();
    }
}

impl NetworkMonitor for NotBuilt {
    fn current(&self) -> Option<NetworkLevel> {
        None
    }
}
