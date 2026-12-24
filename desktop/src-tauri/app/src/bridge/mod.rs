//! The bridge between the mail engine and the webview.
//!
//! **Ownership.** One Tokio task owns the [`AppState`], the patch counter
//! (`seq`), the document and inline-image caches, the [`Platform`] seams and
//! what each OS area keeps on this side (the pending window size). Nothing
//! else touches them, so there is no lock: engine events arrive on the
//! engine's channel, and everything else (commands from the webview, protocol
//! requests, link clicks, the operating system's events) arrives as a
//! [`Request`] on one channel, each with a one-shot reply where an answer is
//! needed. The task handles one message at a time, in arrival order.
//!
//! The task talks to the outside world only through [`Host`] (emit a patch,
//! open a link, save settings), the [`Platform`] seams (tray, notifications,
//! clipboard, dialogs, the main window) and the engine command channel, so
//! tests drive it with a fake host, the recording platform and the mock
//! engine. The OS areas' requests and calls are routed in `platform/`, one
//! file per area.
//!
//! **Browser sign-in.** The task runs at most one sign-in of the
//! [`SignInSetup`] it was given per place (the banner, the add-account
//! dialog, the account page: [`SignInPlace`]), each on a task of its own, and
//! owns them: dropping one stops its flow (a real flow's local listener
//! closes) and leaves the others running. A flow asks for the provider's page
//! through this task, which opens only that provider's own `https` sign-in
//! page, and only on a run that may open a browser.

mod platform;
mod resources;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use alcedo_app::accent_colors::accent_paint;
use alcedo_app::attachment_reader::{FileRead, read_files};
use alcedo_app::avatar_rules::AvatarRefusal;
use alcedo_app::compose_draft_store::{LocalDraft, RecoveredDraft};
use alcedo_app::contract::{
    AccentPaintDto, HelpPlace, Intent, ListWindow, Patch, PatchKind, RecipientPickerPageDto,
    RecipientPickerTab, RecipientSuggestionDto, SearchSuggestionDto, SettingsDto, SignInPlace,
    Snapshot, ThemeName, ViewKey,
};
use alcedo_app::key_file::{KeyFileRefusal, read_key_file};
use alcedo_app::state::SignInFailure;
use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::{AppState, Effect, IntentError, Outcome, SaveOutcome};
use alcedo_core::{MessageId, OAuthProvider, OAuthTokens, SecretText, SyncEvent, UiCommand};
use alcedo_oauth::OpenAuthUrl;
use chrono::{DateTime, Local};
use tauri::http::Response;
use tokio::sync::{mpsc, oneshot};

use crate::engine::EngineLink;
use crate::host_extension::{
    FilePick, HostContext, HostExtension, HostReply, PickAnswer, PickAnswerDone, ReplySink,
};
use crate::platform::{Platform, PlatformSink};
use crate::protocol;
use crate::sign_in::SignInSetup;
pub use resources::ResourceCache;
use resources::Served;

/// Event name the webview listens on for patches.
pub const PATCH_EVENT: &str = "alcedo://patch";

/// Told how the save dialog ended; may be called from any thread, once.
pub type SaveDone = Box<dyn FnOnce(SaveOutcome) + Send>;

/// Told which files the person picked (none when the dialog was closed); may
/// be called from any thread, once.
pub type PickDone = Box<dyn FnOnce(Vec<PathBuf>) + Send>;

/// The extension file dialog open now and who hears its answer.
struct PendingPick {
    extension: &'static str,
    done: PickAnswerDone,
}

