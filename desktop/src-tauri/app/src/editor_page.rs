//! The compose editor's frame: the GNOME app's `editor.html` and `editor.js`,
//! served on the mail origin at `/compose/<id>` and `/compose/editor.js`.
//!
//! Pure, like [`crate::protocol`]: every header is unit-tested. The page may
//! run its own script file and nothing else (`script-src 'self'`, no inline
//! script, no eval), load no network resource, and show images from the mail
//! origin or `data:` only. It talks to the app's page with `postMessage`, to
//! the one origin written into it here; it never gets Tauri IPC.

use tauri::http::{Response, header};

use crate::protocol::{not_found, with_common_headers};

/// Path prefix of an editor page on the mail origin.
pub const EDITOR_PATH_PREFIX: &str = "/compose/";

/// The script the page loads (`<script src="editor.js">`, relative to the page).
const SCRIPT_PATH: &str = "/compose/editor.js";

/// The two files the GNOME app also uses, from its resource folder.
const EDITOR_HTML: &str = include_str!("../../../../data/resources/compose/editor.html");
const EDITOR_JS: &str = include_str!("../../../../data/resources/compose/editor.js");

/// Where the host's origin goes: right after the charset, before anything runs.
const CHARSET_META: &str = r#"<meta charset="utf-8" />"#;

/// Answer a request for an editor path, or `None` when `path` is not one.
/// `host_origin` is the one origin the page may talk to (the app's page);
/// `frame_ancestors` the origins that may embed it.
pub fn editor_response(
    path: &str,
    host_origin: &str,
    frame_ancestors: &str,
) -> Option<Response<Vec<u8>>> {
    if path == SCRIPT_PATH {
        return Some(script_response());
    }
    let id = path.strip_prefix(EDITOR_PATH_PREFIX)?;
    Some(if is_editor_id(id) {
        page_response(host_origin, frame_ancestors)
    } else {
        not_found()
    })
}

/// True for the path of an editor page (`/compose/<id>`), which a frame may
/// load. The script is a subresource, not a page.
pub fn is_editor_page_path(path: &str) -> bool {
    path.strip_prefix(EDITOR_PATH_PREFIX)
        .is_some_and(is_editor_id)
}

/// A composer id: 1 to 20 ASCII digits (a `u64`).
fn is_editor_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit())
}

/// The editor frame's policy. `'self'` is the mail origin: the frame is not
/// sandboxed, so it keeps that origin (a sandboxed frame's `'self'` matches
/// nothing). `style-src 'unsafe-inline'`: the page has a `<style>` element,
/// and mail bodies and the editor's own commands write `style=` attributes.
pub fn editor_csp(frame_ancestors: &str) -> String {
    format!(
        "default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; \
         img-src 'self' data:; base-uri 'none'; form-action 'none'; \
         frame-ancestors {frame_ancestors}"
    )
}

fn page_response(host_origin: &str, frame_ancestors: &str) -> Response<Vec<u8>> {
    let Some(html) = page_with_host_origin(EDITOR_HTML, host_origin) else {
        tracing::error!("editor.html has no charset line to put the host origin after");
        return not_found();
    };
    with_common_headers(Response::builder())
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CONTENT_SECURITY_POLICY, editor_csp(frame_ancestors))
        .body(html.into_bytes())
        .unwrap_or_else(|_| not_found())
}

fn script_response() -> Response<Vec<u8>> {
    with_common_headers(Response::builder())
        .header(header::CONTENT_TYPE, "text/javascript; charset=utf-8")
        .body(EDITOR_JS.as_bytes().to_vec())
        .unwrap_or_else(|_| not_found())
}

/// `html` with a `<meta name="alcedo-host-origin">` naming `host_origin`, which
/// `editor.js` reads to know the one window it may talk to.
fn page_with_host_origin(html: &str, host_origin: &str) -> Option<String> {
    let at = html.find(CHARSET_META)? + CHARSET_META.len();
    let meta = format!(
        r#"<meta name="alcedo-host-origin" content="{}" />"#,
        escape_attribute(host_origin)
    );
    let mut page = String::with_capacity(html.len() + meta.len());
    page.push_str(&html[..at]);
    page.push_str(&meta);
    page.push_str(&html[at..]);
    Some(page)
}

