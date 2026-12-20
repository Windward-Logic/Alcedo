//! The bridge driven end to end: mock engine in, a fake host and the
//! recording platform out.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use alcedo_app::contract::{
    AccentPaintDto, ColorScheme, HelpPlace, HelpTopic, Intent, MenuTarget, Patch, PatchKind,
    PickerMode, ReaderDto, RowDto, SearchScope, SelectMode, SettingChange, SettingsDto, ThemeName,
    ViewKey,
};
use alcedo_app::mock_engine::{MockEngine, MockFixture, MockProbe};
use alcedo_app::mock_rich::NEWSLETTER_IMAGE_URL;
use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::window_state::MainWindowEvent;
use alcedo_app::state::{AppConfig, AppState, SaveOutcome};
use alcedo_app::window_state::WindowMode;
use alcedo_core::{Folder, MessageId, SpecialUse, SyncEvent, UiCommand};
use chrono::{DateTime, Local, TimeZone, Utc};
use tauri::http::{StatusCode, header};
use tokio::sync::mpsc;

use super::{
    AutosavePauses, BridgeConfig, BridgeError, BridgeHandle, Host, PickDone, SaveDone, spawn,
};
use crate::engine::EngineLink;
use crate::host_extension::FilePick;
use crate::platform::fakes::{Call, Recording};
use crate::sign_in::SignInSetup;

mod account_settings;
mod add_account;
mod attachments;
mod extensions;
mod launch;
mod pgp_keys;
mod platform;
mod remove_account;
mod sign_in;
mod tray;
mod window;
use alcedo_app::compose_draft_store::{LocalDraft, RecoveredDraft};

const MAIL_ORIGIN: &str = "alcedo-mail://localhost";
/// The avatar key of the test runs: what every photo address carries.
const AVATAR_KEY: &str = "5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e";
const WAIT: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Recorded {
    opened: Vec<String>,
    /// Sign-in pages opened in the browser.
    sign_in_pages: Vec<String>,
    saved: Vec<SettingsDto>,
    quits: u32,
    saved_files: Vec<(String, String)>,
    /// What the fake file dialog answers with, and what it was asked.
    offered_files: Vec<std::path::PathBuf>,
    picks: Vec<(bool, Vec<String>)>,
    /// Messages the fake store was given, the ones it was told to clear, what
    /// it offers as left by an earlier session, and what it was told to forget.
    local_saves: Vec<(u32, LocalDraft)>,
    local_clears: Vec<u32>,
    left_behind: Vec<RecoveredDraft>,
    forgotten: usize,
    /// Composer windows opened (with their titles) and closed, in order.
    shown_windows: Vec<(u32, String)>,
    closed_windows: Vec<u32>,
    shown_message_windows: Vec<(MessageId, String)>,
    closed_message_windows: Vec<MessageId>,
    /// The message each file dialog stood over.
    pick_parents: Vec<u32>,
    /// Photo dialogs shown.
    photo_picks: u32,
    /// OpenPGP key file dialogs shown.
    key_file_picks: u32,
    /// Help shown, and reloaded in a new theme, in order.
    help: Vec<(bool, HelpPlace, ThemeName)>,
    /// Each extension file dialog shown, as asked for.
    extension_picks: Vec<FilePick>,
    /// The extension file dialog left open (the person has not answered).
    open_extension_pick: Option<PickDone>,
}

struct FakeHost {
    patches: mpsc::UnboundedSender<Patch>,
    recorded: Arc<Mutex<Recorded>>,
}

impl Host for FakeHost {
    fn emit_patch(&self, patch: &Patch) {
        let _ = self.patches.send(patch.clone());
    }
    fn open_external(&self, url: &str) {
        self.recorded.lock().unwrap().opened.push(url.to_string());
    }
    fn open_sign_in_page(&self, url: &str) {
        self.recorded
            .lock()
            .unwrap()
            .sign_in_pages
            .push(url.to_string());
    }
    fn save_settings(&self, settings: &SettingsDto) {
        self.recorded.lock().unwrap().saved.push(settings.clone());
    }
    fn quit(&self) {
        self.recorded.lock().unwrap().quits += 1;
    }
    fn save_text_file(&self, file_name: &str, text: &str, done: SaveDone) {
        let mut recorded = self.recorded.lock().unwrap();
        recorded
            .saved_files
            .push((file_name.to_string(), text.to_string()));
        // The person picks a file at once.
        done(SaveOutcome::Saved);
    }
    fn pick_files(&self, composer: u32, images_only: bool, extensions: &[String], done: PickDone) {
        self.recorded.lock().unwrap().pick_parents.push(composer);
        self.pick(images_only, extensions, done);
    }
    fn pick_key_file(&self, done: PickDone) {
        let mut recorded = self.recorded.lock().unwrap();
        recorded.key_file_picks += 1;
        // The person picks at once.
        done(recorded.offered_files.clone());
    }
    fn pick_photo(&self, done: PickDone) {
        let mut recorded = self.recorded.lock().unwrap();
        recorded.photo_picks += 1;
        // The person picks at once.
        done(recorded.offered_files.clone());
    }
    fn pick_extension_file(&self, pick: &FilePick, done: PickDone) {
        // The dialog stays open until the test answers for the person.
        let mut recorded = self.recorded.lock().unwrap();
        recorded.extension_picks.push(pick.clone());
        recorded.open_extension_pick = Some(done);
    }
    fn show_composer_window(&self, composer: u32, title: &str) {
        self.recorded
            .lock()
            .unwrap()
            .shown_windows
            .push((composer, title.to_string()));
    }
    fn close_composer_window(&self, composer: u32) {
        self.recorded.lock().unwrap().closed_windows.push(composer);
    }
    fn show_message_window(&self, message: MessageId, title: &str) {
        self.recorded
            .lock()
            .unwrap()
            .shown_message_windows
            .push((message, title.to_string()));
    }
    fn close_message_window(&self, message: MessageId) {
        self.recorded
            .lock()
            .unwrap()
            .closed_message_windows
            .push(message);
    }
    fn save_local_draft(&self, composer: u32, local: LocalDraft) {
        self.recorded
            .lock()
            .unwrap()
            .local_saves
            .push((composer, local));
    }
    fn clear_local_draft(&self, composer: u32) {
        self.recorded.lock().unwrap().local_clears.push(composer);
    }
    fn load_recovered_drafts(&self) -> Vec<RecoveredDraft> {
        self.recorded.lock().unwrap().left_behind.clone()
    }
    fn forget_recovered_drafts(&self, drafts: &[RecoveredDraft]) {
        self.recorded.lock().unwrap().forgotten += drafts.len();
    }
    fn show_help(&self, place: &HelpPlace, theme: ThemeName, _accent: AccentPaintDto) {
        self.recorded
            .lock()
            .unwrap()
            .help
            .push((false, place.clone(), theme));
    }
    fn reload_help(&self, place: &HelpPlace, theme: ThemeName) {
        self.recorded
            .lock()
            .unwrap()
            .help
            .push((true, place.clone(), theme));
    }
}

impl FakeHost {
    fn pick(&self, images_only: bool, extensions: &[String], done: PickDone) {
        let mut recorded = self.recorded.lock().unwrap();
        recorded.picks.push((images_only, extensions.to_vec()));
        // The person picks at once.
        done(recorded.offered_files.clone());
    }
}