/// What the bridge needs from the app around it.
pub trait Host: Send + 'static {
    /// Send one numbered patch to the webview.
    fn emit_patch(&self, patch: &Patch);
    /// Open an `http`/`https` link in the system browser. The URL is already
    /// checked by `AppState`.
    fn open_external(&self, url: &str);
    /// Open a provider's sign-in page in the system browser. The URL is
    /// already checked: that provider's own `https` page.
    fn open_sign_in_page(&self, url: &str);
    /// Write the settings file. Called rarely (a toggle, the window closing).
    fn save_settings(&self, settings: &SettingsDto);
    /// Close the app, as the Quit command asks.
    fn quit(&self);
    /// Ask where to save `text`, suggesting `file_name`, write it there and
    /// tell `done` how that went. Returns at once: the dialog is the person's.
    fn save_text_file(&self, file_name: &str, text: &str, done: SaveDone);
    /// Ask which files to add to a message: the system's file dialog, with
    /// pictures first when `images_only` (`extensions` are the picture types
    /// to offer besides `image/*`). Returns at once: the dialog is the person's.
    /// The dialog stands over the window of the message `composer`, or the
    /// main window when it has none.
    fn pick_files(&self, composer: u32, images_only: bool, extensions: &[String], done: PickDone);
    /// Ask which picture to use as an account's chip photo: the system's
    /// file dialog over the main window, for one picture. Returns at once.
    fn pick_photo(&self, done: PickDone);
    /// Ask which OpenPGP secret key file to import: the system's file
    /// dialog over the main window, for one file, OpenPGP keys first
    /// (GNOME's filter). Returns at once.
    fn pick_key_file(&self, done: PickDone);
    /// Ask for one file an extension wants: the system's file dialog over
    /// the main window, titled and filtered as `pick` says (its types only).
    /// `done` hears the file, or none when the dialog was closed. Returns at
    /// once.
    fn pick_extension_file(&self, pick: &FilePick, done: PickDone);
    /// Open the window of the message `composer`, named `title`, or bring it
    /// forward. Returns at once.
    fn show_composer_window(&self, composer: u32, title: &str);
    /// Close the window of the message `composer`, without asking again.
    fn close_composer_window(&self, composer: u32);
    /// Open the window of the mail `message`, named `title`, or bring it
    /// forward. Returns at once.
    fn show_message_window(&self, message: MessageId, title: &str);
    /// Close the window of the mail `message`, without asking.
    fn close_message_window(&self, message: MessageId);
    /// Keep a message in the file that brings it back after a crash. Returns
    /// at once; the store writes on its own thread.
    fn save_local_draft(&self, composer: u32, local: LocalDraft);
    /// Remove the file of the message `composer`.
    fn clear_local_draft(&self, composer: u32);
    /// The drafts an earlier session left behind (read once, at start).
    fn load_recovered_drafts(&self) -> Vec<RecoveredDraft>;
    /// Remove drafts of an earlier session.
    fn forget_recovered_drafts(&self, drafts: &[RecoveredDraft]);
    /// Show the help window at `place` in `theme`, its title bar in `accent`,
    /// or move the open one there and bring it forward. Returns at once.
    fn show_help(&self, place: &HelpPlace, theme: ThemeName, accent: AccentPaintDto);
    /// Load an open help window again in `theme`, at the section it shows
    /// (`place` when it shows none). Nothing when it was closed.
    fn reload_help(&self, place: &HelpPlace, theme: ThemeName);
}

/// The pause after the last change before a message is kept in a file on this
/// computer, and before it is saved to the Drafts folder: GNOME's.
pub const LOCAL_AUTOSAVE_PAUSE: Duration = Duration::from_millis(200);
pub const IMAP_AUTOSAVE_PAUSE: Duration = Duration::from_millis(3000);

#[derive(Clone, Copy)]
pub struct AutosavePauses {
    pub local: Duration,
    pub imap: Duration,
}

impl Default for AutosavePauses {
    fn default() -> Self {
        Self {
            local: LOCAL_AUTOSAVE_PAUSE,
            imap: IMAP_AUTOSAVE_PAUSE,
        }
    }
}

/// Reads the wall clock; a parameter so tests can fix the time.
pub type Clock = fn() -> DateTime<Local>;

pub struct BridgeConfig {
    /// See [`LOCAL_AUTOSAVE_PAUSE`] and [`IMAP_AUTOSAVE_PAUSE`]; a parameter so
    /// tests need not wait seconds.
    pub autosave_pauses: AutosavePauses,
    /// Origins allowed to embed a mail document (`frame-ancestors`).
    pub frame_ancestors: String,
    pub clock: Clock,
    /// Who runs a browser sign-in (the fake in a demo).
    pub sign_in: SignInSetup,
    /// Where opened attachments' private copies go
    /// (`local_files::opened_attachments_folder`); None: they cannot be
    /// opened.
    pub opened_attachments: Option<PathBuf>,
    /// The extensions' host sides; an extension's request reaches only the
    /// one with its name.
    pub host_extensions: Vec<Arc<dyn HostExtension>>,
    /// The guide the app serves, as text, for the host sides
    /// (`HostContext::help_guide_text`).
    pub guide_text: Arc<str>,
}

#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error("the app is shutting down")]
    Gone,
    #[error(transparent)]
    Intent(#[from] IntentError),
}

