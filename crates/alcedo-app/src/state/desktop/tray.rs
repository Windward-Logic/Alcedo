//! The tray icon (task 6.3). As GNOME: it exists exactly while "Close to
//! tray" is on, its title carries the unread count, and its menu has "Show
//! Alcedo" and "Quit"; a left click shows the main window.

use crate::state::{AppState, Outcome};

/// A click on the tray icon or its menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayEvent {
    /// A left click on the icon.
    Activate,
    /// "Show Alcedo".
    ShowWindow,
    Quit,
}

/// The words the tray shows, in the user's language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayLabels {
    pub show: String,
    pub quit: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayCall {
    /// Show the icon with this many unread.
    Start {
        labels: TrayLabels,
        unread: u32,
    },
    SetUnread {
        unread: u32,
    },
    /// Take the icon away.
    Stop,
}

/// What the tray area keeps. Nothing until 6.3.
#[derive(Debug, Default)]
pub(in crate::state) struct TrayArea;

pub(super) fn on_event(_state: &mut AppState, event: TrayEvent, _out: &mut Outcome) {
    tracing::debug!(?event, "tray click: not built yet (6.3)");
}

pub(super) fn refresh(_state: &mut AppState, _out: &mut Outcome) {}
