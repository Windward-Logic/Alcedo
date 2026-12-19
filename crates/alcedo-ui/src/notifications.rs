//! Desktop and shell indicators for new inbox mail.

use std::collections::{HashMap, HashSet};

use alcedo_app::notification_rules::{MailNotificationAction, NotifyVerdict, notify_verdict};
use alcedo_core::{Contact, Envelope};

/// Whether a new-mail desktop notification should fire: always for a
/// verification code, never for a blocked sender, otherwise unless an
/// extension holds it back.
pub fn should_notify(envelope: &Envelope, otp: Option<&str>, contacts: &[Contact]) -> bool {
    match notify_verdict(envelope, otp, contacts) {
        NotifyVerdict::Always => true,
        NotifyVerdict::Never => false,
        NotifyVerdict::UnlessHeldBack => crate::extension::registered()
            .iter()
            .all(|ext| ext.allow_notification(envelope, contacts)),
    }
}

pub use alcedo_app::notifications::*;

/// Action run when the notification banner itself is clicked
/// ([`MailNotificationAction::BANNER`]: open, never Copy or Delete).
pub fn mail_notification_default_action() -> &'static str {
    notification_action_name(MailNotificationAction::BANNER)
}

/// The application action a notification click runs.
fn notification_action_name(action: MailNotificationAction) -> &'static str {
    match action {
        MailNotificationAction::Open => crate::menu::ACTION_OPEN_MESSAGE,
        MailNotificationAction::CopyCode => crate::menu::ACTION_COPY_VERIFICATION_CODE,
        MailNotificationAction::MarkRead => crate::menu::ACTION_MARK_NOTIFIED_MESSAGE_READ,
        MailNotificationAction::Delete => crate::menu::ACTION_DELETE_NOTIFIED_MESSAGE,
    }
}

thread_local! {
    static PENDING_NOTIFICATION_OTP: std::cell::RefCell<HashMap<i64, String>> =
        std::cell::RefCell::new(HashMap::new());
    static PENDING_MAIL_NOTIFICATIONS: std::cell::RefCell<HashSet<i64>> =
        std::cell::RefCell::new(HashSet::new());
}

fn set_pending_notification_otp(id: i64, code: &str) {
    PENDING_NOTIFICATION_OTP.with(|slot| {
        slot.borrow_mut().insert(id, code.to_string());
    });
}

/// Stored verification code for a live OTP notification, if any.
pub fn pending_notification_otp(id: i64) -> Option<String> {
    PENDING_NOTIFICATION_OTP.with(|slot| slot.borrow().get(&id).cloned())
}

pub fn clear_pending_notification_otp() {
    PENDING_NOTIFICATION_OTP.with(|slot| slot.borrow_mut().clear());
}

pub fn clear_pending_notification_otp_if(id: i64) -> bool {
    PENDING_NOTIFICATION_OTP.with(|slot| slot.borrow_mut().remove(&id).is_some())
}

/// Copy a notified verification code immediately (notification action handler).
pub fn copy_pending_notification_otp(id: i64) -> bool {
    let Some(code) = pending_notification_otp(id) else {
        return false;
    };
    copy_text_to_clipboard(&code);
    true
}

#[cfg(target_os = "linux")]
mod imp {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::time::Duration;

    use relm4::adw;
    use relm4::adw::prelude::*;
    use relm4::gtk;
    use relm4::gtk::gdk;
    use relm4::gtk::gdk::prelude::{DisplayExt, DisplayExtManual, ToplevelExt};
    use relm4::gtk::gio;
    use relm4::gtk::glib;
    use relm4::gtk::prelude::{GtkApplicationExt, GtkWindowExt, NativeExt, WidgetExt};

    use alcedo_core::{Envelope, MessageId};

    use alcedo_app::notification_rules::MailNotificationAction;

    use crate::menu::ACTION_OPEN_MESSAGE;

    use super::{
        UnreadAttention, classify_unread_attention, notification_body, notification_title,
    };

