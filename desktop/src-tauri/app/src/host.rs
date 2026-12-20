//! The bridge's [`Host`] on a real Tauri app: emits patches to the windows,
//! opens and closes composer windows, opens links with the opener plugin and
//! writes the settings file.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use alcedo_app::compose_draft_store::{DraftSlot, DraftStore, LocalDraft, RecoveredDraft};
use alcedo_app::contract::{AccentPaintDto, HelpPlace, Patch, SettingsDto, ThemeName};
use alcedo_app::help_sections::HelpPageSections;
use alcedo_core::MessageId;
use tauri::{AppHandle, Emitter};
use tauri_plugin_opener::OpenerExt;

use crate::bridge::{Host, PATCH_EVENT, PickDone, SaveDone};
use crate::host_extension::FilePick;
use crate::settings_store;
use crate::webview_policy::{TrustedOrigins, help_page_url};
use crate::windows::{self, ComposerWindowLabels, MAIN_WINDOW, MessageWindowLabels};

/// The picture types GNOME's photo dialog offers (JPEG, PNG, GIF, WebP).
const PHOTO_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "gif", "webp"];

/// The key files GNOME's import dialog offers (`pick_pgp_key_file`).
const KEY_FILE_EXTENSIONS: &[&str] = &["asc", "gpg", "pgp"];
const KEY_FILE_MIME_TYPE: &str = "application/pgp-keys";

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
    /// The sections extensions added to the help page the app serves.
    help_sections: HelpPageSections,
    /// The label of each message's window. Only the bridge task calls the
    /// host, so the lock is never waited on; no window call is made under it.
    composer_windows: Mutex<ComposerWindowLabels>,
    /// The same for the windows of mails being read.
    message_windows: Mutex<MessageWindowLabels>,
}

impl TauriHost {
    pub fn new(
        app: AppHandle,
        settings_path: Option<PathBuf>,
        drafts: Option<DraftStore>,
        trusted: TrustedOrigins,
        spell_language: String,
        help_sections: HelpPageSections,
    ) -> Self {
        Self {
            app,
            settings_path,
            drafts,
            trusted,
            spell_language,
            help_sections,
            composer_windows: Mutex::default(),
            message_windows: Mutex::default(),
        }
    }

