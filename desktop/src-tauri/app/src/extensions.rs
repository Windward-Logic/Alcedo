//! What an app binary adds to the desktop app: features that live outside
//! the public crates (the paid edition, or the public test extension).
//! Given once, to [`crate::run_with`]; the free app passes
//! [`DesktopExtensions::default`], which adds nothing.
//!
//! Extension code is trusted code built into the binary, never loaded at run
//! time. It adds no command, capability or plugin: the app's IPC surface stays
//! the one `command_guard_tests.rs` pins.

use std::sync::Arc;

use alcedo_sync::SyncExtensions;

/// The screen state's synchronous decisions for one extension: pure rules,
/// no I/O. Only its name so far; the hooks come with the contract that
/// carries them (and the trait moves into `alcedo-app` then).
pub trait ExtensionRules {
    /// The extension's name, as its messages carry it.
    fn name(&self) -> &'static str;
}

/// The app-side work of one extension that needs I/O (secrets the user
/// types, sign-in, events). Only its name so far; its requests come with the
/// contract that carries them.
pub trait HostExtension: Send + Sync {
    /// The extension's name, as its messages carry it.
    fn name(&self) -> &'static str;
}

/// Everything an app binary adds, by layer.
#[derive(Default)]
pub struct DesktopExtensions {
    /// Handed to the real engine (`SyncRuntime::start`); the demo engine runs
    /// none.
    pub sync: SyncExtensions,
    pub host: Vec<Arc<dyn HostExtension>>,
    pub rules: Vec<Box<dyn ExtensionRules + Send>>,
    /// The paid edition is installed, so "Get Pro" is not offered.
    pub is_pro: bool,
}