enum Request {
    AppReady {
        reply: oneshot::Sender<Snapshot>,
    },
    Intent {
        intent: Intent,
        reply: oneshot::Sender<Result<(), IntentError>>,
    },
    ListWindow {
        view: ViewKey,
        start: u32,
        len: u32,
        reply: oneshot::Sender<ListWindow>,
    },
    SearchSuggestions {
        text: String,
        cursor: u32,
        reply: oneshot::Sender<Vec<SearchSuggestionDto>>,
    },
    RecipientSuggestions {
        text: String,
        reply: oneshot::Sender<Vec<RecipientSuggestionDto>>,
    },
    RecipientPicker {
        tab: RecipientPickerTab,
        query: String,
        offset: u32,
        limit: u32,
        reply: oneshot::Sender<RecipientPickerPageDto>,
    },
    Resource {
        path_and_query: String,
        reply: oneshot::Sender<Response<Vec<u8>>>,
    },
    LinkClicked {
        url: String,
    },
    /// The operating system told the app something (`platform/`).
    Platform(PlatformEvent),
    /// A host extension asked for something. Its payload is never logged.
    Extension {
        extension: &'static str,
        reply: HostReply,
    },
    /// The open dialog of an extension's file pick ended: the file chosen,
    /// or none. Never logged.
    ExtensionFilePicked {
        paths: Vec<PathBuf>,
    },
    /// The person closed the window of the message `composer`.
    ComposerWindowClosing {
        composer: u32,
    },
    /// The person closed the window of the mail `message`.
    MessageWindowClosing {
        message: MessageId,
    },
    Flush {
        reply: oneshot::Sender<()>,
    },
    /// The save dialog ended.
    TextFileSaved {
        outcome: SaveOutcome,
    },
    /// The file dialog ended with these files.
    FilesPicked {
        composer: u32,
        images_only: bool,
        paths: Vec<PathBuf>,
    },
    /// The photo dialog of the account page `page` ended with this file.
    AvatarPicked {
        page: u32,
        path: PathBuf,
    },
    /// The picture of the pick `pick` was read and cropped off the bridge task.
    AvatarPrepared {
        page: u32,
        pick: u32,
        result: Result<Vec<u8>, AvatarRefusal>,
    },
    /// The key file dialog of the pick `pick` ended with this file.
    KeyFilePicked {
        page: u32,
        pick: u32,
        path: PathBuf,
    },
    /// The key file of the pick `pick` was read off the bridge task. The
    /// text is a `SecretText`: `Debug` cannot print it.
    KeyFileRead {
        page: u32,
        pick: u32,
        read: Result<SecretText, KeyFileRefusal>,
    },
    /// Files were read off the bridge task.
    FilesRead {
        composer: u32,
        inline: bool,
        files: Vec<FileRead>,
    },
    /// The short pause after the last change of a message ended.
    LocalAutosaveDue {
        composer: u32,
    },
    /// The long pause after the last change of a message ended.
    ImapAutosaveDue {
        composer: u32,
    },
    /// The delay before send `send` goes ended.
    SendDelayDue {
        send: u32,
    },
    /// The flow of the sign-in `sign_in` asks to show the provider's page.
    OpenSignInPage {
        sign_in: u32,
        url: String,
    },
    /// The sign-in `sign_in` ended.
    SignInFinished {
        sign_in: u32,
        result: Result<OAuthTokens, SignInFailure>,
    },
    /// A picture from the clipboard, as raw bytes.
    PastedImage {
        composer: u32,
        bytes: Vec<u8>,
        reply: oneshot::Sender<Result<(), IntentError>>,
    },
}

/// A cheap, clonable way to reach the bridge task from any thread.
#[derive(Clone)]
pub struct BridgeHandle {
    requests: mpsc::UnboundedSender<Request>,
}

impl BridgeHandle {
    /// The whole screen, numbered with the last patch sent.
    pub async fn app_ready(&self) -> Result<Snapshot, BridgeError> {
        self.ask(|reply| Request::AppReady { reply }).await
    }

    pub async fn intent(&self, intent: Intent) -> Result<(), BridgeError> {
        Ok(self
            .ask(|reply| Request::Intent { intent, reply })
            .await??)
    }

    pub async fn list_window(
        &self,
        view: ViewKey,
        start: u32,
        len: u32,
    ) -> Result<ListWindow, BridgeError> {
        self.ask(|reply| Request::ListWindow {
            view,
            start,
            len,
            reply,
        })
        .await
    }

    pub async fn search_suggestions(
        &self,
        text: String,
        cursor: u32,
    ) -> Result<Vec<SearchSuggestionDto>, BridgeError> {
        self.ask(|reply| Request::SearchSuggestions {
            text,
            cursor,
            reply,
        })
        .await
    }

    /// A window onto the recipient picker's list.
    pub async fn recipient_picker(
        &self,
        tab: RecipientPickerTab,
        query: String,
        offset: u32,
        limit: u32,
    ) -> Result<RecipientPickerPageDto, BridgeError> {
        self.ask(|reply| Request::RecipientPicker {
            tab,
            query,
            offset,
            limit,
            reply,
        })
        .await
    }

    /// What a recipient field offers for the `text` typed in it.
    pub async fn recipient_suggestions(
        &self,
        text: String,
    ) -> Result<Vec<RecipientSuggestionDto>, BridgeError> {
        self.ask(|reply| Request::RecipientSuggestions { text, reply })
            .await
    }

    /// A picture pasted into the composer, as raw bytes (never JSON).
    pub async fn attach_pasted(&self, composer: u32, bytes: Vec<u8>) -> Result<(), BridgeError> {
        Ok(self
            .ask(|reply| Request::PastedImage {
                composer,
                bytes,
                reply,
            })
            .await??)
    }

    /// Answer an `alcedo-mail` request.
    pub async fn resource(&self, path_and_query: String) -> Result<Response<Vec<u8>>, BridgeError> {
        self.ask(|reply| Request::Resource {
            path_and_query,
            reply,
        })
        .await
    }

    /// A link in a mail asked for a new window. Goes through the same checks
    /// as an `OpenLink` intent.
    pub fn link_clicked(&self, url: String) {
        self.tell(Request::LinkClicked { url });
    }

    /// The operating system told the app something: the main window's
    /// events, a tray click, a notification button, a second launch, the
    /// network. Its size is saved by [`Self::flush`].
    pub fn platform(&self, event: PlatformEvent) {
        self.tell(Request::Platform(event));
    }

