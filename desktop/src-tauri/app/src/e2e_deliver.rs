//! Test-only new mail for the demo: when a run on mock data names a folder in
//! `ALCEDO_E2E_DELIVER`, each file a check puts there makes the demo engine
//! deliver one new Inbox mail (`alcedo_app::mock_engine::MockDelivery`). The
//! file's name says which, after an optional order prefix up to the last
//! `-`: `1-contact`, `2-code`, `3-blocked`, `4-stranger`. Files are taken in
//! name order and deleted once taken, which tells the check its file was read.
//! `e2e/run-e2e.sh` names the folder.
//!
//! The module is compiled into debug builds only (`lib.rs`), so a release
//! binary has neither the switch nor the hook. `e2e/check-release.sh` proves
//! that.

use std::path::{Path, PathBuf};
use std::time::Duration;

use alcedo_app::mock_engine::MockDelivery;

/// Set by `e2e/run-e2e.sh`, nowhere else.
const DELIVER_ENV: &str = "ALCEDO_E2E_DELIVER";

/// How often the folder is looked at; a check waits on the app's answer, so
/// this only sets how soon the mail comes.
const LOOK_EVERY: Duration = Duration::from_millis(100);

/// The deliveries the check asks for, or `None` when this run is not that
/// check. A thread of its own watches the folder (reading a folder blocks,
/// so not on the async runtime) and ends when the engine is gone.
pub fn deliveries() -> Option<flume::Receiver<MockDelivery>> {
    let folder = watched_folder(|name| std::env::var_os(name))?;
    let (asked, deliveries) = flume::unbounded();
    let watching = std::thread::Builder::new()
        .name("e2e-deliver".into())
        .spawn(move || {
            loop {
                for delivery in take_deliveries(&folder) {
                    if asked.send(delivery).is_err() {
                        return;
                    }
                }
                if asked.is_disconnected() {
                    return;
                }
                std::thread::sleep(LOOK_EVERY);
            }
        });
    if let Err(err) = watching {
        tracing::warn!(%err, "the e2e delivery folder is not watched");
        return None;
    }
    Some(deliveries)
}

/// The folder to watch, or `None` when the hook is off. `env` reads one
/// variable, so a test never touches the real environment.
fn watched_folder(env: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    // Never on the real mail store: the switch works on mock data only.
    env("ALCEDO_MOCK")?;
    // The hook deletes the files in the folder it names, so it also needs the
    // e2e sandbox, as every other Phase 6 e2e seam does.
    env("ALCEDO_E2E_SANDBOX")?;
    env(DELIVER_ENV).map(PathBuf::from)
}

/// The deliveries the files in `folder` ask for, in name order; each file
/// is deleted. A file whose name is no delivery is deleted too (and said),
/// so it is not read again; a file that cannot be deleted is skipped, so it
/// never delivers twice. Hidden files and folders are left alone.
fn take_deliveries(folder: &Path) -> Vec<MockDelivery> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && !is_hidden(path))
        .collect();
    files.sort();
    let mut taken = Vec::new();
    for file in files {
        if let Err(err) = std::fs::remove_file(&file) {
            tracing::warn!(%err, "an e2e delivery file could not be taken");
            continue;
        }
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        match delivery_named(&name) {
            Some(delivery) => taken.push(delivery),
            None => {
                tracing::warn!(file = %name, "not an e2e delivery (contact, code, blocked, stranger)")
            }
        }
    }
    taken
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with('.'))
}

/// `contact`, `2-code`, `a-b-blocked`: the word after the last `-`.
fn delivery_named(name: &str) -> Option<MockDelivery> {
    let word = name.rsplit_once('-').map_or(name, |(_, word)| word);
    word.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_name_names_its_delivery_after_an_order_prefix() {
        assert_eq!(delivery_named("contact"), Some(MockDelivery::Contact));
        assert_eq!(
            delivery_named("2-code"),
            Some(MockDelivery::VerificationCode)
        );
        assert_eq!(
            delivery_named("10-x-blocked"),
            Some(MockDelivery::BlockedSender)
        );
        assert_eq!(delivery_named("contact-1"), None);
        assert_eq!(delivery_named("2-"), None);
    }

    #[test]
    fn files_are_taken_in_name_order_and_deleted() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["2-code", "1-contact", "3-blocked", "4-nonsense", ".hidden"] {
            std::fs::write(dir.path().join(name), "").unwrap();
        }
        std::fs::create_dir(dir.path().join("5-contact")).unwrap();

        let taken = take_deliveries(dir.path());

        assert_eq!(
            taken,
            [
                MockDelivery::Contact,
                MockDelivery::VerificationCode,
                MockDelivery::BlockedSender
            ]
        );
        let mut left: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, [".hidden", "5-contact"]);
        assert!(take_deliveries(dir.path()).is_empty(), "each file once");
    }

    /// Only reads the answer for the names given; it never touches a folder.
    fn env_with<'a>(set: &'a [&str]) -> impl Fn(&str) -> Option<std::ffi::OsString> + 'a {
        move |name| {
            set.contains(&name)
                .then(|| "/nonexistent/alcedo-e2e".into())
        }
    }

    #[test]
    fn the_hook_is_off_without_the_sandbox_or_without_mock_data() {
        let on = ["ALCEDO_MOCK", "ALCEDO_E2E_SANDBOX", DELIVER_ENV];
        assert!(watched_folder(env_with(&on)).is_some());
        assert!(watched_folder(env_with(&["ALCEDO_MOCK", DELIVER_ENV])).is_none());
        assert!(watched_folder(env_with(&["ALCEDO_E2E_SANDBOX", DELIVER_ENV])).is_none());
        assert!(watched_folder(env_with(&["ALCEDO_MOCK", "ALCEDO_E2E_SANDBOX"])).is_none());
    }

    #[test]
    fn a_missing_folder_delivers_nothing() {
        assert!(take_deliveries(Path::new("/nonexistent/alcedo-e2e")).is_empty());
    }
}
