//! `cargo test` runs on the owner's real session bus, so no test may build a
//! real tray, send a real notification, open a file with a real program,
//! write the real clipboard or show a real dialog (the plan's decision 2).
//! Read from the source: a real back end is made only in `platform/real.rs`,
//! `real::build` is called only by start-up, and the system calls behind the
//! seams stay inside `platform/`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::command_guard_tests::{source_roots, sources_except};

/// This file names the patterns it looks for.
const THIS_FILE: &str = "guard_tests.rs";

/// The seams' traits (`platform/mod.rs`).
const SEAMS: [&str; 8] = [
    "Tray",
    "Notifier",
    "FileOpener",
    "SaveDialog",
    "Clipboard",
    "Badge",
    "NetworkMonitor",
    "MainWindow",
];

/// System calls a seam stands in front of, which only `platform/` may make.
/// (`gtk::FileChooserNative` is not here: the composer's pickers in
/// `host.rs` use it too.)
const SYSTEM_CALLS: [&str; 8] = [
    "gtk::Clipboard",
    "ksni::",
    // The shared ksni tray, and Tauri's tray on Windows and macOS.
    "alcedo_app::tray::spawn",
    "TrayIconBuilder",
    "org.freedesktop.Notifications",
    "com.canonical.Unity.LauncherEntry",
    "NetworkMonitor::default",
    ".open_path(",
];

fn sources() -> Vec<(PathBuf, String)> {
    sources_except(THIS_FILE)
}

/// A library file by its path under `src/`; a binary file as `bin:` and its
/// path under the binary's `src/`, so it never passes for a library file.
fn relative(path: &Path) -> String {
    let [library, binary] = source_roots();
    let (prefix, rest) = match (path.strip_prefix(&library), path.strip_prefix(&binary)) {
        (Ok(rest), _) => ("", rest),
        (_, Ok(rest)) => ("bin:", rest),
        _ => ("", path),
    };
    format!("{prefix}{}", rest.to_string_lossy().replace('\\', "/"))
}

/// Each type that implements a seam, with the file it does so in. The
/// recording fakes are left out; the "not built" stub is in: it stands for a
/// real back end, so it is held to `real.rs` too.
fn seam_types(sources: &[(PathBuf, String)]) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for (path, text) in sources {
        let file = relative(path);
        if file == "platform/fakes.rs" {
            continue;
        }
        for seam in SEAMS {
            let needle = format!("impl {seam} for ");
            for (at, _) in text.match_indices(&needle) {
                let name: String = text[at + needle.len()..]
                    .chars()
                    .take_while(|ch| ch.is_alphanumeric() || *ch == '_')
                    .collect();
                found.push((name, file.clone()));
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

#[test]
fn real_back_ends_are_made_only_in_real_rs() {
    let sources = sources();
    let types = seam_types(&sources);
    let names: BTreeSet<&str> = types.iter().map(|(name, _)| name.as_str()).collect();
    for expected in [
        "KsniTray",
        "SystemClipboard",
        "SystemOpener",
        "SystemSaveDialog",
        "TauriBadge",
        "TauriMainWindow",
        "TauriTray",
        "UnityBadge",
        "WithHideOnClose",
    ] {
        assert!(names.contains(expected), "the scan found {expected}");
    }
    for (name, home) in &types {
        let made = format!("{name}::");
        for (path, text) in &sources {
            let file = relative(path);
            if file == "platform/real.rs" || &file == home {
                continue;
            }
            assert!(
                !text.contains(&made),
                "{file} makes the real back end {name}; only platform/real.rs may"
            );
        }
    }
}

#[test]
fn only_start_up_builds_the_platform() {
    let sources = sources();
    let callers: Vec<String> = sources
        .iter()
        .filter(|(_, text)| text.contains("real::build("))
        .map(|(path, _)| relative(path))
        .collect();
    assert_eq!(callers, ["startup.rs"]);
    let (_, real) = sources
        .iter()
        .find(|(path, _)| relative(path) == "platform/real.rs")
        .expect("real.rs");
    assert!(!real.contains("#[cfg(test)]"), "real.rs holds no tests");
}

#[test]
fn system_calls_behind_a_seam_stay_in_platform() {
    let sources = sources();
    for call in SYSTEM_CALLS {
        for (path, text) in &sources {
            let file = relative(path);
            let inside = file.starts_with("platform/")
                && !matches!(
                    file.as_str(),
                    "platform/fakes.rs" | "platform/choose.rs" | "platform/mod.rs"
                );
            assert!(
                inside || !text.contains(call),
                "{file} calls {call}; only a back end in platform/ may"
            );
        }
    }
}

#[test]
fn the_single_instance_plugin_is_set_up_only_at_start_up() {
    let sources = sources();
    let users: Vec<String> = sources
        .iter()
        .filter(|(_, text)| text.contains("tauri_plugin_single_instance"))
        .map(|(path, _)| relative(path))
        // The plugin pin names it.
        .filter(|file| file != "command_guard_tests.rs")
        .collect();
    assert_eq!(users, ["startup.rs"]);
}
