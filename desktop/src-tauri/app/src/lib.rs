//! Alcedo desktop app: the Tauri wiring around the bridge. Start-up, in its
//! named steps, is in `startup.rs`; the operating system's surfaces are
//! behind the seams of `platform/`.
//!
//! A library, so that an app binary brings its own conf, capabilities and
//! front end (`tauri::generate_context!()`) and its own [`DesktopExtensions`],
//! then calls [`run_with`]. The free app's binary is `src-tauri/src/main.rs`.

#![cfg_attr(not(test), deny(clippy::too_many_lines))]

mod avatar_image;
mod bridge;
#[cfg(test)]
mod command_guard_tests;
mod commands;
mod drag_log;
#[cfg(debug_assertions)]
mod e2e_close_main;
#[cfg(debug_assertions)]
mod e2e_deliver;
#[cfg(debug_assertions)]
mod e2e_files;
#[cfg(debug_assertions)]
mod e2e_guard;
#[cfg(debug_assertions)]
mod e2e_sign_in_hold;
mod editor_page;
mod engine;
mod extensions;
mod help_page;
mod host;
mod host_extension;
mod legal_page;
#[cfg(target_os = "linux")]
mod link_menu;
mod local_files;
mod main_window_events;
mod main_window_rebuild;
mod platform;
pub mod protocol;
#[cfg(target_os = "linux")]
mod search_menu;
/// Not used by the app yet: the Windows start-up installs it (Phase 4.3).
pub mod secret_stores;
pub mod secret_vault;
mod settings_store;
mod sign_in;
mod spell_check;
mod startup;
mod webkit_ipc;
pub mod webview_policy;
mod window_frame;
mod windows;

use tauri::http::{Method, Request, Response, StatusCode, header};
use tauri::ipc::Invoke;
use tauri::{Manager, UriSchemeContext, UriSchemeResponder, Wry};

use bridge::BridgeHandle;
use help_page::HelpPage;
use legal_page::{ThirdPartyNotice, is_notice_path};
use webview_policy::{TrustedOrigins, is_trusted_ipc_request};

pub use alcedo_app::extension_rules::ExtensionRules;
pub use alcedo_app::help_sections::HelpSectionSpec;
pub use extensions::DesktopExtensions;
pub use host_extension::{
    BadFilePick, FilePick, HostContext, HostExtension, NotAWebPage, PickAnswer, PickAnswerDone,
};
pub use settings_store::config_dir;
pub use startup::run_with;

/// gettext domain shared with the GNOME app, so the same strings stay
/// translated. At the crate root: `tr!` looks for it there.
const I18N_DOMAIN: &str = "alcedo";

/// The app's commands, refused unless the request comes from the app's own
/// page. The spike showed the capability file alone lets a frame on the
/// `alcedo-mail` origin call commands if it ever got the invoke key; task 3.1
/// found that a mail-origin page loaded as the whole window could name the app
/// origin itself (see [`is_trusted_ipc_request`]).
///
/// Every command the page can call is listed here and nowhere else, and this
/// is the app's only invoke handler: `command_guard_tests.rs` fails otherwise.
/// Plugin commands (`plugin:*`) never come here; the capability alone stops
/// them.
pub(crate) fn origin_guarded_commands(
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
        commands::window_action,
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

/// The `alcedo-mail` protocol's handler. Made once; `help` (the help page
/// with the extensions' sections, and its script hash) is worked out at
/// start-up.
pub(crate) fn mail_resource_handler(
    trusted: TrustedOrigins,
    notice: Option<ThirdPartyNotice>,
    help: Option<HelpPage>,
) -> impl Fn(UriSchemeContext<'_, Wry>, Request<Vec<u8>>, UriSchemeResponder) + Send + Sync + 'static
{
    if help.is_none() {
        tracing::error!("the bundled help page is not as expected; help shows nothing");
    }
    move |ctx, request, responder| {
        serve_mail_resource(
            &trusted,
            help.as_ref(),
            notice.as_ref(),
            ctx,
            request,
            responder,
        )
    }
}

/// Answer an `alcedo-mail` request: the compose editor's two files, the
/// help page and the licence notice at once, anything else from the bridge's caches, off the
/// webview's thread.
#[expect(clippy::too_many_lines)]
fn serve_mail_resource(
    trusted: &TrustedOrigins,
    help: Option<&HelpPage>,
    notice: Option<&ThirdPartyNotice>,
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
    if host_ok
        && is_get
        && let Some(page) =
            help.and_then(|help| help.response(request.uri().path(), request.uri().query()))
    {
        responder.respond(page);
        return;
    }
    if host_ok && is_get && is_notice_path(request.uri().path()) {
        // The file's path is fixed; the disk is read off the webview's thread.
        let notice = notice.cloned();
        let frame_ancestors = trusted.frame_ancestors();
        tauri::async_runtime::spawn_blocking(move || {
            let text = notice.and_then(|notice| notice.read());
            responder.respond(protocol::third_party_response(
                text.as_deref(),
                &frame_ancestors,
            ));
        });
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