    fn message_windows(&self) -> MutexGuard<'_, MessageWindowLabels> {
        self.message_windows
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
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
            filter: images_only.then(|| PickFilter::images(extensions.to_vec())),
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
            filter: Some(PickFilter::images(
                PHOTO_EXTENSIONS
                    .iter()
                    .map(|ext| (*ext).to_owned())
                    .collect(),
            )),
            all_files: false,
        };
        pick_with_dialog(&self.app, request, done);
    }

    fn pick_key_file(&self, done: PickDone) {
        // A test run answers for the dialog, which cannot be driven.
        #[cfg(debug_assertions)]
        if let Some(paths) = crate::e2e_files::offered_files() {
            done(paths);
            return;
        }
        // GNOME's filter, with "All files" beside it.
        let request = PickDialog {
            parent: MAIN_WINDOW.to_owned(),
            title: alcedo_i18n::tr!("Import OpenPGP key"),
            multiple: false,
            filter: Some(PickFilter {
                name: alcedo_i18n::tr!("OpenPGP keys"),
                mime_types: vec![KEY_FILE_MIME_TYPE.to_owned()],
                extensions: KEY_FILE_EXTENSIONS
                    .iter()
                    .map(|ext| (*ext).to_owned())
                    .collect(),
            }),
            all_files: true,
        };
        pick_with_dialog(&self.app, request, done);
    }

    fn pick_extension_file(&self, pick: &FilePick, done: PickDone) {
        // A test run answers for the dialog, which cannot be driven.
        #[cfg(debug_assertions)]
        if let Some(paths) = crate::e2e_files::offered_extension_file(pick) {
            done(paths);
            return;
        }
        // The extension's types only: what it asked for is all it can read.
        let request = PickDialog {
            parent: MAIN_WINDOW.to_owned(),
            title: pick.title().to_owned(),
            multiple: false,
            filter: Some(PickFilter {
                name: pick.filter_name().to_owned(),
                mime_types: Vec::new(),
                extensions: pick.extensions().to_vec(),
            }),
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

    fn show_message_window(&self, message: MessageId, title: &str) {
        let label = self.message_windows().for_showing(message.0);
        let app = self.app.clone();
        let title = title.to_owned();
        let trusted = self.trusted.clone();
        let spell_language = self.spell_language.clone();
        let queued = self.app.run_on_main_thread(move || {
            if let Err(err) = windows::show_message_window(
                &app,
                &label,
                message.0,
                &title,
                trusted,
                &spell_language,
            ) {
                tracing::warn!(%err, "a message window could not open");
            }
        });
        if let Err(err) = queued {
            tracing::warn!(%err, "no message window: the app is closing");
        }
    }

    fn close_message_window(&self, message: MessageId) {
        let Some(label) = self.message_windows().take(message.0) else {
            return;
        };
        let app = self.app.clone();
        let queued = self.app.run_on_main_thread(move || {
            if let Err(err) = windows::close_message_window(&app, &label) {
                tracing::warn!(%err, "a message window could not close");
            }
        });
        if let Err(err) = queued {
            tracing::debug!(%err, "a message window went with the app");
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

    fn show_help(&self, place: &HelpPlace, theme: ThemeName, accent: AccentPaintDto) {
        let app = self.app.clone();
        let url = help_page_url(place, theme);
        let sections = self.help_sections.clone();
        // Built on the main thread, so the bridge does not wait for it.
        let queued = self.app.run_on_main_thread(move || {
            if let Err(err) = windows::show_help_window(&app, url, &sections, &accent) {
                tracing::warn!(%err, "the help window could not open");
            }
        });
        if let Err(err) = queued {
            tracing::debug!(%err, "no help window: the app is closing");
        }
    }

    fn reload_help(&self, place: &HelpPlace, theme: ThemeName) {
        let app = self.app.clone();
        let place = place.clone();
        let sections = self.help_sections.clone();
        let queued = self.app.run_on_main_thread(move || {
            if let Err(err) = windows::reload_help_window(&app, theme, &place, &sections) {
                tracing::warn!(%err, "the help window could not follow the theme");
            }
        });
        if let Err(err) = queued {
            tracing::debug!(%err, "the help window went with the app");
        }
    }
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

/// An "open" dialog: over which window, named what, for one file or
/// several.
struct PickDialog {
    /// The window it stands over (the main window when that one is gone).
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    parent: String,
    title: String,
    multiple: bool,
    /// The files offered first.
    filter: Option<PickFilter>,
    /// "All files" as another choice.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    all_files: bool,
}

/// A named choice of file types in the dialog.
struct PickFilter {
    name: String,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    mime_types: Vec<String>,
    /// Extensions without the dot.
    extensions: Vec<String>,
}

impl PickFilter {
    /// Pictures, with these types besides `image/*`.
    fn images(extensions: Vec<String>) -> Self {
        Self {
            name: alcedo_i18n::tr!("Images"),
            mime_types: vec!["image/*".to_owned()],
            extensions,
        }
    }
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
        if let Some(choice) = &request.filter {
            let filter = gtk::FileFilter::new();
            filter.set_name(Some(&choice.name));
            for mime_type in &choice.mime_types {
                filter.add_mime_type(mime_type);
            }
            for extension in &choice.extensions {
                filter.add_pattern(&format!("*.{extension}"));
            }
            dialog.add_filter(filter.clone());
            dialog.set_filter(&filter);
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
        if let Some(choice) = &request.filter {
            dialog = dialog.add_filter(&choice.name, &choice.extensions);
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
