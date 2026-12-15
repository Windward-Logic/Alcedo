//! A notification click's activation token, and GNOME's two 1×1 windows
//! that use it (ported from `alcedo-ui/src/notifications.rs` to GTK 3).
//!
//! On Wayland a program that does not have the keyboard cannot set the
//! clipboard, and cannot bring its window forward on its own (spike S5).
//! The notification server hands a token with each click (the
//! `ActivationToken` signal, just before `ActionInvoked`). It is used once:
//! - the banner click: set on the display, so the main window's next
//!   `present` comes forward with it;
//! - Copy: a 1×1 "claim" window presents itself with it, writes the
//!   clipboard once it has the keyboard, and closes;
//! - Mark as read and Delete: a 1×1 see-through "sink" window takes it and
//!   closes, or GNOME Shell shows a busy pointer until its own timeout.
//!
//! On X11 none of this is needed: the clipboard is written directly, and a
//! background click only says its start-up is complete.
//!
//! Read from GNOME's source, not run on a real desktop: the headless shell
//! makes no real token (spike S5). The by-hand step is the owner's.
//!
//! **Ownership.** The token slot is shared by the notifier's worker (puts)
//! and the clipboard seam (takes), behind one short lock. Everything else
//! here runs on the main thread, where GTK lives; the claim window is kept
//! in a main-thread `thread_local`.

use std::cell::RefCell;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use alcedo_app::state::desktop::notifying::NotificationAction;
use gtk::glib;
use gtk::prelude::*;
use tauri::AppHandle;

/// How long a Copy click's token waits for the clipboard write it is for.
/// The write follows the click at once; an unused one (e2e's recording
/// clipboard) must not be taken by a later, unrelated copy.
const TOKEN_LIFETIME: Duration = Duration::from_secs(5);
/// How long the claim window waits for the keyboard before it gives up.
const CLAIM_GIVE_UP: Duration = Duration::from_secs(2);
/// How long a window stays after it did its job (GNOME's 300 ms).
const LINGER: Duration = Duration::from_millis(300);

/// What a click's token is used for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenUse {
    /// The banner: the main window comes forward.
    PresentMainWindow,
    /// Copy: the claim window writes the clipboard.
    Clipboard,
    /// Mark as read, Delete: nothing comes forward; the token is used up.
    Background,
}

impl TokenUse {
    pub fn of(action: NotificationAction) -> Self {
        match action {
            NotificationAction::Default => Self::PresentMainWindow,
            NotificationAction::Copy => Self::Clipboard,
            NotificationAction::MarkRead | NotificationAction::Delete => Self::Background,
        }
    }
}

/// Where a click's token goes (the notifier's side of the handoff).
pub trait UsesActivation: Send + Sync {
    fn use_token(&self, token_use: TokenUse, token: String);
}

/// One Copy click's token, until the clipboard write takes it or it goes
/// stale. Times are parameters, so the rule is tested without a clock.
#[derive(Default)]
pub struct TokenSlot(Mutex<Option<(String, Instant)>>);

impl TokenSlot {
    pub fn put(&self, token: String, now: Instant) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some((token, now));
    }

    pub fn take(&self, now: Instant) -> Option<String> {
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        held.and_then(|(token, put_at)| {
            (now.saturating_duration_since(put_at) <= TOKEN_LIFETIME).then_some(token)
        })
    }
}

/// The real handoff: tokens for the clipboard wait in the slot; the others
/// are used on the main thread at once.
pub struct Activation {
    app: AppHandle,
    clipboard_token: TokenSlot,
}

impl Activation {
    pub fn new(app: AppHandle) -> Self {
        Self {
            app,
            clipboard_token: TokenSlot::default(),
        }
    }

    /// The token of the Copy click this write answers, if any.
    pub fn take_clipboard_token(&self) -> Option<String> {
        self.clipboard_token.take(Instant::now())
    }
}

impl UsesActivation for Activation {
    fn use_token(&self, token_use: TokenUse, token: String) {
        match token_use {
            TokenUse::Clipboard => self.clipboard_token.put(token, Instant::now()),
            TokenUse::PresentMainWindow => on_main_thread(&self.app, move || {
                if is_wayland() {
                    set_display_token(&token);
                }
            }),
            TokenUse::Background => on_main_thread(&self.app, move || {
                complete_in_background(&token);
            }),
        }
    }
}

