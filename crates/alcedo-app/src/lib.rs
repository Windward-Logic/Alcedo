//! Pure screen rules shared by every Alcedo front end (GNOME, desktop).
//!
//! No GTK, no Tauri. Modules here were moved out of `alcedo-ui` as they were;
//! `alcedo-ui` re-exports them at their old paths. Rules take time and ids as
//! parameters. The only module that runs a loop is `mock_engine`.

/// gettext domain of the text in this crate, read by the `alcedo_i18n` macros.
/// It is the app's domain, so moved strings keep their translations.
const I18N_DOMAIN: &str = "alcedo";

pub mod account_validation;
pub mod attachment_save;
pub mod attachments_temp;
pub mod compose_draft_store;
pub mod date_label;
pub mod extension_views;
pub mod folder_bar;
pub mod list_density;
pub mod message_list;
pub mod mock;
pub mod mock_engine;
pub mod mock_rich;
pub mod notifications;
pub mod reader_body;
