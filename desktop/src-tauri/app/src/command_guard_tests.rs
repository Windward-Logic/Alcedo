//! The app's IPC surface, read from the source: every command the page can
//! call goes through [`crate::origin_guarded_commands`], and nothing else
//! reaches Rust over IPC. A new command (Phase 4's sign-in, secrets and
//! account commands) that skipped the guard fails here, not in a review.
//!
//! Tauri sends `plugin:*` commands to the plugin's own handler, never to the
//! app's, so a plugin's commands skip the origin guard: only the capability
//! (pinned by the binary's `config_guard_tests.rs`) stops them. Hence the
//! plugin list is pinned too, and single instance must be registered before
//! any other plugin.
//!
//! The scan reads this library's `src/` and the free app binary's (`../src/`),
//! so the binary cannot add a command, a handler or a plugin unnoticed.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// This file names the patterns it looks for, so it is left out of the scan.
const THIS_FILE: &str = "command_guard_tests.rs";

/// Every `.rs` file of the scan but this one, with its text.
fn sources() -> Vec<(PathBuf, String)> {
    sources_except(THIS_FILE)
}

/// The folders the scans read: this library's sources, then the free app
/// binary's (one folder up: the library sits inside the binary's package).
/// Not `../../src`, which is the web front end.
pub(crate) fn source_roots() -> [PathBuf; 2] {
    let library = Path::new(env!("CARGO_MANIFEST_DIR"));
    [library.join("src"), library.join("../src")]
}

/// Every `.rs` file under the [`source_roots`] but the one named `skip` (a
/// scan names the patterns it looks for), with its text. Also used by
/// `platform/guard_tests.rs`.
pub(crate) fn sources_except(skip: &str) -> Vec<(PathBuf, String)> {
    fn walk(dir: &Path, skip: &str, found: &mut Vec<(PathBuf, String)>) {
        for entry in fs::read_dir(dir).expect("read src") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                walk(&path, skip, found);
            } else if path.extension().is_some_and(|ext| ext == "rs")
                && path.file_name().is_some_and(|name| name != skip)
            {
                let text = fs::read_to_string(&path).expect("read source");
                found.push((path, text));
            }
        }
    }
    let mut found = Vec::new();
    let [library, binary] = source_roots();
    walk(&library, skip, &mut found);
    assert!(found.len() > 5, "the scan found the library's sources");
    let library_files = found.len();
    walk(&binary, skip, &mut found);
    assert!(
        found.len() > library_files,
        "the scan found the binary's main.rs"
    );
    found
}

/// Where `needle` occurs, as (file, text after it).
fn occurrences<'a>(sources: &'a [(PathBuf, String)], needle: &str) -> Vec<(&'a Path, &'a str)> {
    sources
        .iter()
        .flat_map(|(path, text)| {
            text.match_indices(needle)
                .map(move |(at, _)| (path.as_path(), &text[at + needle.len()..]))
        })
        .collect()
}

/// The function names marked `#[tauri::command]`.
fn tauri_commands(sources: &[(PathBuf, String)]) -> BTreeSet<String> {
    occurrences(sources, "#[tauri::command")
        .into_iter()
        .map(|(path, after)| {
            let fn_at = after
                .find("fn ")
                .unwrap_or_else(|| panic!("a function after #[tauri::command] in {path:?}"));
            after[fn_at + 3..]
                .split(|ch: char| !(ch.is_alphanumeric() || ch == '_'))
                .next()
                .expect("a name")
                .to_string()
        })
        .collect()
}

/// The names in the one `generate_handler![...]`, and the file it is in.
fn handler_commands(sources: &[(PathBuf, String)]) -> (PathBuf, BTreeSet<String>) {
    let handlers = occurrences(sources, "generate_handler![");
    assert_eq!(
        handlers.len(),
        1,
        "one command list, the guarded one: {:?}",
        handlers.iter().map(|(path, _)| path).collect::<Vec<_>>()
    );
    let (path, after) = handlers[0];
    let list = &after[..after.find(']').expect("the list ends")];
    let names = list
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(|item| item.rsplit("::").next().expect("a name").to_string())
        .collect();
    (path.to_path_buf(), names)
}

#[test]
fn every_tauri_command_is_in_the_guarded_list() {
    let sources = sources();
    let commands = tauri_commands(&sources);
    let (_, listed) = handler_commands(&sources);
    assert!(!commands.is_empty(), "the scan found the commands");
    assert_eq!(
        commands, listed,
        "each #[tauri::command] is registered in origin_guarded_commands, and only there"
    );
}

#[test]
fn the_command_list_lives_inside_the_origin_guard() {
    let sources = sources();
    let (path, _) = handler_commands(&sources);
    assert!(path.ends_with("src/lib.rs"), "{path:?}");
    let lib = &sources
        .iter()
        .find(|(file, _)| file == &path)
        .expect("lib.rs")
        .1;
    let guard_at = lib.find("fn origin_guarded_commands(").expect("the guard");
    let guard_end = guard_at + lib[guard_at..].find("\n}\n").expect("the guard ends");
    let list_at = lib.find("generate_handler![").expect("the list");
    assert!(
        (guard_at..guard_end).contains(&list_at),
        "generate_handler! is called inside origin_guarded_commands"
    );
}

#[test]
fn the_only_invoke_handler_is_the_origin_guard() {
    // Tauri keeps the last `invoke_handler` given, so a second one would
    // replace the guard for every command.
    let sources = sources();
    let handlers: Vec<&str> = occurrences(&sources, ".invoke_handler(")
        .into_iter()
        .map(|(_, after)| after.split('(').next().expect("an argument").trim())
        .collect();
    assert_eq!(handlers, ["origin_guarded_commands"]);
}

/// Neither plugin brings commands: the opener's are refused by the
/// capability, and single instance has none (2.5.5, read from its source:
/// its `plugin::Builder` sets no invoke handler).
#[test]
fn the_only_plugins_are_single_instance_and_the_opener_and_the_app_makes_none() {
    let sources = sources();
    let mut plugins: Vec<&str> = occurrences(&sources, ".plugin(")
        .into_iter()
        .map(|(_, after)| after.split(')').next().expect("an argument").trim())
        .collect();
    plugins.sort_unstable();
    assert_eq!(
        plugins,
        [
            "tauri_plugin_opener::init(",
            "tauri_plugin_single_instance::Builder::new(",
        ]
    );
    assert!(
        occurrences(&sources, "plugin::Builder").is_empty()
            && occurrences(&sources, "plugin::TauriPlugin").is_empty(),
        "a plugin of the app's own would bring commands the guard never sees"
    );
}

/// A second launch must be found before any other plugin's setup runs (the
/// plugin's own rule), so its registration comes first in the builder.
#[test]
fn single_instance_is_registered_before_the_opener() {
    let sources = sources();
    let (_, startup) = sources
        .iter()
        .find(|(path, _)| path.ends_with("src/startup.rs"))
        .expect("startup.rs");
    let instance = startup
        .find("with_instance_check(tauri::Builder::default()")
        .expect("the builder starts with the instance check");
    let opener = startup
        .find(".plugin(tauri_plugin_opener::init())")
        .expect("the opener");
    assert!(instance < opener);
}
