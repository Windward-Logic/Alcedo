//! The system's dialogs to choose where files are saved: GTK's
//! `FileChooserNative` over the main window on Linux (as the activity log's
//! Save uses), `rfd`'s native dialogs on Windows and macOS. They only answer
//! a path; writing the file is the caller's (6.7a: `attachment_save`).

use tauri::AppHandle;

use super::{PathChosen, SaveDialog};

pub struct SystemSaveDialog {
    app: AppHandle,
}

impl SystemSaveDialog {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl SaveDialog for SystemSaveDialog {
    fn choose_file(&mut self, suggested_name: &str, done: PathChosen) {
        ask(&self.app, Some(suggested_name.to_owned()), done);
    }

    fn choose_folder(&mut self, done: PathChosen) {
        ask(&self.app, None, done);
    }
}

/// A file dialog suggesting `file_name`, or a folder dialog when there is
/// none.
#[cfg(target_os = "linux")]
fn ask(app: &AppHandle, file_name: Option<String>, done: PathChosen) {
    use gtk::prelude::*;
    use tauri::Manager;

    use crate::windows::MAIN_WINDOW;

    // Shared with the error path below: if the main thread is gone, the
    // closure never runs and `done` must still hear "none".
    let done = std::sync::Arc::new(std::sync::Mutex::new(Some(done)));
    let answer = done.clone();
    let handle = app.clone();
    let queued = app.run_on_main_thread(move || {
        let parent = handle
            .get_webview_window(MAIN_WINDOW)
            .and_then(|window| window.gtk_window().ok());
        let (title, action) = match file_name {
            Some(_) => (
                alcedo_i18n::tr!("Save attachment"),
                gtk::FileChooserAction::Save,
            ),
            None => (
                alcedo_i18n::tr!("Save all attachments"),
                gtk::FileChooserAction::SelectFolder,
            ),
        };
        let dialog = gtk::FileChooserNative::new(
            Some(&title),
            parent.as_ref(),
            action,
            Some(&alcedo_i18n::tr!("Save")),
            Some(&alcedo_i18n::tr!("Cancel")),
        );
        if let Some(name) = &file_name {
            dialog.set_do_overwrite_confirmation(true);
            dialog.set_current_name(name);
        }
        // The dialog stays alive in its own signal handler until it answers.
        let keep = dialog.clone();
        dialog.connect_response(move |_, response| {
            let _keep_alive = &keep;
            let Some(done) = take(&answer) else { return };
            let accepted = response == gtk::ResponseType::Accept;
            done(accepted.then(|| keep.filename()).flatten());
        });
        dialog.show();
    });
    if let Err(err) = queued {
        tracing::warn!(%err, "no save dialog: the window is gone");
        if let Some(done) = take(&done) {
            done(None);
        }
    }
}

/// `done`, the first time only.
#[cfg(target_os = "linux")]
fn take(done: &std::sync::Mutex<Option<PathChosen>>) -> Option<PathChosen> {
    done.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()
}

#[cfg(not(target_os = "linux"))]
fn ask(_app: &AppHandle, file_name: Option<String>, done: PathChosen) {
    tauri::async_runtime::spawn(async move {
        let dialog = rfd::AsyncFileDialog::new();
        let chosen = match file_name {
            Some(name) => dialog.set_file_name(name).save_file().await,
            None => dialog.pick_folder().await,
        };
        done(chosen.map(|file| file.path().to_path_buf()));
    });
}
