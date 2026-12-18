//! What the webview may do: which page may call the app's commands, which
//! loads it may make, and where the mail documents come from.
//!
//! Pure functions, so every rule is tested without a window. The spike
//! (`phase-1-SPIKE.md`) found that Tauri's capability file does not refuse a
//! frame served from the app's own `alcedo-mail` scheme, so commands are also
//! checked here by the `Origin` header of each IPC request.

use alcedo_app::contract::{HelpPlace, ThemeName};
use alcedo_app::extension_rules::DOCUMENT_PATH_PREFIX;
use alcedo_app::help_sections::HelpPageSections;
use alcedo_app::mail_document::PREVIEW_PATH_PREFIX;
use tauri::Url;

use crate::editor_page::is_editor_page_path;
use alcedo_app::contract::THIRD_PARTY_LICENSES_PATH;

use crate::help_page::{HELP_PATH, theme_query};

/// Scheme the mail documents and their inline images are served from.
pub const MAIL_SCHEME: &str = "alcedo-mail";

/// Path prefix of a mail document on the mail origin.
pub const MESSAGE_PATH_PREFIX: &str = "/msg/";

/// Path prefix of a message's source (the "Message Source" dialog's frame).
pub const RAW_SOURCE_PATH_PREFIX: &str = "/raw/";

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

    /// The one origin the app's page has in this run: the dev server when
    /// developing, else the built app. The editor frame talks to it alone.
    pub fn page_origin(&self) -> &str {
        self.dev.as_deref().unwrap_or(&self.app)
    }

    fn contains(&self, origin: &str) -> bool {
        origin == self.app || self.dev.as_deref() == Some(origin)
    }
}

/// True when an IPC request comes from the app's own page: its `Origin`
/// header names the app, **and** the window shows an app page (`page_url`,
/// from the webview itself). A mail frame has either an opaque origin
/// (`null`) or the mail origin; both are refused, as is a request with no
/// `Origin` at all.
///
/// The header alone is not enough: on Tauri's postMessage route the headers
/// come from the message itself. A page on the mail origin loaded as the whole
/// window (the compose editor, whose policy blocks the `ipc:` route) gets
/// Tauri's `invoke` and can write `Origin: tauri://localhost`; the window's
/// address still says `alcedo-mail://`.
pub fn is_trusted_ipc_request(
    origin: Option<&str>,
    page_url: Option<&Url>,
    trusted: &TrustedOrigins,
) -> bool {
    origin.is_some_and(|origin| trusted.contains(origin))
        && page_url.is_some_and(|url| trusted.contains(&origin_of(url)))
}

/// True when the webview (main frame or any frame) may load `url`: the app's
/// own pages, a mail document, a message's source, the licence notice, a
/// Markdown preview, an extension's document or a compose editor on the mail
/// origin, and the empty page a frame starts with. Links never navigate:
/// they ask for a new window, which the window's new-window handler turns
/// into an `OpenLink` intent.
pub fn may_load(url: &Url, trusted: &TrustedOrigins) -> bool {
    if url.as_str() == "about:blank" {
        return true;
    }
    let origin = origin_of(url);
    if trusted.contains(&origin) {
        return true;
    }
    is_mail_origin(&origin)
        && (url.path().starts_with(MESSAGE_PATH_PREFIX)
            || url.path().starts_with(RAW_SOURCE_PATH_PREFIX)
            || url.path().starts_with(PREVIEW_PATH_PREFIX)
            || url.path().starts_with(DOCUMENT_PATH_PREFIX)
            || url.path() == THIRD_PARTY_LICENSES_PATH
            || is_editor_page_path(url.path()))
}

/// True when `url` may be the window's own document, its main frame: the
/// app's pages only. Mail documents, previews and the compose editor load in
/// frames; as the whole window, a page gets Tauri's `invoke` and its key, and
/// the window's address is what [`is_trusted_ipc_request`] reads.
pub fn may_show_in_main_frame(url: &Url, trusted: &TrustedOrigins) -> bool {
    trusted.contains(&origin_of(url))
}

