//! The main window's size, place and maximised state through the bridge
//! (task 6.9a): its moves and resizes wait in the bridge and are written once,
//! when it flushes (at exit).

use alcedo_app::contract::SettingsDto;
use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::window_state::Placing;
use tokio::sync::oneshot;

use super::platform::idle_bridge;
use super::*;
use crate::bridge::{Bridge, Request};

fn tell(bridge: &mut Bridge<FakeHost>, event: MainWindowEvent) {
    bridge.on_request(Request::Platform(PlatformEvent::Window(event)));
}

fn flush(bridge: &mut Bridge<FakeHost>) {
    let (reply, _answer) = oneshot::channel();
    bridge.on_request(Request::Flush { reply });
}

fn saved(bridge: &Bridge<FakeHost>) -> Vec<SettingsDto> {
    bridge.host.recorded.lock().unwrap().saved.clone()
}

fn resized(width: u32, height: u32, mode: WindowMode) -> MainWindowEvent {
    MainWindowEvent::Resized {
        width,
        height,
        mode,
    }
}

#[test]
fn flush_saves_maximised_with_the_normal_size_and_place() {
    let recording = Recording::default();
    let mut idle = idle_bridge(&recording);
    let bridge = &mut idle.bridge;
    tell(
        bridge,
        MainWindowEvent::Opened {
            placing: Placing::ByApp,
            window_is_dark: false,
        },
    );
    tell(bridge, resized(1100, 700, WindowMode::Normal));
    tell(
        bridge,
        MainWindowEvent::Moved {
            x: 200,
            y: 100,
            mode: WindowMode::Normal,
        },
    );
    tell(bridge, resized(1600, 860, WindowMode::Maximized));
    tell(
        bridge,
        MainWindowEvent::Moved {
            x: 0,
            y: 0,
            mode: WindowMode::Maximized,
        },
    );
    assert!(
        saved(bridge).is_empty(),
        "nothing is written while it moves"
    );

    flush(bridge);
    let saved = saved(bridge);
    assert_eq!(saved.len(), 1);
    let window = &saved[0];
    assert_eq!((window.window_width, window.window_height), (1100, 700));
    assert!(window.window_maximized);
    assert_eq!((window.window_x, window.window_y), (Some(200), Some(100)));
    assert!(recording.calls().is_empty(), "no seam is asked anything");
}

#[test]
fn flush_on_wayland_saves_no_place() {
    let recording = Recording::default();
    let mut idle = idle_bridge(&recording);
    let bridge = &mut idle.bridge;
    tell(
        bridge,
        MainWindowEvent::Opened {
            placing: Placing::BySystem,
            window_is_dark: false,
        },
    );
    tell(
        bridge,
        MainWindowEvent::Moved {
            x: 26,
            y: 23,
            mode: WindowMode::Normal,
        },
    );
    tell(bridge, resized(1100, 700, WindowMode::Normal));
    flush(bridge);
    let saved = saved(bridge);
    assert_eq!(saved.len(), 1);
    assert_eq!((saved[0].window_width, saved[0].window_height), (1100, 700));
    assert_eq!((saved[0].window_x, saved[0].window_y), (None, None));
}

#[test]
fn a_second_flush_with_nothing_new_writes_nothing() {
    let recording = Recording::default();
    let mut idle = idle_bridge(&recording);
    let bridge = &mut idle.bridge;
    flush(bridge);
    assert!(saved(bridge).is_empty(), "no event, no write");
    tell(bridge, resized(1100, 700, WindowMode::Normal));
    flush(bridge);
    tell(bridge, resized(1100, 700, WindowMode::Normal));
    flush(bridge);
    assert_eq!(saved(bridge).len(), 1, "the same size again is not written");
}

#[test]
fn a_minimised_window_at_exit_keeps_its_normal_frame() {
    let recording = Recording::default();
    let mut idle = idle_bridge(&recording);
    let bridge = &mut idle.bridge;
    tell(
        bridge,
        MainWindowEvent::Opened {
            placing: Placing::ByApp,
            window_is_dark: false,
        },
    );
    tell(bridge, resized(1100, 700, WindowMode::Normal));
    tell(
        bridge,
        MainWindowEvent::Moved {
            x: 200,
            y: 100,
            mode: WindowMode::Normal,
        },
    );
    // Windows: closed from the taskbar while minimised.
    tell(
        bridge,
        MainWindowEvent::Moved {
            x: -32_000,
            y: -32_000,
            mode: WindowMode::Minimized,
        },
    );
    tell(bridge, resized(0, 0, WindowMode::Minimized));
    flush(bridge);
    let window = &saved(bridge)[0];
    assert_eq!((window.window_width, window.window_height), (1100, 700));
    assert_eq!((window.window_x, window.window_y), (Some(200), Some(100)));
    assert!(!window.window_maximized);
}

fn choose_scheme(bridge: &mut Bridge<FakeHost>, scheme: ColorScheme) {
    let (reply, _answer) = oneshot::channel();
    bridge.on_request(Request::Intent {
        intent: Intent::SetSetting {
            change: SettingChange::ColorScheme(scheme),
        },
        reply,
    });
}

#[test]
fn choosing_a_scheme_reaches_the_window_frames_and_system_pins_nothing() {
    let recording = Recording::default();
    let mut idle = idle_bridge(&recording);
    let bridge = &mut idle.bridge;
    choose_scheme(bridge, ColorScheme::Dark);
    choose_scheme(bridge, ColorScheme::Light);
    choose_scheme(bridge, ColorScheme::System);
    assert_eq!(
        recording.calls(),
        [
            Call::FrameTheme(Some(ThemeName::Dark)),
            Call::FrameTheme(Some(ThemeName::Light)),
            Call::FrameTheme(None),
        ]
    );
}

#[test]
fn a_window_that_opens_dark_on_system_makes_the_first_snapshot_dark() {
    let recording = Recording::default();
    let mut idle = idle_bridge(&recording);
    let bridge = &mut idle.bridge;
    tell(
        bridge,
        MainWindowEvent::Opened {
            placing: Placing::ByApp,
            window_is_dark: true,
        },
    );
    assert_eq!(
        bridge.state.snapshot(0, &base()).appearance.theme,
        ThemeName::Dark
    );
}
