//! The single-instance step (6.6). The plugin owns the run's name on the
//! session bus from `tauri::Builder::build()` on, long before the store and
//! the bridge exist, so a second start can hand over its command line in
//! that gap; macOS can hand over URLs before the app's setup too. The
//! [`LaunchInbox`] keeps every launch (this start's own command line first)
//! until the bridge runs, then hands them over in order; later ones go
//! straight through. What a launch may ask for is the state's rule
//! (`alcedo_app::launch_args`); nothing here reads the arguments.

use std::ffi::OsString;
use std::sync::{Mutex, MutexGuard, PoisonError};

use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::launch::LaunchEvent;

use crate::bridge::BridgeHandle;

/// At most this many launches wait for the bridge; more are dropped (each
/// is a click in another program, so a flood is not a person).
const MAX_WAITING: usize = 16;

/// Where launches go once the app runs.
pub(crate) trait LaunchSink {
    fn deliver(&self, event: LaunchEvent);
}

impl LaunchSink for BridgeHandle {
    fn deliver(&self, event: LaunchEvent) {
        self.platform(PlatformEvent::Launch(event));
    }
}

/// Launches before the bridge, then the way to it. Kept in Tauri's state,
/// reached from the plugin's thread and the main thread; the lock is held
/// only to queue a launch or hand one to the bridge (a channel send, no I/O),
/// so none is lost or reordered between the two.
pub(crate) struct LaunchInbox<S = BridgeHandle> {
    slot: Mutex<Slot<S>>,
}

enum Slot<S> {
    Waiting(Vec<LaunchEvent>),
    Open(S),
}

impl<S: LaunchSink> LaunchInbox<S> {
    /// `first` is this start's own launch; it goes first.
    pub(crate) fn new(first: LaunchEvent) -> Self {
        Self {
            slot: Mutex::new(Slot::Waiting(vec![first])),
        }
    }

    pub(crate) fn deliver(&self, event: LaunchEvent) {
        match &mut *self.lock() {
            Slot::Open(sink) => sink.deliver(event),
            Slot::Waiting(waiting) if waiting.len() < MAX_WAITING => waiting.push(event),
            Slot::Waiting(_) => tracing::debug!("too many launches before start-up; one dropped"),
        }
    }

    /// The app runs: what waited goes to `sink`, in order, and so does every
    /// later launch.
    pub(crate) fn open(&self, sink: S) {
        let mut slot = self.lock();
        if let Slot::Waiting(waiting) = &mut *slot {
            for event in waiting.drain(..) {
                sink.deliver(event);
            }
        }
        *slot = Slot::Open(sink);
    }

    /// A panic elsewhere while holding the lock leaves a queue or a handle,
    /// both still sound.
    fn lock(&self) -> MutexGuard<'_, Slot<S>> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// This start's command line. An item that is not UTF-8 becomes empty, so
/// it keeps its place (the first is the program) and is never a link.
pub(crate) fn command_line(args: impl IntoIterator<Item = OsString>) -> Vec<String> {
    args.into_iter()
        .map(|arg| arg.into_string().unwrap_or_default())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[derive(Clone, Default)]
    struct Recorded(Arc<Mutex<Vec<LaunchEvent>>>);

    impl LaunchSink for Recorded {
        fn deliver(&self, event: LaunchEvent) {
            self.0.lock().unwrap().push(event);
        }
    }

    impl Recorded {
        fn seen(&self) -> Vec<LaunchEvent> {
            self.0.lock().unwrap().clone()
        }
    }

    fn started() -> LaunchEvent {
        LaunchEvent::Started {
            args: vec!["alcedo-desktop".into()],
        }
    }

    fn second(link: &str) -> LaunchEvent {
        LaunchEvent::SecondLaunch {
            args: vec!["alcedo-desktop".into(), link.into()],
        }
    }

    #[test]
    fn launches_before_start_up_wait_and_then_go_in_order() {
        let inbox = LaunchInbox::new(started());
        inbox.deliver(second("mailto:ada@example.com"));
        inbox.deliver(LaunchEvent::OpenedUrls {
            urls: vec!["mailto:bo@example.com".into()],
        });
        let sink = Recorded::default();
        assert!(sink.seen().is_empty());

        inbox.open(sink.clone());
        assert_eq!(
            sink.seen(),
            [
                started(),
                second("mailto:ada@example.com"),
                LaunchEvent::OpenedUrls {
                    urls: vec!["mailto:bo@example.com".into()]
                },
            ]
        );
    }

    #[test]
    fn a_launch_once_the_app_runs_goes_straight_through() {
        let inbox = LaunchInbox::new(started());
        let sink = Recorded::default();
        inbox.open(sink.clone());
        inbox.deliver(second("mailto:ada@example.com"));
        assert_eq!(sink.seen(), [started(), second("mailto:ada@example.com")]);
    }

    #[test]
    fn a_flood_of_launches_before_start_up_is_cut_short() {
        let inbox = LaunchInbox::new(started());
        for _ in 0..100 {
            inbox.deliver(second("mailto:ada@example.com"));
        }
        let sink = Recorded::default();
        inbox.open(sink.clone());
        assert_eq!(sink.seen().len(), MAX_WAITING);
        assert_eq!(sink.seen()[0], started());
    }

    #[test]
    fn launches_from_another_thread_during_start_up_are_all_kept() {
        let inbox = Arc::new(LaunchInbox::new(started()));
        let sink = Recorded::default();
        let sender = {
            let inbox = inbox.clone();
            std::thread::spawn(move || {
                for _ in 0..10 {
                    inbox.deliver(second("mailto:ada@example.com"));
                }
            })
        };
        inbox.open(sink.clone());
        sender.join().unwrap();
        assert_eq!(sink.seen().len(), 11, "none lost between queue and bridge");
        assert_eq!(sink.seen()[0], started());
    }

    #[cfg(unix)]
    #[test]
    fn an_argument_that_is_not_text_keeps_its_place_and_is_no_link() {
        use std::os::unix::ffi::OsStringExt;
        let args = command_line([
            OsString::from("alcedo-desktop"),
            OsString::from_vec(b"mailto:ada@\xffexample.com".to_vec()),
            OsString::from("mailto:bo@example.com"),
        ]);
        assert_eq!(args, ["alcedo-desktop", "", "mailto:bo@example.com"]);
    }
}
