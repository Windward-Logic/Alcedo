//! What the webview may do: which page may call the app's commands, which
//! loads it may make, and where the mail documents come from.
//!
//! Pure functions, so every rule is tested without a window. The spike
//! (`phase-1-SPIKE.md`) found that Tauri's capability file does not refuse a
//! frame served from the app's own `alcedo-mail` scheme, so commands are also
//! checked here by the `Origin` header of each IPC request.

use tauri::Url;

/// Scheme the mail documents and their inline images are served from.
pub const MAIL_SCHEME: &str = "alcedo-mail";

/// Path prefix of a mail document on the mail origin.
pub const MESSAGE_PATH_PREFIX: &str = "/msg/";

/// Origin of the app's own pages in a build (Tauri serves custom schemes as
/// `http://<scheme>.localhost` on Windows).
pub fn app_origin() -> &'static str {
    if cfg!(windows) {
        "http://tauri.localhost"
    } else {
        "tauri://localhost"
    }
}

/// Origin of the mail documents on this platform.
pub fn mail_origin() -> &'static str {
    if cfg!(windows) {
        "http://alcedo-mail.localhost"
    } else {
        "alcedo-mail://localhost"
    }
}

/// The origins the app's own pages may have: the built app, plus the Vite
/// dev server while developing (`npm run tauri dev`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustedOrigins {
    app: String,
    dev: Option<String>,
}

impl TrustedOrigins {
    /// `dev_url` counts only when `is_dev` is true, so a release build never
    /// trusts a localhost web server.
    pub fn new(app: &str, dev_url: Option<&Url>, is_dev: bool) -> Self {
        Self {
            app: app.to_string(),
            dev: dev_url.filter(|_| is_dev).map(origin_of),
        }
    }

    /// Origins a mail frame may be embedded in (`frame-ancestors`): both
    /// platform forms of the app origin, plus the dev server when developing.
    pub fn frame_ancestors(&self) -> String {
        let mut ancestors = vec!["tauri://localhost", "http://tauri.localhost"];
        if let Some(dev) = &self.dev {
            ancestors.push(dev);
        }
        ancestors.join(" ")
    }

    fn contains(&self, origin: &str) -> bool {
        origin == self.app || self.dev.as_deref() == Some(origin)
    }
}

/// True when an IPC request with this `Origin` header comes from the app's
/// own pages. A mail frame has either an opaque origin (`null`) or the mail
/// origin; both are refused, as is a request with no `Origin` at all.
pub fn is_trusted_ipc_origin(origin: Option<&str>, trusted: &TrustedOrigins) -> bool {
    origin.is_some_and(|origin| trusted.contains(origin))
}

/// True when the webview (main frame or any frame) may load `url`: the app's
/// own pages, a mail document on the mail origin, and the empty page a frame
/// starts with. Links never navigate: they ask for a new window, which the
/// window's new-window handler turns into an `OpenLink` intent.
pub fn may_load(url: &Url, trusted: &TrustedOrigins) -> bool {
    if url.as_str() == "about:blank" {
        return true;
    }
    let origin = origin_of(url);
    if trusted.contains(&origin) {
        return true;
    }
    is_mail_origin(&origin) && url.path().starts_with(MESSAGE_PATH_PREFIX)
}

/// True for this platform's form of the mail origin only: on Linux the
/// Windows form is a loopback web address, which must never load.
fn is_mail_origin(origin: &str) -> bool {
    origin == mail_origin()
}

/// `scheme://host[:port]`. `Url::origin` is opaque for custom schemes such as
/// `tauri:`, so it cannot be compared; this can.
fn origin_of(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    match url.port() {
        Some(port) => format!("{}://{host}:{port}", url.scheme()),
        None => format!("{}://{host}", url.scheme()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).expect("test url")
    }

    fn built() -> TrustedOrigins {
        TrustedOrigins::new(
            "tauri://localhost",
            Some(&url("http://localhost:1420")),
            false,
        )
    }

    fn developing() -> TrustedOrigins {
        TrustedOrigins::new(
            "tauri://localhost",
            Some(&url("http://localhost:1420/")),
            true,
        )
    }

    #[test]
    fn app_origin_may_call_commands() {
        assert!(is_trusted_ipc_origin(Some("tauri://localhost"), &built()));
    }

    #[test]
    fn mail_frames_may_not_call_commands() {
        for origin in [
            "alcedo-mail://localhost",
            "http://alcedo-mail.localhost",
            "null",
        ] {
            assert!(!is_trusted_ipc_origin(Some(origin), &built()), "{origin}");
        }
    }

    #[test]
    fn request_without_origin_is_refused() {
        assert!(!is_trusted_ipc_origin(None, &built()));
    }

    #[test]
    fn dev_server_is_trusted_only_in_dev_mode() {
        assert!(!is_trusted_ipc_origin(
            Some("http://localhost:1420"),
            &built()
        ));
        assert!(is_trusted_ipc_origin(
            Some("http://localhost:1420"),
            &developing()
        ));
        assert!(!is_trusted_ipc_origin(
            Some("http://localhost:1421"),
            &developing()
        ));
    }

    #[test]
    fn app_pages_and_mail_documents_may_load() {
        let trusted = built();
        assert!(may_load(&url("tauri://localhost/index.html"), &trusted));
        assert!(may_load(
            &url(&format!("{}/msg/4?k=ab", mail_origin())),
            &trusted
        ));
        assert!(may_load(&url("about:blank"), &trusted));
    }

    #[test]
    fn other_platforms_mail_origin_may_not_load() {
        let other = if cfg!(windows) {
            "alcedo-mail://localhost/msg/4?k=ab"
        } else {
            "http://alcedo-mail.localhost/msg/4?k=ab"
        };
        assert!(!may_load(&url(other), &built()));
    }

    #[test]
    fn links_and_other_mail_paths_may_not_load() {
        let trusted = built();
        for refused in [
            "https://example.com/",
            "http://localhost:1420/",
            "alcedo-mail://localhost/cid/abc",
            "alcedo-mail://evil/msg/1",
            "mailto:someone@example.com",
            "javascript:alert(1)",
            "data:text/html,<script>1</script>",
            "file:///etc/passwd",
        ] {
            assert!(!may_load(&url(refused), &trusted), "{refused}");
        }
    }

    #[test]
    fn frame_ancestors_name_the_app_and_the_dev_server_only_in_dev() {
        assert_eq!(
            built().frame_ancestors(),
            "tauri://localhost http://tauri.localhost"
        );
        assert!(
            developing()
                .frame_ancestors()
                .ends_with(" http://localhost:1420")
        );
    }
}
