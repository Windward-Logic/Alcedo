//! New-mail notifications with buttons on macOS (`UNUserNotificationCenter`).
//!
//! Read from docs/source, not run: only `cargo check` for
//! `x86_64-apple-darwin` reaches the AppKit half on the build machine.
//! `currentNotificationCenter` throws (an Objective-C exception, which ends
//! the process) unless the app runs from a bundle with a bundle id, so
//! [`MacNotifications::new`] gives `None` outside an `.app`.
//!
//! The rules that are plain text (request ids, the category of a set of
//! buttons, the bundle check) are compiled on every system and tested here.
//! Each request is `alcedo-mail-<number>`; a button's identifier is its key;
//! the banner click comes back as `default`.

use std::path::Path;

/// The prefix of every request id this app makes.
const REQUEST_PREFIX: &str = "alcedo-mail-";

/// A button on a notification: the fixed key it reports, and its text.
#[derive(Clone, Copy, Debug)]
pub struct MacButton<'a> {
    pub key: &'a str,
    pub label: &'a str,
}

/// One notification to show.
#[derive(Clone, Copy, Debug)]
pub struct MacNotification<'a> {
    /// This run's number for it.
    pub number: u32,
    pub title: &'a str,
    pub body: &'a str,
    pub buttons: &'a [MacButton<'a>],
    /// Older ones are passive (no banner, no sound): GNOME's low priority.
    pub is_prominent: bool,
}

/// What a notification told the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MacEvent {
    Clicked { number: u32, key: String },
    Dismissed { number: u32 },
}

/// Whether `exe` runs from inside an app bundle (`X.app/Contents/MacOS/x`).
pub fn is_inside_app_bundle(exe: &Path) -> bool {
    let mut parts = exe.ancestors().skip(1);
    let (Some(macos), Some(contents), Some(bundle)) = (parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    let name = |path: &Path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
    };
    name(macos).as_deref() == Some("MacOS")
        && name(contents).as_deref() == Some("Contents")
        && name(bundle).is_some_and(|name| name.ends_with(".app"))
}

pub fn request_id(number: u32) -> String {
    format!("{REQUEST_PREFIX}{number}")
}

/// The number of a request this app made; `None` for anything else.
pub fn number_of(request_id: &str) -> Option<u32> {
    request_id.strip_prefix(REQUEST_PREFIX)?.parse().ok()
}

