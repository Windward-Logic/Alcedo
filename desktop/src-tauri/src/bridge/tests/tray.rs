//! The tray and close to tray through the bridge (task 6.3): its Quit saves
//! what the bridge still holds before the app ends; its clicks and the close
//! button reach the main window's seam.

use alcedo_app::contract::SettingChange;
use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::tray::{TrayEvent, TrayLabels};
use alcedo_app::state::desktop::window_state::MainWindowEvent;

use super::platform::idle_bridge;
use super::*;
use crate::bridge::{Bridge, Request};

fn labels() -> TrayLabels {
    TrayLabels {
        show: "Show Alcedo".into(),
        quit: "Quit".into(),
    }
}

fn tell(bridge: &mut Bridge<FakeHost>, event: PlatformEvent) {
    bridge.on_request(Request::Platform(event));
}

fn close_to_tray(bridge: &mut Bridge<FakeHost>) {
    bridge
        .apply_intent(
            Intent::SetSetting {
                change: SettingChange::CloseToTray(true),
            },
            &fixed_now(),
        )
        .unwrap();
}

#[test]
fn quit_from_the_tray_flushes_settings_first() {
    let recording = Recording::default();
    let mut idle = idle_bridge(&recording);
    close_to_tray(&mut idle.bridge);
    tell(
        &mut idle.bridge,
        PlatformEvent::Window(MainWindowEvent::Resized {
            width: 1111,
            height: 777,
            mode: WindowMode::Normal,
        }),
    );
    tell(&mut idle.bridge, PlatformEvent::Tray(TrayEvent::Quit));

    let recorded = idle.bridge.host.recorded.lock().unwrap();
    let last = recorded.saved.last().expect("settings saved");
    assert_eq!((last.window_width, last.window_height), (1111, 777));
    assert!(last.close_to_tray);
    assert_eq!(recorded.quits, 1);
    // No notification was shown, so none is withdrawn.
    assert_eq!(
        recording.calls(),
        [
            Call::TrayStarted {
                labels: labels(),
                unread: 0
            },
            Call::TrayStopped,
        ]
    );
}

#[test]
fn the_close_button_hides_and_the_tray_brings_the_window_back() {
    let recording = Recording::default();
    let mut idle = idle_bridge(&recording);
    tell(
        &mut idle.bridge,
        PlatformEvent::Window(MainWindowEvent::CloseRequested),
    );
    assert_eq!(recording.calls(), [], "off: the window closes by itself");

    close_to_tray(&mut idle.bridge);
    for event in [
        PlatformEvent::Window(MainWindowEvent::CloseRequested),
        PlatformEvent::Tray(TrayEvent::Activate),
        PlatformEvent::Window(MainWindowEvent::CloseRequested),
        PlatformEvent::Tray(TrayEvent::ShowWindow),
    ] {
        tell(&mut idle.bridge, event);
    }
    assert_eq!(
        recording.calls(),
        [
            Call::TrayStarted {
                labels: labels(),
                unread: 0
            },
            Call::Hidden,
            Call::Presented,
            Call::Hidden,
            Call::Presented,
        ]
    );
    assert_eq!(idle.bridge.host.recorded.lock().unwrap().quits, 0);
}
