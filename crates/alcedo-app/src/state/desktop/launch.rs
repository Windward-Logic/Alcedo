//! A second launch and `mailto:` (task 6.6): a second start of the app hands
//! its arguments here and quits; on macOS the system hands opened URLs.

use crate::state::{AppState, Outcome};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchEvent {
    /// A second start's command line, unchecked (its first item is the
    /// program). External input: only `mailto:` items may count.
    SecondLaunch { args: Vec<String> },
    /// URLs macOS asked the app to open, unchecked.
    OpenedUrls { urls: Vec<String> },
}

/// What the launch area keeps. Nothing until 6.6.
#[derive(Debug, Default)]
pub(in crate::state) struct Launch;

pub(super) fn on_event(_state: &mut AppState, event: LaunchEvent, _out: &mut Outcome) {
    // Counts only: the text is external input and can hold addresses.
    match event {
        LaunchEvent::SecondLaunch { args } => {
            tracing::debug!(args = args.len(), "a second launch: not built yet (6.6)");
        }
        LaunchEvent::OpenedUrls { urls } => {
            tracing::debug!(urls = urls.len(), "URLs to open: not built yet (6.6)");
        }
    }
}
