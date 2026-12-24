//! Start-up, in the order the plan's decision 5 and the spike (S2) settled:
//! text domain and language ([`text`]), TLS crypto provider, logging, the Tokio runtime Tauri also
//! uses, the program name (Linux), then the Tauri builder with the
//! single-instance check registered first. Once Tauri is up (its `setup`),
//! the [`StartSteps`] run in order: instance check, secret store, sign-in
//! setup, engine (the store), wipe of opened attachments, main window. A
//! second launch is found before the store opens, so it never meets the
//! store lock; [`run_steps`] stops at once when the instance check says the
//! launch was handed over.
//!
//! `ALCEDO_MOCK` starts the mock engine and never opens the mail store.
//!
//! The app binary gives its own context (conf, capabilities, front end) and
//! extensions to [`run_with`]; nothing here names a binary.

mod instance;
#[cfg(test)]
mod tests;
mod text;

use std::path::PathBuf;
use std::sync::Arc;

use alcedo_app::avatar_key::{AVATAR_KEY_HEX_LEN, AvatarKey};
use alcedo_app::contract::{SettingsDto, UiLanguage};
use alcedo_app::extension_rules::ExtensionRules;
use alcedo_app::help_sections::HelpPageSections;
use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::launch::LaunchEvent;
use alcedo_app::state::desktop::window_state::MainWindowEvent;
use alcedo_app::state::{AppConfig, AppState};
use alcedo_app::window_state::{Placing, Rect, SavedWindow, restore_plan};
use alcedo_i18n::{tr, trf};
use alcedo_sync::SyncExtensions;
use chrono::Local;
use tauri::{App, AppHandle, Manager, Monitor, PackageInfo, RunEvent, Wry};

use crate::bridge::{self, BridgeConfig, BridgeHandle};
use crate::engine::{self, EngineChoice, EngineLink, StartError};
use crate::extensions::DesktopExtensions;
use crate::host::TauriHost;
use crate::host_extension::HostExtension;
use crate::legal_page::ThirdPartyNotice;
use crate::main_window_rebuild::MainWindowRebuild;
use crate::platform::choose::{self, Choices, Os};
use crate::platform::e2e_backends::E2eSwitches;
use crate::platform::fakes::Recording;
use crate::platform::real;
use crate::sign_in::{self, SignInSetup};
use crate::webview_policy::{MAIL_SCHEME, TrustedOrigins, app_origin, mail_origin};
use crate::window_frame;
use crate::{
    HelpPage, local_files, mail_resource_handler, main_window_events, origin_guarded_commands,
    secret_stores, settings_store, windows,
};
use instance::LaunchInbox;

/// What the instance check found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InstanceAnswer {
    /// This is the only run: start.
    First,
    /// A run was already there and has this launch's arguments: stop.
    Forwarded,
}

/// Why start-up stopped.
#[derive(Debug)]
pub(crate) enum StartFailure {
    Engine(StartError),
    Window(tauri::Error),
}

/// How start-up ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Started {
    Running,
    Forwarded,
}

/// The steps once Tauri is up, in the order [`run_steps`] calls them. A
/// step that fails ends start-up; no later step runs.
pub(crate) trait StartSteps {
    fn check_instance(&mut self) -> InstanceAnswer;
    /// Before the engine reads any secret.
    fn install_secret_store(&mut self);
    fn set_up_sign_in(&mut self);
    /// Opens the store: the one step a second launch must never reach.
    fn start_engine(&mut self) -> Result<(), StartError>;
    /// Only the first instance wipes: a second one would delete files the
    /// first has open.
    fn wipe_opened_attachments(&mut self);
    fn open_main_window(&mut self) -> tauri::Result<()>;
}

/// Run `steps` in order; the real start-up and its test use this alone.
pub(crate) fn run_steps(steps: &mut impl StartSteps) -> Result<Started, StartFailure> {
    if steps.check_instance() == InstanceAnswer::Forwarded {
        return Ok(Started::Forwarded);
    }
    steps.install_secret_store();
    steps.set_up_sign_in();
    steps.start_engine().map_err(StartFailure::Engine)?;
    steps.wipe_opened_attachments();
    steps.open_main_window().map_err(StartFailure::Window)?;
    Ok(Started::Running)
}

