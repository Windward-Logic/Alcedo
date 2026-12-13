//! The bridge's [`Host`] on a real Tauri app: emits patches to the windows,
//! opens and closes composer windows, opens links with the opener plugin and
//! writes the settings file.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use alcedo_app::compose_draft_store::{DraftSlot, DraftStore, LocalDraft, RecoveredDraft};
use alcedo_app::contract::{HelpTopic, Patch, SettingsDto, ThemeName};
use tauri::{AppHandle, Emitter};
use tauri_plugin_opener::OpenerExt;

use crate::bridge::{Host, PATCH_EVENT, PickDone, SaveDone};
use crate::settings_store;
use crate::webview_policy::{TrustedOrigins, help_page_url};
use crate::windows::{self, ComposerWindowLabels, MAIN_WINDOW};

/// The picture types GNOME's photo dialog offers (JPEG, PNG, GIF, WebP).
const PHOTO_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "gif", "webp"];

pub struct TauriHost {
    app: AppHandle,
    /// `None` when the system has no config folder: settings then last for
    /// this run only.
    settings_path: Option<PathBuf>,
    /// Where messages being written are kept. `None` when no folder is safe
    /// to use: nothing is kept then, and nothing is recovered.
    drafts: Option<DraftStore>,
    /// What a composer window may load, as the main window.
    trusted: TrustedOrigins,
    /// The spell checking language set when the app started.
    spell_language: String,
    /// The label of each message's window. Only the bridge task calls the
    /// host, so the lock is never waited on; no window call is made under it.
    composer_windows: Mutex<ComposerWindowLabels>,
}

impl TauriHost {
    pub fn new(
        app: AppHandle,
        settings_path: Option<PathBuf>,
        drafts: Option<DraftStore>,
        trusted: TrustedOrigins,
        spell_language: String,
    ) -> Self {
        Self {
            app,
            settings_path,
            drafts,
            trusted,
            spell_language,
            composer_windows: Mutex::default(),
        }
    }

