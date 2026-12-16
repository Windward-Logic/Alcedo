//! What an app binary adds to the desktop app: features that live outside
//! the public crates (the paid edition, or the public test extension).
//! Given once, to [`crate::run_with`]; the free app passes
//! [`DesktopExtensions::default`], which adds nothing.
//!
//! Extension code is trusted code built into the binary, never loaded at run
//! time. It adds no command, capability or plugin: the app's IPC surface stays
//! the one `command_guard_tests.rs` pins.

use std::sync::Arc;

use alcedo_app::extension_rules::ExtensionRules;
use alcedo_app::help_sections::HelpSectionSpec;
use alcedo_sync::SyncExtensions;

use crate::host_extension::HostExtension;

/// Everything an app binary adds, by layer.
#[derive(Default)]
pub struct DesktopExtensions {
    /// Handed to the real engine (`SyncRuntime::start`); the demo engine runs
    /// none.
    pub sync: SyncExtensions,
    pub host: Vec<Arc<dyn HostExtension>>,
    pub rules: Vec<Box<dyn ExtensionRules + Send>>,
    /// Added to the in-app help guide.
    pub help_sections: Vec<HelpSectionSpec>,
    /// The paid edition is installed, so "Get Pro" is not offered.
    pub is_pro: bool,
}