/// Start the app with the binary's `context` (its own conf, capabilities
/// and front end, from `tauri::generate_context!()`) and `extensions`, and
/// block until it quits.
#[expect(clippy::too_many_lines)]
pub fn run_with(context: tauri::Context<Wry>, extensions: DesktopExtensions) {
    // First, while the process has one thread: it calls setlocale.
    let text = text::set_up_text(crate::I18N_DOMAIN, context.package_info());

    let notice = ThirdPartyNotice::find(
        tauri::utils::platform::resource_dir(context.package_info(), &tauri::Env::default())
            .ok()
            .as_deref(),
    );

    let has_notice = notice.is_some();

    // rustls needs one process-wide crypto provider before any TLS connect.
    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .expect("install rustls CryptoProvider");

    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    text.report();
    tracing::info!(
        sync = extensions.sync.commands.len(),
        host = extensions.host.len(),
        rules = extensions.rules.len(),
        help_sections = extensions.help_sections.len(),
        is_pro = extensions.is_pro,
        "desktop extensions"
    );

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .expect("tokio");
    tauri::async_runtime::set(runtime.handle().clone());

    set_program_name();

    let choice = EngineChoice::from_env(
        std::env::var("ALCEDO_MOCK").ok().as_deref(),
        std::env::var("ALCEDO_MOCK_TRACKER").ok().as_deref(),
    );
    // Read as the store reads it (a value that is not UTF-8 counts as unset),
    // so the two never disagree about which database is open.
    let database = std::env::var("ALCEDO_DB").ok();
    let kind = choose::run_kind(choice.is_mock(), cfg!(debug_assertions), in_e2e_sandbox());
    let choices = choose::choose(kind, Os::current(), database.as_deref());
    let e2e = E2eSwitches::for_run(kind, |name| std::env::var_os(name));
    // Never a fixed key: without random bits the photos would be open to
    // any mail (review finding 6), so the run stops here.
    let Some(avatar_key) = new_avatar_key() else {
        tracing::error!("the system gave no random bits; Alcedo cannot start");
        std::process::exit(1);
    };
    let trusted = TrustedOrigins::new(
        app_origin(),
        context.config().build.dev_url.as_ref(),
        tauri::is_dev(),
    );

    // Once: the page the app serves and the text of the same page.
    let help = HelpPage::with_sections(&extensions.help_sections);
    let guide_text = help.as_ref().map(HelpPage::guide_text).unwrap_or_default();
    let help_sections = help.as_ref().map(HelpPage::sections).unwrap_or_default();

    let start = PendingStart {
        screen: ScreenFacts {
            mock: choice.is_mock(),
            build: BuildFacts::new(context.package_info(), &extensions),
            avatar_key,
            ui_language: text.ui_language(),
            has_third_party_licenses: has_notice,
        },
        choice,
        choices: choices.clone(),
        e2e,
        runtime: runtime.handle().clone(),
        trusted: trusted.clone(),
        sync: extensions.sync,
        screen_extensions: ScreenExtensions {
            rules: extensions.rules,
            host: extensions.host,
            guide_text,
            help_sections,
        },
    };
    // Before the builder: a second start can hand over its launch from
    // `build()` on, before the bridge exists.
    let launches: LaunchInbox = LaunchInbox::new(LaunchEvent::Started {
        args: instance::command_line(std::env::args_os()),
    });
    let built = with_instance_check(tauri::Builder::default(), instance_check(&choices))
        .manage(launches)
        .plugin(tauri_plugin_opener::init())
        .register_asynchronous_uri_scheme_protocol(
            MAIL_SCHEME,
            mail_resource_handler(trusted.clone(), notice, help),
        )
        .invoke_handler(origin_guarded_commands(trusted))
        .on_window_event(crate::drag_log::record)
        .setup(move |app| {
            start.run(app);
            Ok(())
        })
        .build(context);
    let app = match built {
        Ok(app) => app,
        Err(err) => {
            tracing::error!(%err, "the app could not be set up");
            std::process::exit(1);
        }
    };
    app.run(on_run_event);
}

/// Sets the Wayland app id and X11 class, so docks match the
/// `email.alcedo.Desktop.desktop` file; unlike Tauri's `enable_gtk_app_id` it
/// takes no name on the session bus (spike S2).
#[cfg(target_os = "linux")]
fn set_program_name() {
    gtk::glib::set_prgname(Some(choose::APP_ID));
}