/// The address the help window is sent to: the help page on this
/// platform's mail origin, in `theme`, at `place`. Always with a section, so
/// moving an open window to another one is a scroll, not a reload. A place
/// is a bundled topic or an added section whose id an address keeps as it
/// is ([`HelpPageSections`]).
pub fn help_page_url(place: &HelpPlace, theme: ThemeName) -> Url {
    let address = format!(
        "{}{HELP_PATH}?{}#{}",
        mail_origin(),
        theme_query(theme),
        place.anchor()
    );
    Url::parse(&address).expect("the help page's address is a URL")
}

/// True when `url` may load in the help window, as its page or as a move
/// inside it: exactly the help page on this platform's mail origin, in one
/// of the two themes, with no section or one the served page has (a bundled
/// topic or one of `sections`). Nothing else: not an app page, not a mail,
/// not the other platform's mail origin. GNOME's help window likewise
/// ignores every navigation but its own page.
pub fn may_show_in_help_window(url: &Url, sections: &HelpPageSections) -> bool {
    is_mail_origin(&origin_of(url))
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == HELP_PATH
        && url.query().is_some_and(|query| {
            query == theme_query(ThemeName::Light) || query == theme_query(ThemeName::Dark)
        })
        && url
            .fragment()
            .is_none_or(|anchor| sections.place(anchor).is_some())
}