    /// The close button of the window of the message `composer` was pressed.
    pub fn composer_window_closing(&self, composer: u32) {
        self.tell(Request::ComposerWindowClosing { composer });
    }

    /// The close button of the window of the mail `message` was pressed.
    pub fn message_window_closing(&self, message: i64) {
        self.tell(Request::MessageWindowClosing {
            message: MessageId(message),
        });
    }

    /// Save anything pending (the window size); returns once written.
    pub async fn flush(&self) {
        let _ = self.ask(|reply| Request::Flush { reply }).await;
    }

    async fn ask<T>(
        &self,
        request: impl FnOnce(oneshot::Sender<T>) -> Request,
    ) -> Result<T, BridgeError> {
        let (reply, answer) = oneshot::channel();
        self.requests
            .send(request(reply))
            .map_err(|_| BridgeError::Gone)?;
        answer.await.map_err(|_| BridgeError::Gone)
    }

    fn tell(&self, request: Request) {
        if self.requests.send(request).is_err() {
            tracing::debug!("bridge is gone; request dropped");
        }
    }
}

/// Start the bridge task on `runtime`. It asks the engine for the first list
/// right away and runs until every [`BridgeHandle`] is dropped. `platform`
/// makes the seams, given where they report the operating system's events.
pub fn spawn<H: Host>(
    runtime: &tokio::runtime::Handle,
    state: AppState,
    host: H,
    platform: impl FnOnce(PlatformSink) -> Platform,
    engine: EngineLink,
    config: BridgeConfig,
) -> BridgeHandle {
    let (requests_tx, requests_rx) = mpsc::unbounded_channel();
    let events: PlatformSink = {
        // Weak, so the seams do not keep the task alive.
        let replies = requests_tx.downgrade();
        std::sync::Arc::new(move |event| {
            if let Some(replies) = replies.upgrade() {
                let _ = replies.send(Request::Platform(event));
            }
        })
    };
    let bridge = Bridge {
        state,
        host,
        platform: platform(events),
        desktop: platform::DesktopBridge::new(config.opened_attachments),
        engine_commands: engine.commands,
        resources: ResourceCache::default(),
        seq: 0,
        frame_ancestors: config.frame_ancestors,
        clock: config.clock,
        autosave: HashMap::new(),
        autosave_pauses: config.autosave_pauses,
        sign_in: config.sign_in,
        signing_in: HashMap::new(),
        host_extensions: config.host_extensions,
        guide_text: config.guide_text,
        extension_pick: None,
        // Weak, so the task still ends when every handle is dropped.
        replies: requests_tx.downgrade(),
    };
    runtime.spawn(bridge.run(engine.events, requests_rx));
    BridgeHandle {
        requests: requests_tx,
    }
}

struct Bridge<H> {
    state: AppState,
    host: H,
    platform: Platform,
    /// What each OS area keeps on the bridge's side.
    desktop: platform::DesktopBridge,
    engine_commands: flume::Sender<UiCommand>,
    resources: ResourceCache,
    /// Number of the last patch sent.
    seq: u64,
    frame_ancestors: String,
    clock: Clock,
    /// The pauses running for each message being written, by its id; a
    /// change replaces that message's pair only. Owned by this task alone; a
    /// pair goes once its last pause has run.
    autosave: HashMap<u32, [AbortOnDrop; 2]>,
    autosave_pauses: AutosavePauses,
    sign_in: SignInSetup,
    /// The browser sign-ins running now, one per place. Owned by this task
    /// alone; dropping one stops its flow.
    signing_in: HashMap<SignInPlace, RunningSignIn>,
    host_extensions: Vec<Arc<dyn HostExtension>>,
    guide_text: Arc<str>,
    /// The extension file dialog open now, if any: one at a time over the
    /// main window. Owned by this task alone.
    extension_pick: Option<PendingPick>,
    /// Where the host reports back to this task.
    replies: mpsc::WeakUnboundedSender<Request>,
}

impl<H: Host> Bridge<H> {
    async fn run(
        mut self,
        events: flume::Receiver<SyncEvent>,
        mut requests: mpsc::UnboundedReceiver<Request>,
    ) {
        let start = self.state.start();
        self.carry_out(start);
        platform::started(&mut self);
        let recovered = self.host.load_recovered_drafts();
        if !recovered.is_empty() {
            tracing::info!(
                count = recovered.len(),
                "drafts from an earlier session found"
            );
            let outcome = self.state.recovered_drafts(recovered);
            self.carry_out(outcome);
        }
        let mut engine_running = true;
        loop {
            tokio::select! {
                event = events.recv_async(), if engine_running => match event {
                    Ok(event) => self.on_event(event),
                    Err(_) => {
                        tracing::warn!("mail engine stopped; the screen no longer updates");
                        engine_running = false;
                    }
                },
                request = requests.recv() => match request {
                    Some(request) => self.on_request(request),
                    None => break,
                },
            }
        }
        tracing::debug!("bridge stopped");
    }

