//! The tray icon and close to tray (task 6.3), as GNOME's `app.rs`: the icon
//! lives exactly while "Close to tray" is on, its count is the Inbox unread,
//! its clicks bring the main window back or quit, and the main window's close
//! hides it only while the setting is on.

use super::session::{Session, shown_windows};
use super::*;
use crate::contract::SettingChange;
use crate::state::desktop::PlatformCall;
use crate::state::desktop::PlatformEvent;
use crate::state::desktop::notifying::NotifyCall;
use crate::state::desktop::tray::{TrayCall, TrayEvent, TrayLabels};
use crate::state::desktop::window_state::{MainWindowEvent, WindowCall};

fn tray_calls(out: &Outcome) -> Vec<TrayCall> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Platform(PlatformCall::Tray(call)) => Some(call.clone()),
            _ => None,
        })
        .collect()
}

/// Every effect, by kind, for the checks that care about order.
#[derive(Debug, PartialEq, Eq)]
enum Seen {
    Tray(TrayCall),
    Window(WindowCall),
    WithdrewAll,
    Quit,
    Other,
}

fn seen(out: &Outcome) -> Vec<Seen> {
    out.effects
        .iter()
        .map(|effect| match effect {
            Effect::Platform(PlatformCall::Tray(call)) => Seen::Tray(call.clone()),
            Effect::Platform(PlatformCall::Window(call)) => Seen::Window(*call),
            Effect::Platform(PlatformCall::Notify(NotifyCall::WithdrawAll)) => Seen::WithdrewAll,
            Effect::Quit => Seen::Quit,
            _ => Seen::Other,
        })
        .collect()
}

fn set_close_to_tray(session: &mut Session, on: bool) -> Outcome {
    session.apply(Intent::SetSetting {
        change: SettingChange::CloseToTray(on),
    })
}

fn platform(session: &mut Session, event: PlatformEvent) -> Outcome {
    session.state.platform_event(event, &base())
}

fn close_main_window(session: &mut Session) -> Outcome {
    platform(
        session,
        PlatformEvent::Window(MainWindowEvent::CloseRequested),
    )
}

/// The Inbox unread of every account, as the folder pane shows it.
fn inbox_unread_on_screen(session: &Session) -> u32 {
    let snapshot = session.state.snapshot(0, &base());
    snapshot.unread.iter().map(|unread| unread.inbox).sum()
}

fn start(unread: u32) -> TrayCall {
    TrayCall::Start {
        labels: TrayLabels {
            show: "Show Alcedo".into(),
            quit: "Quit".into(),
        },
        unread,
    }
}

#[test]
fn tray_follows_the_setting_live() {
    let mut session = Session::inbox();
    let unread = inbox_unread_on_screen(&session);
    assert!(unread > 0, "the demo has unread mail");

    let on = set_close_to_tray(&mut session, true);
    assert_eq!(tray_calls(&on), [start(unread)]);
    let again = set_close_to_tray(&mut session, true);
    assert_eq!(tray_calls(&again), [], "already shown");

    let off = set_close_to_tray(&mut session, false);
    assert_eq!(tray_calls(&off), [TrayCall::Stop]);
    let nothing = session.apply(Intent::SetSetting {
        change: SettingChange::ShowMessagePreview(false),
    });
    assert_eq!(tray_calls(&nothing), [], "no icon while off");

    let back = set_close_to_tray(&mut session, true);
    assert_eq!(tray_calls(&back), [start(unread)]);
}

#[test]
fn the_tray_starts_with_the_app_when_the_setting_is_on() {
    let fixture = MockFixture::standard(base());
    let mut state = AppState::new(
        config(),
        SettingsDto {
            close_to_tray: true,
            ..SettingsDto::default()
        },
    );
    let first = state.apply_event(
        SyncEvent::AccountAdded(fixture.accounts[0].clone()),
        &base(),
    );
    assert_eq!(tray_calls(&first), [start(0)]);
}