/// Sets the process's AppUserModelID to the one the installer puts on the
/// Start-menu shortcut, so the taskbar and the toasts match it whichever way
/// the app was started. Read from source, not run: this crate is not
/// cross-checked for Windows.
#[cfg(windows)]
fn set_program_name() {
    if let Err(err) = native_desktop::app_user_model_id::set_for_process(choose::APP_ID) {
        tracing::warn!(%err, "could not set the AppUserModelID");
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
fn set_program_name() {}

/// Only a debug build ever reads the e2e switch: a release build is never an
/// e2e run, and its binary holds no switch name.
fn in_e2e_sandbox() -> bool {
    #[cfg(debug_assertions)]
    {
        std::env::var_os("ALCEDO_E2E_SANDBOX").is_some()
    }
    #[cfg(not(debug_assertions))]
    {
        false
    }
}

/// The single-instance name to check on this run, or none: scoped by
/// [`choose`], so a demo, an e2e run or another database never hands its
/// launch to the person's own app, and nothing is named like GNOME's.
fn instance_check(choices: &Choices) -> Option<&str> {
    let name = choices.instance.as_deref();
    tracing::debug!(name, "single-instance check");
    name
}

/// Registers the single-instance plugin first, as it requires: a second
/// launch is found in `build()`, before any other plugin or step runs, and
/// exits there once the first run has its arguments.
fn with_instance_check(builder: tauri::Builder<Wry>, name: Option<&str>) -> tauri::Builder<Wry> {
    let Some(name) = name else {
        return builder;
    };
    builder.plugin(
        tauri_plugin_single_instance::Builder::new()
            .dbus_id(name)
            .callback(on_second_launch)
            .build(),
    )
}

/// External input: never the arguments in a log (they can hold a `mailto:`
/// link); the state checks them. The working folder is never used. Runs on
/// the plugin's own thread.
fn on_second_launch(app: &AppHandle, args: Vec<String>, _cwd: String) {
    tracing::info!(arguments = args.len(), "a second launch handed over");
    app.state::<LaunchInbox>()
        .deliver(LaunchEvent::SecondLaunch { args });
}

fn on_run_event(handle: &AppHandle, event: RunEvent) {
    match event {
        RunEvent::Exit => {
            if let Some(bridge) = handle.try_state::<BridgeHandle>() {
                tracing::debug!("saving pending settings before exit");
                tauri::async_runtime::block_on(bridge.flush());
            }
        }
        // macOS hands a `mailto:` over as an Apple Event, not an argument
        // (decision 4). Not compiled here: Linux only.
        #[cfg(target_os = "macos")]
        RunEvent::Opened { urls } => {
            tracing::info!(urls = urls.len(), "the system opened links with the app");
            let urls = urls.iter().map(ToString::to_string).collect();
            handle
                .state::<LaunchInbox>()
                .deliver(LaunchEvent::OpenedUrls { urls });
        }
        _ => {}
    }
}

/// What start-up carries from before Tauri into its steps.
struct PendingStart {
    choice: EngineChoice,
    choices: Choices,
    e2e: E2eSwitches,
    runtime: tokio::runtime::Handle,
    trusted: TrustedOrigins,
    screen: ScreenFacts,
    /// The binary's engine extensions, taken by the engine step.
    sync: SyncExtensions,
    /// The binary's screen and host extensions, taken by the bridge step.
    screen_extensions: ScreenExtensions,
}

/// The extensions the bridge runs: their rules in the screen state, their
/// host sides beside it.
#[derive(Default)]
struct ScreenExtensions {
    rules: Vec<Box<dyn ExtensionRules + Send>>,
    host: Vec<Arc<dyn HostExtension>>,
    /// The guide as text, for the host sides ([`HostContext::help_guide_text`]
    /// (crate::HostContext::help_guide_text)); the page the app serves.
    guide_text: Arc<str>,
    /// The sections extensions added to that page: Help may open at them.
    help_sections: HelpPageSections,
}

/// What the app binary is, as the screen state is told it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct BuildFacts {
    /// The binary's own version (its conf, else its package), so another
    /// app's About shows its own rather than this library's.
    version: String,
    /// The paid edition is installed, so "Get Pro" is not offered.
    is_pro: bool,
}

impl BuildFacts {
    fn new(package: &PackageInfo, extensions: &DesktopExtensions) -> Self {
        Self {
            version: package.version.to_string(),
            is_pro: extensions.is_pro,
        }
    }
}

/// What the screen state is told at start, beside what the engine found.
struct ScreenFacts {
    mock: bool,
    build: BuildFacts,
    avatar_key: AvatarKey,
    /// The language every window shows, from the text set up first.
    ui_language: UiLanguage,
    /// The licence notice is shipped, so About has its row.
    has_third_party_licenses: bool,
}

impl ScreenFacts {
    fn app_config(&self, had_accounts: bool, time_zone: Option<String>) -> AppConfig {
        AppConfig {
            mail_origin: mail_origin().to_string(),
            mock: self.mock,
            had_accounts,
            pro_installed: self.build.is_pro,
            version: self.build.version.clone(),
            has_third_party_licenses: self.has_third_party_licenses,
            avatar_key: self.avatar_key.clone(),
            time_zone,
            ui_language: self.ui_language,
        }
    }
}

impl PendingStart {
    /// The steps, on the app Tauri just set up; a failure ends the process.
    fn run(self, app: &mut App) {
        let mut steps = RealSteps {
            app,
            pending: self,
            sign_in: None,
            engine: None,
            opened_attachments: None,
        };
        match run_steps(&mut steps) {
            Ok(Started::Running) => {}
            Ok(Started::Forwarded) => {
                tracing::info!("handed over to the running app");
                std::process::exit(0);
            }
            Err(StartFailure::Engine(err)) => {
                tracing::error!(%err, "the mail engine could not start");
                show_start_error(&err);
                std::process::exit(1);
            }
            Err(StartFailure::Window(err)) => {
                tracing::error!(%err, "the main window could not open");
                std::process::exit(1);
            }
        }
    }
}

/// The real steps, each handing on what the next needs.
struct RealSteps<'a> {
    app: &'a mut App,
    pending: PendingStart,
    sign_in: Option<SignInSetup>,
    /// The running engine and the settings it was started with.
    engine: Option<(EngineLink, SettingsDto)>,
    /// This run's folder for opened attachments, once wiped.
    opened_attachments: Option<PathBuf>,
}

