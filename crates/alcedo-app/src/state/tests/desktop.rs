//! The desktop's OS areas' seam (6.2a): every OS event reaches its area and,
//! until the area's task builds it, changes nothing (the attachment area's
//! own desktop steps never change the state); the main window's focus is
//! kept for the notification rule. Tasks 6.3–6.9a grow this file or their
//! own.

use std::path::PathBuf;

use super::*;
use crate::state::desktop::PlatformEvent;
use crate::state::desktop::attachments_open::{AttachmentEvent, DesktopFileEvent};
use crate::state::desktop::notifying::{NotificationAction, NotificationEvent};
use crate::state::desktop::window_state::{MainWindowEvent, is_attended};
use crate::window_state::{Placing, WindowMode};

fn changes_nothing(out: &Outcome) -> bool {
    out.commands.is_empty() && out.patches.is_empty() && out.effects.is_empty()
}

/// One event of each kind, as the desktop's seams send them.
fn every_event() -> Vec<PlatformEvent> {
    vec![
        PlatformEvent::Notification(NotificationEvent::Action {
            notification: 1,
            action: NotificationAction::Delete,
        }),
        PlatformEvent::Notification(NotificationEvent::Closed { notification: 1 }),
        PlatformEvent::Attachment(AttachmentEvent::Desktop(DesktopFileEvent::SavePathChosen {
            request: 1,
            path: Some(PathBuf::from("/tmp/a.pdf")),
        })),
        PlatformEvent::Attachment(AttachmentEvent::Desktop(DesktopFileEvent::FolderChosen {
            request: 2,
            path: None,
        })),
        PlatformEvent::Attachment(AttachmentEvent::Desktop(DesktopFileEvent::Copied {
            path: PathBuf::from("/tmp/opened-attachments/abcd1234_a.pdf"),
        })),
        PlatformEvent::Window(MainWindowEvent::CloseRequested),
        PlatformEvent::Window(MainWindowEvent::Opened {
            placing: Placing::ByApp,
            window_is_dark: false,
        }),
        PlatformEvent::Window(MainWindowEvent::Moved {
            x: 10,
            y: 20,
            mode: WindowMode::Normal,
        }),
        PlatformEvent::Window(MainWindowEvent::Resized {
            width: 900,
            height: 700,
            mode: WindowMode::Maximized,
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
fn the_main_window_is_remembered_maximised_with_its_normal_size_and_place() {
    let (_, mut state, _) = inbox_state();
    let normal = (
        state.settings().window_width,
        state.settings().window_height,
    );
    let out = state.remember_window(crate::window_state::WindowChanges {
        size: None,
        maximized: Some(true),
        position: Some((200, 100)),
    });
    let [Effect::SaveSettings { settings }] = &out.effects[..] else {
        panic!("one save: {out:?}");
    };
    assert!(settings.window_maximized);
    assert_eq!((settings.window_width, settings.window_height), normal);
    assert_eq!(
        (settings.window_x, settings.window_y),
        (Some(200), Some(100))
    );
    assert!(
        out.patches.is_empty(),
        "no window is told: only the file needs it"
    );
}

#[test]
fn a_remembered_place_far_off_is_kept_within_the_settings_range() {
    let (_, mut state, _) = inbox_state();
    let out = state.remember_window(crate::window_state::WindowChanges {
        position: Some((-5_000_000, 240)),
        ..Default::default()
    });
    let [Effect::SaveSettings { settings }] = &out.effects[..] else {
        panic!("one save: {out:?}");
    };
    assert_eq!(settings.window_x, Some(-100_000));
    assert_eq!(settings.window_y, Some(240));
}