    fn on_event(&mut self, event: SyncEvent) {
        let now = (self.clock)();
        let outcome = self.state.apply_event(event, &now);
        self.carry_out(outcome);
    }

    #[expect(clippy::too_many_lines)]
    fn on_request(&mut self, request: Request) {
        let now = (self.clock)();
        match request {
            Request::AppReady { reply } => {
                // A launch's link that waited for the page opens first, so
                // this snapshot shows its message.
                let outcome = self.state.page_ready();
                self.carry_out(outcome);
                let _ = reply.send(self.state.snapshot(self.seq, &now));
            }
            Request::Intent { intent, reply } => {
                let result = self.apply_intent(intent, &now);
                let _ = reply.send(result);
            }
            Request::ListWindow {
                view,
                start,
                len,
                reply,
            } => {
                let _ = reply.send(self.state.list_window(view, start, len, &now));
            }
            Request::SearchSuggestions {
                text,
                cursor,
                reply,
            } => {
                let _ = reply.send(self.state.search_suggestions(&text, cursor, &now));
            }
            Request::RecipientPicker {
                tab,
                query,
                offset,
                limit,
                reply,
            } => {
                let _ = reply.send(self.state.recipient_picker_page(tab, &query, offset, limit));
            }
            Request::RecipientSuggestions { text, reply } => {
                let _ = reply.send(self.state.recipient_suggestions(&text));
            }
            Request::Resource {
                path_and_query,
                reply,
            } => {
                let served = Served {
                    cache: &self.resources,
                    state: &self.state,
                };
                let _ = reply.send(protocol::build_response(
                    &path_and_query,
                    &served,
                    &self.frame_ancestors,
                ));
            }
            Request::LinkClicked { url } => {
                // The refusal reason names only the scheme, never the URL.
                if let Err(err) = self.apply_intent(Intent::OpenLink { url }, &now) {
                    tracing::info!(%err, "link in a mail not opened");
                }
            }
            Request::Platform(event) => platform::on_event(self, event, &now),
            Request::Extension { extension, reply } => self.on_host_reply(extension, reply),
            Request::ExtensionFilePicked { paths } => self.extension_file_picked(paths),
            Request::ComposerWindowClosing { composer } => {
                tracing::debug!(composer, "a composer window's close button");
                let outcome = self.state.composer_window_closing(composer);
                self.carry_out(outcome);
            }
            Request::MessageWindowClosing { message } => {
                tracing::debug!("a message window's close button");
                let outcome = self.state.message_window_closing(message);
                self.carry_out(outcome);
            }
            Request::TextFileSaved { outcome } => {
                let outcome = self.state.text_file_saved(outcome);
                self.carry_out(outcome);
            }
            Request::FilesPicked {
                composer,
                images_only,
                paths,
            } => {
                let outcome = self.state.files_picked(composer, paths, images_only);
                self.carry_out(outcome);
            }
            Request::AvatarPicked { page, path } => {
                let outcome = self.state.set_avatar_from_path(page, path);
                self.carry_out(outcome);
            }
            Request::AvatarPrepared { page, pick, result } => {
                let outcome = self.state.avatar_prepared(page, pick, result);
                self.carry_out(outcome);
            }
            Request::KeyFilePicked { page, pick, path } => {
                let replies = self.replies.clone();
                // A read of at most 1 MiB: still never on the bridge task.
                tokio::task::spawn_blocking(move || {
                    let read = read_key_file(&path);
                    if let Some(replies) = replies.upgrade() {
                        let _ = replies.send(Request::KeyFileRead { page, pick, read });
                    }
                });
            }
            Request::KeyFileRead { page, pick, read } => {
                let outcome = self.state.pgp_key_file_read(page, pick, read);
                self.carry_out(outcome);
            }
            Request::FilesRead {
                composer,
                inline,
                files,
            } => {
                let outcome = self.state.files_read(composer, inline, files);
                self.carry_out(outcome);
            }
            Request::LocalAutosaveDue { composer } => {
                let outcome = self.state.autosave_local(composer);
                self.carry_out(outcome);
            }
            Request::ImapAutosaveDue { composer } => {
                self.autosave.remove(&composer);
                let outcome = self.state.autosave_imap(composer);
                self.carry_out(outcome);
            }
            Request::SendDelayDue { send } => {
                tracing::debug!(send, "send delay over");
                let outcome = self.state.send_delay_elapsed(send);
                self.carry_out(outcome);
            }
            Request::PastedImage {
                composer,
                bytes,
                reply,
            } => {
                tracing::info!(bytes = bytes.len(), "a picture pasted into the composer");
                let result = self.state.paste_image(composer, bytes).map(|outcome| {
                    self.carry_out(outcome);
                });
                let _ = reply.send(result);
            }
            Request::OpenSignInPage { sign_in, url } => self.open_sign_in_page(sign_in, &url),
            Request::SignInFinished { sign_in, result } => {
                self.signing_in.retain(|_, running| running.id != sign_in);
                // The failure's text can name the address: never at info.
                tracing::info!(sign_in, signed_in = result.is_ok(), "browser sign-in ended");
                if let Err(SignInFailure::Refused(reason)) = &result {
                    tracing::debug!(sign_in, %reason, "browser sign-in refused");
                }
                let outcome = self.state.sign_in_finished(sign_in, result);
                self.carry_out(outcome);
            }
            Request::Flush { reply } => {
                platform::flush(self);
                let _ = reply.send(());
            }
        }
    }

