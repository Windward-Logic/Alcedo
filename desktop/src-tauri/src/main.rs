// No console window behind the app on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(not(test), deny(clippy::too_many_lines))]

//! The free app: the library run with this binary's own conf, capabilities
//! and front end, and no extensions.

#[cfg(test)]
mod config_guard_tests;

fn main() {
    alcedo_desktop_app::run_with(
        tauri::generate_context!(),
        alcedo_desktop_app::DesktopExtensions::default(),
    );
}
