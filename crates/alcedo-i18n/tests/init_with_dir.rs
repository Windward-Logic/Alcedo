#![cfg(target_os = "linux")]

//! `init_with_dir` on Linux, where glibc chooses the language. Each case runs
//! in a child process (this test binary again, running only
//! [`child_reports_the_language`]) with its own environment, because
//! `setlocale` and gettext's choice are process-wide and glibc caches them.
//! No test here sets a variable in its own process, and the system locale is
//! never changed: only installed English locales are applied.

use std::path::Path;
use std::process::Command;

/// Set only for the child: the catalogue folder to pass to `init_with_dir`.
const CHILD_DIR: &str = "ALCEDO_I18N_TEST_CHILD_DIR";
const DOMAIN: &str = "alcedo";

/// Not a check of its own: the parent runs it in a child process with
/// [`CHILD_DIR`] set, and reads what it prints.
#[test]
fn child_reports_the_language() {
    let Some(dir) = std::env::var_os(CHILD_DIR) else {
        return;
    };
    let answer = alcedo_i18n::init_with_dir(DOMAIN, Path::new(&dir), &[]);
    let language = match &answer {
        Ok(Some(language)) => language.as_str(),
        Ok(None) | Err(_) => "none",
    };
    // libtest prints the test's name on the line output starts on.
    println!();
    println!("language={language}");
    if let Err(err) = &answer {
        println!("error={err}");
    }
    println!("inbox={}", alcedo_i18n::translate(DOMAIN, "Inbox"));
}

/// Run the child with only `vars` for the locale, and return
/// `(language, inbox)` as it printed them.
fn run_child(dir: &Path, vars: &[(&str, &str)]) -> (String, String) {
    let mut command = Command::new(std::env::current_exe().expect("test binary"));
    command.args(["--exact", "child_reports_the_language", "--nocapture"]);
    command.args(["--test-threads", "1"]);
    for (name, _) in std::env::vars_os() {
        let name = name.to_string_lossy();
        if name.starts_with("LC_") || matches!(&*name, "LANG" | "LANGUAGE" | "ALCEDO_LOCALEDIR") {
            command.env_remove(&*name);
        }
    }
    command.env(CHILD_DIR, dir).envs(vars.iter().copied());
    let output = command.output().expect("child runs");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "child failed: {stdout}");
    let field = |name: &str| {
        stdout
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .unwrap_or_else(|| panic!("no {name} in: {stdout}"))
            .to_string()
    };
    (field("language="), field("inbox="))
}

fn compile_catalogues(out: &Path) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let status = Command::new("python3")
        .args(["-I", "scripts/i18n.py", "compile"])
        .arg(out)
        .current_dir(&root)
        .status()
        .expect("python3 runs");
    assert!(status.success(), "catalogue compile failed");
}

/// A case's name, catalogue folder, locale variables and expected
/// `(language, translation of "Inbox")`.
type Case<'a> = (
    &'a str,
    &'a Path,
    &'a [(&'a str, &'a str)],
    (&'a str, &'a str),
);

#[test]
fn glibc_chooses_and_the_loaded_catalogue_names_the_language() {
    let catalogues = tempfile::tempdir().expect("temp dir");
    compile_catalogues(catalogues.path());
    let empty = tempfile::tempdir().expect("temp dir");
    let cases: &[Case] = &[
        (
            "LANGUAGE in an English locale",
            catalogues.path(),
            &[("LANG", "en_US.UTF-8"), ("LANGUAGE", "de")],
            ("de", "Posteingang"),
        ),
        (
            "LANGUAGE list, first without a catalogue",
            catalogues.path(),
            &[("LANG", "en_US.UTF-8"), ("LANGUAGE", "pt:fr")],
            ("fr", "Boîte de réception"),
        ),
        (
            "glibc ignores LANGUAGE in C.UTF-8",
            catalogues.path(),
            &[("LANG", "C.UTF-8"), ("LANGUAGE", "de")],
            ("none", "Inbox"),
        ),
        (
            "no catalogue in the folder",
            empty.path(),
            &[("LANG", "en_US.UTF-8"), ("LANGUAGE", "de")],
            ("none", "Inbox"),
        ),
    ];
    for (name, dir, vars, (language, inbox)) in cases {
        let (got_language, got_inbox) = run_child(dir, vars);
        assert_eq!(
            (got_language.as_str(), got_inbox.as_str()),
            (*language, *inbox),
            "{name}"
        );
    }
}

/// Whether this machine has generated a German locale. The plan's machine
/// has not, and the case that needs one not to exist says so.
fn german_locale_installed() -> bool {
    let output = Command::new("locale")
        .arg("-a")
        .output()
        .expect("locale runs");
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .any(|name| name.starts_with("de_DE"))
}

#[test]
fn an_ungenerated_german_locale_gives_english() {
    if german_locale_installed() {
        eprintln!("skipped: de_DE is installed here, so glibc would apply it");
        return;
    }
    let catalogues = tempfile::tempdir().expect("temp dir");
    compile_catalogues(catalogues.path());
    // setlocale fails, the process stays in "C", and glibc ignores the rest.
    let answer = run_child(catalogues.path(), &[("LANG", "de_DE.UTF-8")]);
    assert_eq!(answer, ("none".to_string(), "Inbox".to_string()));
    for vars in [
        &[("LANG", "de_DE.UTF-8"), ("LANGUAGE", "de")][..],
        &[("LANG", "en_US.UTF-8"), ("LC_MESSAGES", "de_DE.UTF-8")],
    ] {
        let answer = run_child(catalogues.path(), vars);
        assert_eq!(
            answer,
            ("none".to_string(), "Inbox".to_string()),
            "{vars:?}"
        );
    }
}