    /// Hand `payload` to the host extension `name`, with what it may do.
    fn to_host_extension(&self, name: &str, payload: serde_json::Value) {
        let Some(extension) = self
            .host_extensions
            .iter()
            .find(|extension| extension.name() == name)
        else {
            tracing::warn!(extension = name, "request for no host extension dropped");
            return;
        };
        let replies = self.replies.clone();
        let sink: ReplySink = Arc::new(move |extension, reply| {
            if let Some(replies) = replies.upgrade() {
                let _ = replies.send(Request::Extension { extension, reply });
            }
        });
        let ctx = HostContext::new(
            extension.name(),
            self.engine_commands.clone(),
            sink,
            self.guide_text.clone(),
        );
        extension.handle(payload, ctx);
    }

    /// What a host extension asked of the screen.
    fn on_host_reply(&mut self, extension: &'static str, reply: HostReply) {
        match reply {
            HostReply::ToWeb(payload) => self.emit(PatchKind::Extension {
                extension: extension.to_string(),
                payload: Box::new(payload),
            }),
            HostReply::Toast(text) => {
                let outcome = self.state.extension_toast(text);
                self.carry_out(outcome);
            }
            HostReply::OpenUrl(url) => {
                tracing::info!(extension, scheme = url.scheme(), "extension opens a page");
                self.host.open_external(url.as_str());
            }
            HostReply::ToRules(payload) => {
                let outcome = self.state.extension_host_replied(extension, payload);
                self.carry_out(outcome);
            }
            HostReply::PickFile { pick, done } => self.pick_extension_file(extension, &pick, done),
        }
    }

    /// Show the open dialog `extension` asked for, unless one is open: that
    /// one keeps the window, and this one is answered "busy".
    fn pick_extension_file(
        &mut self,
        extension: &'static str,
        pick: &FilePick,
        done: PickAnswerDone,
    ) {
        if let Some(open) = &self.extension_pick {
            tracing::info!(
                extension,
                open = open.extension,
                "extension file pick refused: one is open"
            );
            done(PickAnswer::Busy);
            return;
        }
        tracing::info!(extension, "extension file pick");
        self.extension_pick = Some(PendingPick { extension, done });
        let replies = self.replies.clone();
        self.host.pick_extension_file(
            pick,
            Box::new(move |paths| {
                if let Some(replies) = replies.upgrade() {
                    let _ = replies.send(Request::ExtensionFilePicked { paths });
                }
            }),
        );
    }

    /// The extension's dialog ended: its host side hears the file (or that
    /// none was chosen), and another may open.
    fn extension_file_picked(&mut self, paths: Vec<PathBuf>) {
        let Some(PendingPick { extension, done }) = self.extension_pick.take() else {
            tracing::debug!("a file pick ended with none open");
            return;
        };
        let answer = paths
            .into_iter()
            .next()
            .map_or(PickAnswer::Cancelled, PickAnswer::Chosen);
        let chosen = matches!(answer, PickAnswer::Chosen(_));
        tracing::info!(extension, chosen, "extension file pick ended");
        done(answer);
    }

    /// A refused request from an extension's page is still refused, and its
    /// page is told why (the refused intent's own outcome is dropped).
    fn apply_intent(&mut self, intent: Intent, now: &DateTime<Local>) -> Result<(), IntentError> {
        let listener = alcedo_app::state::refusal_listener(&intent);
        let outcome = self.state.apply_intent(intent, now).inspect_err(|err| {
            tracing::debug!(%err, "intent refused");
        });
        match outcome {
            Ok(outcome) => {
                self.carry_out(outcome);
                Ok(())
            }
            Err(err) => {
                if let Some(extension) = listener {
                    let reply = self.state.extension_request_refused(&extension, &err);
                    self.carry_out(reply);
                }
                Err(err)
            }
        }
    }

    /// Effects first, so a document is stored before the patch that names its
    /// address reaches the webview; then engine commands; then the patches.
    fn carry_out(&mut self, outcome: Outcome) {
        let Outcome {
            commands,
            patches,
            effects,
        } = outcome;
        for effect in effects {
            self.carry_out_effect(effect);
        }
        for command in commands {
            if self.engine_commands.send(command).is_err() {
                tracing::warn!("mail engine is gone; command dropped");
            }
        }
        for kind in patches {
            self.emit(kind);
        }
    }