/// Writes `text` to the clipboard: directly on X11 or while one of the
/// app's windows has the keyboard, else through the claim window. Call it
/// on the main thread.
pub fn copy_text(text: &str, token: Option<String>) {
    if !is_wayland() || app_has_keyboard() {
        write_clipboard(text);
        return;
    }
    claim_clipboard(text, token);
}

fn on_main_thread(app: &AppHandle, run: impl FnOnce() + Send + 'static) {
    if let Err(err) = app.run_on_main_thread(run) {
        tracing::debug!(%err, "activation token not used: the app is closing");
    }
}

fn write_clipboard(text: &str) {
    gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).set_text(text);
}

/// The display's backend, by its type's name (no `gdkwayland` binding is in
/// the lock). Start-up asks it too (window placing, 6.9a).
pub(crate) fn is_wayland() -> bool {
    gtk::gdk::Display::default().is_some_and(|display| is_wayland_display(display.type_().name()))
}

fn is_wayland_display(type_name: &str) -> bool {
    type_name == "GdkWaylandDisplay"
}

/// Whether one of the app's own windows (not a claim or sink) has the
/// keyboard.
fn app_has_keyboard() -> bool {
    gtk::Window::list_toplevels().into_iter().any(|widget| {
        widget
            .downcast::<gtk::Window>()
            .is_ok_and(|window| !is_helper(&window) && window.is_visible() && has_keyboard(&window))
    })
}

fn has_keyboard(window: &gtk::Window) -> bool {
    window
        .window()
        .is_some_and(|surface| surface.state().contains(gtk::gdk::WindowState::FOCUSED))
}

const CLAIM_NAME: &str = "alcedo-clipboard-claim";
const SINK_NAME: &str = "alcedo-activation-sink";

fn is_helper(window: &gtk::Window) -> bool {
    matches!(window.widget_name().as_str(), CLAIM_NAME | SINK_NAME)
}

/// The next window to come forward on this display uses `token` (GTK 3's
/// Wayland back end hands it to xdg-activation in its focus call).
fn set_display_token(token: &str) {
    let Some(display) = gtk::gdk::Display::default() else {
        return;
    };
    let Ok(token) = std::ffi::CString::new(token) else {
        tracing::debug!("an activation token with a NUL byte was dropped");
        return;
    };
    use gtk::glib::translate::ToGlibPtr;
    let display: *mut gtk::gdk::ffi::GdkDisplay = display.to_glib_none().0;
    // SAFETY: GDK's public Wayland call; `display` is a live Wayland display
    // (checked by the caller) and GDK copies the string.
    unsafe { gdk_wayland_display_set_startup_notification_id(display, token.as_ptr()) };
}

#[link(name = "gdk-3")]
unsafe extern "C" {
    fn gdk_wayland_display_set_startup_notification_id(
        display: *mut gtk::gdk::ffi::GdkDisplay,
        startup_id: *const std::ffi::c_char,
    );
}

/// A tiny undecorated window that is no part of the app's own.
fn helper_window(name: &str) -> gtk::Window {
    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_widget_name(name);
    window.set_title("");
    window.set_decorated(false);
    window.set_resizable(false);
    window.set_default_size(1, 1);
    window.set_skip_taskbar_hint(true);
    window.set_skip_pager_hint(true);
    window.set_accept_focus(true);
    window.set_focus_on_map(true);
    window
}

/// GNOME's `complete_background_activation`: the token is used up by a
/// window of the app that already has the keyboard, else by the sink.
fn complete_in_background(token: &str) {
    if !is_wayland() {
        gtk::gdk::notify_startup_complete_with_id(token);
        return;
    }
    let focused = gtk::Window::list_toplevels()
        .into_iter()
        .filter_map(|widget| widget.downcast::<gtk::Window>().ok())
        .find(|window| !is_helper(window) && window.is_visible() && has_keyboard(window));
    if let Some(window) = focused {
        window.set_startup_id(token);
        return;
    }
    let sink = helper_window(SINK_NAME);
    sink.set_opacity(0.0);
    sink.connect_notify_local(Some("is-active"), |window, _| {
        if window.is_active() {
            let window = window.clone();
            glib::idle_add_local_once(move || window.close());
        }
    });
    glib::timeout_add_local_once(LINGER, {
        let sink = sink.clone();
        move || sink.close()
    });
    set_display_token(token);
    sink.set_startup_id(token);
    sink.present();
}

/// The claim window on show, and the text it is to write.
struct Claim {
    window: gtk::Window,
    text: String,
    is_written: bool,
}

thread_local! {
    /// The main thread's claim window, while one is up.
    static CLAIM: RefCell<Option<Claim>> = const { RefCell::new(None) };
}