    const NOTIFICATION_ID: &str = "new-mail";
    const DESKTOP_URIS: &[&str] = &[
        "application://email.alcedo.Mail.desktop",
        "application://email.alcedo.Mail",
    ];
    const LAUNCHER_PATH: &str = "/com/canonical/unity/launcherentry/dev_alcedo_Mail";
    const LAUNCHER_INTERFACE: &str = "com.canonical.Unity.LauncherEntry";

    fn add_new_mail_action_buttons(notification: &gio::Notification, message_id: i64, otp: bool) {
        let target = message_id.to_variant();
        for &button in MailNotificationAction::buttons(otp) {
            let Some(label) = button.button_label() else {
                continue;
            };
            notification.add_button_with_target_value(
                label,
                super::notification_action_name(button),
                Some(&target),
            );
        }
    }

    pub fn window_is_minimized(window: &impl IsA<gtk::Native>) -> bool {
        let Some(surface) = window.surface() else {
            return false;
        };
        let Ok(toplevel) = surface.dynamic_cast::<gdk::Toplevel>() else {
            return false;
        };
        toplevel.state().contains(gdk::ToplevelState::MINIMIZED)
    }

    pub fn is_attending_main(window: &adw::ApplicationWindow) -> bool {
        window.is_visible()
            && window.is_mapped()
            && !window_is_minimized(window.upcast_ref::<gtk::Native>())
            && window.is_active()
    }

    fn set_urgency_hint(window: &adw::ApplicationWindow, urgent: bool) {
        use glib::translate::IntoGlib;

        let Some(display) = relm4::gtk::gdk::Display::default() else {
            return;
        };
        if !display.backend().is_x11() {
            return;
        }
        let Some(surface) = window.surface() else {
            return;
        };

        unsafe extern "C" {
            fn gdk_x11_surface_set_urgency_hint(
                surface: *mut std::ffi::c_void,
                urgency: glib::ffi::gboolean,
            );
        }

        // SAFETY: the display backend was checked to be X11 above, so `surface`
        // is a live GdkX11Surface for as long as `window` holds it.
        unsafe {
            gdk_x11_surface_set_urgency_hint(surface.as_ptr() as *mut _, urgent.into_glib());
        }
    }

    pub fn apply_unread(
        window: &adw::ApplicationWindow,
        previous: Option<u32>,
        current: u32,
    ) -> UnreadAttention {
        let attending = is_attending_main(window);
        let result = classify_unread_attention(previous, current, attending);
        let urgent = result == UnreadAttention::DemandAttention;

        update_launcher(current, urgent);

        match result {
            UnreadAttention::DemandAttention => {
                set_urgency_hint(window, true);
            }
            UnreadAttention::Clear => clear_all(window),
            UnreadAttention::SilentUpdate => {}
        }

        result
    }

    pub fn clear_attention(window: &adw::ApplicationWindow, current: u32) {
        set_urgency_hint(window, false);
        update_launcher(current, false);
    }

    pub fn clear_all(window: &adw::ApplicationWindow) {
        set_urgency_hint(window, false);
        update_launcher(0, false);
        withdraw_all_mail_notifications();
        super::clear_pending_notification_otp();
    }

    const CLIPBOARD_CLAIM_NAME: &str = "alcedo-clipboard-claim";
    const ACTIVATION_SINK_NAME: &str = "alcedo-activation-sink";