    fn composer_windows(&self) -> MutexGuard<'_, ComposerWindowLabels> {
        // A panic under the lock leaves only labels behind, which stay right.
        self.composer_windows
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl Host for TauriHost {
    fn emit_patch(&self, patch: &Patch) {
        if let Err(err) = self.app.emit(PATCH_EVENT, patch) {
            tracing::warn!(%err, seq = patch.seq, "could not send a patch to the window");
        }
    }

    fn open_external(&self, url: &str) {
        // The opener's error can quote the URL, so it stays at debug level.
        if let Err(err) = self.app.opener().open_url(url, None::<&str>) {
            tracing::warn!("the browser could not be started for a link");
            tracing::debug!(%err, "opener error");
        }
    }

    fn open_sign_in_page(&self, url: &str) {
        // As for links: the opener's error can quote the address.
        if let Err(err) = self.app.opener().open_url(url, None::<&str>) {
            tracing::warn!("the browser could not be started for the sign-in page");
            tracing::debug!(%err, "opener error");
        }
    }

    fn quit(&self) {
        // The run loop's exit event saves what is pending.
        self.app.exit(0);
    }

    fn copy_text(&self, text: &str) {
        copy_to_clipboard(&self.app, text.to_owned());
    }

    fn save_text_file(&self, file_name: &str, text: &str, done: SaveDone) {
        save_with_dialog(&self.app, file_name.to_owned(), text.to_owned(), done);
    }

    fn pick_files(&self, composer: u32, images_only: bool, extensions: &[String], done: PickDone) {
        // A test run answers for the dialog, which cannot be driven.
        #[cfg(debug_assertions)]
        if let Some(paths) = crate::e2e_files::offered_files() {
            done(paths);
            return;
        }
        let parent = self
            .composer_windows()
            .of(composer)
            .unwrap_or(MAIN_WINDOW)
            .to_owned();
        let title = if images_only {
            alcedo_i18n::tr!("Insert image")
        } else {
            alcedo_i18n::tr!("Attach files")
        };
        let request = PickDialog {
            parent,
            title,
            multiple: true,
            images: images_only.then(|| extensions.to_vec()),
            all_files: true,
        };
        pick_with_dialog(&self.app, request, done);
    }

    fn pick_photo(&self, done: PickDone) {
        // A test run answers for the dialog, which cannot be driven.
        #[cfg(debug_assertions)]
        if let Some(paths) = crate::e2e_files::offered_files() {
            done(paths);
            return;
        }
        // GNOME's photo dialog offers pictures only.
        let request = PickDialog {
            parent: MAIN_WINDOW.to_owned(),
            title: alcedo_i18n::tr!("Choose chip photo"),
            multiple: false,
            images: Some(
                PHOTO_EXTENSIONS
                    .iter()
                    .map(|ext| (*ext).to_owned())
                    .collect(),
            ),
            all_files: false,
        };
        pick_with_dialog(&self.app, request, done);
    }

    fn show_composer_window(&self, composer: u32, title: &str) {
        let label = self.composer_windows().for_showing(composer);
        let app = self.app.clone();
        let title = title.to_owned();
        let trusted = self.trusted.clone();
        let spell_language = self.spell_language.clone();
        // Built on the main thread, so the bridge does not wait for it.
        let queued = self.app.run_on_main_thread(move || {
            if let Err(err) = windows::show_composer_window(
                &app,
                &label,
                composer,
                &title,
                trusted,
                &spell_language,
            ) {
                tracing::warn!(%err, composer, "the composer window could not open");
            }
        });
        if let Err(err) = queued {
            tracing::warn!(%err, "no composer window: the app is closing");
        }
    }

    fn close_composer_window(&self, composer: u32) {
        let Some(label) = self.composer_windows().take(composer) else {
            return;
        };
        let app = self.app.clone();
        let queued = self.app.run_on_main_thread(move || {
            if let Err(err) = windows::close_composer_window(&app, &label) {
                tracing::warn!(%err, composer, "the composer window could not close");
            }
        });
        if let Err(err) = queued {
            tracing::debug!(%err, "the composer window went with the app");
        }
    }

    fn save_settings(&self, settings: &SettingsDto) {
        let Some(path) = &self.settings_path else {
            return;
        };
        // A small file, written rarely; block_in_place keeps the other
        // runtime workers free while it is written.
        let result = tokio::task::block_in_place(|| settings_store::save(path, settings));
        if let Err(err) = result {
            tracing::warn!(%err, "could not save the settings");
        }
    }

    fn save_local_draft(&self, composer: u32, local: LocalDraft) {
        if let Some(store) = &self.drafts {
            store.save_local(DraftSlot::window(u64::from(composer)), local);
        }
    }

    fn clear_local_draft(&self, composer: u32) {
        if let Some(store) = &self.drafts {
            store.clear(DraftSlot::window(u64::from(composer)));
        }
    }

    fn load_recovered_drafts(&self) -> Vec<RecoveredDraft> {
        self.drafts
            .as_ref()
            .map(DraftStore::load_recovered)
            .unwrap_or_default()
    }

    fn forget_recovered_drafts(&self, drafts: &[RecoveredDraft]) {
        if let Some(store) = &self.drafts {
            store.forget(drafts);
        }
    }

    fn show_help(&self, topic: HelpTopic, theme: ThemeName) {
        let app = self.app.clone();
        let url = help_page_url(topic, theme);
        // Built on the main thread, so the bridge does not wait for it.
        let queued = self.app.run_on_main_thread(move || {
            if let Err(err) = windows::show_help_window(&app, url) {
                tracing::warn!(%err, "the help window could not open");
            }
        });
        if let Err(err) = queued {
            tracing::debug!(%err, "no help window: the app is closing");
        }
    }

    fn reload_help(&self, topic: HelpTopic, theme: ThemeName) {
        let app = self.app.clone();
        let queued = self.app.run_on_main_thread(move || {
            if let Err(err) = windows::reload_help_window(&app, theme, topic) {
                tracing::warn!(%err, "the help window could not follow the theme");
            }
        });
        if let Err(err) = queued {
            tracing::debug!(%err, "the help window went with the app");
        }
    }
}

/// GTK widgets and the clipboard belong to the main thread.
#[cfg(target_os = "linux")]
fn copy_to_clipboard(app: &AppHandle, text: String) {
    let queued = app.run_on_main_thread(move || {
        gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).set_text(&text);
    });
    if let Err(err) = queued {
        tracing::warn!(%err, "text not copied: the window is gone");
    }
}

#[cfg(not(target_os = "linux"))]
fn copy_to_clipboard(_app: &AppHandle, _text: String) {
    tracing::warn!("copying to the clipboard is not built for this system yet");
}

