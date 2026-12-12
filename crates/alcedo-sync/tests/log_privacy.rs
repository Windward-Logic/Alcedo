//! Folder names are private, like addresses: the engine logs a folder by its
//! id at info, warn and error, and its name at debug at most. These tests
//! read the engine's own source, so a line no test can reach (most need a
//! live IMAP server) is still checked.

use std::path::{Path, PathBuf};

/// The levels a release build writes to the journal.
const LOUD: [&str; 3] = ["info!(", "warn!(", "error!("];

/// Whether a field or argument of a log line names a folder by its name.
fn names_a_folder(identifier: &str) -> bool {
    identifier.ends_with("imap_name")
        || identifier.contains("mailbox")
        || identifier == "source_name"
        || identifier == "folder_display_name"
}

/// The text between a macro's opening and closing parenthesis, from `start`
/// (just after the opening one). A string literal is emptied, but the names
/// it captures (`{folder}`) are kept after it.
fn arguments(source: &str, start: usize) -> String {
    let mut depth = 1;
    let mut out = String::new();
    let mut chars = source[start..].chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                out.push_str("\"\"");
                let mut captured: Option<String> = None;
                while let Some(inner) = chars.next() {
                    match inner {
                        '\\' => {
                            chars.next();
                        }
                        '"' => break,
                        '{' => captured = Some(String::new()),
                        '}' | ':' => {
                            if let Some(name) = captured.take() {
                                out.push(' ');
                                out.push_str(&name);
                            }
                        }
                        _ => {
                            if let Some(name) = captured.as_mut() {
                                name.push(inner);
                            }
                        }
                    }
                }
            }
            '(' => {
                depth += 1;
                out.push(c);
            }
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return out;
                }
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// Every info, warn or error line in `source` that logs a folder name, as
/// `line: arguments`.
fn loud_folder_names(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    for level in LOUD {
        let mut from = 0;
        while let Some(at) = source[from..].find(level) {
            let begin = from + at;
            let start = begin + level.len();
            from = start;
            let before = source[..begin].chars().next_back();
            if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let args = arguments(source, start);
            let named = args
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .any(names_a_folder);
            if named {
                let line = source[..start].lines().count();
                let args = args.split_whitespace().collect::<Vec<_>>().join(" ");
                found.push(format!("{line}: {level}{args})"));
            }
        }
    }
    found
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read source dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn no_folder_name_is_logged_at_info_warn_or_error() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for source in ["alcedo-sync/src", "alcedo-imap/src"] {
        rust_files(&crates.join(source), &mut files);
    }
    let mut found = Vec::new();
    for file in files {
        let source = std::fs::read_to_string(&file).expect("read source");
        for hit in loud_folder_names(&source) {
            found.push(format!("{}:{hit}", file.display()));
        }
    }
    assert!(
        found.is_empty(),
        "folder names at info/warn/error:\n{}",
        found.join("\n")
    );
}

#[test]
fn the_check_finds_a_folder_name_and_passes_an_id() {
    let named = "warn!(error = %err, folder = %sent.imap_name, \"failed (mailbox)\");\n\
                 info!(\"syncing {imap_name:?}\");";
    let by_id =
        "warn!(error = %err, folder = sent.id.0, \"skipping mailbox\");\ndebug!(mailbox, \"x\");";
    assert_eq!(
        loud_folder_names(named).len(),
        2,
        "{:?}",
        loud_folder_names(named)
    );
    assert!(
        loud_folder_names(by_id).is_empty(),
        "{:?}",
        loud_folder_names(by_id)
    );
}
