//! The e2e run's own back ends for the seams that must never reach a real
//! program (the plan's decisions 3 and 7): the file opener and the
//! clipboard append to the logs `e2e/run-e2e.sh` names, the save dialog
//! answers with its folder, and the network state can be fixed. Each switch
//! lives under the run's throwaway `WORK` folder.
//!
//! **Who reads the switches.** [`E2eSwitches::for_run`] reads them once at
//! start, and only for an e2e run (a debug build on demo data inside the
//! sandbox, [`RunKind::E2e`]); a release build holds none of their names
//! (`e2e/check-release.sh` proves that). A switch that is not set leaves the
//! seam to the in-memory recording fake.

use std::ffi::{OsStr, OsString};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use alcedo_app::state::desktop::network::NetworkLevel;

use super::choose::RunKind;
use super::{Clipboard, FileOpener, NetworkMonitor, PathChosen, SaveDialog};

/// The switches of one e2e run; all empty on any other run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct E2eSwitches {
    /// `E2E_OPENED_LOG`: each opened file's path, one per line (the
    /// `xdg-open` stubs write their arguments to the same file).
    opened_log: Option<PathBuf>,
    /// `ALCEDO_E2E_CLIPBOARD_LOG`: each copied text as one JSON string a line.
    clipboard_log: Option<PathBuf>,
    /// `ALCEDO_E2E_SAVE_DIR`: where every save dialog answers.
    save_dir: Option<PathBuf>,
    /// `ALCEDO_E2E_NETWORK`: the network state the run sees, instead of the
    /// host's (`online`, `limited`, `portal`, `local` or `offline`).
    network: Option<NetworkLevel>,
}

impl E2eSwitches {
    /// The switches for a run of `kind`; `lookup` reads one variable (the
    /// environment, at start).
    pub fn for_run(kind: RunKind, lookup: impl Fn(&str) -> Option<OsString>) -> Self {
        if kind != RunKind::E2e {
            return Self::default();
        }
        Self::read(lookup)
    }

    #[cfg(debug_assertions)]
    fn read(lookup: impl Fn(&str) -> Option<OsString>) -> Self {
        let path = |name: &str| {
            lookup(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        let network = lookup("ALCEDO_E2E_NETWORK").and_then(|value| {
            let level = value.to_str().and_then(network_level);
            if level.is_none() {
                tracing::warn!("ALCEDO_E2E_NETWORK is not a network state; the host's is used");
            }
            level
        });
        Self {
            opened_log: path("E2E_OPENED_LOG"),
            clipboard_log: path("ALCEDO_E2E_CLIPBOARD_LOG"),
            save_dir: path("ALCEDO_E2E_SAVE_DIR"),
            network,
        }
    }

    /// A release build is never an e2e run (`choose::run_kind`).
    #[cfg(not(debug_assertions))]
    fn read(_lookup: impl Fn(&str) -> Option<OsString>) -> Self {
        Self::default()
    }

    pub fn opener(&self) -> Option<Box<dyn FileOpener>> {
        let log = self.opened_log.clone()?;
        Some(Box::new(E2eOpener { log }))
    }

    pub fn clipboard(&self) -> Option<Box<dyn Clipboard>> {
        let log = self.clipboard_log.clone()?;
        Some(Box::new(E2eClipboard { log }))
    }

    pub fn save_dialog(&self) -> Option<Box<dyn SaveDialog>> {
        let folder = self.save_dir.clone()?;
        Some(Box::new(E2eSaveDialog { folder }))
    }

    pub fn network(&self) -> Option<Box<dyn NetworkMonitor>> {
        Some(Box::new(E2eNetwork(self.network?)))
    }
}

/// GNOME's five states by the words the switch takes.
#[cfg_attr(
    not(debug_assertions),
    allow(dead_code, reason = "only a debug build reads the switch")
)]
fn network_level(word: &str) -> Option<NetworkLevel> {
    Some(match word {
        "online" => NetworkLevel::Online,
        "limited" => NetworkLevel::Limited,
        "portal" => NetworkLevel::Portal,
        "local" => NetworkLevel::Local,
        "offline" => NetworkLevel::Offline,
        _ => return None,
    })
}

/// Where the save dialog answers for `suggested_name`: always inside
/// `folder`, whatever the name holds (it can come from a mail).
fn save_answer(folder: &Path, suggested_name: &str) -> PathBuf {
    let name = Path::new(suggested_name)
        .file_name()
        .unwrap_or(OsStr::new("attachment"));
    folder.join(name)
}

/// One line at the end of `log`. A failed write is said once per call; the
/// check that reads the log then fails on its own.
fn append_line(log: &Path, line: &str) {
    let written = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .and_then(|mut file| writeln!(file, "{line}"));
    if let Err(err) = written {
        tracing::warn!(%err, "an e2e log could not be written");
    }
}

struct E2eOpener {
    log: PathBuf,
}

impl FileOpener for E2eOpener {
    fn open(&mut self, path: &Path) {
        append_line(&self.log, &path.to_string_lossy());
    }
}

struct E2eClipboard {
    log: PathBuf,
}

impl Clipboard for E2eClipboard {
    fn copy_text(&mut self, text: &str) {
        // A JSON string keeps a copied line break inside its own line.
        let line = serde_json::Value::from(text).to_string();
        append_line(&self.log, &line);
    }
}

struct E2eSaveDialog {
    folder: PathBuf,
}

impl SaveDialog for E2eSaveDialog {
    fn choose_file(&mut self, suggested_name: &str, done: PathChosen) {
        done(Some(save_answer(&self.folder, suggested_name)));
    }