    #[expect(clippy::too_many_lines)]
    fn carry_out_effect(&mut self, effect: Effect) {
        match effect {
            Effect::StoreDocument {
                message,
                key,
                document,
            } => self.resources.store_document(message, key, document),
            Effect::StorePreview {
                composer,
                key,
                document,
            } => self.resources.store_preview(composer, key, document),
            Effect::StoreInlineImages { images } => {
                let dropped = self.resources.store_inline_images(images);
                if dropped > 0 {
                    tracing::debug!(dropped, "inline parts that are not raster images not kept");
                }
            }
            Effect::OpenExternal { url } => {
                tracing::info!(scheme = scheme_of(&url), "opening a link in the browser");
                self.host.open_external(&url);
            }
            Effect::Extension { extension, payload } => self.to_host_extension(&extension, payload),
            Effect::SaveSettings { settings } => self.host.save_settings(&settings),
            Effect::CopyText { text } => {
                tracing::info!(
                    chars = text.chars().count(),
                    "copying text to the clipboard"
                );
                self.platform.clipboard.copy_text(&text);
            }
            Effect::SaveTextFile { file_name, text } => {
                tracing::info!(bytes = text.len(), "asking where to save a text file");
                let replies = self.replies.clone();
                self.host.save_text_file(
                    &file_name,
                    &text,
                    Box::new(move |outcome| {
                        if let Some(replies) = replies.upgrade() {
                            let _ = replies.send(Request::TextFileSaved { outcome });
                        }
                    }),
                );
            }
            Effect::SaveRawSource { file_name, bytes } => {
                platform::raw_source::save(self, &file_name, bytes);
            }
            Effect::PickFiles {
                composer,
                images_only,
                extensions,
            } => {
                tracing::info!(images_only, "asking which files to add");
                let replies = self.replies.clone();
                self.host.pick_files(
                    composer,
                    images_only,
                    &extensions,
                    Box::new(move |paths| {
                        if paths.is_empty() {
                            return;
                        }
                        if let Some(replies) = replies.upgrade() {
                            let _ = replies.send(Request::FilesPicked {
                                composer,
                                images_only,
                                paths,
                            });
                        }
                    }),
                );
            }
            Effect::ReadFiles {
                composer,
                inline,
                paths,
            } => {
                tracing::info!(count = paths.len(), inline, "reading files for a message");
                let replies = self.replies.clone();
                // Disk reads of up to 100 MB each: never on the bridge task.
                tokio::task::spawn_blocking(move || {
                    let files = read_files(&paths);
                    if let Some(replies) = replies.upgrade() {
                        let _ = replies.send(Request::FilesRead {
                            composer,
                            inline,
                            files,
                        });
                    }
                });
            }
            Effect::PickAvatar { page } => {
                tracing::info!(page, "asking which picture to use as a chip photo");
                let replies = self.replies.clone();
                self.host.pick_photo(Box::new(move |paths| {
                    let Some(path) = paths.into_iter().next() else {
                        return;
                    };
                    if let Some(replies) = replies.upgrade() {
                        let _ = replies.send(Request::AvatarPicked { page, path });
                    }
                }));
            }
            Effect::PrepareAvatar { page, pick, path } => {
                let replies = self.replies.clone();
                // A read of up to 10 MB and a decode: never on the bridge task.
                tokio::task::spawn_blocking(move || {
                    let result = crate::avatar_image::prepare(&path);
                    if let Some(replies) = replies.upgrade() {
                        let _ = replies.send(Request::AvatarPrepared { page, pick, result });
                    }
                });
            }
            Effect::PickKeyFile { page, pick } => {
                tracing::info!(page, "asking which OpenPGP key file to import");
                let replies = self.replies.clone();
                // The dialog answers on the window's thread: the read starts
                // from the bridge task ([`Request::KeyFilePicked`]).
                self.host.pick_key_file(Box::new(move |paths| {
                    let Some(path) = paths.into_iter().next() else {
                        return;
                    };
                    if let Some(replies) = replies.upgrade() {
                        let _ = replies.send(Request::KeyFilePicked { page, pick, path });
                    }
                }));
            }
            Effect::AutosaveSoon { composer } => self.restart_autosave(composer),
            Effect::HoldSend { send, seconds } => {
                tracing::info!(seconds, "holding a message before it is sent");
                self.hold_send(send, seconds);
            }
            Effect::SaveLocalDraft { composer, local } => {
                self.host.save_local_draft(composer, *local);
            }
            Effect::ClearLocalDraft { composer } => {
                self.host.clear_local_draft(composer);
            }
            Effect::ForgetRecoveredDrafts { drafts } => {
                tracing::info!(count = drafts.len(), "drafts of an earlier session removed");
                self.host.forget_recovered_drafts(&drafts);
            }
            Effect::ShowComposerWindow { composer, title } => {
                tracing::info!(composer, "opening a composer window");
                self.host.show_composer_window(composer, &title);
            }
            Effect::CloseComposerWindow { composer } => {
                tracing::info!(composer, "closing a composer window");
                self.host.close_composer_window(composer);
            }
            Effect::ShowMessageWindow { message, title } => {
                tracing::info!("opening a message window");
                self.host.show_message_window(message, &title);
            }
            Effect::CloseMessageWindow { message } => {
                tracing::info!("closing a message window");
                self.host.close_message_window(message);
            }
            Effect::StartSignIn {
                sign_in,
                place,
                provider,
                email,
            } => self.start_sign_in(sign_in, place, provider, &email),
            Effect::CancelSignIn { sign_in } => {
                let running = self.signing_in.len();
                self.signing_in.retain(|_, flow| flow.id != sign_in);
                if self.signing_in.len() < running {
                    tracing::info!(sign_in, "browser sign-in stopped");
                }
            }
            Effect::Quit => {
                tracing::info!("quit asked for");
                self.host.quit();
            }
            Effect::OpenHelp { place, theme } => {
                tracing::info!(section = place.anchor(), "opening help");
                let accent = accent_paint(self.state.settings().accent_color, theme);
                self.host.show_help(&place, theme, accent);
            }
            Effect::ReloadHelp { place, theme } => {
                tracing::debug!(?theme, "help follows the theme");
                self.host.reload_help(&place, theme);
            }
            Effect::Platform(call) => platform::carry_out(self, call),
        }
    }

