//! Which back end each seam gets on this run (the plan's decision 3), and the
//! name the single-instance check uses (decision 5). Pure: start-up gathers
//! the facts and passes them in.
//!
//! | Seam | e2e (debug, demo, `ALCEDO_E2E_SANDBOX`) | demo | real run |
//! |---|---|---|---|
//! | tray, notifier, badge | real (talks to the sandbox's fake bus) | real | real |
//! | file opener, save dialog, clipboard | recording fake | real | real |
//! | network | real, or fixed by `ALCEDO_E2E_NETWORK` | real | real |
//! | single instance | `….Demo` | `….Demo` | `email.alcedo.Desktop`, or `….Db<hash>` on another database |
//!
//! `cargo test` builds no back end at all (`guard_tests.rs`). On Windows and
//! macOS the instance name cannot be scoped, so a demo or another-database run
//! gets no instance check there: it must never hand its arguments to the
//! person's real app.

use aws_lc_rs::digest;

/// The desktop app's identifier (`tauri.conf.json`); never GNOME's
/// `email.alcedo.Mail`, nor `dev.alcedo.Mail`, its ID before the rename.
pub const APP_ID: &str = "email.alcedo.Desktop";

/// What kind of run this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunKind {
    /// The person's own mail.
    Real,
    /// Demo data (`ALCEDO_MOCK`), outside the e2e sandbox.
    Demo,
    /// A debug build on demo data inside the e2e sandbox.
    E2e,
}

/// `is_debug_build` and `in_e2e_sandbox` are separate so a release build
/// can never be an e2e run, whatever its environment says.
pub fn run_kind(is_mock: bool, is_debug_build: bool, in_e2e_sandbox: bool) -> RunKind {
    match (is_mock, is_debug_build && in_e2e_sandbox) {
        (false, _) => RunKind::Real,
        (true, true) => RunKind::E2e,
        (true, false) => RunKind::Demo,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Linux,
    Windows,
    Mac,
}

impl Os {
    pub fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::Mac
        } else {
            Self::Linux
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// The system's own.
    Real,
    /// A recording fake: nothing outside the process.
    Recording,
}

/// The back end of every seam, and the single-instance name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choices {
    pub tray: Backend,
    pub notifier: Backend,
    pub badge: Backend,
    pub opener: Backend,
    pub save_dialog: Backend,
    pub clipboard: Backend,
    pub network: Backend,
    /// The name a second launch looks for (on Linux the D-Bus name before
    /// `.SingleInstance`); `None`: no instance check on this run.
    pub instance: Option<String>,
}

/// `other_database` is `ALCEDO_DB` when it is set.
pub fn choose(kind: RunKind, os: Os, other_database: Option<&str>) -> Choices {
    let keeps_to_the_process = match kind {
        RunKind::E2e => Backend::Recording,
        RunKind::Demo | RunKind::Real => Backend::Real,
    };
    Choices {
        tray: Backend::Real,
        notifier: Backend::Real,
        badge: Backend::Real,
        opener: keeps_to_the_process,
        save_dialog: keeps_to_the_process,
        clipboard: keeps_to_the_process,
        network: Backend::Real,
        instance: instance_name(kind, os, other_database),
    }
}

fn instance_name(kind: RunKind, os: Os, other_database: Option<&str>) -> Option<String> {
    let scoped = match (kind, other_database) {
        (RunKind::Demo | RunKind::E2e, _) => format!("{APP_ID}.Demo"),
        (RunKind::Real, Some(path)) => format!("{APP_ID}.Db{}", short_hash(path)),
        (RunKind::Real, None) => return Some(APP_ID.to_owned()),
    };
    // Only Linux's name can be scoped (the plugin's `dbus_id`).
    (os == Os::Linux).then_some(scoped)
}

