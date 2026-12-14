//! New-mail toasts with buttons on Windows (WinRT `ToastNotification`).
//!
//! Read from docs/source, not run: only `cargo check` for
//! `x86_64-pc-windows-gnu` reaches the WinRT half on the build machine.
//! An unpackaged app needs a registered AppUserModelID (a Start-menu shortcut
//! carrying it, made by the installer) for its toasts to show under its own
//! name; a click is heard only while the app runs (no COM activator yet).
//!
//! The toast's XML and the arguments a click brings back are plain text
//! rules, compiled on every system so they are tested here too. Each toast is
//! tagged with this run's number in the group [`GROUP`]; a button's
//! arguments are `"<number>:<key>"`, the toast's own click is `"<number>:default"`.

/// The group every new-mail toast belongs to, so they can be withdrawn
/// together.
pub const GROUP: &str = "mail";

/// A button on a toast: the fixed key it reports, and its text.
#[derive(Clone, Copy, Debug)]
pub struct ToastButton<'a> {
    pub key: &'a str,
    pub label: &'a str,
}

/// One toast to show.
#[derive(Clone, Copy, Debug)]
pub struct Toast<'a> {
    /// This run's number for it.
    pub number: u32,
    pub title: &'a str,
    /// One or two lines.
    pub body: &'a str,
    pub buttons: &'a [ToastButton<'a>],
    /// The newest pops up; older ones go straight to the Action Center
    /// (GNOME's normal and low priority).
    pub is_prominent: bool,
}

/// The toast's XML. Every text from a mail (sender, subject) and every label
/// is escaped, so a subject can never add XML of its own.
pub fn toast_xml(toast: &Toast<'_>) -> String {
    let number = toast.number;
    let mut xml = format!(
        "<toast launch=\"{number}:default\" activationType=\"foreground\">\
         <visual><binding template=\"ToastGeneric\"><text>{}</text>",
        escape(toast.title)
    );
    // ToastGeneric shows at most three lines: the title and two of the body.
    for line in toast.body.splitn(2, '\n') {
        xml.push_str(&format!("<text>{}</text>", escape(line)));
    }
    xml.push_str("</binding></visual>");
    if !toast.buttons.is_empty() {
        xml.push_str("<actions>");
        for button in toast.buttons {
            xml.push_str(&format!(
                "<action content=\"{}\" arguments=\"{number}:{}\" activationType=\"foreground\"/>",
                escape(button.label),
                escape(button.key)
            ));
        }
        xml.push_str("</actions>");
    }
    xml.push_str("</toast>");
    xml
}

/// The number and key of a click's arguments; `None` for anything this app
/// did not write.
pub fn parse_arguments(arguments: &str) -> Option<(u32, &str)> {
    let (number, key) = arguments.split_once(':')?;
    let number = number.parse().ok()?;
    (!key.is_empty()).then_some((number, key))
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // XML 1.0 refuses other control characters; a subject may hold them.
            ch if ch.is_control() && !matches!(ch, '\t' | '\n' | '\r') => out.push(' '),
            ch => out.push(ch),
        }
    }
    out
}

/// What a toast told the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToastEvent {
    /// The toast or one of its buttons was clicked.
    Clicked { number: u32, key: String },
    /// The person closed it.
    Dismissed { number: u32 },
}

#[cfg(windows)]
pub use winrt::Toasts;

#[cfg(windows)]
mod winrt {
    use std::collections::HashMap;
    use std::sync::Arc;

    use windows::Data::Xml::Dom::XmlDocument;
    use windows::Foundation::TypedEventHandler;
    use windows::UI::Notifications::{
        ToastActivatedEventArgs, ToastDismissalReason, ToastDismissedEventArgs, ToastNotification,
        ToastNotificationManager,
    };
    use windows::core::{HSTRING, IInspectable, Interface, Result};

    use super::{GROUP, Toast, ToastEvent, parse_arguments, toast_xml};

    type OnEvent = Arc<dyn Fn(ToastEvent) + Send + Sync>;

    /// A toast on show, kept so its handlers live as long as it does.
    struct Shown {
        toast: ToastNotification,
        activated: i64,
        dismissed: i64,
    }

    /// This run's toasts. Owned by one caller (the desktop's notifier seam);
    /// the handlers run on a WinRT thread and only call `on_event`.
    pub struct Toasts {
        app_id: HSTRING,
        group: HSTRING,
        shown: HashMap<u32, Shown>,
        on_event: OnEvent,
    }

    impl Toasts {
        /// `app_id` is the AppUserModelID the installer registers.
        pub fn new(app_id: &str, on_event: impl Fn(ToastEvent) + Send + Sync + 'static) -> Self {
            Self {
                app_id: HSTRING::from(app_id),
                group: HSTRING::from(GROUP),
                shown: HashMap::new(),
                on_event: Arc::new(on_event),
            }
        }

