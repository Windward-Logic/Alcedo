//! The app-side work of an extension that needs I/O, and what the app lets
//! it do. The bridge hands each [`HostExtension`] only the requests its
//! rules addressed to it (`Effect::Extension`), with a [`HostContext`] that
//! can reach that extension's page, its engine side, the toast and the
//! system browser, and nothing else.
//!
//! Payloads are the extension's business: neither this module nor the
//! bridge logs them.

use std::sync::Arc;

use alcedo_core::{ExtensionMessage, UiCommand};
use serde_json::Value;
use tauri::Url;

/// One extension's I/O side, built into the binary. Shared by the bridge
/// task and whatever `handle` spawns, so it is `Send + Sync`.
pub trait HostExtension: Send + Sync {
    /// The extension's name, as its messages carry it.
    fn name(&self) -> &'static str;

    /// A request from this extension's rules. Called on the bridge task:
    /// return quickly, and `tokio::spawn` slow work (the bridge task runs on
    /// the app's runtime).
    fn handle(&self, request: Value, ctx: HostContext);
}

/// What a host extension asks of the screen, sent back to the bridge task.
pub(crate) enum HostReply {
    /// A patch for the extension's page.
    ToWeb(Value),
    /// A toast with this text.
    Toast(String),
    /// Open this `http`/`https` page in the system browser.
    OpenUrl(Url),
    /// A payload for the extension's own rules (`ExtensionRules::host_replied`).
    ToRules(Value),
}

/// Where a context's replies go: the bridge task, tagged with the extension
/// it came from. Never holds the task alive.
pub(crate) type ReplySink = Arc<dyn Fn(&'static str, HostReply) + Send + Sync>;

/// What one host extension may do, for one request or later. Cheap to clone
/// and safe to move into a spawned task; once the app is closing, what it
/// sends is dropped.
#[derive(Clone)]
pub struct HostContext {
    extension: &'static str,
    engine: flume::Sender<UiCommand>,
    replies: ReplySink,
    /// The guide this app serves, as text; made once at start-up.
    guide_text: Arc<str>,
}

/// [`HostContext::open_url`] was given a link that is not a web page.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("only http and https pages open in the browser, not {scheme:?} links")]
pub struct NotAWebPage {
    pub scheme: String,
}

impl HostContext {
    pub(crate) fn new(
        extension: &'static str,
        engine: flume::Sender<UiCommand>,
        replies: ReplySink,
        guide_text: Arc<str>,
    ) -> Self {
        Self {
            extension,
            engine,
            replies,
            guide_text,
        }
    }

    /// Send `payload` to this extension's page.
    pub fn emit_to_web(&self, payload: Value) {
        (self.replies)(self.extension, HostReply::ToWeb(payload));
    }

    /// Tell this extension's rules `payload`, usually what a slow job found.
    /// The rules keep the state and decide what the screen shows; they answer
    /// in `ExtensionRules::host_replied`. Once the app is closing, it is
    /// dropped.
    pub fn tell_rules(&self, payload: Value) {
        (self.replies)(self.extension, HostReply::ToRules(payload));
    }

    /// The plain text of the help guide this app serves: the bundled page
    /// and every extension's sections. The same text for every call.
    pub fn help_guide_text(&self) -> Arc<str> {
        self.guide_text.clone()
    }

    /// Send `payload` to this extension's engine side.
    pub fn send_engine(&self, payload: Value) {
        let command = UiCommand::Extension(ExtensionMessage {
            extension: self.extension.to_string(),
            payload,
        });
        if self.engine.send(command).is_err() {
            tracing::warn!(
                extension = self.extension,
                "mail engine is gone; command dropped"
            );
        }
    }

    /// Open `url` in the system browser. Only web pages: any other scheme
    /// (a file, a script, the app's own) is refused.
    pub fn open_url(&self, url: Url) -> Result<(), NotAWebPage> {
        if !is_web_page(&url) {
            tracing::warn!(
                extension = self.extension,
                scheme = url.scheme(),
                "extension link not opened"
            );
            return Err(NotAWebPage {
                scheme: url.scheme().to_string(),
            });
        }
        (self.replies)(self.extension, HostReply::OpenUrl(url));
        Ok(())
    }

    /// Show a toast with `text`.
    pub fn toast(&self, text: String) {
        (self.replies)(self.extension, HostReply::Toast(text));
    }
}

fn is_web_page(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[test]
    fn open_url_refuses_non_http_schemes() {
        let opened: Arc<Mutex<Vec<String>>> = Arc::default();
        let seen = opened.clone();
        let replies: ReplySink = Arc::new(move |_, reply| {
            if let HostReply::OpenUrl(url) = reply {
                seen.lock().unwrap().push(url.to_string());
            }
        });
        let (engine, _commands) = flume::unbounded();
        let ctx = HostContext::new("a", engine, replies, Arc::from(""));

        for link in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "alcedo-mail://localhost/x",
        ] {
            let refused = ctx.open_url(Url::parse(link).unwrap());
            assert!(refused.is_err(), "{link} refused");
        }
        ctx.open_url(Url::parse("https://example.org/a").unwrap())
            .expect("a web page opens");

        assert_eq!(*opened.lock().unwrap(), ["https://example.org/a"]);
    }
}