fn fixed_now() -> DateTime<Local> {
    Local.from_utc_datetime(&base().naive_utc())
}

fn base() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 3, 10, 12, 0, 0).unwrap()
}

struct Running {
    bridge: BridgeHandle,
    patches: mpsc::UnboundedReceiver<Patch>,
    recorded: Arc<Mutex<Recorded>>,
    /// Every call to the platform's seams, in order.
    platform: Recording,
    fixture: MockFixture,
    /// Tells when the engine has answered every command sent so far.
    engine: MockProbe,
    /// The bridge's end of the engine's events, only to see that it is
    /// empty ([`Running::catch_up`]); never received from.
    engine_events: flume::Receiver<SyncEvent>,
}

fn start(fixture: MockFixture) -> Running {
    start_with(fixture, SettingsDto::default())
}

fn start_with_left_behind(fixture: MockFixture, left_behind: Vec<RecoveredDraft>) -> Running {
    start_in(fixture, SettingsDto::default(), left_behind)
}

fn start_with(fixture: MockFixture, settings: SettingsDto) -> Running {
    start_in(fixture, settings, Vec::new())
}

/// The demo's sign-in: the fake, and no browser.
fn demo_sign_in() -> SignInSetup {
    SignInSetup {
        backend: Arc::new(crate::sign_in::FakeSignIn::default()),
        opens_browser: false,
    }
}

fn start_in(
    fixture: MockFixture,
    settings: SettingsDto,
    left_behind: Vec<RecoveredDraft>,
) -> Running {
    start_full(
        fixture,
        settings,
        left_behind,
        demo_sign_in(),
        TestExtensions::default(),
    )
}

fn start_with_sign_in(fixture: MockFixture, sign_in: SignInSetup) -> Running {
    start_full(
        fixture,
        SettingsDto::default(),
        Vec::new(),
        sign_in,
        TestExtensions::default(),
    )
}

/// The extensions a test runs; none by default, as the free app.
#[derive(Default)]
struct TestExtensions {
    rules: Vec<Box<dyn crate::ExtensionRules + Send>>,
    host: Vec<Arc<dyn crate::HostExtension>>,
    /// The guide text the host sides may read.
    guide_text: Arc<str>,
}

fn start_full(
    fixture: MockFixture,
    settings: SettingsDto,
    left_behind: Vec<RecoveredDraft>,
    sign_in: SignInSetup,
    extensions: TestExtensions,
) -> Running {
    let runtime = tokio::runtime::Handle::current();
    let (event_tx, event_rx) = flume::unbounded::<SyncEvent>();
    let (cmd_tx, cmd_rx) = flume::unbounded::<UiCommand>();
    let (_, engine) =
        MockEngine::start_with_probe(runtime.clone(), event_tx, cmd_rx, fixture.clone());
    let engine_events = event_rx.clone();
    let (patch_tx, patch_rx) = mpsc::unbounded_channel();
    let recorded = Arc::new(Mutex::new(Recorded {
        left_behind,
        ..Recorded::default()
    }));
    let state = AppState::new(
        AppConfig {
            mail_origin: MAIL_ORIGIN.into(),
            mock: false,
            had_accounts: true,
            pro_installed: false,
            version: "0.0.0-test".into(),
            has_third_party_licenses: false,
            avatar_key: alcedo_app::avatar_key::AvatarKey::from_hex(AVATAR_KEY).unwrap(),
            time_zone: None,
            ui_language: alcedo_app::contract::UiLanguage::En,
        },
        settings,
    )
    .with_extension_rules(extensions.rules);
    let platform = Recording::default();
    let bridge = spawn(
        &runtime,
        state,
        FakeHost {
            patches: patch_tx,
            recorded: recorded.clone(),
        },
        {
            let platform = platform.clone();
            move |_events| platform.platform()
        },
        EngineLink {
            events: event_rx,
            commands: cmd_tx,
            has_accounts: true,
        },
        BridgeConfig {
            autosave_pauses: AutosavePauses {
                local: Duration::from_millis(30),
                imap: Duration::from_millis(150),
            },
            frame_ancestors: "tauri://localhost".into(),
            clock: fixed_now,
            sign_in,
            opened_attachments: None,
            host_extensions: extensions.host,
            guide_text: extensions.guide_text,
        },
    );
    Running {
        bridge,
        patches: patch_rx,
        recorded,
        platform,
        fixture,
        engine,
        engine_events,
    }
}

impl Running {
    /// What the seams were asked, without the unread badge: the demo's unread
    /// counts reach the badge whenever the engine sends them, so a test about
    /// something else must not depend on when.
    fn calls_but_the_badge(&self) -> Vec<Call> {
        let mut calls = self.platform.calls();
        calls.retain(|call| !matches!(call, Call::Badge { .. }));
        calls
    }

    /// Patches up to and including the first one `found` accepts.
    async fn wait_for<T>(&mut self, mut found: impl FnMut(&PatchKind) -> Option<T>) -> T {
        tokio::time::timeout(WAIT, async {
            loop {
                let patch = self.patches.recv().await.expect("bridge alive");
                if let Some(value) = found(&patch.kind) {
                    return value;
                }
            }
        })
        .await
        .expect("patch arrived in time")
    }

    async fn wait_for_document(&mut self, id: MessageId, not: Option<&str>) -> ReaderDto {
        self.wait_for(|kind| match kind {
            PatchKind::Reader {
                reader: Some(reader),
            } if reader.id == id
                && reader.doc_url.is_some()
                && reader.doc_url.as_deref() != not =>
            {
                Some(reader.clone())
            }
            _ => None,
        })
        .await
    }

    /// The first mail opens at start: wait for its document, then for
    /// everything that opening it asked of the engine ([`Self::catch_up`]).
    async fn wait_for_first_mail_read(&mut self) -> ReaderDto {
        let reader = self
            .wait_for(|kind| match kind {
                PatchKind::Reader {
                    reader: Some(reader),
                } if reader.doc_url.is_some() => Some(reader.clone()),
                _ => None,
            })
            .await;
        self.catch_up().await;
        reader
    }

    /// Select the listed row `row`, wait for its document, then for
    /// everything that opening it asked of the engine ([`Self::catch_up`]).
    async fn open_row(&mut self, row: &RowDto) -> ReaderDto {
        self.bridge
            .intent(select(row.id, SelectMode::Replace))
            .await
            .unwrap();
        let reader = self.wait_for_document(row.id, None).await;
        self.catch_up().await;
        reader
    }