    /// Consume a notification activation token without showing the main window.
    ///
    /// GNOME Shell shows a busy cursor until some surface uses the xdg-activation
    /// token from a notification action. Open presents the main window; Copy
    /// presents the clipboard-claim window. Delete / mark-read must still
    /// complete the token or the spinner lasts until Shell times out.
    pub fn complete_background_activation() {
        let Some(display) = gdk::Display::default() else {
            return;
        };
        #[allow(deprecated)]
        if display.startup_notification_id().is_none() {
            return;
        }

        if display.backend().is_x11() {
            #[allow(deprecated)]
            if let Some(id) = display.startup_notification_id() {
                display.notify_startup_complete(id.as_str());
            }
            return;
        }

        for window in relm4::main_application().windows() {
            let name = window.widget_name();
            if name.as_str() == CLIPBOARD_CLAIM_NAME || name.as_str() == ACTIVATION_SINK_NAME {
                continue;
            }
            if window.is_visible()
                && window.is_mapped()
                && window.is_active()
                && !window_is_minimized(&window)
            {
                if let Some(surface) = window.surface()
                    && let Ok(toplevel) = surface.dynamic_cast::<gdk::Toplevel>()
                {
                    #[allow(deprecated)]
                    if let Some(id) = display.startup_notification_id() {
                        toplevel.set_startup_id(id.as_str());
                    }
                }
                return;
            }
        }

        present_activation_sink();
    }

    fn present_activation_sink() {
        let win = gtk::Window::builder()
            .decorated(false)
            .resizable(false)
            .default_width(1)
            .default_height(1)
            .title("")
            .can_focus(true)
            .build();
        let focus = gtk::Box::builder().can_focus(true).build();
        win.set_child(Some(&focus));
        win.set_titlebar(Some(&gtk::Box::new(gtk::Orientation::Horizontal, 0)));
        win.set_widget_name(ACTIVATION_SINK_NAME);
        win.set_opacity(0.0);

        win.connect_notify_local(Some("is-active"), {
            let win = win.clone();
            move |window, _| {
                if !window.is_active() {
                    return;
                }
                let win = win.clone();
                glib::idle_add_local_once(move || {
                    win.close();
                });
            }
        });
        win.connect_map({
            let focus = focus.clone();
            move |_| {
                focus.grab_focus();
            }
        });
        glib::timeout_add_local_once(Duration::from_millis(300), {
            let win = win.clone();
            move || {
                win.close();
            }
        });
        win.present();
    }

    pub fn copy_text_to_clipboard(text: &str) {
        if let Some(display) = gdk::Display::default()
            && display.backend().is_x11()
        {
            display.clipboard().set_text(text);
            for window in relm4::main_application().windows() {
                window.clipboard().set_text(text);
            }
            return;
        }
        // Mutter (and other compositors) cancel set_selection from a client
        // that is not the keyboard-focus client. GTK `is-active` fires on
        // present() before that, so claiming here would drop the OTP and
        // leave the previous clipboard contents in place.
        if clipboard_owner_is_focused() {
            if let Some(display) = gdk::Display::default() {
                display.clipboard().set_text(text);
            }
            for window in relm4::main_application().windows() {
                window.clipboard().set_text(text);
            }
            return;
        }
        claim_wayland_clipboard(text);
    }

    fn clipboard_owner_is_focused() -> bool {
        relm4::main_application().windows().iter().any(|window| {
            let name = window.widget_name();
            name.as_str() != CLIPBOARD_CLAIM_NAME
                && name.as_str() != ACTIVATION_SINK_NAME
                && window.is_visible()
                && window.is_mapped()
                && !window_is_minimized(window)
                && clipboard_window_is_focused(window)
        })
    }

    fn clipboard_window_is_focused(window: &gtk::Window) -> bool {
        let Some(surface) = window.surface() else {
            return false;
        };
        let Ok(toplevel) = surface.dynamic_cast::<gdk::Toplevel>() else {
            return false;
        };
        toplevel.state().contains(gdk::ToplevelState::FOCUSED)
    }

    fn take_wayland_activation_token() -> Option<glib::GString> {
        let display = gdk::Display::default()?;
        #[allow(deprecated)]
        display.startup_notification_id()
    }

    fn apply_wayland_activation_token(window: &gtk::Window, token: Option<&str>) {
        let Some(token) = token.filter(|token| !token.is_empty()) else {
            return;
        };
        window.set_startup_id(token);
        if let Some(surface) = window.surface()
            && let Ok(toplevel) = surface.dynamic_cast::<gdk::Toplevel>()
        {
            toplevel.set_startup_id(token);
        }
    }