/// One category per set of buttons, named by their keys.
pub fn category_id(buttons: &[MacButton<'_>]) -> String {
    let keys: Vec<&str> = buttons.iter().map(|button| button.key).collect();
    format!("alcedo-mail:{}", keys.join(","))
}

#[cfg(target_os = "macos")]
pub use appkit::MacNotifications;

#[cfg(target_os = "macos")]
mod appkit {
    use std::collections::{BTreeMap, HashSet};
    use std::sync::Once;

    use block2::{DynBlock, RcBlock};
    use objc2::rc::Retained;
    use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send, sel};
    use objc2_foundation::{NSArray, NSError, NSSet, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationAction,
        UNNotificationActionOptions, UNNotificationCategory, UNNotificationCategoryOptions,
        UNNotificationDefaultActionIdentifier, UNNotificationDismissActionIdentifier,
        UNNotificationInterruptionLevel, UNNotificationPresentationOptions, UNNotificationRequest,
        UNNotificationResponse, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
    };

    use super::{
        MacButton, MacEvent, MacNotification, category_id, is_inside_app_bundle, number_of,
        request_id,
    };

    type OnEvent = Box<dyn Fn(MacEvent) + Send + Sync>;

    struct DelegateIvars {
        on_event: OnEvent,
    }

    define_class!(
        // The center calls it on a queue of its own.
        #[unsafe(super(NSObject))]
        #[name = "AlcedoNotificationDelegate"]
        #[ivars = DelegateIvars]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl UNUserNotificationCenterDelegate for Delegate {
            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn did_receive(
                &self,
                _center: &UNUserNotificationCenter,
                response: &UNNotificationResponse,
                completion_handler: &DynBlock<dyn Fn()>,
            ) {
                let request = response.notification().request().identifier().to_string();
                if let Some(number) = number_of(&request) {
                    let action = response.actionIdentifier();
                    // SAFETY: framework constants, valid for the whole run.
                    let (default, dismiss) = unsafe {
                        (
                            UNNotificationDefaultActionIdentifier,
                            UNNotificationDismissActionIdentifier,
                        )
                    };
                    let event = if &*action == default {
                        MacEvent::Clicked {
                            number,
                            key: "default".to_owned(),
                        }
                    } else if &*action == dismiss {
                        MacEvent::Dismissed { number }
                    } else {
                        MacEvent::Clicked {
                            number,
                            key: action.to_string(),
                        }
                    };
                    (self.ivars().on_event)(event);
                }
                completion_handler.call(());
            }

            /// Shown even while the app is the active one: the app only asks
            /// when its main window is not attended (hidden in the tray).
            #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
            fn will_present(
                &self,
                _center: &UNUserNotificationCenter,
                _notification: &UNNotification,
                completion_handler: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
            ) {
                completion_handler.call((UNNotificationPresentationOptions::Banner
                    | UNNotificationPresentationOptions::List
                    | UNNotificationPresentationOptions::Sound,));
            }
        }
    );

    impl Delegate {
        fn new(on_event: OnEvent) -> Retained<Self> {
            let this = Self::alloc().set_ivars(DelegateIvars { on_event });
            // SAFETY: NSObject's `init` on a fresh allocation.
            unsafe { msg_send![super(this), init] }
        }
    }

    static DELEGATE: Once = Once::new();
    static ASK_PERMISSION: Once = Once::new();

    /// This run's notifications. Keeps no Objective-C object (the center is
    /// a singleton fetched per call), so it can move to the bridge's thread.
    pub struct MacNotifications {
        shown: HashSet<u32>,
        /// Every category registered so far, by id, with its buttons.
        categories: BTreeMap<String, Vec<(String, String)>>,
    }

    impl MacNotifications {
        /// `None` when the app does not run from a bundle (a `cargo run`
        /// binary): the center would throw. The app makes one per run: only
        /// the first call's `on_event` becomes the center's delegate.
        pub fn new(on_event: impl Fn(MacEvent) + Send + Sync + 'static) -> Option<Self> {
            let exe = std::env::current_exe().ok()?;
            if !is_inside_app_bundle(&exe) {
                return None;
            }
            DELEGATE.call_once(|| {
                let delegate = Delegate::new(Box::new(on_event));
                UNUserNotificationCenter::currentNotificationCenter()
                    .setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
                // The center holds its delegate weakly; it lives for the run.
                std::mem::forget(delegate);
            });
            Some(Self {
                shown: HashSet::new(),
                categories: BTreeMap::new(),
            })
        }

        pub fn show(&mut self, notification: &MacNotification<'_>) {
            let center = UNUserNotificationCenter::currentNotificationCenter();
            ASK_PERMISSION.call_once(|| {
                let answered = RcBlock::new(|_granted: Bool, _error: *mut NSError| {});
                center.requestAuthorizationWithOptions_completionHandler(
                    UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
                    &answered,
                );
            });
            let category = self.register_category(&center, notification.buttons);
            let content = UNMutableNotificationContent::new();
            content.setTitle(&NSString::from_str(notification.title));
            content.setBody(&NSString::from_str(notification.body));
            content.setCategoryIdentifier(&NSString::from_str(&category));
            // macOS 12 and later; asking an older one would throw.
            if !notification.is_prominent && content.respondsToSelector(sel!(setInterruptionLevel:))
            {
                content.setInterruptionLevel(UNNotificationInterruptionLevel::Passive);
            }
            let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
                &NSString::from_str(&request_id(notification.number)),
                &content,
                None,
            );
            center.addNotificationRequest_withCompletionHandler(&request, None);
            self.shown.insert(notification.number);
        }

        pub fn withdraw(&mut self, number: u32) {
            self.shown.remove(&number);
            remove(&[request_id(number)]);
        }

        pub fn withdraw_all(&mut self) {
            let ids: Vec<String> = self.shown.drain().map(request_id).collect();
            remove(&ids);
        }

        /// The category for these buttons, registered with the center the
        /// first time it is needed (the center replaces the whole set).
        fn register_category(
            &mut self,
            center: &UNUserNotificationCenter,
            buttons: &[MacButton<'_>],
        ) -> String {
            let id = category_id(buttons);
            if self.categories.contains_key(&id) {
                return id;
            }
            let keys = buttons
                .iter()
                .map(|button| (button.key.to_owned(), button.label.to_owned()))
                .collect();
            self.categories.insert(id.clone(), keys);
            let categories: Vec<Retained<UNNotificationCategory>> = self
                .categories
                .iter()
                .map(|(id, buttons)| category(id, buttons))
                .collect();
            center.setNotificationCategories(&NSSet::from_retained_slice(&categories));
            id
        }
    }

    fn category(id: &str, buttons: &[(String, String)]) -> Retained<UNNotificationCategory> {
        let actions: Vec<Retained<UNNotificationAction>> = buttons
            .iter()
            .map(|(key, label)| {
                let options = if key == "delete" {
                    UNNotificationActionOptions::Destructive
                } else {
                    UNNotificationActionOptions::empty()
                };
                UNNotificationAction::actionWithIdentifier_title_options(
                    &NSString::from_str(key),
                    &NSString::from_str(label),
                    options,
                )
            })
            .collect();
        UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
            &NSString::from_str(id),
            &NSArray::from_retained_slice(&actions),
            &NSArray::new(),
            // So a close by the person comes back as a dismiss.
            UNNotificationCategoryOptions::CustomDismissAction,
        )
    }

    fn remove(ids: &[String]) {
        if ids.is_empty() {
            return;
        }
        let ids: Vec<Retained<NSString>> = ids.iter().map(|id| NSString::from_str(id)).collect();
        let ids = NSArray::from_retained_slice(&ids);
        let center = UNUserNotificationCenter::currentNotificationCenter();
        center.removeDeliveredNotificationsWithIdentifiers(&ids);
        center.removePendingNotificationRequestsWithIdentifiers(&ids);
    }

    const _: fn() = || {
        fn is_send<T: Send>() {}
        is_send::<MacNotifications>();
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_binary_inside_an_app_bundle_may_use_the_center() {
        assert!(is_inside_app_bundle(Path::new(
            "/Applications/Alcedo.app/Contents/MacOS/alcedo-desktop"
        )));
        for bare in [
            "/Users/a/alcedo/target/debug/alcedo-desktop",
            "/Applications/Alcedo/Contents/MacOS/alcedo-desktop",
            "/Contents/MacOS/alcedo-desktop",
            "alcedo-desktop",
        ] {
            assert!(!is_inside_app_bundle(Path::new(bare)), "{bare}");
        }
    }

    #[test]
    fn only_request_ids_this_app_made_are_read() {
        assert_eq!(number_of(&request_id(42)), Some(42));
        for foreign in ["", "alcedo-mail-", "alcedo-mail-x", "other-42", "42"] {
            assert_eq!(number_of(foreign), None, "{foreign:?}");
        }
    }

    #[test]
    fn a_set_of_buttons_has_one_category() {
        let button = |key| MacButton {
            key,
            label: "label",
        };
        let with_code = [button("copy"), button("mark-read"), button("delete")];
        let without = [button("mark-read"), button("delete")];
        assert_eq!(category_id(&with_code), "alcedo-mail:copy,mark-read,delete");
        assert_ne!(category_id(&with_code), category_id(&without));
        assert_eq!(category_id(&[]), "alcedo-mail:");
    }
}
