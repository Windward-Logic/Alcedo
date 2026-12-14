//! The main window built again (carried item 21, decision 14). With "Close
//! to tray" off, closing the main window leaves pop-outs and message windows
//! running; "Manage snippets…", a notification click, a second launch or the
//! tray's Show then need the main window back. It is built with the label
//! `main`, at the size and place it had when it closed.
//!
//! This keeps what a rebuild needs: the origins and spell-check language the
//! first one was built with, and a second [`WindowTracker`] fed the same
//! moves and resizes as the bridge's, which (as the first does) keeps the
//! normal size, place and maximised state, and not those of a maximised or
//! minimised frame.

use std::sync::{Mutex, MutexGuard, PoisonError};

use alcedo_app::state::desktop::window_state::MainWindowEvent;
use alcedo_app::window_state::{Placing, SavedWindow, WindowChanges, WindowTracker};

use crate::webview_policy::TrustedOrigins;

pub struct MainWindowRebuild {
    pub trusted: TrustedOrigins,
    pub spell_language: String,
    /// Written by the main window's event closure and read by the rebuild,
    /// both on the main thread; the lock is held only to copy a few numbers.
    last: Mutex<Last>,
}

struct Last {
    saved: SavedWindow,
    tracker: WindowTracker,
}

/// `saved` with what the window did since.
fn applied(saved: SavedWindow, changes: WindowChanges) -> SavedWindow {
    let (width, height) = changes.size.unwrap_or((saved.width, saved.height));
    SavedWindow {
        width,
        height,
        maximized: changes.maximized.unwrap_or(saved.maximized),
        position: changes.position.or(saved.position),
    }
}

impl MainWindowRebuild {
    pub fn new(
        trusted: TrustedOrigins,
        spell_language: String,
        saved: SavedWindow,
        placing: Placing,
    ) -> Self {
        Self {
            trusted,
            spell_language,
            last: Mutex::new(Last {
                saved,
                tracker: WindowTracker::new(placing),
            }),
        }
    }

    fn last(&self) -> MutexGuard<'_, Last> {
        // A panic under the lock leaves only numbers behind.
        self.last.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A built window starts the tracker over, in the window system it found.
    pub fn opened(&self, placing: Placing) {
        let mut last = self.last();
        last.saved = applied(last.saved, last.tracker.take());
        last.tracker = WindowTracker::new(placing);
    }

    /// Follow the window's moves and resizes, as the bridge's tracker does.
    pub fn follow(&self, event: &MainWindowEvent) {
        match *event {
            MainWindowEvent::Resized {
                width,
                height,
                mode,
            } => self.last().tracker.resized(width, height, mode),
            MainWindowEvent::Moved { x, y, mode } => self.last().tracker.moved(x, y, mode),
            _ => {}
        }
    }

    /// Where the window was when it closed.
    pub fn saved_now(&self) -> SavedWindow {
        let mut last = self.last();
        last.saved = applied(last.saved, last.tracker.take());
        last.saved
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcedo_app::window_state::WindowMode;

    fn saved() -> SavedWindow {
        SavedWindow {
            width: 1000,
            height: 700,
            maximized: false,
            position: Some((10, 20)),
        }
    }

    fn rebuild() -> MainWindowRebuild {
        MainWindowRebuild::new(
            TrustedOrigins::new(crate::webview_policy::app_origin(), None, false),
            "en_US".into(),
            saved(),
            Placing::ByApp,
        )
    }

    #[test]
    fn the_window_comes_back_where_and_as_big_as_it_closed() {
        let rebuild = rebuild();
        rebuild.follow(&MainWindowEvent::Resized {
            width: 1200,
            height: 800,
            mode: WindowMode::Normal,
        });
        rebuild.follow(&MainWindowEvent::Moved {
            x: 50,
            y: 60,
            mode: WindowMode::Normal,
        });
        let back = rebuild.saved_now();
        assert_eq!((back.width, back.height), (1200, 800));
        assert_eq!(back.position, Some((50, 60)));
        assert!(!back.maximized);
        // Asked again with nothing new: the same answer, not the start-up one.
        assert_eq!(rebuild.saved_now(), back);
    }

    #[test]
    fn a_maximised_close_keeps_the_normal_size_and_remembers_maximised() {
        let rebuild = rebuild();
        rebuild.follow(&MainWindowEvent::Resized {
            width: 1920,
            height: 1080,
            mode: WindowMode::Maximized,
        });
        let back = rebuild.saved_now();
        assert_eq!((back.width, back.height), (1000, 700));
        assert!(back.maximized);
    }
}