#[test]
fn the_title_counts_the_inbox_unread_of_every_account() {
    let fixture = MockFixture::standard(base());
    let mut session = Session::inbox();
    set_close_to_tray(&mut session, true);
    let mut unread = |account, inbox, total| {
        let event = SyncEvent::UnreadCounts {
            account,
            inbox,
            total,
        };
        tray_calls(&session.state.apply_event(event, &base()))
    };
    for account in &fixture.accounts {
        unread(account.id, 0, 0);
    }
    let (first, second) = (fixture.accounts[0].id, fixture.accounts[1].id);

    assert_eq!(unread(first, 4, 9), [TrayCall::SetUnread { unread: 4 }]);
    assert_eq!(unread(first, 4, 12), [], "other folders do not count");
    assert_eq!(unread(second, 3, 3), [TrayCall::SetUnread { unread: 7 }]);
    assert_eq!(inbox_unread_on_screen(&session), 7);
}

#[test]
fn close_hides_only_with_close_to_tray() {
    let mut session = Session::inbox();
    let closed = close_main_window(&mut session);
    assert_eq!(seen(&closed), [], "off: the window closes by itself");

    set_close_to_tray(&mut session, true);
    let hidden = close_main_window(&mut session);
    assert_eq!(seen(&hidden), [Seen::Window(WindowCall::Hide)]);
    assert_eq!(tray_calls(&hidden), [], "the icon stays");
}

#[test]
fn a_hidden_window_keeps_pop_outs_open() {
    let mut session = Session::inbox();
    session.apply(Intent::ComposeNew { to: None });
    let composer = session
        .state
        .snapshot(0, &base())
        .composer
        .expect("a composer")
        .id;
    let popped = session.apply(Intent::PopOut { id: composer });
    assert_eq!(shown_windows(&popped).len(), 1, "a window of its own");
    set_close_to_tray(&mut session, true);

    let hidden = close_main_window(&mut session);
    assert_eq!(seen(&hidden), [Seen::Window(WindowCall::Hide)]);
    assert!(
        session.windows().iter().any(|window| window.id == composer),
        "the pop-out is still there"
    );
}

#[test]
fn tray_clicks_bring_the_main_window_back() {
    let mut session = Session::inbox();
    set_close_to_tray(&mut session, true);
    close_main_window(&mut session);
    for click in [TrayEvent::Activate, TrayEvent::ShowWindow] {
        let out = platform(&mut session, PlatformEvent::Tray(click));
        assert_eq!(seen(&out), [Seen::Window(WindowCall::Present)], "{click:?}");
    }
}

#[test]
fn quit_from_the_tray_withdraws_and_takes_the_icon_away_before_quitting() {
    let mut session = Session::inbox();
    set_close_to_tray(&mut session, true);
    let quit = platform(&mut session, PlatformEvent::Tray(TrayEvent::Quit));
    assert_eq!(
        seen(&quit),
        [Seen::WithdrewAll, Seen::Tray(TrayCall::Stop), Seen::Quit]
    );
    // What still comes while the app ends brings no icon back.
    let late = session.apply(Intent::SetSetting {
        change: SettingChange::CloseToTray(true),
    });
    assert_eq!(tray_calls(&late), []);
}

#[test]
fn quit_from_the_menu_takes_the_trays_path() {
    let mut session = Session::inbox();
    set_close_to_tray(&mut session, true);
    let quit = session.apply(Intent::Quit);
    assert_eq!(
        seen(&quit),
        [Seen::WithdrewAll, Seen::Tray(TrayCall::Stop), Seen::Quit]
    );

    let mut without_tray = Session::inbox();
    let quit = without_tray.apply(Intent::Quit);
    assert_eq!(
        seen(&quit),
        [Seen::WithdrewAll, Seen::Quit],
        "no icon to stop"
    );
}

/// A link whose text names another site, so opening it asks first.
const MISLEADING: &str = "https://evil.example/in";

#[test]
fn a_hidden_window_keeps_its_question() {
    let mut session = Session::inbox();
    let open = session.state.open_id().expect("a mail is open");
    let html = format!(r#"<p><a href="{MISLEADING}">bank.example</a></p>"#);
    session.state.apply_event(body_ready(open, &html), &base());
    session.apply(Intent::OpenLink {
        url: MISLEADING.into(),
    });
    let asked = session.question().expect("the link asks first");
    set_close_to_tray(&mut session, true);

    let hidden = close_main_window(&mut session);
    assert_eq!(seen(&hidden), [Seen::Window(WindowCall::Hide)]);
    let back = platform(&mut session, PlatformEvent::Tray(TrayEvent::ShowWindow));
    assert_eq!(seen(&back), [Seen::Window(WindowCall::Present)]);
    assert_eq!(
        session.question(),
        Some(asked),
        "still waiting for an answer"
    );
}
