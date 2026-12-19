//! The start-up order (decision 5): a launch handed over to the running app
//! stops before the store opens and before the wipe; a store that cannot open
//! ends start-up before any window.

use super::*;

/// Records the steps run; answers as told.
struct Steps {
    instance: InstanceAnswer,
    engine_fails: bool,
    ran: Vec<&'static str>,
}

impl Steps {
    fn answering(instance: InstanceAnswer) -> Self {
        Self {
            instance,
            engine_fails: false,
            ran: Vec::new(),
        }
    }
}

impl StartSteps for Steps {
    fn check_instance(&mut self) -> InstanceAnswer {
        self.ran.push("instance");
        self.instance
    }
    fn install_secret_store(&mut self) {
        self.ran.push("secret store");
    }
    fn set_up_sign_in(&mut self) {
        self.ran.push("sign-in");
    }
    fn start_engine(&mut self) -> Result<(), StartError> {
        self.ran.push("engine");
        if self.engine_fails {
            return Err(StartError::AlreadyRunning);
        }
        Ok(())
    }
    fn wipe_opened_attachments(&mut self) {
        self.ran.push("wipe");
    }
    fn open_main_window(&mut self) -> tauri::Result<()> {
        self.ran.push("window");
        Ok(())
    }
}

#[test]
fn a_launch_handed_over_opens_no_store_and_wipes_nothing() {
    let mut steps = Steps::answering(InstanceAnswer::Forwarded);
    assert!(matches!(run_steps(&mut steps), Ok(Started::Forwarded)));
    assert_eq!(steps.ran, ["instance"]);
}

#[test]
fn the_first_run_starts_in_order_secrets_before_the_engine() {
    let mut steps = Steps::answering(InstanceAnswer::First);
    assert!(matches!(run_steps(&mut steps), Ok(Started::Running)));
    assert_eq!(
        steps.ran,
        [
            "instance",
            "secret store",
            "sign-in",
            "engine",
            "wipe",
            "window"
        ]
    );
}

#[test]
fn a_store_that_cannot_open_ends_start_up_before_the_wipe_and_the_window() {
    let mut steps = Steps {
        engine_fails: true,
        ..Steps::answering(InstanceAnswer::First)
    };
    assert!(matches!(
        run_steps(&mut steps),
        Err(StartFailure::Engine(StartError::AlreadyRunning))
    ));
    assert_eq!(steps.ran, ["instance", "secret store", "sign-in", "engine"]);
}

/// Each run checks the name `choose` gave it: a demo or e2e run never finds
/// (and hands its launch to) the person's own app, nor GNOME's.
#[test]
fn every_run_checks_its_own_instance_name() {
    let name = |kind, db| {
        let choices = choose::choose(kind, Os::Linux, db);
        instance_check(&choices).map(str::to_owned)
    };
    assert_eq!(
        name(choose::RunKind::Real, None).as_deref(),
        Some("email.alcedo.Desktop")
    );
    for kind in [choose::RunKind::Demo, choose::RunKind::E2e] {
        assert_eq!(
            name(kind, None).as_deref(),
            Some("email.alcedo.Desktop.Demo")
        );
    }
    let other = name(choose::RunKind::Real, Some("/tmp/other.db")).unwrap();
    assert!(other.starts_with("email.alcedo.Desktop.Db"), "{other}");
    let off_linux = choose::choose(choose::RunKind::Demo, Os::Mac, None);
    assert_eq!(instance_check(&off_linux), None);
}

/// Steps on a real store: the engine step opens the database at `path`, as
/// `ALCEDO_DB` points a real run at it, and holds it as the engine does.
struct OnAStore {
    answer: InstanceAnswer,
    path: PathBuf,
    store: Option<alcedo_store::StoreHandle>,
    ran: Vec<&'static str>,
}

impl OnAStore {
    fn new(answer: InstanceAnswer, path: PathBuf) -> Self {
        Self {
            answer,
            path,
            store: None,
            ran: Vec::new(),
        }
    }
}

impl StartSteps for OnAStore {
    fn check_instance(&mut self) -> InstanceAnswer {
        self.answer
    }
    fn install_secret_store(&mut self) {}
    fn set_up_sign_in(&mut self) {}
    fn start_engine(&mut self) -> Result<(), StartError> {
        self.ran.push("engine");
        let store =
            alcedo_store::StoreHandle::try_open_path(&self.path).map_err(|err| match err {
                alcedo_store::StoreError::AlreadyOpen { .. } => StartError::AlreadyRunning,
                other => StartError::StoreFailed(other),
            })?;
        self.store = Some(store);
        Ok(())
    }
    fn wipe_opened_attachments(&mut self) {
        self.ran.push("wipe");
    }
    fn open_main_window(&mut self) -> tauri::Result<()> {
        Ok(())
    }
}

#[test]
fn second_launch_never_opens_the_store() {
    let folder = tempfile::tempdir().unwrap();
    let database = folder.path().join("mail.db");

    // The first run holds the store, as the running app does.
    let mut first = OnAStore::new(InstanceAnswer::First, database.clone());
    assert!(matches!(run_steps(&mut first), Ok(Started::Running)));
    assert!(database.exists());
    let made = std::fs::metadata(&database).unwrap().modified().unwrap();

    // A second start on the same database, handed over: it never meets the
    // store's lock (no "Alcedo is already running"), opens nothing, wipes
    // nothing.
    let mut second = OnAStore::new(InstanceAnswer::Forwarded, database.clone());
    assert!(matches!(run_steps(&mut second), Ok(Started::Forwarded)));
    assert!(second.ran.is_empty(), "{:?}", second.ran);
    assert!(second.store.is_none());
    assert_eq!(
        std::fs::metadata(&database).unwrap().modified().unwrap(),
        made
    );

    // Had it gone on, it would have met the lock.
    let mut not_handed_over = OnAStore::new(InstanceAnswer::First, database);
    assert!(matches!(
        run_steps(&mut not_handed_over),
        Err(StartFailure::Engine(StartError::AlreadyRunning))
    ));
    drop(first);
}

#[test]
fn a_second_launch_on_a_fresh_database_leaves_no_file() {
    let folder = tempfile::tempdir().unwrap();
    let database = folder.path().join("nested").join("mail.db");
    let mut second = OnAStore::new(InstanceAnswer::Forwarded, database.clone());
    assert!(matches!(run_steps(&mut second), Ok(Started::Forwarded)));
    assert!(!database.exists());
    assert!(!database.parent().unwrap().exists());
}

/// The binary's extensions decide what the screen state is told: the free
/// app's none leave "Get Pro" on offer, the paid edition's take it away.
#[test]
fn free_build_reports_not_pro() {
    let package = PackageInfo {
        name: "Alcedo".into(),
        version: "9.8.7".parse().expect("a version"),
        authors: "",
        description: "",
        crate_name: "alcedo-desktop",
    };
    let config = |extensions: &DesktopExtensions| {
        ScreenFacts {
            mock: false,
            build: BuildFacts::new(&package, extensions),
            avatar_key: AvatarKey::from_bytes([7; AVATAR_KEY_HEX_LEN / 2]),
            ui_language: UiLanguage::default(),
            has_third_party_licenses: false,
        }
        .app_config(true, None)
    };

    let free = config(&DesktopExtensions::default());
    assert!(!free.pro_installed);
    assert_eq!(
        free.version, "9.8.7",
        "the binary's version, not the library's"
    );

    let pro = config(&DesktopExtensions {
        is_pro: true,
        ..DesktopExtensions::default()
    });
    assert!(pro.pro_installed);
}
