//! Keeps `desktop/src/bindings/` in step with the Rust contract types.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ts_rs::{Config, TS};

use super::{
    Intent, ListWindow, Patch, RecipientPickerPageDto, RecipientPickerTab, RecipientSuggestionDto,
    SearchSuggestionDto, Snapshot,
};

/// Set to `1` to write the bindings instead of checking them.
const WRITE_VAR: &str = "ALCEDO_EXPORT_BINDINGS";

fn bindings_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../desktop/src/bindings")
}

/// Every contract type reachable from what the commands and events carry.
fn export_into(dir: &Path) {
    let cfg = Config::new().with_out_dir(dir);
    Snapshot::export_all(&cfg).expect("export Snapshot");
    Patch::export_all(&cfg).expect("export Patch");
    Intent::export_all(&cfg).expect("export Intent");
    ListWindow::export_all(&cfg).expect("export ListWindow");
    SearchSuggestionDto::export_all(&cfg).expect("export SearchSuggestionDto");
    RecipientSuggestionDto::export_all(&cfg).expect("export RecipientSuggestionDto");
    RecipientPickerPageDto::export_all(&cfg).expect("export RecipientPickerPageDto");
    RecipientPickerTab::export_all(&cfg).expect("export RecipientPickerTab");
    crate::compose_edits::ComposeEdit::export_all(&cfg).expect("export ComposeEdit");
}

fn read_ts_files(dir: &Path) -> BTreeMap<String, String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return BTreeMap::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "ts"))
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(entry.path()).expect("read binding");
            (name, text)
        })
        .collect()
}

#[test]
fn export_bindings_match_the_files_on_disk() {
    let fresh = tempfile::tempdir().expect("temp dir");
    export_into(fresh.path());
    let expected = read_ts_files(fresh.path());
    let target = bindings_dir();

    if std::env::var(WRITE_VAR).as_deref() == Ok("1") {
        let _ = std::fs::remove_dir_all(&target);
        std::fs::create_dir_all(&target).expect("create bindings dir");
        for (name, text) in &expected {
            std::fs::write(target.join(name), text).expect("write binding");
        }
        return;
    }

    let on_disk = read_ts_files(&target);
    assert!(
        on_disk == expected,
        "desktop/src/bindings is out of date; run \
         `{WRITE_VAR}=1 cargo test -p alcedo-app --features ts export_bindings`"
    );
}