impl StartSteps for RealSteps<'_> {
    /// The plugin has already run in `build()`: a launch it handed over
    /// exits there and never gets here.
    fn check_instance(&mut self) -> InstanceAnswer {
        InstanceAnswer::First
    }

    fn install_secret_store(&mut self) {
        // A demo keeps secrets in memory, a real run uses the system's store.
        secret_stores::install_secret_store(&self.pending.choice);
    }

    fn set_up_sign_in(&mut self) {
        // A demo signs in with the fake (no browser, no listener, no
        // network); a real run reads the OAuth settings the GNOME app reads.
        let choice = &self.pending.choice;
        self.sign_in = Some(sign_in::sign_in_setup(
            choice,
            local_files::oauth_config_file(
                choice.is_mock(),
                settings_store::config_dir().as_deref(),
                alcedo_oauth::oauth_config_path().as_deref(),
            ),
        ));
    }

    fn start_engine(&mut self) -> Result<(), StartError> {
        let extensions = std::mem::take(&mut self.pending.sync);
        let settings = saved_settings(self.pending.choice.is_mock());
        let engine = engine::start(
            &self.pending.choice,
            &self.pending.runtime,
            extensions,
            settings.mark_trash_read,
        )?;
        self.engine = Some((engine, settings));
        Ok(())
    }

    fn wipe_opened_attachments(&mut self) {
        let folder = local_files::opened_attachments_folder_now(
            self.pending.choice.is_mock(),
            settings_store::config_dir().as_deref(),
        );
        if let Some(folder) = &folder {
            local_files::wipe_opened_attachments(folder);
        } else {
            tracing::info!("no folder for opened attachments this run");
        }
        self.opened_attachments = folder;
    }

    fn open_main_window(&mut self) -> tauri::Result<()> {
        let (Some((engine, settings)), Some(sign_in)) = (self.engine.take(), self.sign_in.take())
        else {
            unreachable!("run_steps starts the engine and sign-in first");
        };
        let opened_attachments = self.opened_attachments.take();
        let extensions = std::mem::take(&mut self.pending.screen_extensions);
        start_bridge_and_window(
            self.app,
            &self.pending,
            BridgeParts {
                engine,
                settings,
                sign_in,
                opened_attachments,
                extensions,
            },
        )
    }
}