    fn choose_folder(&mut self, done: PathChosen) {
        done(Some(self.folder.clone()));
    }
}

#[allow(dead_code, reason = "the network area reads it at start (6.8)")]
struct E2eNetwork(NetworkLevel);

impl NetworkMonitor for E2eNetwork {
    fn current(&self) -> Option<NetworkLevel> {
        Some(self.0)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use super::*;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let map: HashMap<String, OsString> = pairs
            .iter()
            .map(|(name, value)| (name.to_string(), OsString::from(value)))
            .collect();
        move |name| map.get(name).cloned()
    }

    fn every_switch(dir: &Path) -> Vec<(String, String)> {
        [
            ("E2E_OPENED_LOG", "opened.log"),
            ("ALCEDO_E2E_CLIPBOARD_LOG", "clipboard.log"),
            ("ALCEDO_E2E_SAVE_DIR", "saved"),
        ]
        .iter()
        .map(|(name, file)| {
            (
                name.to_string(),
                dir.join(file).to_string_lossy().into_owned(),
            )
        })
        .chain([("ALCEDO_E2E_NETWORK".to_string(), "offline".to_string())])
        .collect()
    }

    fn switches_in(kind: RunKind, dir: &Path) -> E2eSwitches {
        let pairs = every_switch(dir);
        let pairs: Vec<(&str, &str)> = pairs
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        E2eSwitches::for_run(kind, env(&pairs))
    }

    /// What `done` was told.
    fn answer(ask: impl FnOnce(PathChosen)) -> Option<PathBuf> {
        let told = Arc::new(Mutex::new(None));
        let sink = told.clone();
        ask(Box::new(move |path| *sink.lock().unwrap() = Some(path)));
        told.lock().unwrap().take().expect("answered at once")
    }

    #[test]
    fn only_an_e2e_run_reads_the_switches() {
        let dir = tempfile::tempdir().unwrap();
        for kind in [RunKind::Real, RunKind::Demo] {
            let switches = switches_in(kind, dir.path());
            assert_eq!(switches, E2eSwitches::default(), "{kind:?}");
            assert!(switches.opener().is_none());
            assert!(switches.clipboard().is_none());
            assert!(switches.save_dialog().is_none());
            assert!(switches.network().is_none());
        }
        let e2e = switches_in(RunKind::E2e, dir.path());
        assert!(e2e.opener().is_some());
        assert!(e2e.clipboard().is_some());
        assert!(e2e.save_dialog().is_some());
        assert_eq!(
            e2e.network().unwrap().current(),
            Some(NetworkLevel::Offline)
        );
    }

    #[test]
    fn an_unset_or_empty_switch_leaves_the_seam_to_the_recording_fake() {
        let e2e = E2eSwitches::for_run(RunKind::E2e, env(&[("E2E_OPENED_LOG", "")]));
        assert!(e2e.opener().is_none());
        assert!(e2e.clipboard().is_none());
        assert!(e2e.network().is_none());
    }

    #[test]
    fn opened_files_go_to_the_log_one_path_a_line() {
        let dir = tempfile::tempdir().unwrap();
        let mut opener = switches_in(RunKind::E2e, dir.path()).opener().unwrap();
        opener.open(Path::new("/run/a/one.pdf"));
        opener.open(Path::new("/run/a/two.png"));
        let log = std::fs::read_to_string(dir.path().join("opened.log")).unwrap();
        assert_eq!(log, "/run/a/one.pdf\n/run/a/two.png\n");
    }

    #[test]
    fn copied_text_goes_to_the_log_one_json_string_a_line() {
        let dir = tempfile::tempdir().unwrap();
        let mut clipboard = switches_in(RunKind::E2e, dir.path()).clipboard().unwrap();
        clipboard.copy_text("482913");
        clipboard.copy_text("two\nlines \"quoted\"");
        let log = std::fs::read_to_string(dir.path().join("clipboard.log")).unwrap();
        let lines: Vec<String> = log
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines, ["482913", "two\nlines \"quoted\""]);
    }

    #[test]
    fn the_save_dialog_answers_inside_its_folder_whatever_the_name() {
        let dir = tempfile::tempdir().unwrap();
        let saved = dir.path().join("saved");
        let mut dialog = switches_in(RunKind::E2e, dir.path()).save_dialog().unwrap();
        for (name, expected) in [
            ("report.pdf", "report.pdf"),
            ("../../etc/passwd", "passwd"),
            ("/abs/path/x.txt", "x.txt"),
            ("..", "attachment"),
            ("", "attachment"),
        ] {
            let chosen = answer(|done| dialog.choose_file(name, done));
            assert_eq!(chosen, Some(saved.join(expected)), "{name:?}");
        }
        assert_eq!(answer(|done| dialog.choose_folder(done)), Some(saved));
    }

    #[test]
    fn the_network_switch_takes_gnomes_five_states_and_nothing_else() {
        for (word, level) in [
            ("online", NetworkLevel::Online),
            ("limited", NetworkLevel::Limited),
            ("portal", NetworkLevel::Portal),
            ("local", NetworkLevel::Local),
            ("offline", NetworkLevel::Offline),
        ] {
            assert_eq!(network_level(word), Some(level));
        }
        for word in ["Offline", "down", ""] {
            assert_eq!(network_level(word), None, "{word:?}");
        }
        let unknown = E2eSwitches::for_run(RunKind::E2e, env(&[("ALCEDO_E2E_NETWORK", "down")]));
        assert!(unknown.network().is_none(), "the host's state, not a guess");
    }
}