    /// A change to `composer`: both its pauses start over. Its earlier pair is
    /// cancelled, so a message that is typed in without a stop is saved once,
    /// after the stop; another message's pauses run on.
    fn restart_autosave(&mut self, composer: u32) {
        let replies = self.replies.clone();
        let pauses = self.autosave_pauses;
        let wait = |pause: Duration, due: fn(u32) -> Request| {
            let replies = replies.clone();
            tokio::spawn(async move {
                tokio::time::sleep(pause).await;
                if let Some(replies) = replies.upgrade() {
                    let _ = replies.send(due(composer));
                }
            })
        };
        let pair = [
            AbortOnDrop(wait(pauses.local, |composer| Request::LocalAutosaveDue {
                composer,
            })),
            AbortOnDrop(wait(pauses.imap, |composer| Request::ImapAutosaveDue {
                composer,
            })),
        ];
        self.autosave.insert(composer, pair);
    }

    /// The send delay. Not cancelled on Undo: the state knows the send is
    /// gone and ignores its end, and a later send has its own number.
    fn hold_send(&self, send: u32, seconds: u32) {
        let replies = self.replies.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(u64::from(seconds))).await;
            if let Some(replies) = replies.upgrade() {
                let _ = replies.send(Request::SendDelayDue { send });
            }
        });
    }

    /// Run the sign-in `sign_in` on a task of its own. The flow runs on a
    /// second task inside it, so a panic in the flow still ends the sign-in
    /// (as "interrupted"), and stopping the outer task stops the flow.
    fn start_sign_in(
        &mut self,
        sign_in: u32,
        place: SignInPlace,
        provider: OAuthProvider,
        email: &str,
    ) {
        tracing::info!(sign_in, ?place, ?provider, "browser sign-in started");
        let replies = self.replies.clone();
        let open_page: OpenAuthUrl = Box::new({
            let replies = replies.clone();
            move |url| {
                if let Some(replies) = replies.upgrade() {
                    let _ = replies.send(Request::OpenSignInPage { sign_in, url });
                }
            }
        });
        let mut flow = AbortOnDrop(tokio::spawn(
            self.sign_in.backend.sign_in(provider, email, open_page),
        ));
        let task = tokio::spawn(async move {
            let result = match (&mut flow.0).await {
                Ok(result) => result,
                Err(_) => Err(SignInFailure::Interrupted),
            };
            if let Some(replies) = replies.upgrade() {
                let _ = replies.send(Request::SignInFinished { sign_in, result });
            }
        });
        // One per place: the state starts no second one in a place, so this
        // replaces nothing (and a replaced one would stop).
        self.signing_in.insert(
            place,
            RunningSignIn {
                id: sign_in,
                provider,
                _task: AbortOnDrop(task),
            },
        );
    }

    /// Show the running sign-in's page, if it is that provider's own.
    fn open_sign_in_page(&self, sign_in: u32, url: &str) {
        let Some(running) = self
            .signing_in
            .values()
            .find(|running| running.id == sign_in)
        else {
            tracing::debug!(sign_in, "page of a sign-in that is over not opened");
            return;
        };
        let provider = running.provider;
        if !self.sign_in.opens_browser {
            tracing::info!(
                sign_in,
                "this run opens no browser; sign-in page not opened"
            );
            return;
        }
        let Some(page) = alcedo_oauth::sign_in_page(provider, url) else {
            tracing::warn!(
                sign_in,
                ?provider,
                "sign-in page refused: not the provider's own"
            );
            return;
        };
        tracing::info!(
            sign_in,
            ?provider,
            "opening the sign-in page in the browser"
        );
        self.host.open_sign_in_page(&page);
    }

    fn emit(&mut self, kind: PatchKind) {
        self.seq += 1;
        self.host.emit_patch(&Patch {
            seq: self.seq,
            kind,
        });
    }
}

/// A task that stops when it is dropped.
struct AbortOnDrop<T = ()>(tokio::task::JoinHandle<T>);

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// The browser sign-in the bridge runs.
struct RunningSignIn {
    id: u32,
    provider: OAuthProvider,
    /// Dropping it stops the sign-in.
    _task: AbortOnDrop,
}

fn scheme_of(url: &str) -> &str {
    url.split_once(':').map_or("", |(scheme, _)| scheme)
}