/// The settings of the last run.
fn saved_settings(mock: bool) -> SettingsDto {
    let defaults = if mock {
        settings_store::mock_defaults()
    } else {
        SettingsDto::default()
    };
    settings_store::load(settings_store::settings_path(mock).as_deref(), defaults)
}

/// What the earlier start-up steps made for the bridge.
struct BridgeParts {
    engine: EngineLink,
    settings: SettingsDto,
    sign_in: SignInSetup,
    opened_attachments: Option<PathBuf>,
    extensions: ScreenExtensions,
}

/// Start the bridge on the running engine, then open the window.
#[expect(clippy::too_many_lines)]
fn start_bridge_and_window(
    app: &mut App,
    pending: &PendingStart,
    parts: BridgeParts,
) -> tauri::Result<()> {
    let BridgeParts {
        engine,
        mut settings,
        sign_in,
        opened_attachments,
        extensions,
    } = parts;
    let mock = pending.choice.is_mock();
    let settings_path = settings_store::settings_path(mock);
    if settings_store::settle_list_mode(
        settings_path.as_deref(),
        &mut settings,
        engine.has_accounts,
    ) {
        tracing::info!(
            mode = ?settings.message_list_mode,
            has_accounts = engine.has_accounts,
            "first run: list mode chosen"
        );
    }
    let saved_window = SavedWindow::from_settings(&settings);
    let spell_language = settings.spell_check_language.clone();
    let state = AppState::new(
        pending
            .screen
            .app_config(engine.has_accounts, alcedo_core::system_zone_name()),
        settings,
    )
    .with_extension_rules(extensions.rules)
    .with_help_sections(extensions.help_sections.clone());
    // Made here, in one place, so a mock run can only ever get a folder under
    // its config folder.
    let drafts = local_files::draft_store(mock, settings_store::config_dir().as_deref());
    tracing::debug!(has_folder = drafts.is_some(), "local compose drafts");
    // Every window is built with this frame theme, so it is in place before
    // the window first shows (item 15); `SetFrameTheme` keeps it current.
    app.manage(windows::FrameTheme::new(state.frame_theme()));
    let trusted = pending.trusted.clone();
    let handle = app.handle().clone();
    let choices = pending.choices.clone();
    let e2e = pending.e2e.clone();
    let bridge = bridge::spawn(
        &pending.runtime,
        state,
        TauriHost::new(
            handle.clone(),
            settings_path,
            drafts,
            trusted.clone(),
            spell_language.clone(),
            extensions.help_sections,
        ),
        move |events| real::build(&handle, &choices, &Recording::default(), &e2e, events),
        engine,
        BridgeConfig {
            autosave_pauses: bridge::AutosavePauses::default(),
            frame_ancestors: trusted.frame_ancestors(),
            clock: Local::now,
            sign_in,
            opened_attachments,
            host_extensions: extensions.host,
            guide_text: extensions.guide_text,
        },
    );
    app.manage(bridge.clone());
    app.state::<LaunchInbox>().open(bridge.clone());
    open_main_window(
        app.handle(),
        bridge,
        trusted,
        &saved_window,
        &spell_language,
    )?;
    #[cfg(debug_assertions)]
    crate::e2e_close_main::watch(app.handle());
    Ok(())
}

/// The main window ([`windows::open_main_window`]), with what only it has:
/// its size, place and maximised state from the last run, and its events told
/// to the bridge.
fn open_main_window(
    app: &AppHandle,
    bridge: BridgeHandle,
    trusted: TrustedOrigins,
    saved: &SavedWindow,
    spell_language: &str,
) -> tauri::Result<()> {
    let placing = window_placing();
    match app.try_state::<MainWindowRebuild>() {
        Some(rebuild) => rebuild.opened(placing),
        None => {
            app.manage(MainWindowRebuild::new(
                trusted.clone(),
                spell_language.to_owned(),
                *saved,
                placing,
            ));
        }
    }
    let restore = restore_plan(saved, &work_areas(app), placing);
    tracing::debug!(?placing, ?restore, "opening the main window");
    let window = windows::open_main_window(app, bridge.clone(), trusted, &restore, spell_language)?;
    // Before the window's own events, which wait for this step to end.
    let window_is_dark = matches!(window.theme(), Ok(tauri::Theme::Dark));
    bridge.platform(PlatformEvent::Window(MainWindowEvent::Opened {
        placing,
        window_is_dark,
    }));
    window_frame::install_and_show(&window)?;
    main_window_events::forward(&window, bridge);
    Ok(())
}

