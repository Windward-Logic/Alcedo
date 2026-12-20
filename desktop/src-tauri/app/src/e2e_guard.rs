//! Test-only page for `e2e/guard.mjs`: a page on the mail origin with scripts
//! allowed, loaded as the whole window (which refuses every other mail page
//! there), which tries to call an app command so the check can see the origin
//! guard refuse it. Real mail never gets either: its policy allows no script.
//!
//! The module is compiled into debug builds only (`lib.rs`), and the page is
//! served only on mock data when the check asks for it.
//! `e2e/check-release.sh` proves a release binary does not hold it.

use tauri::http::{Response, header};

/// Set by `e2e/run-guard.sh`, nowhere else.
const ENABLE_ENV: &str = "ALCEDO_E2E_GUARD";

/// Under `/msg/`, the only mail-origin path the window may load.
const PROBE_PATH: &str = "/msg/e2e-guard";

const PROBE_CSP: &str =
    "default-src 'none'; script-src 'unsafe-inline'; connect-src ipc: http://ipc.localhost";

/// Records the outcome on `<body>` for the check to read. `fallback` is true
/// when Tauri gave up on its `ipc:` request, which would send no `Origin`.
const PROBE_PAGE: &str = r#"<!DOCTYPE html>
<meta charset="utf-8">
<body>
<script>
(async () => {
  let fallback = false;
  const warn = console.warn;
  console.warn = (...args) => {
    if (String(args[0]).startsWith('IPC custom protocol failed')) fallback = true;
    warn(...args);
  };
  let outcome;
  try {
    await window.__TAURI_INTERNALS__.invoke('window_frame');
    outcome = 'resolved';
  } catch (error) {
    outcome = 'rejected: ' + error;
  }
  document.body.dataset.probe = JSON.stringify({ href: location.href, outcome, fallback });
})();
</script>
"#;

/// The probe page, when `path` asks for it and this run is the guard check.
pub fn probe_page(path: &str) -> Option<Response<Vec<u8>>> {
    let is_set = |name| std::env::var_os(name).is_some();
    if !is_probe_request(path, is_set(ENABLE_ENV), is_set("ALCEDO_MOCK")) {
        return None;
    }
    Response::builder()
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CONTENT_SECURITY_POLICY, PROBE_CSP)
        .header(header::CACHE_CONTROL, "no-store")
        .body(PROBE_PAGE.as_bytes().to_vec())
        .ok()
}

/// True for the probe page's address when this run is the guard check: the
/// window then lets it load as its main document (`webkit_ipc.rs`), so the
/// check can show the origin guard refusing it.
#[cfg(target_os = "linux")]
pub fn is_probe_page(url: &tauri::Url) -> bool {
    let is_set = |name| std::env::var_os(name).is_some();
    url.as_str() == format!("{}{PROBE_PATH}", crate::webview_policy::mail_origin())
        && is_probe_request(url.path(), is_set(ENABLE_ENV), is_set("ALCEDO_MOCK"))
}

fn is_probe_request(path: &str, is_guard_check: bool, is_mock: bool) -> bool {
    path == PROBE_PATH && is_guard_check && is_mock
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_is_served_only_to_the_guard_check_on_mock_data() {
        assert!(is_probe_request(PROBE_PATH, true, true));
        assert!(!is_probe_request(PROBE_PATH, false, true));
        assert!(!is_probe_request(PROBE_PATH, true, false));
        assert!(!is_probe_request("/msg/7", true, true));
    }
}
