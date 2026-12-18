//! WebKitGTK settings for the app's windows that Tauri does not offer.
//!
//! Tauri has two IPC routes. The page's `invoke` uses the `ipc:` scheme, a
//! `fetch` whose `Origin` header WebKit writes and no page can change. The
//! other, `window.webkit.messageHandlers.ipc` (Tauri's fallback when that
//! fetch fails), is open to every frame of the window, and its headers are
//! whatever the sender writes, `Origin` included; WebKitGTK does not tell the
//! handler which frame sent a message (open item 9). The app's page never
//! needs the fallback on Linux, so the route is closed and the origin guard
//! reads an `Origin` that WebKit wrote.
//!
//! The guard also reads the window's address. Tauri's `on_navigation` cannot
//! tell the main frame from a frame, so the window refuses, here, any page
//! but the app's own as its main document (open item 10).

#[cfg(target_os = "linux")]
use tauri::Url;

#[cfg(target_os = "linux")]
use crate::webview_policy::{TrustedOrigins, may_show_in_main_frame};

/// Which page a window may show as its whole document.
#[cfg(target_os = "linux")]
pub enum MainFrameRule {
    /// A mail or composer window: the app's own pages.
    AppPages(TrustedOrigins),
    /// The help window: its one page (`may_show_in_help_window`), at a
    /// bundled topic or one of the sections extensions added to it.
    HelpPage(alcedo_app::help_sections::HelpPageSections),
}

/// Close the postMessage IPC route of `window`; the `ipc:` route stays.
#[cfg(target_os = "linux")]
pub fn close_post_message_route(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    use webkit2gtk::{UserContentManagerExt, WebViewExt};

    window.with_webview(|webview| {
        let Some(manager) = webview.inner().user_content_manager() else {
            tracing::error!("no user content manager; the postMessage IPC route stays open");
            return;
        };
        manager.unregister_script_message_handler(POST_MESSAGE_HANDLER);
        tracing::debug!("postMessage IPC route closed");
    })
}

/// The name wry registers its message handler under.
#[cfg(target_os = "linux")]
const POST_MESSAGE_HANDLER: &str = "ipc";

/// Refuse any page but the ones `rule` allows as the whole window of
/// `window`: the app's own pages, or the help page in the help window.
///
/// Tauri's `on_navigation` gets only a URL, for the main frame and every
/// frame alike, so the rule that lets a mail document load in a frame let it
/// load as the whole window too, where Tauri gives it `invoke` and its key.
/// WebKitGTK says which frame a load is for in one place only: the policy
/// decision on the response of the main frame's own document. Anything there
/// but an app page is ignored, so the window's address, which the origin
/// guard reads, only ever names an app page (open item 10).
#[cfg(target_os = "linux")]
pub fn refuse_foreign_main_frame(
    window: &tauri::WebviewWindow,
    rule: MainFrameRule,
) -> tauri::Result<()> {
    use gtk::glib::prelude::Cast;
    use webkit2gtk::{
        PolicyDecisionExt, PolicyDecisionType, ResponsePolicyDecision, ResponsePolicyDecisionExt,
        URIResponseExt, WebViewExt,
    };

    window.with_webview(move |webview| {
        // wry answers every navigation decision itself and leaves the
        // response decisions alone, so this handler sees each of those.
        webview
            .inner()
            .connect_decide_policy(move |_, decision, kind| {
                if kind != PolicyDecisionType::Response {
                    return false;
                }
                let Some(response) = decision.downcast_ref::<ResponsePolicyDecision>() else {
                    return false;
                };
                if !response.is_main_frame_main_resource() {
                    return false;
                }
                let shown = response
                    .response()
                    .and_then(|response| response.uri())
                    .and_then(|uri| Url::parse(&uri).ok());
                if shown.as_ref().is_some_and(|url| rule.allows(url)) {
                    return false;
                }
                tracing::warn!(
                    scheme = shown.as_ref().map(Url::scheme),
                    "refused as the whole window: not a page this window may show"
                );
                decision.ignore();
                true
            });
    })
}

#[cfg(target_os = "linux")]
impl MainFrameRule {
    fn allows(&self, url: &Url) -> bool {
        match self {
            Self::AppPages(trusted) => may_show_app_page(url, trusted),
            Self::HelpPage(sections) => {
                crate::webview_policy::may_show_in_help_window(url, sections)
            }
        }
    }
}

/// [`may_show_in_main_frame`], plus the guard check's probe page in a debug
/// build (`e2e_guard.rs`), which must load as the whole window to show the
/// origin guard refusing it. The help window never gets the probe.
#[cfg(target_os = "linux")]
fn may_show_app_page(url: &Url, trusted: &TrustedOrigins) -> bool {
    #[cfg(debug_assertions)]
    if crate::e2e_guard::is_probe_page(url) {
        return true;
    }
    may_show_in_main_frame(url, trusted)
}