fn escape_attribute(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::http::StatusCode;

    const HOST: &str = "tauri://localhost";
    const ANCESTORS: &str = "tauri://localhost http://tauri.localhost";

    fn status_of(response: &Option<Response<Vec<u8>>>) -> Option<StatusCode> {
        response.as_ref().map(Response::status)
    }

    fn header_of(response: &Response<Vec<u8>>, name: header::HeaderName) -> String {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string()
    }

    fn page() -> Response<Vec<u8>> {
        editor_response("/compose/7", HOST, ANCESTORS).expect("an editor path")
    }

    fn directive<'a>(csp: &'a str, name: &str) -> Option<&'a str> {
        csp.split(';')
            .map(str::trim)
            .find(|part| part.split_whitespace().next() == Some(name))
    }

    #[test]
    fn the_page_may_run_only_its_own_script_file() {
        let csp = header_of(&page(), header::CONTENT_SECURITY_POLICY);
        assert_eq!(directive(&csp, "default-src"), Some("default-src 'none'"));
        assert_eq!(directive(&csp, "script-src"), Some("script-src 'self'"));
        assert!(!csp.contains("unsafe-eval"), "{csp}");
        assert!(
            !directive(&csp, "script-src")
                .unwrap()
                .contains("unsafe-inline"),
            "{csp}"
        );
    }

    #[test]
    fn the_page_shows_images_from_the_mail_origin_and_data_only() {
        let csp = header_of(&page(), header::CONTENT_SECURITY_POLICY);
        assert_eq!(directive(&csp, "img-src"), Some("img-src 'self' data:"));
        for refused in [
            "connect-src",
            "frame-src",
            "font-src",
            "media-src",
            "object-src",
        ] {
            assert!(!csp.contains(refused), "{refused} in {csp}");
        }
    }

    #[test]
    fn the_page_may_not_submit_rebase_or_be_framed_elsewhere() {
        let csp = header_of(&page(), header::CONTENT_SECURITY_POLICY);
        assert!(csp.contains("base-uri 'none'"), "{csp}");
        assert!(csp.contains("form-action 'none'"), "{csp}");
        assert_eq!(
            directive(&csp, "frame-ancestors"),
            Some(format!("frame-ancestors {ANCESTORS}").as_str())
        );
    }

    #[test]
    fn the_page_names_its_host_and_loads_the_script_file() {
        let response = page();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_of(&response, header::CONTENT_TYPE),
            "text/html; charset=utf-8"
        );
        let html = String::from_utf8(response.body().clone()).unwrap();
        assert!(
            html.contains(r#"<meta name="alcedo-host-origin" content="tauri://localhost" />"#),
            "{html}"
        );
        assert!(html.contains(r#"<script src="editor.js"></script>"#));
        assert!(!html.contains("<script>"), "no inline script");
        assert_eq!(
            header_of(&response, header::X_CONTENT_TYPE_OPTIONS),
            "nosniff"
        );
        assert_eq!(header_of(&response, header::REFERRER_POLICY), "no-referrer");
    }

    #[test]
    fn the_host_origin_cannot_break_out_of_its_attribute() {
        let html = page_with_host_origin(CHARSET_META, r#"x" onload="evil"#).unwrap();
        assert!(
            html.contains(r#"content="x&quot; onload=&quot;evil""#),
            "{html}"
        );
    }

    #[test]
    fn the_script_is_served_as_javascript() {
        let response = editor_response("/compose/editor.js", HOST, ANCESTORS).unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_of(&response, header::CONTENT_TYPE),
            "text/javascript; charset=utf-8"
        );
        assert_eq!(
            header_of(&response, header::X_CONTENT_TYPE_OPTIONS),
            "nosniff"
        );
        let js = String::from_utf8(response.body().clone()).unwrap();
        assert!(js.contains("window.alcedoCompose = {"));
    }

    #[test]
    fn other_compose_paths_are_not_found_and_other_paths_are_not_ours() {
        for path in [
            "/compose/",
            "/compose/x",
            "/compose/-1",
            "/compose/1/../../etc/passwd",
            "/compose/123456789012345678901",
            "/compose/editor.html",
            "/compose/7.js",
        ] {
            assert_eq!(
                status_of(&editor_response(path, HOST, ANCESTORS)),
                Some(StatusCode::NOT_FOUND),
                "{path}"
            );
            assert!(!is_editor_page_path(path), "{path}");
        }
        for path in ["/msg/7", "/cid/abc", "/", "/composer/7"] {
            assert!(editor_response(path, HOST, ANCESTORS).is_none(), "{path}");
        }
        assert!(is_editor_page_path("/compose/7"));
        assert!(!is_editor_page_path("/compose/editor.js"));
    }
}
