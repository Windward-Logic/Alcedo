#![cfg_attr(not(test), deny(clippy::too_many_lines))]

// No console window behind the app on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! The desktop app plus the echo extension. Test only: never bundled.

use std::sync::Arc;

use alcedo_desktop_app::DesktopExtensions;
use alcedo_sync::SyncExtensions;
use alcedo_test_extension::{EchoHost, EchoRules, EchoSync, help_sections};

fn main() {
    let extensions = DesktopExtensions {
        sync: SyncExtensions {
            commands: vec![Arc::new(EchoSync)],
            ..SyncExtensions::default()
        },
        host: vec![Arc::new(EchoHost)],
        rules: vec![Box::new(EchoRules::default())],
        help_sections: help_sections(),
        ..DesktopExtensions::default()
    };
    alcedo_desktop_app::run_with(tauri::generate_context!(), extensions);
}
