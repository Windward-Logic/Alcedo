//! A launch through the bridge (6.6): a second start brings the main window
//! forward through its seam and its `mailto:` link starts a message; this
//! start's own link shows in the page's first snapshot.

use alcedo_app::state::desktop::launch::LaunchEvent;

use super::*;

const PROGRAM: &str = "/usr/bin/alcedo-desktop";

fn args(items: &[&str]) -> Vec<String> {
    std::iter::once(PROGRAM)
        .chain(items.iter().copied())
        .map(String::from)
        .collect()
}

/// Until the demo's first message is open: every account is known by then.
async fn settled(app: &mut Running) {
    app.wait_for(|kind| match kind {
        PatchKind::Reader {
            reader: Some(reader),
        } if reader.doc_url.is_some() => Some(()),
        _ => None,
    })
    .await;
}

/// What the launch made the seams do. The unread badge follows the demo's
/// counts as they arrive (6.4), which is no part of a launch.
fn launch_calls(app: &Running) -> Vec<Call> {
    let mut calls = app.platform.calls();
    calls.retain(|call| !matches!(call, Call::Badge { .. }));
    calls
}

/// A round trip: every request sent before it has been handled.
async fn round_trip(app: &Running) {
    app.bridge
        .list_window(ViewKey::Everything, 0, 1)
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_launch_brings_the_window_forward_and_its_link_starts_a_message() {
    let mut app = start(MockFixture::standard(base()));
    settled(&mut app).await;
    app.bridge.app_ready().await.unwrap();

    app.bridge
        .platform(PlatformEvent::Launch(LaunchEvent::SecondLaunch {
            args: args(&["mailto:ada@example.com?subject=Hi"]),
        }));
    round_trip(&app).await;

    assert_eq!(launch_calls(&app), [Call::Presented]);
    let composer = app.bridge.app_ready().await.unwrap().composer;
    let composer = composer.expect("a message from the link");
    assert_eq!(composer.subject, "Hi");
    let to: Vec<&str> = composer.to.chips.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(to, ["ada@example.com"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hostile_second_launch_only_brings_the_window_forward() {
    let mut app = start(MockFixture::standard(base()));
    settled(&mut app).await;
    app.bridge.app_ready().await.unwrap();

    app.bridge
        .platform(PlatformEvent::Launch(LaunchEvent::SecondLaunch {
            args: args(&[
                "mailto:ada@example.com?subject=Hi%0D%0ABcc:%20eve@evil.example",
                "https://evil.example/",
                "/etc/passwd",
            ]),
        }));
    round_trip(&app).await;

    assert_eq!(launch_calls(&app), [Call::Presented]);
    assert!(app.bridge.app_ready().await.unwrap().composer.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn this_starts_own_link_shows_in_the_first_snapshot() {
    let mut app = start(MockFixture::standard(base()));
    settled(&mut app).await;
    app.bridge
        .platform(PlatformEvent::Launch(LaunchEvent::Started {
            args: args(&["mailto:ada@example.com"]),
        }));
    round_trip(&app).await;

    let snapshot = app.bridge.app_ready().await.unwrap();
    let composer = snapshot.composer.expect("the link's message");
    let to: Vec<&str> = composer.to.chips.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(to, ["ada@example.com"]);
    assert_eq!(launch_calls(&app), [], "its window is opening anyway");
}
