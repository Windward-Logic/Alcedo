//! Pure screen rules shared by every Alcedo front end (GNOME, desktop).
//!
//! No GTK, no Tauri. Modules here were moved out of `alcedo-ui` as they were;
//! `alcedo-ui` re-exports them at their old paths. Rules take time and ids as
//! parameters, with these exceptions: `mock_engine` runs a loop;
//! `compose_draft_store` runs a writer thread, writes files and reads the clock
//! once to name the session; `attachments_temp::wipe_opened_attachments` deletes
//! files; `MockData::new()` reads the clock (`new_at` takes it).

/// gettext domain of the text in this crate, read by the `alcedo_i18n` macros.
/// It is the app's domain, so moved strings keep their translations.
const I18N_DOMAIN: &str = "alcedo";

pub mod accent_colors;
pub mod account_drafts;
pub mod account_form;
pub mod account_refusals;
pub mod account_settings_form;
pub mod account_validation;
pub mod actions;
pub mod activity_log;
pub mod appearance;
pub mod attachment_chips;
pub mod attachment_reader;
pub mod attachment_save;
pub mod attachments_temp;
pub mod auth_banner;
pub mod avatar_key;
pub mod avatar_rules;
pub mod command_rank;
pub mod compose_attachments;
pub mod compose_draft_store;
pub mod compose_edits;
pub mod compose_parts;
pub mod compose_rules;
pub mod contact_rules;
pub mod contract;
pub mod date_label;
pub mod delete_text;
pub mod draft_rules;
pub mod extension_rules;
pub mod extension_views;
pub mod folder_bar;
pub mod folder_editor;
pub mod folder_menu;
pub mod folder_picker;
pub mod folder_text;
pub mod from_addresses;
pub mod help_sections;
pub mod invite_banner;
pub mod invite_reply;
pub mod key_file;
pub mod launch_args;
pub mod link_check;
pub mod list_density;
pub mod mail_document;
pub mod mailto;
pub mod message_list;
pub mod mock;
pub mod mock_engine;
pub mod mock_extras;
pub mod mock_rich;
pub mod move_rules;
pub mod network;
pub mod notification_rules;
pub mod notifications;
pub mod open_read;
pub mod pending_delete;
pub mod preferences_rows;
pub mod preferences_search;
pub mod reaction_rules;
pub mod reader_body;
pub mod recipient_autocomplete;
pub mod recipient_picker;
pub mod recipients;
pub mod reply_draft;
pub mod rule_editor_rules;
pub mod rule_rules;
pub mod search_match;
pub mod search_suggestions;
pub mod send_privacy;
pub mod send_rules;
pub mod settings_file;
pub mod settings_rules;
pub mod shortcuts;
pub mod signature_editor;
pub mod signature_rules;
pub mod size_label;
pub mod snippet_rules;
pub mod startup_selection;
pub mod state;
pub mod status_text;
pub mod sync_errors;
pub mod tray;
pub mod ui_language;
pub mod variant_name;
pub mod window_state;