/// The system's own "save as" dialog over the main window. The file is written
/// after a choice; `done` hears how it went, and nothing is written when the
/// dialog is closed.
#[cfg(target_os = "linux")]
fn save_with_dialog(app: &AppHandle, file_name: String, text: String, done: SaveDone) {
    use gtk::prelude::*;
    use tauri::Manager;

    let handle = app.clone();
    let queued = app.run_on_main_thread(move || {
        let parent = handle
            .get_webview_window(MAIN_WINDOW)
            .and_then(|window| window.gtk_window().ok());
        let dialog = gtk::FileChooserNative::new(
            Some(&alcedo_i18n::tr!("Save activity log")),
            parent.as_ref(),
            gtk::FileChooserAction::Save,
            Some(&alcedo_i18n::tr!("Save")),
            Some(&alcedo_i18n::tr!("Cancel")),
        );
        dialog.set_do_overwrite_confirmation(true);
        dialog.set_current_name(&file_name);
        let done = std::cell::Cell::new(Some(done));
        // The dialog stays alive in its own signal handler until it answers.
        let keep = dialog.clone();
        dialog.connect_response(move |_, response| {
            let _keep_alive = &keep;
            let Some(done) = done.take() else { return };
            if response != gtk::ResponseType::Accept {
                done(alcedo_app::state::SaveOutcome::Cancelled);
                return;
            }
            let written = dialog_path(&keep).and_then(|path| std::fs::write(path, &text).ok());
            done(if written.is_some() {
                alcedo_app::state::SaveOutcome::Saved
            } else {
                alcedo_app::state::SaveOutcome::Failed
            });
        });
        dialog.show();
    });
    if let Err(err) = queued {
        tracing::warn!(%err, "no save dialog: the window is gone");
    }
}

#[cfg(target_os = "linux")]
fn dialog_path(dialog: &gtk::FileChooserNative) -> Option<PathBuf> {
    use gtk::prelude::*;
    dialog.filename()
}

#[cfg(not(target_os = "linux"))]
fn save_with_dialog(_app: &AppHandle, _file_name: String, _text: String, done: SaveDone) {
    tracing::warn!("saving a file is not built for this system yet");
    done(alcedo_app::state::SaveOutcome::Failed);
}

/// An "open" dialog: over which window, named what, for one picture or
/// several files.
struct PickDialog {
    /// The window it stands over (the main window when that one is gone).
    parent: String,
    title: String,
    multiple: bool,
    /// Pictures first, with these types besides `image/*`.
    images: Option<Vec<String>>,
    /// "All files" as another choice.
    all_files: bool,
}

/// The system's "open" dialog. `done` hears the files, or none when the
/// dialog is closed.
#[cfg(target_os = "linux")]
fn pick_with_dialog(app: &AppHandle, request: PickDialog, done: PickDone) {
    use gtk::prelude::*;
    use tauri::Manager;

    let handle = app.clone();
    let queued = app.run_on_main_thread(move || {
        let parent = handle
            .get_webview_window(&request.parent)
            .or_else(|| handle.get_webview_window(MAIN_WINDOW))
            .and_then(|window| window.gtk_window().ok());
        let dialog = gtk::FileChooserNative::new(
            Some(&request.title),
            parent.as_ref(),
            gtk::FileChooserAction::Open,
            Some(&alcedo_i18n::tr!("Open")),
            Some(&alcedo_i18n::tr!("Cancel")),
        );
        dialog.set_select_multiple(request.multiple);
        if let Some(extensions) = &request.images {
            let images = gtk::FileFilter::new();
            images.set_name(Some(&alcedo_i18n::tr!("Images")));
            images.add_mime_type("image/*");
            for extension in extensions {
                images.add_pattern(&format!("*.{extension}"));
            }
            dialog.add_filter(images.clone());
            dialog.set_filter(&images);
        }
        if request.all_files {
            let all_files = gtk::FileFilter::new();
            all_files.set_name(Some(&alcedo_i18n::tr!("All files")));
            all_files.add_pattern("*");
            dialog.add_filter(all_files);
        }
        let done = std::cell::Cell::new(Some(done));
        // The dialog stays alive in its own signal handler until it answers.
        let keep = dialog.clone();
        dialog.connect_response(move |_, response| {
            let _keep_alive = &keep;
            let Some(done) = done.take() else { return };
            if response == gtk::ResponseType::Accept {
                done(keep.filenames());
            } else {
                done(Vec::new());
            }
        });
        dialog.show();
    });
    if let Err(err) = queued {
        tracing::warn!(%err, "no file dialog: the window is gone");
    }
}

/// Other systems use the `rfd` crate's native dialog.
#[cfg(not(target_os = "linux"))]
fn pick_with_dialog(_app: &AppHandle, request: PickDialog, done: PickDone) {
    tauri::async_runtime::spawn(async move {
        let mut dialog = rfd::AsyncFileDialog::new().set_title(request.title);
        if let Some(extensions) = &request.images {
            dialog = dialog.add_filter(alcedo_i18n::tr!("Images"), extensions);
        }
        let picked = if request.multiple {
            dialog.pick_files().await.unwrap_or_default()
        } else {
            dialog.pick_file().await.into_iter().collect()
        };
        done(
            picked
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect(),
        );
    });
}
