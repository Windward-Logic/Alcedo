//! The app's windows: the main one, a window for each message written in
//! a window of its own (GNOME's detached composer) and one for each mail read
//! in a window of its own (GNOME's message window). All are built by
//! [`mail_window`], so the load and new-window rules of [`webview_policy`]
//! hold for every window, and the capability file grants IPC to these labels
//! only (see `capabilities/main.json`). Windows open and close only from
//! Rust, on the state's effects; a page has no permission to make one.
//!
//! The help window is the one other window ([`show_help_window`]): it shows
//! only the bundled help page on the mail origin, gets no IPC (its label is
//! in no capability, and the origin guard refuses its origin) and opens
//! nothing.

use std::collections::HashMap;
use std::sync::Mutex;

use tauri::webview::NewWindowResponse;
use tauri::{
    AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent, Wry,
};

use alcedo_app::contract::ThemeName;
use alcedo_app::window_state::{Place, RestorePlan};
use alcedo_i18n::tr;
use tauri::Url;

use crate::bridge::BridgeHandle;
use crate::webview_policy::{TrustedOrigins, may_load, may_show_in_help_window};

/// Label of the main window.
pub const MAIN_WINDOW: &str = "main";

/// The start of a composer window's label; the rest is the message's id and
/// the opening's number. The capability file names the same pattern.
const COMPOSER_WINDOW_PREFIX: &str = "composer-";

/// The start of a message window's label; the rest is the mail's id and the
/// opening's number. The capability file names the same pattern.
const MESSAGE_WINDOW_PREFIX: &str = "message-";

/// Smallest main window, the same as the settings clamp.
pub const MIN_WINDOW_SIZE: (f64, f64) = (640.0, 480.0);

/// Label of the help window. No capability names it.
pub const HELP_WINDOW: &str = "help";

/// GNOME's help window (`help.rs`: 900 by 640).
const HELP_WINDOW_SIZE: (f64, f64) = (900.0, 640.0);

/// GNOME's message window (`message_window.rs`: 900 by 700), and the smallest
/// it may be.
const MESSAGE_WINDOW_SIZE: (f64, f64) = (900.0, 700.0);
const MIN_MESSAGE_WINDOW_SIZE: (f64, f64) = (480.0, 400.0);

/// GNOME's composer window: its default size, and the smallest it may be.
const COMPOSER_WINDOW_SIZE: (f64, f64) = (720.0, 640.0);
const MIN_COMPOSER_WINDOW_SIZE: (f64, f64) = (480.0, 400.0);

/// The label of each message's window, as last opened. Each opening gets a
/// label of its own, so a window opened again just after it closed (a send
/// that failed at once) never meets the old one, which may still be going.
/// Owned by the [`crate::host::TauriHost`], which only the bridge task calls.
#[derive(Debug, Default)]
pub struct ComposerWindowLabels {
    labels: HashMap<u32, String>,
    openings: u32,
}

impl ComposerWindowLabels {
    /// The label to show `composer` in: its open window's, or a new one.
    pub fn for_showing(&mut self, composer: u32) -> String {
        if let Some(label) = self.labels.get(&composer) {
            return label.clone();
        }
        self.openings = self.openings.wrapping_add(1);
        let label = format!("{COMPOSER_WINDOW_PREFIX}{composer}-{}", self.openings);
        self.labels.insert(composer, label.clone());
        label
    }

    /// The label of `composer`'s window, which is closing: forgotten here.
    pub fn take(&mut self, composer: u32) -> Option<String> {
        self.labels.remove(&composer)
    }

    /// The label of `composer`'s open window, if it has one.
    pub fn of(&self, composer: u32) -> Option<&str> {
        self.labels.get(&composer).map(String::as_str)
    }
}

/// The label of each mail's window, as last opened; the same rule as
/// [`ComposerWindowLabels`] (each opening gets a label of its own), so a
/// window opened again just after it closed never meets the old one.
#[derive(Debug, Default)]
pub struct MessageWindowLabels {
    labels: HashMap<i64, String>,
    openings: u32,
}

impl MessageWindowLabels {
    /// The label to show `message` in: its open window's, or a new one.
    pub fn for_showing(&mut self, message: i64) -> String {
        if let Some(label) = self.labels.get(&message) {
            return label.clone();
        }
        self.openings = self.openings.wrapping_add(1);
        let label = format!("{MESSAGE_WINDOW_PREFIX}{message}-{}", self.openings);
        self.labels.insert(message, label.clone());
        label
    }

    /// The label of `message`'s window, which is closing: forgotten here.
    pub fn take(&mut self, message: i64) -> Option<String> {
        self.labels.remove(&message)
    }
}

