//! The OS areas through the bridge: each platform call reaches its seam, in
//! order; the operating system's events, until their tasks, reach the state
//! and change nothing; a dialog's answer comes back as a platform event.

use std::collections::HashMap;
use std::path::PathBuf;

use alcedo_app::state::Effect;
use alcedo_app::state::Outcome;
use alcedo_app::state::desktop::PlatformCall;
use alcedo_app::state::desktop::attachments_open::{AttachmentCall, AttachmentEvent};
use alcedo_app::state::desktop::attention::AttentionCall;
use alcedo_app::state::desktop::launch::LaunchEvent;
use alcedo_app::state::desktop::network::{NetworkEvent, NetworkLevel};
use alcedo_app::state::desktop::notifying::{
    NotificationAction, NotificationEvent, NotificationRequest, NotifyCall,
};
use alcedo_app::state::desktop::tray::{TrayCall, TrayEvent, TrayLabels};
use alcedo_app::state::desktop::window_state::WindowCall;

use super::*;
use crate::bridge::resources::ResourceCache;
use crate::bridge::{Bridge, Request};

/// A bridge that is not running, to hand calls to.
struct Idle {
    bridge: Bridge<FakeHost>,
    /// The bridge holds its replies' sender weakly; this keeps it open.
    _requests: mpsc::UnboundedSender<Request>,
    /// What the seams send back.
    replies: mpsc::UnboundedReceiver<Request>,
}

fn idle_bridge(platform: &Recording) -> Idle {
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
                avatar_key: alcedo_app::avatar_key::AvatarKey::from_hex(AVATAR_KEY).unwrap(),
            },
            SettingsDto::default(),
        ),
        host: FakeHost {
            patches,
            recorded: Arc::default(),
        },
        platform: platform.platform(),
        desktop: super::super::platform::DesktopBridge::default(),
        engine_commands,
        resources: ResourceCache::default(),
        seq: 0,
        frame_ancestors: String::new(),
        clock: fixed_now,
        autosave: HashMap::new(),
        autosave_pauses: AutosavePauses::default(),
        sign_in: demo_sign_in(),
        signing_in: HashMap::new(),
        replies: requests_tx.downgrade(),
    };
    Idle {
        bridge,
        _requests: requests_tx,
        replies: requests_rx,
    }
}

fn effects(calls: impl IntoIterator<Item = PlatformCall>) -> Outcome {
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
        PlatformCall::Attachment(AttachmentCall::Open {
            path: PathBuf::from("/tmp/opened/a.pdf"),
        }),
        PlatformCall::Window(WindowCall::Present),
        PlatformCall::Window(WindowCall::Hide),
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
            Call::Opened(PathBuf::from("/tmp/opened/a.pdf")),
            Call::Presented,
            Call::Hidden,
            Call::TrayStopped,
        ]
    );
}

#[test]
fn a_save_dialogs_answer_comes_back_as_a_platform_event() {
    let recording = Recording::default();
    let mut idle = idle_bridge(&recording);
    idle.bridge.carry_out(effects([
        PlatformCall::Attachment(AttachmentCall::ChooseSavePath {
            request: 7,
            suggested_name: "contract.pdf".into(),
        }),
        PlatformCall::Attachment(AttachmentCall::ChooseFolder { request: 8 }),
    ]));
    assert_eq!(
        recording.calls(),
        [
            Call::AskedForFile {
                suggested_name: "contract.pdf".into()
            },
            Call::AskedForFolder,
        ]
    );
    // The fake's dialogs are closed at once.
    let answers: Vec<AttachmentEvent> = std::iter::from_fn(|| idle.replies.try_recv().ok())
        .map(|request| match request {
            Request::Platform(PlatformEvent::Attachment(event)) => event,
            _ => panic!("only the dialogs' answers"),
        })
        .collect();
    assert_eq!(
        answers,
        [
            AttachmentEvent::SavePathChosen {
                request: 7,
                path: None
            },
            AttachmentEvent::FolderChosen {
                request: 8,
                path: None
            },
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn os_events_reach_no_seam_until_their_tasks() {
    let app = start(MockFixture::standard(base()));
    for event in [
        PlatformEvent::Tray(TrayEvent::Activate),
        PlatformEvent::Tray(TrayEvent::ShowWindow),
        PlatformEvent::Tray(TrayEvent::Quit),
        PlatformEvent::Notification(NotificationEvent::Action {
            notification: 1,
            action: NotificationAction::Default,
        }),
        PlatformEvent::Notification(NotificationEvent::Closed { notification: 1 }),
        PlatformEvent::Launch(LaunchEvent::SecondLaunch {
            args: vec!["alcedo-desktop".into()],
        }),
        PlatformEvent::Launch(LaunchEvent::OpenedUrls {
            urls: vec!["mailto:ada@example.com".into()],
        }),
        PlatformEvent::Network(NetworkEvent::Changed {
            level: NetworkLevel::Portal,
        }),
        PlatformEvent::Window(MainWindowEvent::Focused { focused: true }),
        PlatformEvent::Window(MainWindowEvent::CloseRequested),
        PlatformEvent::Window(MainWindowEvent::Moved { x: 4, y: 5 }),
    ] {
        app.bridge.platform(event);
    }
    // A round trip: every event before it has been handled.
    app.bridge
        .list_window(ViewKey::Everything, 0, 1)
        .await
        .unwrap();
    assert_eq!(app.platform.calls(), []);
    let recorded = app.recorded.lock().unwrap();
    assert_eq!(recorded.quits, 0, "the tray's Quit is not built yet");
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
                avatar_key: alcedo_app::avatar_key::AvatarKey::from_hex(AVATAR_KEY).unwrap(),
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
        },
    );
    let sink = sink.lock().unwrap().take().expect("the seams were built");
    // As a back end would, from its own thread.
    std::thread::spawn(move || {
        sink(PlatformEvent::Window(MainWindowEvent::Resized {
            width: 1234,
            height: 567,
            maximized: false,
        }));
    })
    .join()
    .unwrap();
    bridge.flush().await;
    let saved = &recorded.lock().unwrap().saved;
    assert_eq!(saved.len(), 1);
    assert_eq!((saved[0].window_width, saved[0].window_height), (1234, 567));
}