/// The section an open help window shows, if its address names one.
pub fn help_place_shown(url: &Url, sections: &HelpPageSections) -> Option<HelpPlace> {
    may_show_in_help_window(url, sections)
        .then(|| url.fragment().and_then(|anchor| sections.place(anchor)))
        .flatten()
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
    use alcedo_app::contract::HelpTopic;
    use alcedo_app::help_sections::HelpSectionSpec;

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

    fn app_page() -> Url {
        url("tauri://localhost/index.html")
    }

    fn trusted_request(origin: Option<&str>, page: &Url, trusted: &TrustedOrigins) -> bool {
        is_trusted_ipc_request(origin, Some(page), trusted)
    }

    #[test]
    fn app_origin_may_call_commands() {
        assert!(trusted_request(
            Some("tauri://localhost"),
            &app_page(),
            &built()
        ));
    }

    #[test]
    fn mail_frames_may_not_call_commands() {
        for origin in [
            "alcedo-mail://localhost",
            "http://alcedo-mail.localhost",
            "null",
        ] {
            assert!(
                !trusted_request(Some(origin), &app_page(), &built()),
                "{origin}"
            );
        }
    }

    #[test]
    fn request_without_origin_is_refused() {
        assert!(!trusted_request(None, &app_page(), &built()));
    }

    #[test]
    fn a_mail_page_as_the_whole_window_is_refused_whatever_origin_it_claims() {
        for page in [
            format!("{}/compose/1", mail_origin()),
            format!("{}/msg/4?k=ab", mail_origin()),
        ] {
            assert!(
                !trusted_request(Some("tauri://localhost"), &url(&page), &built()),
                "{page}"
            );
        }
    }

    #[test]
    fn a_window_whose_address_is_unknown_is_refused() {
        assert!(!is_trusted_ipc_request(
            Some("tauri://localhost"),
            None,
            &built()
        ));
    }

    #[test]
    fn dev_server_is_trusted_only_in_dev_mode() {
        let dev_page = url("http://localhost:1420/");
        assert!(!trusted_request(
            Some("http://localhost:1420"),
            &dev_page,
            &built()
        ));
        assert!(trusted_request(
            Some("http://localhost:1420"),
            &dev_page,
            &developing()
        ));
        assert!(!trusted_request(
            Some("http://localhost:1421"),
            &dev_page,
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
    fn a_message_source_may_load_in_a_frame_but_never_as_the_window() {
        let trusted = built();
        let source = url(&format!("{}/raw/4?k=ab", mail_origin()));
        assert!(may_load(&source, &trusted));
        assert!(!may_show_in_main_frame(&source, &trusted));
    }

    #[test]
    fn the_licence_notice_may_load_in_a_frame_at_its_one_path_only() {
        let trusted = built();
        let notice = url(&format!("{}/legal/third-party", mail_origin()));
        assert!(may_load(&notice, &trusted));
        assert!(!may_show_in_main_frame(&notice, &trusted));
        for refused in [
            format!("{}/legal/third-party/x", mail_origin()),
            format!("{}/legal/", mail_origin()),
            "alcedo-mail://evil/legal/third-party".to_string(),
        ] {
            assert!(!may_load(&url(&refused), &trusted), "{refused}");
        }
    }

    #[test]
    fn compose_editors_on_the_mail_origin_may_load() {
        let trusted = built();
        assert!(may_load(
            &url(&format!("{}/compose/3", mail_origin())),
            &trusted
        ));
        for refused in [
            format!("{}/compose/editor.js", mail_origin()),
            format!("{}/compose/x", mail_origin()),
            "alcedo-mail://evil/compose/3".to_string(),
            "https://example.com/compose/3".to_string(),
        ] {
            assert!(!may_load(&url(&refused), &trusted), "{refused}");
        }
    }

    #[test]
    fn extension_documents_may_load_in_a_frame_but_never_as_the_window() {
        let trusted = built();
        let document = url(&format!("{}/ext/echo/notes?k=ab", mail_origin()));
        assert!(may_load(&document, &trusted));
        assert!(!may_show_in_main_frame(&document, &trusted));
        let other = if cfg!(windows) {
            "alcedo-mail://localhost/ext/echo/notes?k=ab"
        } else {
            "http://alcedo-mail.localhost/ext/echo/notes?k=ab"
        };
        for refused in [
            "alcedo-mail://evil/ext/echo/notes?k=ab",
            "https://example.com/ext/echo/notes?k=ab",
            other,
        ] {
            assert!(!may_load(&url(refused), &trusted), "{refused}");
        }
    }

    #[test]
    fn markdown_previews_on_the_mail_origin_may_load() {
        let trusted = built();
        assert!(may_load(
            &url(&format!("{}/preview/3?k=ab", mail_origin())),
            &trusted
        ));
        assert!(!may_load(
            &url("alcedo-mail://evil/preview/3?k=ab"),
            &trusted
        ));
    }

    #[test]
    fn the_page_origin_is_the_dev_server_only_when_developing() {
        assert_eq!(built().page_origin(), "tauri://localhost");
        assert_eq!(developing().page_origin(), "http://localhost:1420");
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
    fn only_app_pages_may_be_the_whole_window() {
        let trusted = built();
        assert!(may_show_in_main_frame(&app_page(), &trusted));
        assert!(may_show_in_main_frame(
            &url("tauri://localhost/editor-harness.html"),
            &trusted
        ));
        for refused in [
            format!("{}/compose/1", mail_origin()),
            format!("{}/msg/4?k=ab", mail_origin()),
            format!("{}/preview/3?k=ab", mail_origin()),
            "about:blank".to_string(),
            "http://localhost:1420/".to_string(),
            "https://example.com/".to_string(),
        ] {
            assert!(
                !may_show_in_main_frame(&url(&refused), &trusted),
                "{refused}"
            );
        }
    }

    #[test]
    fn the_dev_server_may_be_the_whole_window_only_when_developing() {
        let dev_page = url("http://localhost:1420/");
        assert!(may_show_in_main_frame(&dev_page, &developing()));
        assert!(!may_show_in_main_frame(&dev_page, &built()));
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

    /// The sections an extension added to the served page, for the tests.
    fn added_sections() -> HelpPageSections {
        HelpPageSections::new(&[HelpSectionSpec {
            id: "echo-guide".into(),
            nav_label: "Echo guide".into(),
            html: "<h2>Echo guide</h2>".into(),
            after: "overview".into(),
        }])
    }

    #[test]
    fn help_window_refuses_every_other_page() {
        let trusted = built();
        let sections = added_sections();
        let help = |rest: &str| url(&format!("{}{rest}", mail_origin()));
        let mut places: Vec<HelpPlace> = HelpTopic::ALL.into_iter().map(HelpPlace::Topic).collect();
        places.push(HelpPlace::Added("echo-guide".into()));
        for theme in [ThemeName::Light, ThemeName::Dark] {
            for place in &places {
                let page = help_page_url(place, theme);
                assert!(may_show_in_help_window(&page, &sections), "{page}");
                assert_eq!(help_place_shown(&page, &sections).as_ref(), Some(place));
            }
        }
        // The page with no section (the document itself, as WebKit reports
        // the main frame's response).
        assert!(may_show_in_help_window(
            &help("/help/?theme=dark"),
            &sections
        ));
        assert_eq!(
            help_place_shown(&help("/help/?theme=dark"), &sections),
            None
        );
        // An added section only while the served page has it.
        let added = help_page_url(&HelpPlace::Added("echo-guide".into()), ThemeName::Light);
        assert!(!may_show_in_help_window(
            &added,
            &HelpPageSections::default()
        ));

        let other_mail = if cfg!(windows) {
            "alcedo-mail://localhost/help/?theme=light#overview"
        } else {
            "http://alcedo-mail.localhost/help/?theme=light#overview"
        };
        for refused in [
            help("/help/?theme=light#evil"),
            help("/help/?theme=light#elsewhere"),
            help("/help/?theme=light#Echo-guide"),
            help("/help/?theme=light#echo-guide%20"),
            help("/help/?theme=light#"),
            help("/help/?theme=light#Overview"),
            help("/help/?theme=blue#overview"),
            help("/help/#overview"),
            help("/help/?theme=light&x=1#overview"),
            help("/help?theme=light#overview"),
            help("/help/index.html?theme=light#overview"),
            help("/help/x?theme=light#overview"),
            help("/msg/4?k=ab"),
            help("/compose/1"),
            help("/preview/1?k=ab"),
            help("/avatar/33333333-3333-3333-3333-333333333333"),
            help("/cid/abc"),
            url(other_mail),
            url("alcedo-mail://evil/help/?theme=light#overview"),
            url("alcedo-mail://localhost:8080/help/?theme=light#overview"),
            url("alcedo-mail://user@localhost/help/?theme=light#overview"),
            url("tauri://localhost/index.html"),
            url("tauri://localhost/help/?theme=light#overview"),
            url("http://localhost:1420/"),
            url("https://example.com/help/?theme=light#overview"),
            url("about:blank"),
            url("javascript:alert(1)"),
            url("data:text/html,<script>1</script>"),
            url("file:///etc/passwd"),
            url("mailto:someone@example.com"),
        ] {
            assert!(!may_show_in_help_window(&refused, &sections), "{refused}");
            assert_eq!(help_place_shown(&refused, &sections), None, "{refused}");
        }
        // And the other way round: the help page is no frame's and no main
        // window's page.
        let page = help_page_url(&HelpPlace::Topic(HelpTopic::Rules), ThemeName::Light);
        assert!(!may_load(&page, &trusted));
        assert!(!may_show_in_main_frame(&page, &trusted));
        assert!(!may_load(&page, &developing()));
    }

    /// Sign-in shows in the system browser only: no window and no frame of
    /// the app may load a provider's page or host, built or in development.
    #[test]
    fn provider_sign_in_pages_load_in_no_window_and_no_frame() {
        use alcedo_core::OAuthProvider;
        for provider in [OAuthProvider::Google, OAuthProvider::Microsoft] {
            let endpoint = alcedo_oauth::authorization_endpoint(provider);
            let page = url(&format!("{endpoint}?client_id=id&state=s&code_challenge=c"));
            let host = url(&format!("https://{}/", page.host_str().unwrap()));
            let plain = url(&format!("http://{}/", page.host_str().unwrap()));
            for trusted in [built(), developing()] {
                for refused in [&page, &host, &plain] {
                    assert!(!may_show_in_main_frame(refused, &trusted), "{refused}");
                    assert!(!may_load(refused, &trusted), "{refused}");
                }
            }
        }
    }
}