/// The theme the native frame of every window takes now (`None`: follow the
/// desktop). Rust's state decides it ([`alcedo_app::appearance::frame_theme`]);
/// this keeps the last answer so a window built later starts with it, set
/// before its first show.
#[derive(Default)]
pub struct FrameTheme(Mutex<Option<ThemeName>>);

impl FrameTheme {
    pub fn new(theme: Option<ThemeName>) -> Self {
        Self(Mutex::new(theme))
    }

    fn get(&self) -> Option<ThemeName> {
        *self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn set(&self, theme: Option<ThemeName>) {
        *self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = theme;
    }
}

/// Tauri's name for a frame theme; `None` stays `None`, which Tauri reads as
/// "follow the system" (on Linux it asks the desktop again and does not pin).
fn tauri_theme(theme: Option<ThemeName>) -> Option<tauri::Theme> {
    theme.map(|theme| match theme {
        ThemeName::Light => tauri::Theme::Light,
        ThemeName::Dark => tauri::Theme::Dark,
    })
}

/// The frame theme to build a window with.
fn frame_theme_now<M: Manager<Wry>>(manager: &M) -> Option<tauri::Theme> {
    tauri_theme(
        manager
            .try_state::<FrameTheme>()
            .and_then(|frame| frame.get()),
    )
}

/// Give every open window's frame `theme`, and every window built later.
/// Main thread.
pub fn set_frame_theme(app: &AppHandle, theme: Option<ThemeName>) -> tauri::Result<()> {
    if let Some(frame) = app.try_state::<FrameTheme>() {
        frame.set(theme);
    }
    for window in app.webview_windows().values() {
        window.set_theme(tauri_theme(theme))?;
    }
    Ok(())
}

/// A window on the app's own page, with the rules every window of the app
/// keeps: only the app's pages and the mail origin's documents load, and a
/// link that asks for a new window becomes `OpenLink`.
fn mail_window<'a, M: Manager<Wry>>(
    manager: &'a M,
    label: &str,
    trusted: TrustedOrigins,
    bridge: BridgeHandle,
) -> WebviewWindowBuilder<'a, Wry, M> {
    let window = WebviewWindowBuilder::new(manager, label, WebviewUrl::App("index.html".into()))
        .on_navigation(move |url| {
            let allowed = may_load(url, &trusted);
            if !allowed {
                tracing::debug!(scheme = url.scheme(), "load refused");
            }
            allowed
        })
        .on_new_window(move |url, _features| {
            bridge.link_clicked(url.to_string());
            NewWindowResponse::Deny
        })
        .theme(frame_theme_now(manager));
    // Rows are dragged onto folders with the page's own drag and drop, which
    // Windows only delivers with Tauri's file-drop handler off, so there the
    // handler stays off and a file dropped on the window is refused by the page
    // (and by `may_load`). Elsewhere the handler gives the composer the paths
    // of files dropped on it; it leaves the drags of rows alone (it only takes
    // drops of file addresses).
    #[cfg(windows)]
    let window = window.disable_drag_drop_handler();
    window
}

/// What every window gets once built: spell checking in the language set,
/// and on Linux only the IPC route whose `Origin` WebKit writes, and only the
/// app's pages as the window's own document.
fn finish(
    window: &WebviewWindow,
    spell_language: &str,
    trusted: TrustedOrigins,
) -> tauri::Result<()> {
    #[cfg(target_os = "linux")]
    {
        crate::webkit_ipc::close_post_message_route(window)?;
        crate::webkit_ipc::refuse_foreign_main_frame(
            window,
            crate::webkit_ipc::MainFrameRule::AppPages(trusted),
        )?;
        crate::spell_check::enable(window, spell_language)?;
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (window, spell_language, trusted);
    Ok(())
}

/// The main window, at the size, place and maximised state of `restore`
/// (`alcedo_app::window_state::restore_plan`), all set before it is first
/// shown.
pub fn open_main_window<M: Manager<Wry>>(
    manager: &M,
    bridge: BridgeHandle,
    trusted: TrustedOrigins,
    restore: &RestorePlan,
    spell_language: &str,
) -> tauri::Result<WebviewWindow> {
    let mut builder = mail_window(manager, MAIN_WINDOW, trusted.clone(), bridge)
        .title("Alcedo")
        .inner_size(f64::from(restore.width), f64::from(restore.height))
        .min_inner_size(MIN_WINDOW_SIZE.0, MIN_WINDOW_SIZE.1)
        .maximized(restore.maximized);
    if let Place::At { x, y } = restore.place {
        builder = builder.position(f64::from(x), f64::from(y));
    }
    let window = builder.build()?;
    finish(&window, spell_language, trusted)?;
    Ok(window)
}

/// The window `label` of the message `composer`, named `title`; one already
/// open is brought forward. Its close button asks the state, which asks the
/// page to discard as its button does, so nothing typed is lost unasked.
pub fn show_composer_window(
    app: &AppHandle,
    label: &str,
    composer: u32,
    title: &str,
    trusted: TrustedOrigins,
    spell_language: &str,
) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(label) {
        return window.set_focus();
    }
    let bridge = app.state::<BridgeHandle>().inner().clone();
    let window = mail_window(app, label, trusted.clone(), bridge.clone())
        .title(title)
        .inner_size(COMPOSER_WINDOW_SIZE.0, COMPOSER_WINDOW_SIZE.1)
        .min_inner_size(MIN_COMPOSER_WINDOW_SIZE.0, MIN_COMPOSER_WINDOW_SIZE.1)
        .build()?;
    finish(&window, spell_language, trusted)?;
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            bridge.composer_window_closing(composer);
        }
    });
    Ok(())
}

