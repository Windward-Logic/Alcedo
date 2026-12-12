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