    thread_local! {
        static WAYLAND_CLIPBOARD_CLAIM: RefCell<Option<gtk::Window>> =
            const { RefCell::new(None) };
        static WAYLAND_CLIPBOARD_TEXT: RefCell<String> = const { RefCell::new(String::new()) };
        static WAYLAND_CLIPBOARD_PUBLISHED: Cell<bool> = const { Cell::new(false) };
    }

    fn publish_wayland_clipboard(window: &gtk::Window) {
        let text = WAYLAND_CLIPBOARD_TEXT.with(|slot| slot.borrow().clone());
        if text.is_empty() {
            return;
        }
        if let Some(display) = gdk::Display::default() {
            display.clipboard().set_text(&text);
        }
        window.clipboard().set_text(&text);
        WAYLAND_CLIPBOARD_PUBLISHED.set(true);
    }

    fn close_wayland_clipboard_claim(window: &gtk::Window) {
        WAYLAND_CLIPBOARD_CLAIM.with(|slot| slot.borrow_mut().take());
        WAYLAND_CLIPBOARD_TEXT.with(|slot| slot.borrow_mut().clear());
        WAYLAND_CLIPBOARD_PUBLISHED.set(false);
        window.close();
    }

    /// Wayland ignores clipboard claims without a focused surface. Use a 1×1
    /// window plus the notification's xdg-activation token so the main UI can
    /// stay in the background.
    fn claim_wayland_clipboard(text: &str) {
        WAYLAND_CLIPBOARD_TEXT.with(|slot| {
            *slot.borrow_mut() = text.to_string();
        });
        let token = take_wayland_activation_token();
        if let Some(win) = WAYLAND_CLIPBOARD_CLAIM.with(|slot| slot.borrow().clone()) {
            apply_wayland_activation_token(&win, token.as_deref());
            win.present();
            if clipboard_window_is_focused(&win) {
                publish_wayland_clipboard(&win);
            }
            return;
        }

        WAYLAND_CLIPBOARD_PUBLISHED.set(false);

        let win = gtk::Window::builder()
            .decorated(false)
            .resizable(false)
            .default_width(1)
            .default_height(1)
            .title("")
            .can_focus(true)
            .focusable(true)
            .build();
        let focus = gtk::Box::builder().can_focus(true).focusable(true).build();
        win.set_child(Some(&focus));
        win.set_titlebar(Some(&gtk::Box::new(gtk::Orientation::Horizontal, 0)));
        win.set_application(Some(&relm4::main_application()));
        win.set_widget_name(CLIPBOARD_CLAIM_NAME);
        apply_wayland_activation_token(&win, token.as_deref());

        let try_publish = Rc::new({
            let win = win.clone();
            move || {
                if !clipboard_window_is_focused(&win) {
                    return;
                }
                let first = !WAYLAND_CLIPBOARD_PUBLISHED.get();
                publish_wayland_clipboard(&win);
                if !first {
                    return;
                }
                let win = win.clone();
                glib::timeout_add_local_once(Duration::from_millis(300), move || {
                    close_wayland_clipboard_claim(&win);
                });
            }
        });

        win.connect_notify_local(Some("is-active"), {
            let try_publish = Rc::clone(&try_publish);
            move |_, _| try_publish()
        });
        win.connect_map({
            let focus = focus.clone();
            let try_publish = Rc::clone(&try_publish);
            let token = token.clone();
            move |window| {
                apply_wayland_activation_token(window, token.as_deref());
                focus.grab_focus();
                try_publish();
            }
        });
        win.connect_realize({
            let try_publish = Rc::clone(&try_publish);
            let token = token.clone();
            move |window: &gtk::Window| {
                apply_wayland_activation_token(window, token.as_deref());
                if let Some(surface) = window.surface()
                    && let Ok(toplevel) = surface.dynamic_cast::<gdk::Toplevel>()
                {
                    toplevel.connect_notify_local(Some("state"), {
                        let try_publish = Rc::clone(&try_publish);
                        move |_, _| try_publish()
                    });
                }
                try_publish();
            }
        });
        glib::timeout_add_local_once(Duration::from_secs(2), {
            let win = win.clone();
            move || {
                let still_claiming = WAYLAND_CLIPBOARD_CLAIM.with(|slot| {
                    slot.borrow()
                        .as_ref()
                        .is_some_and(|claimed| claimed == &win)
                });
                if still_claiming && !WAYLAND_CLIPBOARD_PUBLISHED.get() {
                    close_wayland_clipboard_claim(&win);
                }
            }
        });

        WAYLAND_CLIPBOARD_CLAIM.with(|slot| {
            *slot.borrow_mut() = Some(win.clone());
        });
        win.present();
        try_publish();
    }

