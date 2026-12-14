//! Test-only close button for the main window. A WebDriver "close window"
//! only closes the page, not the native window, so `e2e/message-window.mjs`
//! cannot close the main window that way. When a run on mock data inside the
//! e2e sandbox names a file in `ALCEDO_E2E_CLOSE_MAIN`, the file's arrival
//! asks the main window to close as its close button does (the same
//! `CloseRequested` event, so Close to tray still applies); the file is
//! deleted once taken, which tells the check it was read. `e2e/run-e2e.sh`
//! names the file.
//!
//! The module is compiled into debug builds only (`lib.rs`), so a release
//! binary has neither the switch nor the hook. `e2e/check-release.sh` proves
//! that.

use std::path::PathBuf;
use std::time::Duration;

use tauri::{AppHandle, Manager};

use crate::windows::MAIN_WINDOW;

/// Set by `e2e/run-e2e.sh`, nowhere else.
const CLOSE_ENV: &str = "ALCEDO_E2E_CLOSE_MAIN";

/// How often the file is looked for; a check waits on the window's end, so
/// this only sets how soon it closes.
const LOOK_EVERY: Duration = Duration::from_millis(100);

/// The file to watch, or `None` when the hook is off. `env` reads one
/// variable, so a test never touches the real environment.
fn watched_file(env: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    // Never on the real mail store, and (as every e2e seam) only in the
    // sandbox, because the hook deletes the file it names.
    env("ALCEDO_MOCK")?;
    env("ALCEDO_E2E_SANDBOX")?;
    env(CLOSE_ENV).map(PathBuf::from)
}

/// Watch for the file on a thread of its own, once the main window exists.
pub fn watch(app: &AppHandle) {
    let Some(file) = watched_file(|name| std::env::var_os(name)) else {
        return;
    };
    let app = app.clone();
    let watching = std::thread::Builder::new()
        .name("e2e-close-main".into())
        .spawn(move || {
            loop {
                if std::fs::remove_file(&file).is_ok() {
                    let handle = app.clone();
                    let queued = app.run_on_main_thread(move || {
                        if let Some(window) = handle.get_webview_window(MAIN_WINDOW)
                            && let Err(err) = window.close()
                        {
                            tracing::warn!(%err, "the e2e close of the main window failed");
                        }
                    });
                    if queued.is_err() {
                        return;
                    }
                }
                std::thread::sleep(LOOK_EVERY);
            }
        });
    if let Err(err) = watching {
        tracing::warn!(%err, "the e2e close file is not watched");
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::watched_file;

    fn env<'a>(set: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            set.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsString::from(value))
        }
    }

    #[test]
    fn the_hook_needs_mock_data_the_sandbox_and_a_file() {
        let all = [
            ("ALCEDO_MOCK", "1"),
            ("ALCEDO_E2E_SANDBOX", "/x"),
            ("ALCEDO_E2E_CLOSE_MAIN", "/x/close"),
        ];
        assert_eq!(watched_file(env(&all)), Some("/x/close".into()));
        for left_out in 0..all.len() {
            let mut some = all.to_vec();
            some.remove(left_out);
            assert_eq!(
                watched_file(env(&some)),
                None,
                "without {}",
                all[left_out].0
            );
        }
    }
}