/// GNOME's `claim_wayland_clipboard`: a 1×1 window comes forward with the
/// click's token and writes the clipboard once it has the keyboard.
fn claim_clipboard(text: &str, token: Option<String>) {
    let reused = CLAIM.with(|slot| {
        let mut slot = slot.borrow_mut();
        let claim = slot.as_mut()?;
        claim.text = text.to_owned();
        claim.is_written = false;
        Some(claim.window.clone())
    });
    if let Some(window) = reused {
        come_forward(&window, token.as_deref());
        write_if_focused(&window);
        return;
    }
    let window = helper_window(CLAIM_NAME);
    window.connect_focus_in_event(|window, _| {
        write_if_focused(window);
        glib::Propagation::Proceed
    });
    window.connect_window_state_event(|window, _| {
        write_if_focused(window);
        glib::Propagation::Proceed
    });
    glib::timeout_add_local_once(CLAIM_GIVE_UP, {
        let window = window.clone();
        move || {
            if still_claiming(&window, false) {
                tracing::debug!("the clipboard claim window never got the keyboard");
                close_claim(&window);
            }
        }
    });
    CLAIM.with(|slot| {
        *slot.borrow_mut() = Some(Claim {
            window: window.clone(),
            text: text.to_owned(),
            is_written: false,
        });
    });
    come_forward(&window, token.as_deref());
}

fn come_forward(window: &gtk::Window, token: Option<&str>) {
    if let Some(token) = token.filter(|token| !token.is_empty()) {
        set_display_token(token);
        window.set_startup_id(token);
    }
    window.present();
}

/// Writes the claim's text once its window has the keyboard (the
/// compositor refuses the write before), then closes it a moment later.
fn write_if_focused(window: &gtk::Window) {
    if !has_keyboard(window) {
        return;
    }
    let first = CLAIM.with(|slot| {
        let mut slot = slot.borrow_mut();
        let claim = slot.as_mut().filter(|claim| &claim.window == window)?;
        write_clipboard(&claim.text);
        let first = !claim.is_written;
        claim.is_written = true;
        Some(first)
    });
    if first == Some(true) {
        let window = window.clone();
        glib::timeout_add_local_once(LINGER, move || close_claim(&window));
    }
}

/// Whether `window` is still the claim, and whether it has written yet.
fn still_claiming(window: &gtk::Window, is_written: bool) -> bool {
    CLAIM.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|claim| &claim.window == window && claim.is_written == is_written)
    })
}

fn close_claim(window: &gtk::Window) {
    CLAIM.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.as_ref().is_some_and(|claim| &claim.window == window) {
            *slot = None;
        }
    });
    window.close();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_token_is_taken_once() {
        let slot = TokenSlot::default();
        let now = Instant::now();
        slot.put("token-1".into(), now);
        assert_eq!(
            slot.take(now + Duration::from_millis(50)).as_deref(),
            Some("token-1")
        );
        assert_eq!(slot.take(now + Duration::from_millis(60)), None);
    }

    #[test]
    fn a_stale_copy_token_is_never_used() {
        let slot = TokenSlot::default();
        let now = Instant::now();
        slot.put("old".into(), now);
        assert_eq!(
            slot.take(now + TOKEN_LIFETIME + Duration::from_millis(1)),
            None
        );
        // Nor does it stay for the next copy.
        assert_eq!(slot.take(now), None);
    }

    #[test]
    fn a_newer_copy_token_replaces_an_older_one() {
        let slot = TokenSlot::default();
        let now = Instant::now();
        slot.put("first".into(), now);
        slot.put("second".into(), now);
        assert_eq!(slot.take(now).as_deref(), Some("second"));
    }

    #[test]
    fn each_click_uses_its_token_for_its_own_end() {
        assert_eq!(
            TokenUse::of(NotificationAction::Default),
            TokenUse::PresentMainWindow
        );
        assert_eq!(TokenUse::of(NotificationAction::Copy), TokenUse::Clipboard);
        assert_eq!(
            TokenUse::of(NotificationAction::MarkRead),
            TokenUse::Background
        );
        assert_eq!(
            TokenUse::of(NotificationAction::Delete),
            TokenUse::Background
        );
    }

    #[test]
    fn only_a_wayland_display_needs_the_claim() {
        assert!(is_wayland_display("GdkWaylandDisplay"));
        assert!(!is_wayland_display("GdkX11Display"));
        assert!(!is_wayland_display("GdkBroadwayDisplay"));
    }
}