/// The window `label` of the mail `message`, named `title`; one already open
/// is brought forward. Its close button asks the state, which closes it.
pub fn show_message_window(
    app: &AppHandle,
    label: &str,
    message: i64,
    title: &str,
    trusted: TrustedOrigins,
    spell_language: &str,
) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(label) {
        window.unminimize()?;
        return window.set_focus();
    }
    let bridge = app.state::<BridgeHandle>().inner().clone();
    let window = mail_window(app, label, trusted.clone(), bridge.clone())
        .title(title)
        .inner_size(MESSAGE_WINDOW_SIZE.0, MESSAGE_WINDOW_SIZE.1)
        .min_inner_size(MIN_MESSAGE_WINDOW_SIZE.0, MIN_MESSAGE_WINDOW_SIZE.1)
        .build()?;
    finish(&window, spell_language, trusted)?;
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            bridge.message_window_closing(message);
        }
    });
    Ok(())
}

/// The mail left its window `label` (deleted, moved, or the window was
/// closed): the window goes, without asking.
pub fn close_message_window(app: &AppHandle, label: &str) -> tauri::Result<()> {
    match app.get_webview_window(label) {
        Some(window) => window.destroy(),
        None => Ok(()),
    }
}

/// The message left its window `label` (sent, discarded): the window goes,
/// without asking again.
pub fn close_composer_window(app: &AppHandle, label: &str) -> tauri::Result<()> {
    match app.get_webview_window(label) {
        Some(window) => window.destroy(),
        None => Ok(()),
    }
}

/// Show the help window at `url` (from `webview_policy::help_page_url`):
/// the open one is moved there and brought forward, as GNOME presents its
/// one help window again; else it is built. It stands over the main window
/// and goes with it.
pub fn show_help_window(app: &AppHandle, url: Url) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(HELP_WINDOW) {
        window.navigate(url)?;
        window.unminimize()?;
        window.show()?;
        return window.set_focus();
    }
    let builder = WebviewWindowBuilder::new(app, HELP_WINDOW, WebviewUrl::CustomProtocol(url))
        .title(tr!("Alcedo Help"))
        .inner_size(HELP_WINDOW_SIZE.0, HELP_WINDOW_SIZE.1)
        .on_navigation(|url| {
            let allowed = may_show_in_help_window(url);
            if !allowed {
                tracing::debug!(scheme = url.scheme(), "help window: load refused");
            }
            allowed
        })
        // The page has no link off it; a new window is never opened, and
        // no link from help reaches the browser.
        .on_new_window(|_, _| NewWindowResponse::Deny)
        // A dropped file would ask to load it; nothing here takes one.
        .disable_drag_drop_handler()
        .theme(frame_theme_now(app));
    let builder = match app.get_webview_window(MAIN_WINDOW) {
        Some(main) => builder.parent(&main)?,
        None => builder,
    };
    let window = builder.build()?;
    #[cfg(target_os = "linux")]
    {
        crate::webkit_ipc::close_post_message_route(&window)?;
        crate::webkit_ipc::refuse_foreign_main_frame(
            &window,
            crate::webkit_ipc::MainFrameRule::HelpPage,
        )?;
    }
    #[cfg(not(target_os = "linux"))]
    let _ = &window;
    Ok(())
}