/// Build the main window again, as it was when it closed. Main thread.
/// One already there is only brought forward.
pub fn rebuild_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(windows::MAIN_WINDOW) {
        let shown = window
            .show()
            .and_then(|()| window.unminimize())
            .and_then(|()| window.set_focus());
        if let Err(err) = shown {
            tracing::warn!(%err, "the main window did not come forward");
        }
        return;
    }
    let (Some(rebuild), Some(bridge)) = (
        app.try_state::<MainWindowRebuild>(),
        app.try_state::<BridgeHandle>(),
    ) else {
        tracing::warn!("no main window to build again: the app is starting or closing");
        return;
    };
    let saved = rebuild.saved_now();
    tracing::info!("building the main window again");
    if let Err(err) = open_main_window(
        app,
        bridge.inner().clone(),
        rebuild.trusted.clone(),
        &saved,
        &rebuild.spell_language,
    ) {
        tracing::warn!(%err, "the main window could not be built again");
    }
}

/// Whether this window system lets the app place its window: Wayland does
/// not (it reads back 0,0 and ignores a place asked for, spike S10), so it is
/// asked of the display, not of the API. Main thread only.
fn window_placing() -> Placing {
    #[cfg(target_os = "linux")]
    if crate::platform::is_wayland() {
        return Placing::BySystem;
    }
    Placing::ByApp
}

/// The monitors' work areas in logical pixels, each by its own scale, the
/// primary one first when the system knows it (never on Wayland).
fn work_areas(app: &AppHandle) -> Vec<Rect> {
    let monitors = match app.available_monitors() {
        Ok(monitors) => monitors,
        Err(err) => {
            tracing::warn!(%err, "the monitors could not be listed");
            return Vec::new();
        }
    };
    let primary = app.primary_monitor().ok().flatten();
    let is_primary = |monitor: &Monitor| {
        primary.as_ref().is_some_and(|primary| {
            primary.position() == monitor.position() && primary.size() == monitor.size()
        })
    };
    let mut areas: Vec<(bool, Rect)> = monitors
        .iter()
        .map(|monitor| (is_primary(monitor), logical_work_area(monitor)))
        .collect();
    // Stable: the rest keep the system's order.
    areas.sort_by_key(|(primary, _)| !primary);
    areas.into_iter().map(|(_, area)| area).collect()
}

fn logical_work_area(monitor: &Monitor) -> Rect {
    let area = monitor.work_area();
    let scale = monitor.scale_factor();
    let position = area.position.to_logical::<f64>(scale);
    let size = area.size.to_logical::<f64>(scale);
    Rect {
        x: position.x.round() as i32,
        y: position.y.round() as i32,
        width: size.width.round() as u32,
        height: size.height.round() as u32,
    }
}

/// This run's key on chip photo addresses: 128 bits from the system's
/// random source (aws-lc-rs), or none when it has none.
fn new_avatar_key() -> Option<AvatarKey> {
    let mut bytes = [0u8; AVATAR_KEY_HEX_LEN / 2];
    aws_lc_rs::rand::fill(&mut bytes).ok()?;
    Some(AvatarKey::from_bytes(bytes))
}

/// A native error dialog, shown before any window; the app quits after it.
fn show_start_error(err: &StartError) {
    let (heading, body) = match err {
        StartError::AlreadyRunning => (
            tr!("Alcedo is already running"),
            tr!(
                "Another Alcedo window or app is already using this mail database. Close it first, then start Alcedo again."
            ),
        ),
        StartError::StoreFailed(store_err) => (
            tr!("Could not open mail database"),
            trf!(
                "Alcedo could not open its mail database, so it cannot start.\n\n{details}\n\nCheck that the data folder (~/.local/share/alcedo, or $ALCEDO_DB) is writable and not used by another Alcedo instance.",
                details = store_err.to_string()
            ),
        ),
    };
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(heading)
        .set_description(body)
        .set_buttons(rfd::MessageButtons::OkCustom(tr!("Quit")))
        .show();
}
