//! The desktop's OS areas' seam (6.2a): every OS event reaches its area and,
//! until the area's task builds it, changes nothing; the attachment intent
//! answers "not built yet"; the main window's focus is kept for the
//! notification rule. Tasks 6.3–6.9a grow this file or their own.

use std::path::PathBuf;

use super::*;
use crate::contract::AttachmentAction;
use crate::state::desktop::PlatformEvent;
use crate::state::desktop::attachments_open::AttachmentEvent;
use crate::state::desktop::launch::LaunchEvent;
use crate::state::desktop::network::{NetworkEvent, NetworkLevel};
use crate::state::desktop::notifying::{NotificationAction, NotificationEvent};
use crate::state::desktop::tray::TrayEvent;
use crate::state::desktop::window_state::{MainWindowEvent, is_attended};

fn changes_nothing(out: &Outcome) -> bool {
    out.commands.is_empty() && out.patches.is_empty() && out.effects.is_empty()
}

/// One event of each kind, as the desktop's seams send them.
fn every_event() -> Vec<PlatformEvent> {
    vec![
        PlatformEvent::Tray(TrayEvent::Activate),
        PlatformEvent::Tray(TrayEvent::ShowWindow),
        PlatformEvent::Tray(TrayEvent::Quit),
        PlatformEvent::Notification(NotificationEvent::Action {
            notification: 1,
            action: NotificationAction::Delete,
        }),
        PlatformEvent::Notification(NotificationEvent::Closed { notification: 1 }),
        PlatformEvent::Launch(LaunchEvent::SecondLaunch {
            args: vec!["alcedo-desktop".into(), "mailto:ada@example.com".into()],
        }),
        PlatformEvent::Launch(LaunchEvent::OpenedUrls {
            urls: vec!["mailto:ada@example.com".into()],
        }),
        PlatformEvent::Attachment(AttachmentEvent::SavePathChosen {
            request: 1,
            path: Some(PathBuf::from("/tmp/a.pdf")),
        }),
        PlatformEvent::Attachment(AttachmentEvent::FolderChosen {
            request: 2,
            path: None,
        }),
        PlatformEvent::Network(NetworkEvent::Changed {
            level: NetworkLevel::Offline,
        }),
        PlatformEvent::Window(MainWindowEvent::CloseRequested),
        PlatformEvent::Window(MainWindowEvent::Moved { x: 10, y: 20 }),
        PlatformEvent::Window(MainWindowEvent::Resized {
            width: 900,
            height: 700,
            maximized: true,
        }),
    ]
}

#[test]
fn an_os_event_changes_nothing_before_its_area_is_built() {
    let (_, mut state, _) = inbox_state();
    let settings = state.settings().clone();
    let before = state.snapshot(0, &base());
    for event in every_event() {
        let out = state.platform_event(event.clone(), &base());
        assert!(changes_nothing(&out), "{event:?}: {out:?}");
    }
    assert_eq!(state.snapshot(0, &base()), before);
    assert_eq!(state.settings(), &settings, "nothing saved");
}

#[test]
fn opening_or_saving_an_attachment_is_not_built_yet() {
    let (_, mut state, _) = inbox_state();
    let open = state.open_id().unwrap();
    for action in [
        AttachmentAction::Open {
            message: open,
            sha256: "ab".into(),
        },
        AttachmentAction::Save {
            message: open,
            sha256: "ab".into(),
        },
        AttachmentAction::SaveAll { message: open },
    ] {
        assert!(matches!(
            state.apply_intent(Intent::Attachment { action }, &base()),
            Err(IntentError::NotYet { .. })
        ));
    }
}

#[test]
fn the_main_window_counts_as_attended_while_it_has_the_keyboard() {
    let (_, mut state, _) = inbox_state();
    assert!(!is_attended(&state), "not before the window says so");
    let focus = |focused| PlatformEvent::Window(MainWindowEvent::Focused { focused });
    let out = state.platform_event(focus(true), &base());
    assert!(changes_nothing(&out));
    assert!(is_attended(&state));
    state.platform_event(focus(false), &base());
    assert!(!is_attended(&state));
}

#[test]
fn the_status_bar_has_no_network_icon_until_the_monitor_is_built() {
    let (_, state, _) = inbox_state();
    assert_eq!(state.snapshot(0, &base()).status.network, None);
}