    /// Wait until the engine has answered every command the bridge sent, the
    /// bridge has applied every answer, and those answers asked nothing new.
    /// Opening a mail also asks for the next one's body and marks it read;
    /// those answers can come after the open mail's document, and the
    /// prefetched body changes nothing on screen, so no patch can be awaited
    /// for it. An intent sent before them races them: `standard.json` came
    /// out with another `seq` or list `version` from run to run (6.2a,
    /// 6.2b, 6.7a).
    async fn catch_up(&self) {
        tokio::time::timeout(WAIT, async {
            let mut answered = self.engine.caught_up().await.expect("engine running");
            loop {
                // flume keeps an event queued until the bridge's receive
                // takes it, and the bridge applies the event it took before
                // it reads its next request: once the queue is empty, one
                // request's answer means every event so far is applied.
                while !self.engine_events.is_empty() {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
                self.bridge
                    .search_suggestions(String::new(), 0)
                    .await
                    .unwrap();
                // Applying them may have sent the engine more commands.
                let now = self.engine.caught_up().await.expect("engine running");
                if now == answered {
                    return;
                }
                answered = now;
            }
        })
        .await
        .expect("the engine and the bridge catch up in time");
    }

    /// Show `id`'s folder, then open it. Call before reading other patches.
    async fn open(&mut self, id: MessageId) -> ReaderDto {
        let folder = self
            .fixture
            .envelopes
            .iter()
            .find(|envelope| envelope.id == id)
            .expect("message in fixture")
            .folder_id;
        // The engine announces folders first; a view can only be chosen after.
        self.wait_for(|kind| match kind {
            PatchKind::FolderTree { tree } if tree.nodes.iter().any(|n| n.id == folder) => Some(()),
            _ => None,
        })
        .await;
        let view = ViewKey::Folder { id: folder };
        self.bridge
            .intent(Intent::SelectView { view })
            .await
            .unwrap();
        self.wait_for(|kind| match kind {
            PatchKind::ListChanged { list } if list.view == view && list.total > 0 => Some(()),
            _ => None,
        })
        .await;
        self.bridge
            .intent(select(id, SelectMode::Replace))
            .await
            .unwrap();
        self.wait_for_document(id, None).await
    }

    async fn fetch(&self, doc_url: &str) -> tauri::http::Response<Vec<u8>> {
        let path = doc_url.strip_prefix(MAIL_ORIGIN).expect("mail origin url");
        self.bridge.resource(path.to_string()).await.unwrap()
    }
}

fn select(id: MessageId, mode: SelectMode) -> Intent {
    Intent::Select {
        ids: vec![id],
        mode,
    }
}

fn newsletter(fixture: &MockFixture) -> MessageId {
    *fixture
        .bodies
        .iter()
        .find(|(_, body)| body.html.contains(NEWSLETTER_IMAGE_URL))
        .expect("standard fixture has the newsletter")
        .0
}

fn csp(response: &tauri::http::Response<Vec<u8>>) -> String {
    response
        .headers()
        .get(header::CONTENT_SECURITY_POLICY)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn load_remote_images_reprepares_without_engine_reply() {
    let mut app = start(MockFixture::standard(base()));
    let id = newsletter(&app.fixture);
    let blocked = app.open(id).await;
    assert!(blocked.has_blocked_remote_images);
    let blocked_url = blocked.doc_url.clone().unwrap();
    let response = app.fetch(&blocked_url).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(!csp(&response).contains("https:"));
    let html = String::from_utf8(response.into_body()).unwrap();
    assert!(!html.contains(NEWSLETTER_IMAGE_URL));

    // The mock engine, like the real one, answers LoadRemoteImages with
    // nothing; the bridge must re-prepare on its own.
    app.bridge
        .intent(Intent::LoadRemoteImages { id })
        .await
        .unwrap();
    let allowed = app.wait_for_document(id, Some(&blocked_url)).await;
    assert!(!allowed.has_blocked_remote_images);
    let response = app.fetch(allowed.doc_url.as_deref().unwrap()).await;
    assert!(csp(&response).contains(" https:"));
    assert!(!csp(&response).contains("script-src"));
    let html = String::from_utf8(response.into_body()).unwrap();
    assert!(html.contains(NEWSLETTER_IMAGE_URL));
}

#[tokio::test(flavor = "multi_thread")]
async fn patches_are_numbered_without_gaps_and_snapshot_carries_the_last() {
    let mut app = start(MockFixture::standard(base()));
    let mut seen = Vec::new();
    tokio::time::timeout(WAIT, async {
        loop {
            let patch = app.patches.recv().await.unwrap();
            seen.push(patch.seq);
            if matches!(&patch.kind, PatchKind::Reader { reader: Some(r) } if r.doc_url.is_some()) {
                break;
            }
        }
    })
    .await
    .expect("first message opened");
    let before = *seen.last().unwrap();
    let snapshot = app.bridge.app_ready().await.unwrap();
    while let Ok(patch) = app.patches.try_recv() {
        seen.push(patch.seq);
    }
    let expected: Vec<u64> = (1..=seen.len() as u64).collect();
    assert_eq!(seen, expected, "one number per patch, no gaps");
    assert!(snapshot.seq >= before && snapshot.seq <= *seen.last().unwrap());
    assert!(snapshot.reader.is_some(), "snapshot shows the open message");
}

#[tokio::test(flavor = "multi_thread")]
async fn only_web_links_from_a_mail_open_in_the_browser() {
    let app = start(MockFixture::standard(base()));
    for url in [
        "https://example.com/a",
        "javascript:alert(1)",
        "file:///etc/passwd",
        "mailto:someone@example.com",
        "alcedo-mail://localhost/msg/1",
        "http://example.com/b",
    ] {
        app.bridge.link_clicked(url.to_string());
    }
    // Requests are handled in order, so this returns after every click.
    app.bridge.flush().await;
    assert_eq!(
        app.recorded.lock().unwrap().opened,
        ["https://example.com/a", "http://example.com/b"]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_recipient_field_is_offered_the_contacts_the_engine_announced() {
    let app = start(MockFixture::standard(base()));
    let offered = tokio::time::timeout(WAIT, async {
        loop {
            let offered = app
                .bridge
                .recipient_suggestions("ali".into())
                .await
                .unwrap();
            if !offered.is_empty() {
                return offered;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the address book arrived");
    assert_eq!(offered.len(), 1);
    assert!(matches!(
        &offered[0].kind,
        alcedo_app::contract::RecipientSuggestionKind::Person { text } if text == "Alice <alice@example.com>"
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_recipient_picker_lists_the_address_book_a_page_at_a_time() {
    use alcedo_app::contract::RecipientPickerTab;
    let app = start(MockFixture::standard(base()));
    let page = tokio::time::timeout(WAIT, async {
        loop {
            let page = app
                .bridge
                .recipient_picker(RecipientPickerTab::Contacts, String::new(), 1, 2)
                .await
                .unwrap();
            if page.total > 0 {
                return page;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the address book arrived");
    assert!(page.total >= 3, "a group and two people at least");
    assert_eq!(page.items.len(), 2, "the window holds what was asked");
}

#[tokio::test(flavor = "multi_thread")]
async fn window_size_is_saved_on_flush_not_on_every_resize() {
    let app = start(MockFixture::standard(base()));
    for width in [900, 1000, 1100] {
        app.bridge
            .platform(PlatformEvent::Window(MainWindowEvent::Resized {
                width,
                height: 700,
                mode: WindowMode::Normal,
            }));
    }
    app.bridge
        .list_window(ViewKey::Everything, 0, 1)
        .await
        .unwrap();
    assert!(app.recorded.lock().unwrap().saved.is_empty());
    app.bridge.flush().await;
    let saved = &app.recorded.lock().unwrap().saved;
    assert_eq!(saved.len(), 1);
    assert_eq!((saved[0].window_width, saved[0].window_height), (1100, 700));
}

#[tokio::test(flavor = "multi_thread")]
async fn opening_a_message_not_on_screen_is_refused() {
    let app = start(MockFixture::standard(base()));
    let result = app
        .bridge
        .intent(select(MessageId(987_654), SelectMode::Replace))
        .await;
    assert!(matches!(result, Err(BridgeError::Intent(_))));
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_document_is_not_served() {
    let app = start(MockFixture::standard(base()));
    let response = app
        .bridge
        .resource("/msg/1?k=0123456789abcdef0123456789abcdef".into())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn star_on_a_selection_reaches_the_engine() {
    let mut app = start(MockFixture::standard(base()));
    let listed = |kind: &PatchKind| match kind {
        PatchKind::ListChanged { list } => Some(list.total),
        _ => None,
    };
    let total = app
        .wait_for(|kind| listed(kind).filter(|total| *total > 0))
        .await;
    for intent in [
        Intent::SelectAll,
        Intent::RunAction {
            id: "win.mail-star".into(),
        },
        // Ask the engine for its own list again: it empties first.
        Intent::SelectView {
            view: ViewKey::Everything,
        },
    ] {
        app.bridge.intent(intent).await.unwrap();
    }
    app.wait_for(|kind| listed(kind).filter(|total| *total == 0))
        .await;
    app.wait_for(|kind| listed(kind).filter(|total| *total > 0))
        .await;
    let window = app
        .bridge
        .list_window(ViewKey::Everything, 0, total)
        .await
        .unwrap();
    assert_eq!(window.rows.len() as u32, total);
    assert!(window.rows.iter().all(|row| row.flagged));
}

/// What the screenshot check draws: a snapshot of the standard mock data
/// with the first message open, its list rows and the open mail's document.
#[derive(serde::Serialize, serde::Deserialize)]
/// The states are boxed: this struct is deserialised in a debug build on a
/// 2 MB test thread, and a snapshot by value per field is most of its frame.
struct ScreenFixture {
    snapshot: alcedo_app::contract::Snapshot,
    window: alcedo_app::contract::ListWindow,
    /// Prepared HTML by `doc_url`.
    documents: std::collections::BTreeMap<String, String>,
    /// The same list with three rows selected (Ctrl+click on the third and
    /// fourth), as GNOME's `41-multi-select`.
    multi_select: Box<ScreenState>,
    /// Just after the second row was deleted: the toast with Undo, as
    /// GNOME's `38-toast-undo`. Its open mail is in `documents` too.
    toast_undo: Box<ScreenState>,
    /// "Move to Folder" open over the second row, as GNOME's
    /// `36-move-picker`.
    move_picker: Box<ScreenState>,
    /// The third row's menu open, as GNOME's `24-row-menu`.
    row_menu: Box<ScreenState>,
    /// The first account's inbox menu open, as GNOME's `25-folder-menu`.
    folder_menu: Box<ScreenState>,
    /// "New Folder" open, as GNOME's `37-folder-editor`.
    folder_editor: Box<ScreenState>,
    /// The list header's menu open, as GNOME's `40-column-picker`.
    column_menu: Box<ScreenState>,
    /// Grouped into conversations, one of them open, as GNOME's
    /// `35-conversations`.
    conversations: Box<ScreenState>,
    search: Box<ScreenState>,
    /// The main menu open, as GNOME's `03-main-menu`.
    main_menu: Box<ScreenState>,
    /// The command palette open, as GNOME's `23-command-palette`.
    palette: Box<ScreenState>,
    /// The activity log open after that delete, as GNOME's
    /// `39-activity-log`.
    activity: Box<ScreenState>,
    /// What the field offers for `invoice is:` during that search.
    search_suggestions: Vec<alcedo_app::contract::SearchSuggestionDto>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ScreenState {
    snapshot: alcedo_app::contract::Snapshot,
    window: alcedo_app::contract::ListWindow,
}

const SCREEN_FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../src/test/fixtures/standard.json"
);

/// The zone the committed fixture has always been made in. Date labels
/// depend on the local zone, so every export runs in this one.
const SCREEN_FIXTURE_ZONE: &str = "America/New_York";

/// Set only for the child test process [`make_screen_fixture`] starts: where
/// that process writes the fixture it builds.
const SCREEN_FIXTURE_OUT: &str = "ALCEDO_SCREEN_FIXTURE_OUT";

/// `ALCEDO_EXPORT_SCREEN_FIXTURE=1 cargo test export_screen_fixture` rewrites
/// the committed file, the same way the next test builds it.
#[test]
fn export_screen_fixture_when_asked() {
    if std::env::var_os("ALCEDO_EXPORT_SCREEN_FIXTURE").is_none() {
        return;
    }
    make_screen_fixture(std::path::Path::new(SCREEN_FIXTURE));
}

/// The committed fixture is what the demo makes (Phase 5 open item 10), so
/// the screen tests never draw a state the app no longer reaches.
#[test]
#[cfg_attr(
    windows,
    ignore = "date labels follow the local zone, which Windows does not take from TZ"
)]
fn committed_screen_fixture_is_what_the_demo_makes() {
    let dir = tempfile::tempdir().unwrap();
    let made_path = dir.path().join("standard.json");
    make_screen_fixture(&made_path);
    let made = std::fs::read_to_string(&made_path).unwrap();
    let committed = std::fs::read_to_string(SCREEN_FIXTURE).expect("screen fixture exists");
    if let Some((line, (committed_line, made_line))) = committed
        .lines()
        .zip(made.lines())
        .enumerate()
        .find(|(_, (a, b))| a != b)
    {
        panic!(
            "standard.json line {}: committed {committed_line:?}, the demo makes {made_line:?}; \
             regenerate with ALCEDO_EXPORT_SCREEN_FIXTURE=1 cargo test export_screen_fixture",
            line + 1
        );
    }
    assert_eq!(
        committed.lines().count(),
        made.lines().count(),
        "standard.json has another length than the demo makes; regenerate it"
    );
}

/// Build the fixture into `out` in a child run of this test binary, with
/// `TZ` set to [`SCREEN_FIXTURE_ZONE`]: setting it in this process would
/// change the zone under every other test.
fn make_screen_fixture(out: &std::path::Path) {
    let module = module_path!().split_once("::").expect("a crate prefix").1;
    let child_test = format!("{module}::write_screen_fixture_for_the_parent");
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([child_test.as_str(), "--exact", "--test-threads=1"])
        .env(SCREEN_FIXTURE_OUT, out)
        .env("TZ", SCREEN_FIXTURE_ZONE)
        .env_remove("ALCEDO_EXPORT_SCREEN_FIXTURE")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "the fixture build failed: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    // A test name that matched nothing would also end well, with no file.
    assert!(out.exists(), "the child test wrote no fixture");
}

/// The child's half of [`make_screen_fixture`]; does nothing in a normal run.
#[tokio::test(flavor = "multi_thread")]
async fn write_screen_fixture_for_the_parent() {
    let Some(out) = std::env::var_os(SCREEN_FIXTURE_OUT) else {
        return;
    };
    std::fs::write(out, build_screen_fixture().await).unwrap();
}

/// The standard demo's screens, as the JSON the screen tests read.
async fn build_screen_fixture() -> String {
    let mut app = start_with(
        MockFixture::standard(base()),
        crate::settings_store::mock_defaults(),
    );
    let opened = app.wait_for_first_mail_read().await;
    let ScreenState { snapshot, window } = screen_now(&app).await;
    let doc_url = opened.doc_url.unwrap();
    let html = String::from_utf8(app.fetch(&doc_url).await.into_body()).unwrap();
    app.bridge.intent(Intent::OpenMainMenu).await.unwrap();
    let main_menu = screen_now(&app).await;
    app.bridge.intent(Intent::CloseMenu).await.unwrap();
    app.bridge.intent(Intent::OpenPalette).await.unwrap();
    let palette = screen_now(&app).await;
    let id = palette.snapshot.palette.as_ref().expect("a palette").id;
    app.bridge
        .intent(Intent::ClosePalette { id })
        .await
        .unwrap();
    for row in [2, 3] {
        app.bridge
            .intent(select(window.rows[row].id, SelectMode::Toggle))
            .await
            .unwrap();
    }
    let multi_select = screen_now(&app).await;
    let (toast_undo, toast_document, activity) = screen_after_a_delete().await;
    let (move_picker, picker_document) = screen_on_row(1, |_| Intent::OpenFolderPicker {
        mode: PickerMode::Move,
    })
    .await;
    let (row_menu, menu_document) = screen_on_row(2, |id| Intent::OpenRowMenu { id }).await;
    let (folder_menu, folder_menu_document) = screen_on_row(2, |_| Intent::OpenFolderMenu {
        target: MenuTarget::View {
            view: ViewKey::Folder {
                id: first_inbox().id,
            },
        },
    })
    .await;
    let (folder_editor, editor_document) = screen_on_row(1, |_| Intent::NewFolder {
        account: first_inbox().account_id,
        parent: None,
    })
    .await;
    let (column_menu, column_menu_document) = screen_on_row(1, |_| Intent::OpenColumnMenu).await;
    let (conversations, conversations_document) = screen_with_a_conversation_open().await;
    let (search, search_document, search_suggestions) = screen_with_search_results().await;
    let fixture = ScreenFixture {
        snapshot,
        window,
        documents: [
            (doc_url, html),
            toast_document,
            picker_document,
            menu_document,
            folder_menu_document,
            editor_document,
            column_menu_document,
            conversations_document,
            search_document,
        ]
        .into(),
        multi_select: Box::new(multi_select),
        toast_undo: Box::new(toast_undo),
        move_picker: Box::new(move_picker),
        row_menu: Box::new(row_menu),
        folder_menu: Box::new(folder_menu),
        folder_editor: Box::new(folder_editor),
        column_menu: Box::new(column_menu),
        conversations: Box::new(conversations),
        search: Box::new(search),
        main_menu: Box::new(main_menu),
        palette: Box::new(palette),
        activity: Box::new(activity),
        search_suggestions,
    };
    serde_json::to_string_pretty(&fixture).unwrap() + "\n"
}

/// The screen once the engine has nothing more to say ([`Running::catch_up`]):
/// its answers (lists, unread counts) are still arriving when an awaited
/// patch does.
async fn screen_now(app: &Running) -> ScreenState {
    app.catch_up().await;
    let snapshot = app.bridge.app_ready().await.unwrap();
    let window = app
        .bridge
        .list_window(snapshot.view, 0, snapshot.list.total)
        .await
        .unwrap();
    ScreenState { snapshot, window }
}

/// The first account's inbox in the standard mock data.
fn first_inbox() -> Folder {
    let fixture = MockFixture::standard(base());
    fixture.folders[0]
        .1
        .iter()
        .find(|folder| folder.special == SpecialUse::Inbox)
        .expect("fixture inbox")
        .clone()
}

/// The screen with row `row` selected and its mail open, after `intent` on it,
/// and that mail's document.
async fn screen_on_row(
    row: usize,
    intent: fn(MessageId) -> Intent,
) -> (ScreenState, (String, String)) {
    let mut app = start_with(
        MockFixture::standard(base()),
        crate::settings_store::mock_defaults(),
    );
    app.wait_for_first_mail_read().await;
    let view = app.bridge.app_ready().await.unwrap().view;
    let row = app.bridge.list_window(view, 0, 10).await.unwrap().rows[row].clone();
    let id = row.id;
    let doc_url = app.open_row(&row).await.doc_url.unwrap();
    app.bridge.intent(intent(id)).await.unwrap();
    let screen = screen_now(&app).await;
    let html = String::from_utf8(app.fetch(&doc_url).await.into_body()).unwrap();
    (screen, (doc_url, html))
}

/// The list grouped into conversations with the demo one opened, and the
/// document of the mail in the reader.
async fn screen_with_a_conversation_open() -> (ScreenState, (String, String)) {
    let mut app = start_with(
        MockFixture::standard(base()),
        crate::settings_store::mock_defaults(),
    );
    app.wait_for_first_mail_read().await;
    let group = Intent::SetConversationMode { enabled: true };
    app.bridge.intent(group).await.unwrap();
    let grouped = screen_now(&app).await;
    let conversation = grouped
        .window
        .rows
        .iter()
        .find(|row| row.expanded.is_some())
        .expect("the demo conversation");
    let open = Intent::ToggleThread {
        id: conversation.id,
    };
    app.bridge.intent(open).await.unwrap();
    let screen = screen_now(&app).await;
    let reader = screen.snapshot.reader.clone().expect("a message is open");
    let doc_url = reader.doc_url.expect("its document");
    let html = String::from_utf8(app.fetch(&doc_url).await.into_body()).unwrap();
    (screen, (doc_url, html))
}

/// The results of a search for "invoice" with the first one open, as GNOME's
/// reference capture shows, and that mail's document.
async fn screen_with_search_results() -> (
    ScreenState,
    (String, String),
    Vec<alcedo_app::contract::SearchSuggestionDto>,
) {
    let mut app = start_with(
        MockFixture::standard(base()),
        crate::settings_store::mock_defaults(),
    );
    app.wait_for_first_mail_read().await;
    let search = Intent::Search {
        query: "invoice".into(),
        scope: SearchScope::Current,
        filter: None,
    };
    app.bridge.intent(search).await.unwrap();
    let first = screen_now(&app).await.window.rows[0].clone();
    let doc_url = app.open_row(&first).await.doc_url.unwrap();
    let screen = screen_now(&app).await;
    let html = String::from_utf8(app.fetch(&doc_url).await.into_body()).unwrap();
    let suggestions = app.bridge.search_suggestions("invoice is:".into(), 11);
    (screen, (doc_url, html), suggestions.await.unwrap())
}

/// The screen after deleting the second row, once Undo is offered, and the
/// document of the mail that opened in its place; then the same with the
/// activity log open over it.
async fn screen_after_a_delete() -> (ScreenState, (String, String), ScreenState) {
    let mut app = start_with(
        MockFixture::standard(base()),
        crate::settings_store::mock_defaults(),
    );
    app.wait_for_first_mail_read().await;
    let view = app.bridge.app_ready().await.unwrap().view;
    let rows = app.bridge.list_window(view, 0, 3).await.unwrap().rows;
    app.open_row(&rows[1]).await;
    app.bridge.intent(Intent::Delete).await.unwrap();
    let screen = screen_now(&app).await;
    let reader = screen
        .snapshot
        .reader
        .as_ref()
        .expect("the next mail opened");
    assert_eq!(reader.id, rows[2].id);
    let doc_url = reader.doc_url.clone().expect("its document");
    let html = String::from_utf8(app.fetch(&doc_url).await.into_body()).unwrap();
    // GNOME's capture was taken after the toast had gone.
    for toast in &screen.snapshot.toasts {
        let dismiss = Intent::DismissToast { id: toast.id };
        app.bridge.intent(dismiss).await.unwrap();
    }
    app.bridge.intent(Intent::OpenActivityLog).await.unwrap();
    let activity = screen_now(&app).await;
    (screen, (doc_url, html), activity)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_delete_brings_the_row_back_with_an_error_toast() {
    let mut fixture = MockFixture::standard(base());
    let id = newsletter(&fixture);
    fixture.failing_deletes.insert(id);
    let mut app = start(fixture);
    app.open(id).await;
    let before = app.bridge.app_ready().await.unwrap().list.total;
    app.bridge.intent(Intent::Delete).await.unwrap();
    app.wait_for(|kind| match kind {
        PatchKind::Toasts { toasts } => toasts
            .iter()
            .any(|toast| toast.text == "Couldn't move to Trash.")
            .then_some(()),
        _ => None,
    })
    .await;
    // The list asked for after the failure has the row again.
    app.wait_for(|kind| match kind {
        PatchKind::ListChanged { list } if list.total == before => Some(()),
        _ => None,
    })
    .await;
    let snapshot = app.bridge.app_ready().await.unwrap();
    let rows = app
        .bridge
        .list_window(snapshot.view, 0, snapshot.list.total)
        .await
        .unwrap()
        .rows;
    assert!(rows.iter().any(|row| row.id == id));
}

#[test]
fn committed_screen_fixture_matches_the_contract() {
    let text = std::fs::read_to_string(SCREEN_FIXTURE).expect("screen fixture exists");
    let fixture: ScreenFixture = serde_json::from_str(&text).expect("fixture matches the types");
    let reader = fixture.snapshot.reader.expect("a message is open");
    assert!(fixture.documents.contains_key(&reader.doc_url.unwrap()));
    assert_eq!(
        fixture.window.rows.len() as u32,
        fixture.snapshot.list.total
    );
    let multi = fixture.multi_select;
    assert_eq!(multi.snapshot.list.selection.count, 3);
    assert_eq!(multi.window.rows.iter().filter(|r| r.selected).count(), 3);
    // The front end drops rows of another list version than the snapshot's.
    for screen in [
        &multi,
        &fixture.toast_undo,
        &fixture.move_picker,
        &fixture.row_menu,
        &fixture.folder_menu,
        &fixture.folder_editor,
        &fixture.column_menu,
    ] {
        assert_eq!(screen.window.version, screen.snapshot.list.version);
    }
    assert_eq!(fixture.window.version, fixture.snapshot.list.version);
    assert!(fixture.move_picker.snapshot.picker.is_some());
    assert!(fixture.row_menu.snapshot.menu.is_some());
    assert!(fixture.folder_menu.snapshot.menu.is_some());
    assert!(fixture.column_menu.snapshot.menu.is_some());
    assert!(fixture.folder_editor.snapshot.folder_editor.is_some());
    let toast = fixture.toast_undo;
    assert!(toast.snapshot.toasts.iter().any(|toast| toast.undo));
    let reader = toast.snapshot.reader.expect("the next message is open");
    assert!(fixture.documents.contains_key(&reader.doc_url.unwrap()));
}

#[tokio::test(flavor = "multi_thread")]
async fn quit_asks_the_host_to_close_the_app() {
    let app = start_with(MockFixture::standard(base()), SettingsDto::default());

    app.bridge
        .intent(Intent::RunAction {
            id: "app.quit".into(),
        })
        .await
        .unwrap();

    assert_eq!(app.recorded.lock().unwrap().quits, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn f1_shows_help_and_a_theme_change_reloads_it_in_the_new_theme() {
    let app = start_with(MockFixture::standard(base()), SettingsDto::default());
    app.bridge
        .intent(Intent::RunAction {
            id: "app.help".into(),
        })
        .await
        .unwrap();
    app.bridge
        .intent(Intent::OpenHelp {
            topic: Some(HelpTopic::Identities),
        })
        .await
        .unwrap();
    app.bridge
        .intent(Intent::SetSetting {
            change: SettingChange::ColorScheme(ColorScheme::Dark),
        })
        .await
        .unwrap();
    assert_eq!(
        app.recorded.lock().unwrap().help,
        [
            (
                false,
                HelpPlace::Topic(HelpTopic::Overview),
                ThemeName::Light
            ),
            (
                false,
                HelpPlace::Topic(HelpTopic::Identities),
                ThemeName::Light
            ),
            (
                true,
                HelpPlace::Topic(HelpTopic::Identities),
                ThemeName::Dark
            ),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn copy_and_save_reach_the_host_and_a_saved_file_is_answered_with_a_toast() {
    let fixture = MockFixture {
        refuse_sync: Some(alcedo_app::mock_engine::SyncRefusal::Server),
        ..MockFixture::standard(base())
    };
    let inbox = first_inbox().id;
    let mut app = start_with(fixture, SettingsDto::default());
    // The folders are known once the first list is.
    app.wait_for(|kind| match kind {
        PatchKind::ListChanged { list } if list.total > 0 => Some(()),
        _ => None,
    })
    .await;
    app.bridge.intent(Intent::OpenActivityLog).await.unwrap();
    // Something to log: the server refuses the sync.
    app.bridge
        .intent(Intent::SyncView {
            view: ViewKey::Folder { id: inbox },
        })
        .await
        .unwrap();
    app.wait_for(|kind| match kind {
        PatchKind::Toasts { toasts } if !toasts.is_empty() => Some(()),
        _ => None,
    })
    .await;

    app.bridge.intent(Intent::CopyActivityLog).await.unwrap();
    app.bridge.intent(Intent::SaveActivityLog).await.unwrap();

    app.wait_for(|kind| match kind {
        PatchKind::Toasts { toasts } if toasts.iter().any(|t| t.text == "Activity log saved") => {
            Some(())
        }
        _ => None,
    })
    .await;
    let copied: Vec<String> = app
        .platform
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            Call::Copied(text) => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(copied.len(), 1);
    assert!(copied[0].contains("imap: SELECT failed"));
    let recorded = app.recorded.lock().unwrap();
    assert_eq!(recorded.saved_files.len(), 1);
    assert!(recorded.saved_files[0].0.starts_with("alcedo-activity-"));
    assert!(recorded.saved_files[0].1.contains("imap: SELECT failed"));
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n a picture";

impl Running {
    /// A new message, once the accounts are known.
    async fn compose(&mut self) -> u32 {
        self.wait_for(|kind| match kind {
            PatchKind::FolderTree { .. } => Some(()),
            _ => None,
        })
        .await;
        self.bridge
            .intent(Intent::ComposeNew { to: None })
            .await
            .unwrap();
        self.wait_for(|kind| match kind {
            PatchKind::Composer {
                composer: Some(composer),
            } => Some(composer.id),
            _ => None,
        })
        .await
    }
}

#[tokio::test]
async fn files_picked_in_the_dialog_are_read_off_the_bridge_and_shown_by_name_and_size() {
    let mut app = start(MockFixture::standard(base()));
    let folder = tempfile::tempdir().unwrap();
    let (notes, pdf) = (
        folder.path().join("notes.txt"),
        folder.path().join("report.pdf"),
    );
    std::fs::write(&notes, b"hello").unwrap();
    std::fs::write(&pdf, [0u8; 2048]).unwrap();
    app.recorded.lock().unwrap().offered_files = vec![notes, pdf];
    let id = app.compose().await;

    app.bridge.intent(Intent::AttachFiles { id }).await.unwrap();

    let chips = app
        .wait_for(|kind| match kind {
            PatchKind::Composer {
                composer: Some(composer),
            } if composer.attachments.len() == 2 && !composer.is_reading_files => {
                Some(composer.attachments.clone())
            }
            _ => None,
        })
        .await;
    let shown: Vec<_> = chips
        .iter()
        .map(|chip| (chip.name.as_str(), chip.size_label.as_str()))
        .collect();
    assert_eq!(shown, [("notes.txt", "5 B"), ("report.pdf", "2 KB")]);
    let recorded = app.recorded.lock().unwrap();
    assert_eq!(recorded.picks.len(), 1);
    assert!(!recorded.picks[0].0, "not the pictures-only dialog");
    assert!(recorded.picks[0].1.contains(&"png".to_string()));
}

#[tokio::test]
async fn a_closed_file_dialog_adds_nothing() {
    let mut app = start(MockFixture::standard(base()));
    let id = app.compose().await;
    app.bridge.intent(Intent::AttachFiles { id }).await.unwrap();
    // Nothing comes back from the dialog: the next intent is answered, and the
    // message has no file and is not waiting for one.
    app.bridge
        .intent(Intent::ComposerPreview { id, shown: false })
        .await
        .unwrap();
    let composer = app
        .wait_for(|kind| match kind {
            PatchKind::Composer {
                composer: Some(composer),
            } => Some(composer.clone()),
            _ => None,
        })
        .await;
    assert!(composer.attachments.is_empty() && !composer.is_reading_files);
}

#[tokio::test]
async fn a_pasted_picture_is_held_in_rust_and_served_to_the_editor() {
    let mut app = start(MockFixture::standard(base()));
    let id = app.compose().await;
    app.bridge
        .intent(Intent::ComposerFormat {
            id,
            format: alcedo_app::contract::BodyFormat::Html,
            body: String::new(),
        })
        .await
        .unwrap();

    app.bridge.attach_pasted(id, PNG.to_vec()).await.unwrap();

    let shown = app
        .wait_for(|kind| match kind {
            PatchKind::Composer {
                composer: Some(composer),
            } if !composer.inline_images.is_empty() => Some(composer.inline_images.clone()),
            _ => None,
        })
        .await;
    assert_eq!(shown.len(), 1);
    let response = app
        .bridge
        .resource(format!("/cid/{}", shown[0].sha256))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.body().as_slice(), PNG);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/png");
}

#[tokio::test]
async fn pasted_bytes_that_are_not_a_picture_are_refused_with_a_notice() {
    let mut app = start(MockFixture::standard(base()));
    let id = app.compose().await;
    app.bridge
        .attach_pasted(id, b"<svg onload=alert(1)>".to_vec())
        .await
        .unwrap();
    app.wait_for(|kind| match kind {
        PatchKind::Toasts { toasts }
            if toasts
                .iter()
                .any(|t| t.text == "Could not paste that image") =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
}

#[tokio::test]
async fn a_paste_for_a_message_that_is_not_open_is_an_error_not_a_crash() {
    let app = start(MockFixture::standard(base()));
    let result = app.bridge.attach_pasted(99, PNG.to_vec()).await;
    assert!(matches!(result, Err(BridgeError::Intent(_))));
}

// --- autosave ---

/// Let the bridge task and the engine run until nothing is left to do now.
async fn settle() {
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
}

impl Running {
    async fn subject(&self, id: u32, value: &str) {
        self.bridge
            .intent(Intent::ComposerEdit {
                id,
                change: alcedo_app::contract::ComposerChange::Subject {
                    value: value.into(),
                },
            })
            .await
            .unwrap();
    }

    fn local_saved_subjects(&self) -> Vec<String> {
        self.recorded
            .lock()
            .unwrap()
            .local_saves
            .iter()
            .map(|(_, local)| local.draft.subject.clone())
            .collect()
    }
}

#[tokio::test(start_paused = true)]
async fn typing_without_a_stop_is_kept_once_after_the_stop() {
    let mut app = start(MockFixture::standard(base()));
    let id = app.compose().await;

    for word in ["a", "ab", "abc"] {
        app.subject(id, word).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
        settle().await;
    }
    assert!(app.local_saved_subjects().is_empty(), "no stop yet");
    tokio::time::sleep(Duration::from_millis(15)).await;
    settle().await;

    assert_eq!(app.local_saved_subjects(), ["abc"]);
}

#[tokio::test(start_paused = true)]
async fn the_file_comes_first_and_the_drafts_folder_after_the_long_pause() {
    let mut app = start(MockFixture::standard(base()));
    let id = app.compose().await;
    app.subject(id, "Plan").await;

    tokio::time::sleep(Duration::from_millis(100)).await;
    settle().await;
    assert_eq!(app.local_saved_subjects(), ["Plan"]);
    assert!(app.recorded.lock().unwrap().local_clears.is_empty());

    tokio::time::sleep(Duration::from_millis(100)).await;
    settle().await;
    // The engine answered the save: the server copy covers the file.
    assert_eq!(app.recorded.lock().unwrap().local_clears, [id]);
}

#[tokio::test(start_paused = true)]
async fn drafts_left_by_a_crash_are_asked_about_and_discarding_removes_them() {
    let fixture = MockFixture::standard(base());
    let account = fixture.accounts[0].id;
    let draft = serde_json::from_value(serde_json::json!({
        "account_id": account, "to": [], "cc": [], "bcc": [], "subject": "Left behind",
        "body_text": "hi", "request_mdn": false, "tracking_pixel_url": null
    }))
    .unwrap();
    let mut app = start_with_left_behind(
        fixture,
        vec![RecoveredDraft::without_file(draft, Vec::new())],
    );

    let question = app
        .wait_for(|kind| match kind {
            PatchKind::Confirm {
                confirm: Some(confirm),
            } => Some(confirm.clone()),
            _ => None,
        })
        .await;
    assert_eq!(question.title, "Restore unsent message?");
    app.bridge
        .intent(Intent::AnswerConfirm {
            id: question.id,
            accept: false,
            date: None,
            other: true,
        })
        .await
        .unwrap();

    assert_eq!(app.recorded.lock().unwrap().forgotten, 1);
}

// --- sending ---

impl Running {
    /// The toasts of every patch sent so far that was not read yet.
    fn toast_texts_now(&mut self) -> Vec<String> {
        let mut texts = Vec::new();
        while let Ok(patch) = self.patches.try_recv() {
            if let PatchKind::Toasts { toasts } = patch.kind {
                texts = toasts.into_iter().map(|toast| toast.text).collect();
            }
        }
        texts
    }
}

#[tokio::test(start_paused = true)]
async fn a_sent_message_is_held_for_the_delay_then_goes() {
    let settings = SettingsDto {
        send_delay_seconds: 5,
        ..SettingsDto::default()
    };
    let mut app = start_with(MockFixture::standard(base()), settings);
    let id = app.compose().await;
    app.bridge
        .intent(Intent::RecipientAdd {
            id,
            field: alcedo_app::contract::RecipientField::To,
            text: "pat@example.com".into(),
        })
        .await
        .unwrap();
    app.subject(id, "Lunch").await;
    settle().await;
    app.toast_texts_now();

    app.bridge.intent(Intent::Send { id }).await.unwrap();
    settle().await;
    assert_eq!(app.toast_texts_now(), ["Sending in 5 seconds"]);

    tokio::time::sleep(Duration::from_millis(4_900)).await;
    settle().await;
    assert!(
        app.toast_texts_now().is_empty(),
        "nothing changes before the delay ends"
    );

    tokio::time::sleep(Duration::from_millis(200)).await;
    settle().await;
    let email = app.fixture.accounts[0].email.clone();
    assert!(
        app.toast_texts_now()
            .contains(&format!("Message sent from {email}")),
        "sent once the delay is over"
    );
}

// --- composer windows ---

impl Running {
    /// `compose`, then Open in New Window; the main window's place is free
    /// again once the window has the message.
    async fn compose_in_window(&mut self) -> u32 {
        let id = self.compose().await;
        self.bridge.intent(Intent::PopOut { id }).await.unwrap();
        self.wait_for(|kind| match kind {
            PatchKind::ComposerWindow {
                id: window,
                composer: Some(_),
            } if *window == id => Some(()),
            _ => None,
        })
        .await;
        id
    }
}

#[tokio::test(start_paused = true)]
async fn two_messages_typed_in_at_once_are_each_kept() {
    let mut app = start(MockFixture::standard(base()));
    let popped = app.compose_in_window().await;
    app.bridge
        .intent(Intent::ComposeNew { to: None })
        .await
        .unwrap();
    let here = app
        .wait_for(|kind| match kind {
            PatchKind::Composer {
                composer: Some(composer),
            } => Some(composer.id),
            _ => None,
        })
        .await;
    assert_ne!(popped, here);

    app.subject(popped, "Lunch").await;
    app.subject(here, "Budget").await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    settle().await;

    let mut saved = app.local_saved_subjects();
    saved.sort();
    assert_eq!(
        saved,
        ["Budget", "Lunch"],
        "one's pause does not stop the other's"
    );
}

#[tokio::test]
async fn a_window_opens_for_its_message_and_its_close_button_goes_through_the_page() {
    let mut app = start(MockFixture::standard(base()));
    let id = app.compose().await;
    app.subject(id, "Lunch").await;
    app.bridge.intent(Intent::PopOut { id }).await.unwrap();
    assert_eq!(
        app.recorded.lock().unwrap().shown_windows,
        [(id, "Lunch".to_string())]
    );

    app.bridge.composer_window_closing(id);
    let asked_to_close = app
        .wait_for(|kind| match kind {
            PatchKind::ComposerWindow {
                composer: Some(composer),
                ..
            } if composer.close_request > 0 => Some(composer.close_request),
            _ => None,
        })
        .await;
    assert_eq!(asked_to_close, 1);
    assert!(app.recorded.lock().unwrap().closed_windows.is_empty());

    // The page does what Discard does; the message holds a subject, so the
    // window asks first.
    app.bridge.intent(Intent::Discard { id }).await.unwrap();
    let question = app
        .wait_for(|kind| match kind {
            PatchKind::ComposerWindow {
                composer: Some(composer),
                ..
            } => composer.confirm.clone(),
            _ => None,
        })
        .await;
    app.bridge
        .intent(Intent::AnswerConfirm {
            id: question.id,
            accept: true,
            date: None,
            other: false,
        })
        .await
        .unwrap();

    assert_eq!(app.recorded.lock().unwrap().closed_windows, [id]);
}

#[tokio::test]
async fn a_mail_opens_in_a_window_of_its_own_and_its_close_button_closes_it() {
    let mut app = start(MockFixture::standard(base()));
    let id = app.fixture.envelopes[0].id;
    app.open(id).await;
    app.bridge
        .intent(Intent::Message {
            id,
            action: alcedo_app::contract::MessageAction::OpenWindow,
        })
        .await
        .unwrap();
    {
        let recorded = app.recorded.lock().unwrap();
        assert_eq!(recorded.shown_message_windows.len(), 1);
        assert_eq!(recorded.shown_message_windows[0].0, id);
    }

    app.bridge.message_window_closing(id.0);
    app.bridge
        .list_window(ViewKey::Everything, 0, 1)
        .await
        .unwrap();
    assert_eq!(app.recorded.lock().unwrap().closed_message_windows, [id]);
}

#[tokio::test]
async fn the_file_dialog_stands_over_the_window_of_its_message() {
    let mut app = start(MockFixture::standard(base()));
    let id = app.compose_in_window().await;

    app.bridge.intent(Intent::AttachFiles { id }).await.unwrap();

    assert_eq!(app.recorded.lock().unwrap().pick_parents, [id]);
}

// --- a refused save to Drafts ---

#[tokio::test(start_paused = true)]
async fn a_refused_save_to_drafts_is_not_tried_again_and_again_while_nothing_changes() {
    let mut fixture = MockFixture::standard(base());
    fixture.compose.refuse_draft_saves = true;
    let mut app = start(fixture);
    let id = app.compose().await;
    app.subject(id, "Plan").await;

    // Many long pauses go by with nothing typed.
    let mut failure_toasts = std::collections::HashSet::new();
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        settle().await;
        while let Ok(patch) = app.patches.try_recv() {
            if let PatchKind::Toasts { toasts } = patch.kind {
                failure_toasts.extend(
                    toasts
                        .into_iter()
                        .filter(|toast| toast.text.starts_with("Couldn't save to Drafts"))
                        .map(|toast| toast.id),
                );
            }
        }
    }

    assert_eq!(failure_toasts.len(), 1, "the refusal is told once");
    assert!(
        app.recorded.lock().unwrap().local_saves.len() <= 2,
        "the file is written for the change, and at most once more after the refusal"
    );
}

/// The test thread has 2 MB and the debug deserialiser keeps a frame per
/// field, so the fixture once overflowed it (5.9, then 5.11a). Reading it on a
/// quarter of that fails long before the real thread would: a new big DTO
/// must be boxed in `Snapshot`.
#[test]
fn the_screen_fixture_reads_on_a_small_stack() {
    let text = std::fs::read_to_string(SCREEN_FIXTURE).expect("screen fixture exists");
    let read = std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(move || serde_json::from_str::<ScreenFixture>(&text).is_ok())
        .unwrap();
    assert!(read.join().expect("no stack overflow"));
}
