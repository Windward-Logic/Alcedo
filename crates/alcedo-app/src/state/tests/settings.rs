//! `SetSetting`: what is refused, what a change saves and sends, and what a
//! change does besides (regroup, prune, trim, prepare the reader again).

use alcedo_core::{AccountId, ComposeFormat};

use super::session::Session;
use super::*;
use crate::compose_rules::{decode_format_overrides, encode_format_overrides};
use crate::contract::{
    AccentColor, BodyFormat, ColorScheme, MessageListMode, SettingChange, SettingsDto,
};

fn set(session: &mut Session, change: SettingChange) -> Result<Outcome, IntentError> {
    session
        .state
        .apply_intent(Intent::SetSetting { change }, &base())
}

fn saved(out: &Outcome) -> Option<&SettingsDto> {
    out.effects.iter().find_map(|effect| match effect {
        Effect::SaveSettings { settings } => Some(settings.as_ref()),
        _ => None,
    })
}

fn sent(out: &Outcome) -> Option<&SettingsDto> {
    out.patches.iter().find_map(|patch| match patch {
        PatchKind::Settings { settings } => Some(settings.as_ref()),
        _ => None,
    })
}

#[test]
fn out_of_range_change_is_refused() {
    use SettingChange as Change;
    let refused = [
        (Change::ApplicationFontSize(9), "application_font_size"),
        (Change::ApplicationFontSize(25), "application_font_size"),
        (Change::ReaderFontSize(9), "reader_font_size"),
        (Change::ReaderFontSize(25), "reader_font_size"),
        (Change::EditorFontSize(0), "editor_font_size"),
        (Change::EditorFontSize(255), "editor_font_size"),
        (Change::SendDelaySeconds(61), "send_delay_seconds"),
        (Change::ActivityLogLimit(49), "activity_log_limit"),
        (Change::ActivityLogLimit(2001), "activity_log_limit"),
    ];
    let mut session = Session::inbox();
    let before = session.state.settings.clone();
    for (change, key) in refused {
        let error = set(&mut session, change.clone()).expect_err("out of range");
        assert!(
            matches!(error, IntentError::SettingOutOfRange { key: refused } if refused == key),
            "{change:?}: {error:?}"
        );
    }
    assert_eq!(session.state.settings, before, "nothing changed");
}

#[test]
fn the_ends_of_each_range_are_taken() {
    use SettingChange as Change;
    let mut session = Session::inbox();
    for change in [
        Change::ApplicationFontSize(10),
        Change::ReaderFontSize(24),
        Change::EditorFontSize(10),
        Change::SendDelaySeconds(0),
        Change::SendDelaySeconds(60),
        Change::ActivityLogLimit(50),
        Change::ActivityLogLimit(2000),
    ] {
        set(&mut session, change.clone()).unwrap_or_else(|err| panic!("{change:?}: {err}"));
    }
    let settings = &session.state.settings;
    assert_eq!(
        (
            settings.application_font_size,
            settings.reader_font_size,
            settings.editor_font_size
        ),
        (10, 24, 10)
    );
    assert_eq!(settings.send_delay_seconds, 60);
    assert_eq!(settings.activity_log_limit, 2000);
}

#[test]
fn a_tracking_pixel_url_with_control_characters_or_too_long_is_refused() {
    let mut session = Session::inbox();
    for url in [
        "https://track.example/\r\nX-Evil: 1".to_string(),
        format!("https://track.example/{}", "x".repeat(2100)),
    ] {
        let error = set(&mut session, SettingChange::TrackingPixelUrl(url)).unwrap_err();
        assert!(matches!(error, IntentError::SettingNotValid { .. }));
    }
    assert!(session.state.settings.tracking_pixel_url.is_empty());
}

#[test]
fn a_change_is_sent_to_every_window_and_saved() {
    let mut session = Session::inbox();
    let out = set(&mut session, SettingChange::ColorScheme(ColorScheme::Dark)).unwrap();
    assert_eq!(sent(&out).unwrap().color_scheme, ColorScheme::Dark);
    assert_eq!(saved(&out).unwrap().color_scheme, ColorScheme::Dark);

    let out = set(&mut session, SettingChange::AccentColor(AccentColor::Teal)).unwrap();
    assert_eq!(saved(&out).unwrap().accent_color, AccentColor::Teal);
}

#[test]
fn the_same_value_again_saves_nothing() {
    let mut session = Session::inbox();
    let out = set(&mut session, SettingChange::ShowMessagePreview(true)).unwrap();
    assert!(saved(&out).is_none());
    assert!(sent(&out).is_none());
}

#[test]
fn the_view_menus_switches_send_setting_changes() {
    let mut session = Session::inbox();
    let out = session.apply(Intent::RunAction {
        id: "app.toggle-preview".into(),
    });
    assert!(!saved(&out).expect("saved").show_message_preview);
    let out = session.apply(Intent::RunAction {
        id: "app.toggle-rail".into(),
    });
    assert!(!saved(&out).expect("saved").rail_visible);
    assert!(!sent(&out).expect("sent").rail_visible);
}

