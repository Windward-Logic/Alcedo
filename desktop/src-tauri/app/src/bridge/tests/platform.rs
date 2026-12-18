//! The OS areas through the bridge: each platform call reaches its seam, in
//! order; the operating system's events, until their tasks, reach the state
//! and change nothing. (Attachments, whose calls check and write first:
//! `attachments.rs`.)

use std::collections::HashMap;
use std::path::PathBuf;

use alcedo_app::contract::NetworkStateDto;
use alcedo_app::state::Effect;
use alcedo_app::state::Outcome;
use alcedo_app::state::desktop::PlatformCall;
use alcedo_app::state::desktop::attention::AttentionCall;
use alcedo_app::state::desktop::network::{NetworkEvent, NetworkLevel};
use alcedo_app::state::desktop::notifying::{
    NotificationAction, NotificationEvent, NotificationRequest, NotifyCall,
};
use alcedo_app::state::desktop::tray::{TrayCall, TrayLabels};
use alcedo_app::state::desktop::window_state::WindowCall;

use super::*;
use crate::bridge::resources::ResourceCache;
use crate::bridge::{Bridge, Request};
use crate::platform::fakes::KnownNetwork;
use crate::platform::{Platform, SavePurpose};

/// A bridge that is not running, to hand calls to.
pub(super) struct Idle {
    pub(super) bridge: Bridge<FakeHost>,
    /// The bridge holds its replies' sender weakly; this keeps it open.
    _requests: mpsc::UnboundedSender<Request>,
    /// What the seams send back.
    pub(super) replies: mpsc::UnboundedReceiver<Request>,
}

pub(super) fn idle_bridge(platform: &Recording) -> Idle {
    idle_bridge_with(platform.platform(), None)
}

/// An idle bridge on `platform`, writing opened copies into
/// `opened_attachments`.
pub(super) fn idle_bridge_with(
    platform: crate::platform::Platform,
    opened_attachments: Option<PathBuf>,
) -> Idle {
    let (requests_tx, requests_rx) = mpsc::unbounded_channel();
    let (patches, _) = mpsc::unbounded_channel();
    let (engine_commands, _) = flume::unbounded();
    let bridge = Bridge {
        state: AppState::new(
            AppConfig {
                mail_origin: MAIL_ORIGIN.into(),
                mock: false,
                had_accounts: true,
                pro_installed: false,
                version: "0.0.0-test".into(),
                has_third_party_licenses: false,
                avatar_key: alcedo_app::avatar_key::AvatarKey::from_hex(AVATAR_KEY).unwrap(),
                time_zone: None,
                ui_language: alcedo_app::contract::UiLanguage::En,
            },
            SettingsDto::default(),
        ),
        host: FakeHost {
            patches,
            recorded: Arc::default(),
        },
        platform,
        desktop: super::super::platform::DesktopBridge::new(opened_attachments),
        engine_commands,
        resources: ResourceCache::default(),
        seq: 0,
        frame_ancestors: String::new(),
        clock: fixed_now,
        autosave: HashMap::new(),
        autosave_pauses: AutosavePauses::default(),
        sign_in: demo_sign_in(),
        signing_in: HashMap::new(),
        host_extensions: Vec::new(),
        guide_text: Arc::from(""),
        extension_pick: None,
        replies: requests_tx.downgrade(),
    };
    Idle {
        bridge,
        _requests: requests_tx,
        replies: requests_rx,
    }
}

pub(super) fn effects(calls: impl IntoIterator<Item = PlatformCall>) -> Outcome {
    Outcome {
        effects: calls.into_iter().map(Effect::Platform).collect(),
        ..Outcome::default()
    }
}

#[test]
fn each_platform_call_reaches_its_seam_in_order() {
    let recording = Recording::default();
    let mut idle = idle_bridge(&recording);
    let labels = TrayLabels {
        show: "Show Alcedo".into(),
        quit: "Quit".into(),
    };
    let request = NotificationRequest {
        notification: 4,
        title: "Ada".into(),
        body: "Lunch".into(),
        actions: vec![NotificationAction::MarkRead],
        is_prominent: false,
    };
    idle.bridge.carry_out(effects([
        PlatformCall::Tray(TrayCall::Start {
            labels: labels.clone(),
            unread: 3,
        }),
        PlatformCall::Attention(AttentionCall::Set {
            unread: 3,
            urgent: true,
        }),
        PlatformCall::Notify(NotifyCall::Show(request.clone())),
        PlatformCall::Notify(NotifyCall::Withdraw { notification: 4 }),
        PlatformCall::Notify(NotifyCall::WithdrawAll),
        PlatformCall::Tray(TrayCall::SetUnread { unread: 2 }),
        PlatformCall::Window(WindowCall::Present),
        PlatformCall::Window(WindowCall::Hide),
        PlatformCall::Window(WindowCall::Rebuild),
        PlatformCall::Tray(TrayCall::Stop),
    ]));
    assert_eq!(
        recording.calls(),
        [
            Call::TrayStarted { labels, unread: 3 },
            Call::Badge {
                unread: 3,
                urgent: true
            },
            Call::Notified(request),
            Call::Withdrawn { notification: 4 },
            Call::WithdrewAll,
            Call::TrayUnread { unread: 2 },
            Call::Presented,
            Call::Hidden,
            Call::Rebuilt,
            Call::TrayStopped,
        ]
    );
}