    pub fn send_new_mail_notification(envelope: &Envelope, otp: Option<&str>, prominent: bool) {
        let notification = gio::Notification::new(&notification_title(envelope));
        let body = notification_body(envelope, otp);
        notification.set_body(Some(&body));
        notification.set_icon(&gio::ThemedIcon::new("email.alcedo.Mail"));
        notification.set_priority(if prominent {
            gio::NotificationPriority::Normal
        } else {
            gio::NotificationPriority::Low
        });
        if let Some(code) = otp {
            super::set_pending_notification_otp(envelope.id.0, code);
        }
        notification.set_default_action_and_target_value(
            super::mail_notification_default_action(),
            Some(&envelope.id.0.to_variant()),
        );
        add_new_mail_action_buttons(&notification, envelope.id.0, otp.is_some());
        let id = super::mail_notification_id(envelope.id);
        super::PENDING_MAIL_NOTIFICATIONS.with(|slot| {
            slot.borrow_mut().insert(envelope.id.0);
        });
        let app = relm4::main_application();
        app.send_notification(Some(&id), &notification);
        app.withdraw_notification(NOTIFICATION_ID);
    }

    pub fn withdraw_message_notification(id: MessageId) {
        super::PENDING_MAIL_NOTIFICATIONS.with(|slot| {
            slot.borrow_mut().remove(&id.0);
        });
        let app = relm4::main_application();
        app.withdraw_notification(&super::mail_notification_id(id));
        if super::PENDING_MAIL_NOTIFICATIONS.with(|slot| slot.borrow().is_empty()) {
            app.withdraw_notification(NOTIFICATION_ID);
        }
    }

    pub fn withdraw_all_mail_notifications() {
        let ids =
            super::PENDING_MAIL_NOTIFICATIONS.with(|slot| std::mem::take(&mut *slot.borrow_mut()));
        let app = relm4::main_application();
        for id in ids {
            app.withdraw_notification(&super::mail_notification_id(MessageId(id)));
        }
        app.withdraw_notification(NOTIFICATION_ID);
    }

    pub fn send_named_notification(
        id: &str,
        title: &str,
        body: &str,
        open_message: Option<MessageId>,
    ) {
        let notification = gio::Notification::new(title);
        notification.set_body(Some(body));
        notification.set_icon(&gio::ThemedIcon::new("email.alcedo.Mail"));
        notification.set_priority(gio::NotificationPriority::Normal);
        if let Some(message_id) = open_message {
            notification.set_default_action_and_target_value(
                ACTION_OPEN_MESSAGE,
                Some(&message_id.0.to_variant()),
            );
        }
        relm4::main_application().send_notification(Some(id), &notification);
    }

    thread_local! {
        static LAST_LAUNCHER_STATE: Cell<Option<(u32, bool)>> = const { Cell::new(None) };
    }

    fn update_launcher(unread: u32, urgent: bool) {
        let state = Some((unread, urgent));
        if LAST_LAUNCHER_STATE.with(|last| last.replace(state)) == state {
            return;
        }

        let hints = glib::VariantDict::new(None);
        hints.insert("count", i64::from(unread));
        hints.insert("count-visible", unread > 0);
        hints.insert("urgent", urgent);
        let properties = hints.end();

        let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>) else {
            tracing::debug!("failed to connect to session bus for Unity launcher badge");
            return;
        };