#[test]
fn hiding_the_folder_pane_is_saved_and_shown() {
    let mut session = Session::inbox();
    let out = set(&mut session, SettingChange::FoldersDocked(false)).unwrap();
    assert!(!saved(&out).expect("saved").folders_docked);
    assert!(!sent(&out).expect("sent").folders_docked);
}

#[test]
fn a_typed_type_list_is_split_as_gnome_does() {
    let mut session = Session::inbox();
    let out = set(
        &mut session,
        SettingChange::RiskyAttachmentExtensions(" .EXE, bat  cmd,exe,, \"js\"".into()),
    )
    .unwrap();
    assert_eq!(
        saved(&out).unwrap().risky_attachment_extensions,
        ["exe", "bat", "cmd", "js"]
    );
    let out = set(
        &mut session,
        SettingChange::RiskyAttachmentMimeTypes("Text/HTML application/wasm".into()),
    )
    .unwrap();
    assert_eq!(
        saved(&out).unwrap().risky_attachment_mime_types,
        ["text/html", "application/wasm"]
    );
    // Emptied on purpose: nothing warns any more.
    set(
        &mut session,
        SettingChange::TypicalInlineImageExtensions(String::new()),
    )
    .unwrap();
    assert!(
        session
            .state
            .settings
            .typical_inline_image_extensions
            .is_empty()
    );
    let long = "exe, ".repeat(1000);
    assert!(set(&mut session, SettingChange::RiskyAttachmentExtensions(long)).is_err());
}

#[test]
fn a_new_general_format_forgets_the_accounts_that_now_match_it() {
    let mut session = Session::inbox();
    let (ada, bob) = (session.state.accounts[0].id, session.state.accounts[1].id);
    let own = [(ada, ComposeFormat::Html), (bob, ComposeFormat::Markdown)].into();
    session.state.settings.compose_format_by_account = encode_format_overrides(&own);

    let out = set(&mut session, SettingChange::ComposeFormat(BodyFormat::Html)).unwrap();

    let saved = saved(&out).unwrap();
    assert_eq!(saved.compose_format, BodyFormat::Html);
    let left = decode_format_overrides(&saved.compose_format_by_account);
    assert_eq!(left.get(&ada), None);
    assert_eq!(left.get(&bob), Some(&ComposeFormat::Markdown));
}

#[test]
fn the_list_mode_setting_regroups_as_the_view_menu_does() {
    let mut session = Session::inbox();
    let out = set(
        &mut session,
        SettingChange::MessageListMode(MessageListMode::Conversation),
    )
    .unwrap();
    // As GNOME: the list is asked for again grouped, nothing stays open.
    assert!(!out.commands.is_empty());
    assert!(
        out.patches
            .iter()
            .any(|patch| matches!(patch, PatchKind::Reader { reader: None }))
    );
    assert_eq!(
        saved(&out).unwrap().message_list_mode,
        MessageListMode::Conversation
    );
    let saves = out
        .effects
        .iter()
        .filter(|effect| matches!(effect, Effect::SaveSettings { .. }))
        .count();
    assert_eq!(saves, 1, "saved once");
}

#[test]
fn a_lower_activity_log_limit_drops_the_oldest_at_once() {
    let mut session = Session::inbox();
    let account = session.state.accounts[0].id;
    for n in 0..80 {
        session.state.apply_event(
            SyncEvent::Status {
                account,
                text: format!("Syncing {n}…"),
            },
            &base(),
        );
    }
    session.apply(Intent::OpenActivityLog);

    let out = set(&mut session, SettingChange::ActivityLogLimit(50)).unwrap();

    let shown = out.patches.iter().find_map(|patch| match patch {
        PatchKind::Activity {
            activity: Some(log),
        } => Some(log.entries.len()),
        _ => None,
    });
    assert_eq!(shown, Some(50));
    assert!(
        session.state.snapshot(0, &base()).activity.unwrap().entries[0]
            .title
            .ends_with("Syncing 79…")
    );
}

#[test]
fn turning_remote_images_on_prepares_the_open_message_again() {
    let (_, mut state, _) = inbox_state();
    let open = state.open_id().unwrap();
    let newsletter = &rich_standard_mails()[0].body.html;
    let first = state.apply_event(body_ready(open, newsletter), &base());
    let blocked = reader_patch(&first).unwrap().clone();
    assert!(blocked.has_blocked_remote_images);

    let out = state
        .apply_intent(
            Intent::SetSetting {
                change: SettingChange::LoadRemoteImages(true),
            },
            &base(),
        )
        .unwrap();

    let shown = reader_patch(&out).expect("the reader again");
    assert!(!shown.has_blocked_remote_images);
    assert_ne!(shown.doc_url, blocked.doc_url, "the frame reloads");
    assert!(
        stored_documents(&out)[0]
            .html
            .contains(NEWSLETTER_IMAGE_URL)
    );
}

#[test]
fn every_save_is_tidied_first() {
    let mut session = Session::inbox();
    let account = AccountId(uuid::Uuid::from_u128(7));
    session.state.settings.hidden_accounts = vec![account, account];
    let out = set(&mut session, SettingChange::CloseToTray(true)).unwrap();
    assert_eq!(saved(&out).unwrap().hidden_accounts, [account]);
}