/// Load the open help window again in another theme (its address names
/// it), at the section it shows; `fallback` when its address names none.
/// No window, nothing to do: it was closed.
pub fn reload_help_window(
    app: &AppHandle,
    theme: alcedo_app::contract::ThemeName,
    fallback: alcedo_app::contract::HelpTopic,
) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window(HELP_WINDOW) else {
        return Ok(());
    };
    let topic = window
        .url()
        .ok()
        .as_ref()
        .and_then(crate::webview_policy::help_topic_shown)
        .unwrap_or(fallback);
    window.navigate(crate::webview_policy::help_page_url(topic, theme))
}

/// The main window went: the help window goes too, so no hidden window
/// keeps the app running.
pub fn close_help_window(app: &AppHandle) -> tauri::Result<()> {
    match app.get_webview_window(HELP_WINDOW) {
        Some(window) => window.destroy(),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::{FrameTheme, tauri_theme};
    use alcedo_app::contract::ThemeName;

    #[test]
    fn only_a_forced_theme_is_given_to_tauri_and_system_stays_unforced() {
        assert_eq!(tauri_theme(Some(ThemeName::Dark)), Some(tauri::Theme::Dark));
        assert_eq!(
            tauri_theme(Some(ThemeName::Light)),
            Some(tauri::Theme::Light)
        );
        // `None` is how Tauri is told "follow the desktop"; never Light.
        assert_eq!(tauri_theme(None), None);
    }

    #[test]
    fn a_window_built_later_gets_the_last_frame_theme() {
        let frame = FrameTheme::default();
        assert_eq!(frame.get(), None);
        frame.set(Some(ThemeName::Dark));
        assert_eq!(frame.get(), Some(ThemeName::Dark));
        frame.set(None);
        assert_eq!(frame.get(), None);
    }

    use super::*;

    /// The capability file, as the build reads it.
    const CAPABILITY: &str = include_str!("../capabilities/main.json");

    fn capability() -> serde_json::Value {
        serde_json::from_str(CAPABILITY).expect("capabilities/main.json is JSON")
    }

    fn strings(value: &serde_json::Value) -> Vec<&str> {
        value
            .as_array()
            .expect("a list")
            .iter()
            .map(|item| item.as_str().expect("a name"))
            .collect()
    }

    #[test]
    fn only_the_main_composer_and_message_windows_get_ipc() {
        assert_eq!(
            strings(&capability()["windows"]),
            ["main", "composer-*", "message-*"]
        );
        assert!(
            capability().get("webviews").is_none(),
            "no other webview is named"
        );
        assert!(
            capability().get("remote").is_none(),
            "no remote page gets IPC"
        );
    }

    #[test]
    fn a_composer_or_message_window_may_only_listen_as_the_main_window_does() {
        // The same capability, so it can be no wider: no window, webview or
        // plugin command, and the app's commands are guarded by origin.
        assert_eq!(
            strings(&capability()["permissions"]),
            ["core:event:allow-listen", "core:event:allow-unlisten"]
        );
    }

    /// What the app's pages are granted today, the whole file. Widening it
    /// (a permission, a window, a remote URL, a platform) is a review, not an
    /// accident: change this test with it.
    #[test]
    fn the_capability_grants_exactly_what_it_grants_today() {
        assert_eq!(
            capability(),
            serde_json::json!({
                "$schema": "../gen/schemas/desktop-schema.json",
                "identifier": "main",
                "description": capability()["description"],
                "windows": ["main", "composer-*", "message-*"],
                "permissions": ["core:event:allow-listen", "core:event:allow-unlisten"],
            })
        );
    }

    /// The capabilities the build resolved and compiled into the app
    /// (`tauri-build` copies them to `OUT_DIR`): this one file, as it is.
    #[test]
    fn no_other_capability_reaches_the_build() {
        let resolved: serde_json::Value =
            serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/capabilities.json")))
                .expect("the resolved capabilities are JSON");
        let mut main = capability();
        let main_object = main.as_object_mut().expect("an object");
        main_object.remove("$schema");
        main_object.insert("local".to_string(), serde_json::Value::Bool(true));
        assert_eq!(resolved, serde_json::json!({ "main": main }));

        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let files: Vec<String> = std::fs::read_dir(dir.join("capabilities"))
            .expect("the capabilities folder")
            .map(|entry| {
                entry
                    .expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(
            files,
            ["main.json"],
            "the build reads every file in the folder"
        );
        assert!(
            !dir.join("permissions").exists(),
            "no app permission files: an app ACL manifest changes how Tauri checks app commands"
        );
    }

    /// `tauri.conf.json` can also grant: inline capabilities, the asset
    /// protocol's file scope, a weaker pattern. Its security block holds the
    /// page's policy and the frozen prototype only.
    #[test]
    fn the_config_grants_nothing_beside_the_capability_file() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json");
        let security = config["app"]["security"]
            .as_object()
            .expect("a security block");
        let keys: Vec<&str> = security.keys().map(String::as_str).collect();
        assert_eq!(keys, ["csp", "freezePrototype"]);
        assert_eq!(
            config["app"]["windows"],
            serde_json::json!([]),
            "windows come from Rust"
        );
        assert!(config["app"].get("withGlobalTauri").is_none());
        assert_eq!(
            include_str!("../build.rs").trim(),
            "fn main() {\n    tauri_build::build()\n}",
            "no app manifest or other capability folder in the build script"
        );
    }

    #[test]
    fn a_message_keeps_its_windows_label_while_it_is_open() {
        let mut labels = ComposerWindowLabels::default();
        let first = labels.for_showing(42);
        assert_eq!(
            labels.for_showing(42),
            first,
            "brought forward, not opened again"
        );
        assert_eq!(labels.of(42), Some(first.as_str()));
        assert_ne!(
            labels.for_showing(7),
            first,
            "another message, another window"
        );
    }

    #[test]
    fn a_window_opened_again_after_it_closed_gets_a_new_label() {
        let mut labels = ComposerWindowLabels::default();
        let first = labels.for_showing(42);
        assert_eq!(labels.take(42), Some(first.clone()));
        assert_eq!(labels.of(42), None);
        assert_eq!(labels.take(42), None, "closed once");
        assert_ne!(labels.for_showing(42), first);
    }

    /// Whether a capability window pattern (a label, or a prefix and `*`)
    /// names `label`.
    fn names(pattern: &str, label: &str) -> bool {
        match pattern.strip_suffix('*') {
            Some(prefix) => label.starts_with(prefix),
            None => pattern == label,
        }
    }

    /// Decision 12: the help window is in no capability, so it may call no
    /// core or plugin command (`plugin:event|listen` included); and an app
    /// command from its page is refused by the origin guard, whatever
    /// origin the request claims, because the window shows the mail origin.
    #[test]
    fn the_help_window_gets_no_ipc() {
        let capability = capability();
        for pattern in strings(&capability["windows"]) {
            assert!(
                !names(pattern, HELP_WINDOW),
                "{pattern} names the help window"
            );
        }
        assert!(names("composer-*", "composer-1-1"), "the matcher matches");
        assert!(names("message-*", "message-1-1"), "the matcher matches");

        use crate::webview_policy::{
            app_origin, help_page_url, is_trusted_ipc_request, mail_origin,
        };
        use alcedo_app::contract::{HelpTopic, ThemeName};
        let trusted = TrustedOrigins::new(app_origin(), None, false);
        let developing = TrustedOrigins::new(
            app_origin(),
            Some(&Url::parse("http://localhost:1420/").unwrap()),
            true,
        );
        for theme in [ThemeName::Light, ThemeName::Dark] {
            let page = help_page_url(HelpTopic::Overview, theme);
            for origin in [
                Some(mail_origin()),
                Some(app_origin()),
                Some("tauri://localhost"),
                Some("http://tauri.localhost"),
                Some("http://localhost:1420"),
                Some("null"),
                None,
            ] {
                for trusted in [&trusted, &developing] {
                    assert!(
                        !is_trusted_ipc_request(origin, Some(&page), trusted),
                        "{origin:?} from {page}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_mail_keeps_its_windows_label_while_it_is_open_and_a_new_opening_gets_a_new_one() {
        let mut labels = MessageWindowLabels::default();
        let first = labels.for_showing(42);
        assert_eq!(labels.for_showing(42), first);
        assert!(names("message-*", &first));
        assert_eq!(labels.take(42), Some(first.clone()));
        assert_eq!(labels.take(42), None);
        assert_ne!(labels.for_showing(42), first);
    }

    #[test]
    fn message_window_labels_match_the_capability_pattern() {
        let label = MessageWindowLabels::default().for_showing(42);
        let capability = capability();
        let pattern = strings(&capability["windows"])[2];
        let prefix = pattern.strip_suffix('*').expect("a prefix pattern");
        assert!(label.starts_with(prefix));
        assert_eq!(prefix, MESSAGE_WINDOW_PREFIX);
    }

    #[test]
    fn composer_window_labels_match_the_capability_pattern() {
        let label = ComposerWindowLabels::default().for_showing(42);
        let capability = capability();
        let pattern = strings(&capability["windows"])[1];
        let prefix = pattern.strip_suffix('*').expect("a prefix pattern");
        assert!(label.starts_with(prefix));
        assert_eq!(prefix, COMPOSER_WINDOW_PREFIX);
    }
}
