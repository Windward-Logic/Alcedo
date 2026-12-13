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

/// Until 6.6 handles a second launch, no run checks: a second launch would
/// otherwise close with nothing shown.
#[test]
fn the_instance_check_is_off_until_a_second_launch_is_handled() {
    for kind in [
        choose::RunKind::Real,
        choose::RunKind::Demo,
        choose::RunKind::E2e,
    ] {
        let choices = choose::choose(kind, Os::Linux, None);
        assert!(choices.instance.is_some(), "the name is ready for 6.6");
        assert_eq!(instance_check(&choices), None);
    }
}
