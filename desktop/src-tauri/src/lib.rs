//! Alcedo desktop app: start-up and the Tauri wiring around the bridge.
//!
//! Start-up follows the GNOME binary (`crates/alcedo/src/lib.rs`): text
//! domain, TLS crypto provider, logging, then a Tokio runtime that Tauri also
//! uses. `ALCEDO_MOCK` starts the mock engine and never opens the mail store.

mod bridge;
mod commands;
#[cfg(debug_assertions)]
mod e2e_files;
#[cfg(debug_assertions)]
mod e2e_guard;
mod editor_page;
mod engine;
mod host;
mod local_files;
pub mod protocol;
mod settings_store;
mod spell_check;
pub mod webview_policy;
mod window_frame;

use alcedo_app::contract::SettingsDto;
use alcedo_app::state::{AppConfig, AppState};
use alcedo_i18n::{tr, trf};
use chrono::Local;
use tauri::http::{Method, Request, Response, StatusCode, header};
use tauri::ipc::Invoke;
use tauri::webview::NewWindowResponse;
use tauri::{
    App, Manager, RunEvent, UriSchemeContext, UriSchemeResponder, WebviewUrl, WebviewWindowBuilder,
    WindowEvent, Wry,
};

use bridge::{BridgeConfig, BridgeHandle};
use engine::{EngineChoice, EngineLink, StartError};
use host::TauriHost;
use webview_policy::{
    MAIL_SCHEME, TrustedOrigins, app_origin, is_trusted_ipc_request, mail_origin, may_load,
};
use window_frame::FrameState;

/// gettext domain shared with the GNOME app, so the same strings stay
/// translated.
const I18N_DOMAIN: &str = "alcedo";

/// Label of the one window; the capability file grants IPC to it alone.
const MAIN_WINDOW: &str = "main";

/// Smallest window, the same as the settings clamp.
const MIN_WINDOW_SIZE: (f64, f64) = (640.0, 480.0);

/// Start the app and block until it quits.
pub fn run() {
    // First, while the process has one thread: it calls setlocale.
    let i18n = alcedo_i18n::init(I18N_DOMAIN);

    // rustls needs one process-wide crypto provider before any TLS connect.
    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .expect("install rustls CryptoProvider");

    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    if let Err(err) = i18n {
        tracing::warn!(%err, "Alcedo's text stays in English");
    }

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .expect("tokio");
    tauri::async_runtime::set(runtime.handle().clone());
    let runtime_handle = runtime.handle().clone();

    let choice = EngineChoice::from_env(
        std::env::var("ALCEDO_MOCK").ok().as_deref(),
        std::env::var("ALCEDO_MOCK_TRACKER").ok().as_deref(),
    );
    // Before any window: a store that cannot be opened ends the run here.
    let engine = match engine::start(&choice, &runtime_handle) {
        Ok(engine) => engine,
        Err(err) => {
            tracing::error!(%err, "the mail engine could not start");
            show_start_error(&err);
            std::process::exit(1);
        }
    };
    let context = tauri::generate_context!();
    let trusted = TrustedOrigins::new(
        app_origin(),
        context.config().build.dev_url.as_ref(),
        tauri::is_dev(),
    );

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .register_asynchronous_uri_scheme_protocol(MAIL_SCHEME, {
            let trusted = trusted.clone();
            move |ctx, request, responder| serve_mail_resource(&trusted, ctx, request, responder)
        })
        .invoke_handler(origin_guarded_commands(trusted.clone()))
        .setup(move |app| {
            start_app(app, engine, choice.is_mock(), &runtime_handle, trusted)?;
            Ok(())
        })
        .build(context)
        .expect("build the Tauri app");

    app.run(|handle, event| {
        if let RunEvent::Exit = event
            && let Some(bridge) = handle.try_state::<BridgeHandle>()
        {
            tracing::debug!("saving pending settings before exit");
            tauri::async_runtime::block_on(bridge.flush());
        }
    });
}

/// The app's commands, refused unless the request comes from the app's own
/// page. The spike showed the capability file alone lets a frame on the
/// `alcedo-mail` origin call commands if it ever got the invoke key; task 3.1
/// found that a mail-origin page loaded as the whole window could name the app
/// origin itself (see [`is_trusted_ipc_request`]).
fn origin_guarded_commands(
    trusted: TrustedOrigins,
) -> impl Fn(Invoke<Wry>) -> bool + Send + Sync + 'static {
    let commands: fn(Invoke<Wry>) -> bool = tauri::generate_handler![
        commands::app_ready,
        commands::intent,
        commands::list_window,
        commands::search_suggestions,
        commands::recipient_picker,
        commands::recipient_suggestions,
        commands::compose_edit,
        commands::attach_pasted,
        commands::window_frame,
    ];
    move |invoke| {
        let origin = invoke
            .message
            .headers()
            .get(header::ORIGIN)
            .and_then(|value| value.to_str().ok());
        // The window's own address, which no page can write.
        let page_url = invoke.message.webview_ref().url().ok();
        if is_trusted_ipc_request(origin, page_url.as_ref(), &trusted) {
            return commands(invoke);
        }
        tracing::warn!(
            command = invoke.message.command(),
            "command refused: not from the app's own page"
        );
        invoke.resolver.reject("refused");
        true
    }
}

