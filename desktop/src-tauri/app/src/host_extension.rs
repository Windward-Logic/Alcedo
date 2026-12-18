//! The app-side work of an extension that needs I/O, and what the app lets
//! it do. The bridge hands each [`HostExtension`] only the requests its
//! rules addressed to it (`Effect::Extension`), with a [`HostContext`] that
//! can reach that extension's page, its engine side, the toast and the
//! system browser, and nothing else.
//!
//! Payloads are the extension's business: neither this module nor the
//! bridge logs them. Nor a picked file's path, which only the extension's
//! host side is handed.

use std::path::{Path, PathBuf};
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
    /// Ask the person for one file with the open dialog; `done` hears the
    /// answer ([`HostContext::pick_file`]).
    PickFile {
        pick: FilePick,
        done: PickAnswerDone,
    },
}

/// Told how an extension's file pick ended; called once, on the bridge task:
/// return quickly, and move slow work (reading the file) off it.
pub type PickAnswerDone = Box<dyn FnOnce(PickAnswer) + Send>;

/// How an extension's file pick ended.
#[derive(Debug, PartialEq, Eq)]
pub enum PickAnswer {
    /// The file the person chose. For the extension's host side only: never
    /// put it in a page payload, a toast or a log.
    Chosen(PathBuf),
    /// The dialog was closed without a file.
    Cancelled,
    /// An extension's file dialog is already open over the window; nothing
    /// was shown.
    Busy,
}

/// The most file extensions one pick may offer.
pub const PICK_EXTENSIONS_MAX: usize = 8;
/// The longest file extension a pick may offer, in letters.
pub const PICK_EXTENSION_MAX_LEN: usize = 16;
/// The longest title or filter name of a pick, in characters.
pub const PICK_TEXT_MAX_CHARS: usize = 200;

/// What an extension asks the open dialog for: one file, of these types.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePick {
    title: String,
    filter_name: String,
    /// Lower case, without the dot.
    extensions: Vec<String>,
}

/// [`FilePick::new`] was given something the dialog cannot show.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum BadFilePick {
    #[error(
        "a file pick needs a title and a filter name of at most {PICK_TEXT_MAX_CHARS} characters"
    )]
    Text,
    #[error("a file pick offers 1 to {PICK_EXTENSIONS_MAX} file extensions")]
    ExtensionCount,
    #[error("a file extension is 1 to {PICK_EXTENSION_MAX_LEN} ASCII letters or digits")]
    Extension,
}

impl FilePick {
    /// The dialog titled `title`, offering only files whose extension is one
    /// of `extensions` (a leading dot is dropped, case is ignored), under the
    /// filter name `filter_name`.
    pub fn new(
        title: impl Into<String>,
        filter_name: impl Into<String>,
        extensions: &[&str],
    ) -> Result<Self, BadFilePick> {
        let (title, filter_name) = (title.into(), filter_name.into());
        let is_text =
            |text: &str| !text.trim().is_empty() && text.chars().count() <= PICK_TEXT_MAX_CHARS;
        if !is_text(&title) || !is_text(&filter_name) {
            return Err(BadFilePick::Text);
        }
        if extensions.is_empty() || extensions.len() > PICK_EXTENSIONS_MAX {
            return Err(BadFilePick::ExtensionCount);
        }
        let extensions = extensions
            .iter()
            .map(|extension| pick_extension(extension).ok_or(BadFilePick::Extension))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            title,
            filter_name,
            extensions,
        })
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn filter_name(&self) -> &str {
        &self.filter_name
    }

    /// The extensions offered, lower case, without the dot.
    pub fn extensions(&self) -> &[String] {
        &self.extensions
    }

    /// Whether the filter offers `path`: its extension, in any case, is one
    /// of the pick's.
    pub fn matches(&self, path: &Path) -> bool {
        path.extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                self.extensions
                    .iter()
                    .any(|offered| offered.eq_ignore_ascii_case(extension))
            })
    }
}

/// `extension` as a filter keeps it: lower case, without a leading dot, or
/// `None` when it is not 1 to [`PICK_EXTENSION_MAX_LEN`] letters or digits.
fn pick_extension(extension: &str) -> Option<String> {
    let bare = extension.strip_prefix('.').unwrap_or(extension);
    let is_plain = !bare.is_empty()
        && bare.len() <= PICK_EXTENSION_MAX_LEN
        && bare.chars().all(|c| c.is_ascii_alphanumeric());
    is_plain.then(|| bare.to_ascii_lowercase())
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

    /// Ask the person for one file with the system's open dialog over the
    /// main window, offering only `pick`'s file types. `done` hears the
    /// chosen file, or that the dialog was closed, or `Busy` at once when an
    /// extension's dialog is already open. The path is this host side's
    /// alone: the page never learns it unless the extension sends it, which
    /// it must not. Once the app is closing, `done` is never called.
    pub fn pick_file(&self, pick: FilePick, done: impl FnOnce(PickAnswer) + Send + 'static) {
        (self.replies)(
            self.extension,
            HostReply::PickFile {
                pick,
                done: Box::new(done),
            },
        );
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

    #[test]
    fn a_file_pick_offers_only_plain_extensions_and_matches_them_in_any_case() {
        let pick = FilePick::new("Add calendar", "Calendar files", &[".ICS", "ifb"]).unwrap();
        assert_eq!(pick.extensions(), ["ics", "ifb"], "no dot, lower case");
        for (file, offered) in [
            ("/x/a.ics", true),
            ("/x/B.ICS", true),
            ("/x/c.ifb", true),
            ("/x/d.ics.txt", false),
            ("/x/ics", false),
            ("/x/e.", false),
        ] {
            assert_eq!(pick.matches(Path::new(file)), offered, "{file}");
        }

        let nine: Vec<String> = (0..=PICK_EXTENSIONS_MAX).map(|n| format!("e{n}")).collect();
        let nine: Vec<&str> = nine.iter().map(String::as_str).collect();
        let long = "a".repeat(PICK_EXTENSION_MAX_LEN + 1);
        let long_title = "t".repeat(PICK_TEXT_MAX_CHARS + 1);
        let refused: [(&str, &str, &[&str], BadFilePick); 7] = [
            ("T", "N", &[], BadFilePick::ExtensionCount),
            ("T", "N", &nine, BadFilePick::ExtensionCount),
            ("T", "N", &["*"], BadFilePick::Extension),
            ("T", "N", &["ics;*"], BadFilePick::Extension),
            ("T", "N", &[long.as_str()], BadFilePick::Extension),
            (" ", "N", &["ics"], BadFilePick::Text),
            (long_title.as_str(), "N", &["ics"], BadFilePick::Text),
        ];
        for (title, name, extensions, error) in refused {
            assert_eq!(
                FilePick::new(title, name, extensions),
                Err(error),
                "{extensions:?}"
            );
        }
    }
}
