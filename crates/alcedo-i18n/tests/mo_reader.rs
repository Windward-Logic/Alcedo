//! Reads the shipped catalogues, compiled by `scripts/i18n.py`, with the
//! `.mo` reader Windows and macOS use, so the reader is checked against the
//! real writer and not only against the test writer in `src/test_mo.rs`.
//! Nothing here changes the locale or the environment.

use std::path::{Path, PathBuf};
use std::process::Command;

use alcedo_i18n::parse_mo;

/// Windows installs Python as `python`.
const PYTHON: &str = if cfg!(windows) { "python" } else { "python3" };

fn compile_catalogues(out: &Path) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let status = Command::new(PYTHON)
        .args(["-I", "scripts/i18n.py", "compile"])
        .arg(out)
        .current_dir(&root)
        .status()
        .expect("python runs");
    assert!(status.success(), "catalogue compile failed");
}

fn catalogue_path(dir: &Path, language: &str) -> PathBuf {
    dir.join(language).join("LC_MESSAGES").join("alcedo.mo")
}

#[test]
fn every_shipped_catalogue_parses_with_its_language() {
    let out = tempfile::tempdir().expect("temp dir");
    compile_catalogues(out.path());
    for language in ["de", "es", "fr", "it"] {
        let bytes = std::fs::read(catalogue_path(out.path(), language)).expect("compiled");
        let catalogue = parse_mo(&bytes).expect("parses");
        assert_eq!(catalogue.language(), Some(language));
        assert!(catalogue.len() > 1_000, "{language}: {}", catalogue.len());
        assert!(catalogue.translate("Inbox").is_some(), "{language}");
    }
}

#[test]
fn french_entries_read_as_glibc_reads_them() {
    let out = tempfile::tempdir().expect("temp dir");
    compile_catalogues(out.path());
    let bytes = std::fs::read(catalogue_path(out.path(), "fr")).expect("compiled");
    let french = parse_mo(&bytes).expect("parses");
    assert_eq!(french.translate("Inbox"), Some("Boîte de réception"));
    assert_eq!(
        french.translate("strftime pattern: short month, day\u{4}%b %-d"),
        Some("%-d %b")
    );
    // French uses the singular for zero.
    assert_eq!(
        french.translate_plural("Message archived", 0),
        Some("Message archivé")
    );
    assert_eq!(
        french.translate_plural("Message archived", 2),
        Some("{n} messages archivés")
    );
}

/// Only the systems without glibc load catalogues through this reader; on
/// Linux `tests/init_with_dir.rs` covers `init_with_dir`.
#[cfg(not(target_os = "linux"))]
#[test]
fn init_with_dir_loads_the_preferred_shipped_catalogue() {
    let out = tempfile::tempdir().expect("temp dir");
    compile_catalogues(out.path());
    let preferred = vec!["ja-JP".to_string(), "de-AT".to_string()];
    let language = alcedo_i18n::init_with_dir("alcedo", out.path(), &preferred);
    assert_eq!(language.expect("init").as_deref(), Some("de"));
    assert_eq!(alcedo_i18n::translate("alcedo", "Inbox"), "Posteingang");
}