/// Answer an `alcedo-mail` request: the compose editor's two files at once,
/// anything else from the bridge's caches, off the webview's thread.
fn serve_mail_resource(
    trusted: &TrustedOrigins,
    ctx: UriSchemeContext<'_, Wry>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let host_ok = matches!(
        request.uri().host(),
        Some("localhost" | "alcedo-mail.localhost")
    );
    let is_get = request.method() == Method::GET;
    #[cfg(debug_assertions)]
    if host_ok
        && is_get
        && let Some(page) = e2e_guard::probe_page(request.uri().path())
    {
        responder.respond(page);
        return;
    }
    if host_ok
        && is_get
        && let Some(editor) = editor_page::editor_response(
            request.uri().path(),
            trusted.page_origin(),
            &trusted.frame_ancestors(),
        )
    {
        responder.respond(editor);
        return;
    }
    let bridge = ctx.app_handle().try_state::<BridgeHandle>();
    let (true, true, Some(bridge)) = (host_ok, is_get, bridge) else {
        responder.respond(empty_response(StatusCode::NOT_FOUND));
        return;
    };
    let bridge = bridge.inner().clone();
    let path_and_query = request
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str().to_string())
        .unwrap_or_default();
    tauri::async_runtime::spawn(async move {
        let response = bridge
            .resource(path_and_query)
            .await
            .unwrap_or_else(|_| empty_response(StatusCode::SERVICE_UNAVAILABLE));
        responder.respond(response);
    });
}

fn empty_response(status: StatusCode) -> Response<Vec<u8>> {
    let mut response = Response::new(Vec::new());
    *response.status_mut() = status;
    response
}

/// Start the bridge on the running engine, then open the window.
fn start_app(
    app: &mut App,
    engine: EngineLink,
    mock: bool,
    runtime: &tokio::runtime::Handle,
    trusted: TrustedOrigins,
) -> tauri::Result<()> {
    let settings_path = settings_store::settings_path(mock);
    let defaults = if mock {
        settings_store::mock_defaults()
    } else {
        SettingsDto::default()
    };
    let mut settings = settings_store::load(settings_path.as_deref(), defaults);
    if settings_store::settle_list_mode(
        settings_path.as_deref(),
        &mut settings,
        engine.has_accounts,
    ) {
        tracing::info!(
            mode = %settings.message_list_mode,
            has_accounts = engine.has_accounts,
            "first run: list mode chosen"
        );
    }
    let size = (settings.window_width, settings.window_height);
    let spell_language = settings.spell_check_language.clone();
    let state = AppState::new(
        AppConfig {
            mail_origin: mail_origin().to_string(),
            mock,
            had_accounts: engine.has_accounts,
            // Only the free build exists on the desktop so far; the paid one sets this.
            pro_installed: false,
        },
        settings,
    );
    let bridge = bridge::spawn(
        runtime,
        state,
        TauriHost::new(app.handle().clone(), settings_path),
        engine,
        BridgeConfig {
            frame_ancestors: trusted.frame_ancestors(),
            clock: Local::now,
        },
    );
    app.manage(bridge.clone());
    // Task 3.7 reads this to autosave and recover drafts. It is made here, in
    // one place, so a mock run can only ever get a folder under its config
    // folder.
    let drafts = local_files::draft_store(mock, settings_store::config_dir().as_deref());
    tracing::debug!(has_folder = drafts.is_some(), "local compose drafts");
    app.manage(drafts);
    open_main_window(app, bridge, trusted, size, &spell_language)
}

/// The main window, with the load and new-window rules from
/// [`webview_policy`]: links in mail never navigate; they become `OpenLink`.
fn open_main_window(
    app: &App,
    bridge: BridgeHandle,
    trusted: TrustedOrigins,
    (width, height): (u32, u32),
    spell_language: &str,
) -> tauri::Result<()> {
    let links = bridge.clone();
    let window = WebviewWindowBuilder::new(app, MAIN_WINDOW, WebviewUrl::App("index.html".into()))
        .title("Alcedo")
        .inner_size(f64::from(width), f64::from(height))
        .min_inner_size(MIN_WINDOW_SIZE.0, MIN_WINDOW_SIZE.1)
        .on_navigation(move |url| {
            let allowed = may_load(url, &trusted);
            if !allowed {
                tracing::debug!(scheme = url.scheme(), "load refused");
            }
            allowed
        })
        .on_new_window(move |url, _features| {
            links.link_clicked(url.to_string());
            NewWindowResponse::Deny
        });
    // Rows are dragged onto folders with the page's own drag and drop, which
    // Windows only delivers with Tauri's file-drop handler off, so there the
    // handler stays off and a file dropped on the window is refused by the page
    // (and by `may_load`). Elsewhere the handler gives the composer the paths
    // of files dropped on it; it leaves the drags of rows alone (it only takes
    // drops of file addresses).
    #[cfg(windows)]
    let window = window.disable_drag_drop_handler();
    let window = window.build()?;
    let frame = FrameState::default();
    app.manage(frame.clone());
    #[cfg(target_os = "linux")]
    window_frame::install(&window, frame)?;
    #[cfg(target_os = "linux")]
    spell_check::enable(&window, spell_language)?;
    #[cfg(not(target_os = "linux"))]
    let _ = spell_language;
    let sized = window.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Resized(size) = event
            && let Ok(scale) = sized.scale_factor()
        {
            let logical = size.to_logical::<f64>(scale);
            bridge.window_resized(logical.width.round() as u32, logical.height.round() as u32);
        }
    });
    Ok(())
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