        for uri in DESKTOP_URIS {
            // Unity expects (sa{sv}); a tuple of Variant would wrap the dict as (sv).
            let params = glib::Variant::tuple_from_iter([uri.to_variant(), properties.clone()]);
            if let Err(error) = bus.emit_signal(
                None,
                LAUNCHER_PATH,
                LAUNCHER_INTERFACE,
                "Update",
                Some(&params),
            ) {
                tracing::debug!(%error, uri, "failed to update Unity launcher badge");
            }
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use relm4::adw;
    use relm4::gtk;
    use relm4::gtk::prelude::{GtkWindowExt, IsA};

    use alcedo_core::{Envelope, MessageId};

    use super::{UnreadAttention, classify_unread_attention};

    pub fn window_is_minimized(_window: &impl IsA<gtk::Native>) -> bool {
        false
    }

    pub fn is_attending_main(window: &adw::ApplicationWindow) -> bool {
        window.is_active()
    }

    pub fn apply_unread(
        window: &adw::ApplicationWindow,
        previous: Option<u32>,
        current: u32,
    ) -> UnreadAttention {
        classify_unread_attention(previous, current, is_attending_main(window))
    }

    pub fn clear_attention(_window: &adw::ApplicationWindow, _current: u32) {}

    pub fn clear_all(_window: &adw::ApplicationWindow) {
        super::clear_pending_notification_otp();
    }

    pub fn copy_text_to_clipboard(_text: &str) {}

    pub fn complete_background_activation() {}

    pub fn send_new_mail_notification(_envelope: &Envelope, _otp: Option<&str>, _prominent: bool) {}

    pub fn withdraw_message_notification(_id: MessageId) {}

    pub fn withdraw_all_mail_notifications() {}

    pub fn send_named_notification(
        _id: &str,
        _title: &str,
        _body: &str,
        _open_message: Option<MessageId>,
    ) {
    }
}

pub use imp::{
    apply_unread, clear_all, clear_attention, complete_background_activation,
    copy_text_to_clipboard, is_attending_main, send_named_notification, send_new_mail_notification,
    window_is_minimized, withdraw_all_mail_notifications, withdraw_message_notification,
};

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn pending_otp_roundtrip() {
        clear_pending_notification_otp();
        set_pending_notification_otp(7, "482193");
        assert_eq!(pending_notification_otp(7).as_deref(), Some("482193"));
        assert!(!clear_pending_notification_otp_if(8));
        assert_eq!(pending_notification_otp(7).as_deref(), Some("482193"));
        set_pending_notification_otp(9, "111111");
        assert_eq!(pending_notification_otp(7).as_deref(), Some("482193"));
        assert_eq!(pending_notification_otp(9).as_deref(), Some("111111"));
        assert!(clear_pending_notification_otp_if(7));
        assert!(pending_notification_otp(7).is_none());
        assert_eq!(pending_notification_otp(9).as_deref(), Some("111111"));
        clear_pending_notification_otp();
        assert!(pending_notification_otp(9).is_none());
    }

    #[test]
    fn banner_click_opens_the_message() {
        assert_eq!(
            mail_notification_default_action(),
            crate::menu::ACTION_OPEN_MESSAGE
        );
    }

    #[test]
    fn each_button_runs_its_own_action() {
        let actions: Vec<_> = MailNotificationAction::buttons(true)
            .iter()
            .map(|button| notification_action_name(*button))
            .collect();
        assert_eq!(
            actions,
            [
                crate::menu::ACTION_COPY_VERIFICATION_CODE,
                crate::menu::ACTION_MARK_NOTIFIED_MESSAGE_READ,
                crate::menu::ACTION_DELETE_NOTIFIED_MESSAGE,
            ]
        );
    }
}