        pub fn show(&mut self, toast: &Toast<'_>) -> Result<()> {
            let document = XmlDocument::new()?;
            document.LoadXml(&HSTRING::from(toast_xml(toast)))?;
            let notification = ToastNotification::CreateToastNotification(&document)?;
            notification.SetTag(&HSTRING::from(toast.number.to_string()))?;
            notification.SetGroup(&self.group)?;
            notification.SetSuppressPopup(!toast.is_prominent)?;
            let activated = notification.Activated(&TypedEventHandler::<
                ToastNotification,
                IInspectable,
            >::new({
                let on_event = Arc::clone(&self.on_event);
                move |_, args| {
                    let Some(args) = args.as_ref() else {
                        return Ok(());
                    };
                    let arguments = args.cast::<ToastActivatedEventArgs>()?.Arguments()?;
                    let arguments = arguments.to_string();
                    if let Some((number, key)) = parse_arguments(&arguments) {
                        on_event(ToastEvent::Clicked {
                            number,
                            key: key.to_owned(),
                        });
                    }
                    Ok(())
                }
            }))?;
            let number = toast.number;
            let dismissed = notification.Dismissed(&TypedEventHandler::<
                ToastNotification,
                ToastDismissedEventArgs,
            >::new({
                let on_event = Arc::clone(&self.on_event);
                move |_, args| {
                    // Hidden by the app or timed out into the Action Center:
                    // still there, or already forgotten by the app.
                    let by_the_person = args
                        .as_ref()
                        .and_then(|args| args.Reason().ok())
                        .is_some_and(|reason| reason == ToastDismissalReason::UserCanceled);
                    if by_the_person {
                        on_event(ToastEvent::Dismissed { number });
                    }
                    Ok(())
                }
            }))?;
            ToastNotificationManager::CreateToastNotifierWithId(&self.app_id)?
                .Show(&notification)?;
            if let Some(old) = self.shown.insert(
                number,
                Shown {
                    toast: notification,
                    activated,
                    dismissed,
                },
            ) {
                forget(old);
            }
            Ok(())
        }

        /// Takes one toast down, from the screen or the Action Center.
        pub fn withdraw(&mut self, number: u32) -> Result<()> {
            if let Some(shown) = self.shown.remove(&number) {
                forget(shown);
            }
            ToastNotificationManager::History()?.RemoveGroupedTagWithId(
                &HSTRING::from(number.to_string()),
                &self.group,
                &self.app_id,
            )
        }

        pub fn withdraw_all(&mut self) -> Result<()> {
            for (_, shown) in self.shown.drain() {
                forget(shown);
            }
            ToastNotificationManager::History()?.RemoveGroupWithId(&self.group, &self.app_id)
        }
    }

    fn forget(shown: Shown) {
        // A handler left on a toast the app no longer keeps would still fire.
        let _ = shown.toast.RemoveActivated(shown.activated);
        let _ = shown.toast.RemoveDismissed(shown.dismissed);
    }

    // The desktop's seams must be `Send`; checked here, where the cross
    // check reaches.
    const _: fn() = || {
        fn is_send<T: Send>() {}
        is_send::<Toasts>();
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUTTONS: [ToastButton<'static>; 2] = [
        ToastButton {
            key: "mark-read",
            label: "Mark as read",
        },
        ToastButton {
            key: "delete",
            label: "Delete",
        },
    ];

    fn toast<'a>(title: &'a str, body: &'a str, buttons: &'a [ToastButton<'a>]) -> Toast<'a> {
        Toast {
            number: 7,
            title,
            body,
            buttons,
            is_prominent: true,
        }
    }

    #[test]
    fn a_subject_cannot_add_xml_of_its_own() {
        let xml = toast_xml(&toast(
            "Sam <sam@example.com>",
            "</text><action arguments=\"7:delete\"/> & \"more\"",
            &[],
        ));
        assert_eq!(xml.matches("<action").count(), 0, "{xml}");
        assert!(xml.contains("Sam &lt;sam@example.com&gt;"), "{xml}");
        assert!(
            xml.contains(
                "&lt;/text&gt;&lt;action arguments=&quot;7:delete&quot;/&gt; &amp; &quot;more&quot;"
            ),
            "{xml}"
        );
    }

    #[test]
    fn each_button_reports_its_number_and_key() {
        let xml = toast_xml(&toast("Carol", "Lunch?", &BUTTONS));
        assert!(xml.starts_with("<toast launch=\"7:default\""), "{xml}");
        assert!(
            xml.contains("<action content=\"Mark as read\" arguments=\"7:mark-read\""),
            "{xml}"
        );
        assert!(
            xml.contains("<action content=\"Delete\" arguments=\"7:delete\""),
            "{xml}"
        );
    }

    #[test]
    fn a_toast_with_no_buttons_has_no_actions() {
        assert!(!toast_xml(&toast("Carol", "Lunch?", &[])).contains("<actions>"));
    }

    #[test]
    fn a_code_shows_on_its_own_line() {
        let xml = toast_xml(&toast("Sign-in", "Verification code\n482 913", &[]));
        assert!(
            xml.contains("<text>Sign-in</text><text>Verification code</text><text>482 913</text>"),
            "{xml}"
        );
    }

    #[test]
    fn control_characters_in_a_subject_become_spaces() {
        let xml = toast_xml(&toast("Carol", "a\u{1}b", &[]));
        assert!(xml.contains("<text>a b</text>"), "{xml}");
    }

    #[test]
    fn only_arguments_this_app_writes_are_read() {
        assert_eq!(parse_arguments("7:default"), Some((7, "default")));
        assert_eq!(parse_arguments("12:mark-read"), Some((12, "mark-read")));
        for foreign in ["", "7", "7:", ":copy", "x:copy", "-1:copy"] {
            assert_eq!(parse_arguments(foreign), None, "{foreign:?}");
        }
    }
}