/// The first 8 hex digits of the path's SHA-256: stable per database, and
/// says nothing of the path.
fn short_hash(path: &str) -> String {
    digest::digest(&digest::SHA256, path.as_bytes()).as_ref()[..4]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_debug_demo_inside_the_sandbox_is_an_e2e_run() {
        assert_eq!(run_kind(true, true, true), RunKind::E2e);
        assert_eq!(
            run_kind(true, false, true),
            RunKind::Demo,
            "a release build"
        );
        assert_eq!(run_kind(true, true, false), RunKind::Demo);
        assert_eq!(run_kind(false, true, true), RunKind::Real, "real mail");
    }

    #[test]
    fn an_e2e_run_never_reaches_a_real_program_or_the_clipboard() {
        let e2e = choose(RunKind::E2e, Os::Linux, None);
        assert_eq!(e2e.opener, Backend::Recording);
        assert_eq!(e2e.save_dialog, Backend::Recording);
        assert_eq!(e2e.clipboard, Backend::Recording);
        // The sandbox's fake bus answers these.
        assert_eq!(
            (e2e.tray, e2e.notifier, e2e.badge, e2e.network),
            (Backend::Real, Backend::Real, Backend::Real, Backend::Real)
        );
    }

    #[test]
    fn a_demo_and_a_real_run_get_the_systems_own() {
        for kind in [RunKind::Demo, RunKind::Real] {
            let choices = choose(kind, Os::Linux, None);
            for backend in [
                choices.tray,
                choices.notifier,
                choices.badge,
                choices.opener,
                choices.save_dialog,
                choices.clipboard,
                choices.network,
            ] {
                assert_eq!(backend, Backend::Real, "{kind:?}");
            }
        }
    }

    #[test]
    fn a_demo_never_shares_its_instance_name_with_a_real_run() {
        let real = choose(RunKind::Real, Os::Linux, None).instance;
        assert_eq!(real.as_deref(), Some("email.alcedo.Desktop"));
        for kind in [RunKind::Demo, RunKind::E2e] {
            let demo = choose(kind, Os::Linux, None).instance;
            assert_eq!(demo.as_deref(), Some("email.alcedo.Desktop.Demo"));
        }
        let demo_on_a_db = choose(RunKind::Demo, Os::Linux, Some("/tmp/a.db")).instance;
        assert_eq!(demo_on_a_db.as_deref(), Some("email.alcedo.Desktop.Demo"));
    }

    #[test]
    fn another_database_gets_its_own_instance_name() {
        let name = |path| {
            choose(RunKind::Real, Os::Linux, Some(path))
                .instance
                .unwrap()
        };
        let first = name("/home/a/alcedo.db");
        assert!(first.starts_with("email.alcedo.Desktop.Db"), "{first}");
        let hash = first.trim_start_matches("email.alcedo.Desktop.Db");
        assert_eq!(hash.len(), 8);
        assert!(hash.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_eq!(name("/home/a/alcedo.db"), first, "stable");
        assert_ne!(name("/home/a/other.db"), first);
        assert!(!first.contains("alcedo.db"), "the path is not in the name");
    }

    #[test]
    fn windows_and_macos_check_only_the_real_default_run() {
        for os in [Os::Windows, Os::Mac] {
            assert_eq!(
                choose(RunKind::Real, os, None).instance.as_deref(),
                Some("email.alcedo.Desktop")
            );
            assert_eq!(choose(RunKind::Real, os, Some("/tmp/a.db")).instance, None);
            assert_eq!(choose(RunKind::Demo, os, None).instance, None);
            assert_eq!(choose(RunKind::E2e, os, None).instance, None);
        }
    }

    #[test]
    fn nothing_is_named_like_the_gnome_app() {
        for kind in [RunKind::Real, RunKind::Demo, RunKind::E2e] {
            for db in [None, Some("/tmp/a.db")] {
                let instance = choose(kind, Os::Linux, db).instance.unwrap();
                for gnome in ["email.alcedo.Mail", "dev.alcedo.Mail"] {
                    assert!(!instance.starts_with(gnome), "{instance}");
                }
            }
        }
    }
}