#[test]
fn saving_a_message_source_asks_the_save_dialog_by_its_name() {
    let recording = Recording::default();
    let mut idle = idle_bridge(&recording);
    idle.bridge.carry_out(Outcome {
        effects: vec![Effect::SaveRawSource {
            file_name: "Hello.eml".into(),
            bytes: alcedo_app::state::RawBytes::from(b"Subject: Hello".to_vec()),
        }],
        ..Outcome::default()
    });
    // The recording dialog is closed at once: nothing is written.
    assert_eq!(
        recording.calls(),
        [Call::AskedForFile {
            purpose: SavePurpose::Message,
            suggested_name: "Hello.eml".into()
        }]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn os_events_reach_no_seam_until_their_tasks() {
    let app = start(MockFixture::standard(base()));
    for event in [
        PlatformEvent::Notification(NotificationEvent::Action {
            notification: 1,
            action: NotificationAction::Default,
        }),
        PlatformEvent::Notification(NotificationEvent::Closed { notification: 1 }),
        PlatformEvent::Network(NetworkEvent::Changed {
            level: NetworkLevel::Portal,
        }),
        PlatformEvent::Window(MainWindowEvent::Focused { focused: true }),
        PlatformEvent::Window(MainWindowEvent::CloseRequested),
        PlatformEvent::Window(MainWindowEvent::Moved {
            x: 4,
            y: 5,
            mode: WindowMode::Normal,
        }),
    ] {
        app.bridge.platform(event);
    }
    // A round trip: every event before it has been handled.
    app.bridge
        .list_window(ViewKey::Everything, 0, 1)
        .await
        .unwrap();
    assert_eq!(app.calls_but_the_badge(), []);
    let recorded = app.recorded.lock().unwrap();
    assert!(recorded.saved.is_empty(), "nothing saved");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_seam_tells_the_bridge_through_the_sink_it_was_built_with() {
    let runtime = tokio::runtime::Handle::current();
    let (event_tx, event_rx) = flume::unbounded::<SyncEvent>();
    let (cmd_tx, cmd_rx) = flume::unbounded::<UiCommand>();
    MockEngine::start(
        runtime.clone(),
        event_tx,
        cmd_rx,
        MockFixture::standard(base()),
    );
    let (patches, _patches_rx) = mpsc::unbounded_channel();
    let recorded = Arc::new(Mutex::new(Recorded::default()));
    let sink = Arc::new(Mutex::new(None));
    let recording = Recording::default();
    let bridge = spawn(
        &runtime,
        AppState::new(
            AppConfig {
                mail_origin: MAIL_ORIGIN.into(),
                mock: false,
                had_accounts: true,
                pro_installed: false,
                version: "0.0.0-test".into(),
                has_third_party_licenses: false,
                avatar_key: alcedo_app::avatar_key::AvatarKey::from_hex(AVATAR_KEY).unwrap(),
                time_zone: None,
                ui_language: alcedo_app::contract::UiLanguage::En,
            },
            SettingsDto::default(),
        ),
        FakeHost {
            patches,
            recorded: recorded.clone(),
        },
        {
            let sink = sink.clone();
            move |events| {
                *sink.lock().unwrap() = Some(events);
                recording.platform()
            }
        },
        EngineLink {
            events: event_rx,
            commands: cmd_tx,
            has_accounts: true,
        },
        BridgeConfig {
            autosave_pauses: AutosavePauses::default(),
            frame_ancestors: String::new(),
            clock: fixed_now,
            sign_in: demo_sign_in(),
            opened_attachments: None,
            host_extensions: Vec::new(),
            guide_text: Arc::from(""),
        },
    );
    let sink = sink.lock().unwrap().take().expect("the seams were built");
    // As a back end would, from its own thread.
    std::thread::spawn(move || {
        sink(PlatformEvent::Window(MainWindowEvent::Resized {
            width: 1234,
            height: 567,
            mode: WindowMode::Normal,
        }));
    })
    .join()
    .unwrap();
    bridge.flush().await;
    let saved = &recorded.lock().unwrap().saved;
    assert_eq!(saved.len(), 1);
    assert_eq!((saved[0].window_width, saved[0].window_height), (1234, 567));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_network_state_at_start_is_on_the_first_screen() {
    let runtime = tokio::runtime::Handle::current();
    let (event_tx, event_rx) = flume::unbounded::<SyncEvent>();
    let (cmd_tx, cmd_rx) = flume::unbounded::<UiCommand>();
    MockEngine::start(
        runtime.clone(),
        event_tx,
        cmd_rx,
        MockFixture::standard(base()),
    );
    let (patches, _patches_rx) = mpsc::unbounded_channel();
    let recording = Recording::default();
    let bridge = spawn(
        &runtime,
        AppState::new(
            AppConfig {
                mail_origin: MAIL_ORIGIN.into(),
                mock: false,
                had_accounts: true,
                pro_installed: false,
                version: "0.0.0-test".into(),
                has_third_party_licenses: false,
                avatar_key: alcedo_app::avatar_key::AvatarKey::from_hex(AVATAR_KEY).unwrap(),
                time_zone: None,
                ui_language: alcedo_app::contract::UiLanguage::En,
            },
            SettingsDto::default(),
        ),
        FakeHost {
            patches,
            recorded: Arc::default(),
        },
        move |_events| Platform {
            // Sends no change, so only the read at start can show it.
            network: Box::new(KnownNetwork(NetworkLevel::Offline)),
            ..recording.platform()
        },
        EngineLink {
            events: event_rx,
            commands: cmd_tx,
            has_accounts: true,
        },
        BridgeConfig {
            autosave_pauses: AutosavePauses::default(),
            frame_ancestors: String::new(),
            clock: fixed_now,
            sign_in: demo_sign_in(),
            opened_attachments: None,
            host_extensions: Vec::new(),
            guide_text: Arc::from(""),
        },
    );

    let network = bridge.app_ready().await.unwrap().status.network;

    let network = network.expect("the state read at start");
    assert_eq!(network.state, NetworkStateDto::Offline);
    assert_eq!(network.caption, "Offline");
}
