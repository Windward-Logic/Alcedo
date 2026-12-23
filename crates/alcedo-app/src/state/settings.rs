//! Settings changed from the screen. [`set`] checks a [`SettingChange`]
//! against GNOME's ranges, writes it, does what the change does on screen,
//! and sends and saves the settings. Every save, also one an action makes on
//! the way (a sort, a column, the last folder), goes through [`save`], which
//! tidies the settings first as a load does.
//!
//! Extension point: a task that gives a setting an effect adds it to its arm
//! in [`write`].

use alcedo_core::{ComposeFormat, UiCommand, parse_type_list};
use chrono::{DateTime, TimeZone};

use super::{
    AppState, Effect, IntentError, Outcome, activity, appearance, composing, conversations,
};
use crate::compose_rules::{decode_format_overrides, encode_format_overrides};
use crate::contract::{PatchKind, SettingChange};
use crate::settings_rules::{
    ACTIVITY_LOG_LIMIT, FONT_SIZE, MAX_TYPE_LIST_TEXT, SEND_DELAY_SECONDS,
    is_valid_tracking_pixel_url,
};

/// Change one setting. A value no control can send (out of range, too long)
/// is refused and nothing changes.
pub(super) fn set<Tz: TimeZone>(
    state: &mut AppState,
    change: SettingChange,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    check(&change)?;
    let before = appearance::Before::take(state);
    write(state, change, now, out);
    if !before.has_settings(&state.settings) {
        send(state, out);
        appearance::follow(state, &before, now, out);
        save(state, out);
    }
    Ok(())
}

/// Tidy the settings and have them written to the file.
pub(super) fn save(state: &mut AppState, out: &mut Outcome) {
    state.settings.normalize();
    out.effects.push(Effect::SaveSettings {
        settings: Box::new(state.settings.clone()),
    });
}

/// Tell every window the settings.
pub(super) fn send(state: &AppState, out: &mut Outcome) {
    out.patch(PatchKind::Settings {
        settings: Box::new(state.settings.clone()),
    });
}

fn check(change: &SettingChange) -> Result<(), IntentError> {
    use SettingChange as Change;
    match change {
        Change::ApplicationFontSize(px) => within(*px, &FONT_SIZE, "application_font_size"),
        Change::ReaderFontSize(px) => within(*px, &FONT_SIZE, "reader_font_size"),
        Change::EditorFontSize(px) => within(*px, &FONT_SIZE, "editor_font_size"),
        Change::SendDelaySeconds(seconds) => {
            within(*seconds, &SEND_DELAY_SECONDS, "send_delay_seconds")
        }
        Change::ActivityLogLimit(limit) => {
            within(*limit, &ACTIVITY_LOG_LIMIT, "activity_log_limit")
        }
        Change::TrackingPixelUrl(url) if !is_valid_tracking_pixel_url(url) => {
            Err(IntentError::SettingNotValid {
                key: "tracking_pixel_url",
            })
        }
        Change::RiskyAttachmentExtensions(text)
        | Change::RiskyAttachmentMimeTypes(text)
        | Change::TypicalInlineImageExtensions(text)
            if text.len() > MAX_TYPE_LIST_TEXT =>
        {
            Err(IntentError::SettingNotValid { key: "type list" })
        }
        _ => Ok(()),
    }
}

fn within<T: PartialOrd>(
    value: T,
    range: &std::ops::RangeInclusive<T>,
    key: &'static str,
) -> Result<(), IntentError> {
    if range.contains(&value) {
        Ok(())
    } else {
        Err(IntentError::SettingOutOfRange { key })
    }
}

/// Write a checked change and do what it does besides being saved.
fn write<Tz: TimeZone>(
    state: &mut AppState,
    change: SettingChange,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    use SettingChange as Change;
    let settings = &mut state.settings;
    match change {
        Change::LoadRemoteImages(on) => {
            settings.load_remote_images = on;
            // The open message is prepared again, as GNOME's reader does on
            // `RemoteImagesPreferenceChanged`.
            state.refresh_document(now, out);
        }
        Change::ShowVerificationCodes(on) => settings.show_verification_codes = on,
        Change::CleanupVerificationCodes(on) => settings.cleanup_verification_codes = on,
        Change::ShowMessagePreview(on) => settings.show_message_preview = on,
        Change::MarkTrashRead(on) => {
            settings.mark_trash_read = on;
            // The engine marks the mail, also for rules that run unasked.
            out.commands.push(UiCommand::SetMarkTrashRead(on));
        }
        Change::ListDensity(density) => settings.list_density = density,
        Change::MessageListMode(mode) => conversations::set_mode(state, mode.into(), now, out),
        Change::ColorScheme(scheme) => settings.color_scheme = scheme,
        Change::AccentColor(color) => settings.accent_color = color,
        Change::ApplicationFontSize(px) => settings.application_font_size = px,
        Change::ReaderFontSize(px) => settings.reader_font_size = px,
        Change::EditorFontSize(px) => settings.editor_font_size = px,
        Change::CloseToTray(on) => settings.close_to_tray = on,
        Change::ReadingPane(pane) => settings.reading_pane = pane,
        Change::ComposeFormat(format) => {
            settings.compose_format = format;
            // GNOME's `set_compose_format`: an account's own format that is
            // now the general one is no longer its own.
            let general = ComposeFormat::from(format);
            let mut overrides = decode_format_overrides(&settings.compose_format_by_account);
            overrides.retain(|_, own| *own != general);
            settings.compose_format_by_account = encode_format_overrides(&overrides);
        }
        Change::SendDelaySeconds(seconds) => settings.send_delay_seconds = seconds,
        Change::RequestMdn(on) => {
            settings.request_mdn = on;
            // Every open message shows the notice, in its own window too.
            composing::patch_every(state, out);
        }
        Change::CollectOutgoingContacts(on) => settings.collect_outgoing_contacts = on,
        Change::InsertTrackingPixel(on) => {
            settings.insert_tracking_pixel = on;
            composing::patch_every(state, out);
        }
        Change::TrackingPixelUrl(url) => settings.tracking_pixel_url = url,
        Change::FolderPaneAccounts(accounts) => settings.folder_pane_accounts = accounts,
        Change::RailVisible(on) => settings.rail_visible = on,
        Change::FoldersDocked(on) => settings.folders_docked = on,
        Change::ActivityLogLimit(limit) => {
            settings.activity_log_limit = limit;
            activity::limit_changed(state);
        }
        Change::RiskyAttachmentExtensions(text) => {
            settings.risky_attachment_extensions = parse_type_list(&text);
        }
        Change::RiskyAttachmentMimeTypes(text) => {
            settings.risky_attachment_mime_types = parse_type_list(&text);
        }
        Change::TypicalInlineImageExtensions(text) => {
            settings.typical_inline_image_extensions = parse_type_list(&text);
        }
    }
}
