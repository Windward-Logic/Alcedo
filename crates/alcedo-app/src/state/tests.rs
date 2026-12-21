use std::time::Instant;

use alcedo_core::{
    BodyAttachment, EnvelopeListKind, Folder, FolderId, MessageId, PgpStatus, SpecialUse,
    SyncEvent, UiCommand,
};
use chrono::{DateTime, TimeZone, Utc};

use super::*;
use crate::contract::{
    AttachmentKindDto, Intent, LastFolder, PatchKind, SelectMode, Target, ToggleState, ViewKey,
};
use crate::folder_bar::find_default_folder;
use crate::mock_engine::MockFixture;
use crate::mock_rich::{NEWSLETTER_IMAGE_URL, rich_standard_mails};

mod activity;
mod add_account;
mod appearance;
mod attach;
mod attachments_open;
mod attention;
mod auth_banner;
mod columns;
mod compose;
mod composer_tools;
mod contact_groups;
mod contacts;
mod conversations;
mod delete;
mod desktop;
mod drafting;
mod extension_documents;
mod extension_facts;
mod extension_hooks;
mod extension_host;
mod extension_outputs;
mod extension_send;
mod extensions;
mod folder_pane;
mod folders;
mod from_addresses;
mod help;
mod invites;
mod keyboard;
mod launch;
mod menus;
mod message_readers;
mod message_window;
mod moves;
mod network;
mod notifying;
mod pgp_keys;
mod pgp_screens;
mod preferences;
mod preferences_tabs;
mod questions;
mod raw_source;
mod reader_extras;
mod remove_account;
mod remove_question;
mod reply;
mod rules;
mod search;
mod selection;
mod send;
mod session;
mod settings;
mod sign_in;
mod sign_in_places;
mod signing;
mod snippets_prefs;
mod spaces;
mod tray;
mod windows;

/// A plain click on a row.
fn click(id: MessageId) -> Intent {
    Intent::Select {
        ids: vec![id],
        mode: SelectMode::Replace,
    }
}

fn run(state: &mut AppState, action: &str) -> Outcome {
    state
        .apply_intent(Intent::RunAction { id: action.into() }, &base())
        .unwrap()
}

fn base() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 9, 9, 12, 0, 0).unwrap()
}

/// The avatar key of the test runs.
const AVATAR_KEY: &str = "5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e";

fn config() -> AppConfig {
    AppConfig {
        mail_origin: "alcedo-mail://localhost".into(),
        mock: false,
        had_accounts: true,
        pro_installed: false,
        version: "1.2.3".into(),
        has_third_party_licenses: false,
        avatar_key: crate::avatar_key::AvatarKey::from_hex(AVATAR_KEY).unwrap(),
        time_zone: None,
        ui_language: crate::contract::UiLanguage::En,
    }
}

/// `view` as an older settings file saved it: by store id.
fn saved(view: ViewKey) -> LastFolder {
    match view {
        ViewKey::Everything => LastFolder::Everything,
        ViewKey::Folder { id } => LastFolder::Folder { id },
        ViewKey::Search => unreachable!("a search is never saved"),
        ViewKey::Extension { .. } => unreachable!("an extension's view is never saved"),
    }
}

/// A state that knows the fixture's accounts and folders, showing `view`.
fn state_with(fixture: &MockFixture, view: ViewKey) -> AppState {
    let settings = SettingsDto {
        message_list_mode: crate::contract::MessageListMode::Flat,
        last_folder: Some(saved(view)),
        ..SettingsDto::default()
    };
    state_from(fixture, settings)
}

/// A state started from `settings` (as a restart reads them) that knows the
/// fixture's accounts and folders.
fn state_from(fixture: &MockFixture, settings: SettingsDto) -> AppState {
    let mut state = AppState::new(config(), settings);
    for account in &fixture.accounts {
        state.apply_event(SyncEvent::AccountAdded(account.clone()), &base());
    }
    for (account, folders) in &fixture.folders {
        state.apply_event(
            SyncEvent::FoldersUpdated {
                account: *account,
                folders: folders.clone(),
            },
            &base(),
        );
    }
    state
}

fn inbox_of(fixture: &MockFixture, index: usize) -> &Folder {
    fixture.folders[index]
        .1
        .iter()
        .find(|folder| folder.special == SpecialUse::Inbox)
        .expect("fixture inbox")
}

fn folder_list(fixture: &MockFixture, folder: FolderId) -> Vec<alcedo_core::Envelope> {
    fixture
        .envelopes
        .iter()
        .filter(|envelope| envelope.folder_id == folder)
        .cloned()
        .collect()
}

/// State showing the first account's inbox, list delivered (first row open).
fn inbox_state() -> (MockFixture, AppState, FolderId) {
    let fixture = MockFixture::standard(base());
    let inbox = inbox_of(&fixture, 0).id;
    let mut state = state_with(&fixture, ViewKey::Folder { id: inbox });
    state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: folder_list(&fixture, inbox),
            kind: EnvelopeListKind::Folder(inbox),
        },
        &base(),
    );
    (fixture, state, inbox)
}

fn body_ready(id: MessageId, html: &str) -> SyncEvent {
    SyncEvent::BodyReady {
        id,
        html: html.into(),
        text: String::new(),
        cids: Vec::new(),
        attachments: Vec::new(),
        allow_remote_images: false,
        list_unsubscribe: None,
        message_id_hdr: None,
        in_reply_to: None,
        references_hdr: None,
        pgp: PgpStatus::default(),
        attachments_pending: false,
        attachments_failed: false,
    }
}

/// `UiCommand` has no `PartialEq`; compare by its serialised form.
fn json(command: &UiCommand) -> serde_json::Value {
    serde_json::to_value(command).expect("commands serialise")
}

fn sent(out: &Outcome, command: UiCommand) -> bool {
    out.commands.iter().any(|c| json(c) == json(&command))
}

fn sent_exactly(out: &Outcome, commands: Vec<UiCommand>) -> bool {
    out.commands.iter().map(json).collect::<Vec<_>>()
        == commands.iter().map(json).collect::<Vec<_>>()
}

fn reader_patch(out: &Outcome) -> Option<&crate::contract::ReaderDto> {
    out.patches.iter().rev().find_map(|patch| match patch {
        PatchKind::Reader { reader } => reader.as_ref(),
        _ => None,
    })
}

fn stored_documents(out: &Outcome) -> Vec<&crate::mail_document::PreparedDocument> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::StoreDocument { document, .. } => Some(document),
            _ => None,
        })
        .collect()
}

#[test]
fn replaced_list_for_other_folder_is_ignored() {
    let (fixture, mut state, inbox) = inbox_state();
    let before = state.list_meta();
    let sent = fixture.folders[0]
        .1
        .iter()
        .find(|f| f.special == SpecialUse::Sent)
        .unwrap()
        .id;
    let out = state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: folder_list(&fixture, sent),
            kind: EnvelopeListKind::Folder(sent),
        },
        &base(),
    );
    assert!(out.patches.is_empty());
    assert_eq!(state.list_meta(), before);
    // Nor does the unified inbox's list while a folder is on screen.
    let out = state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: Vec::new(),
            kind: EnvelopeListKind::UnifiedInbox,
        },
        &base(),
    );
    assert!(out.patches.is_empty());
    assert_eq!(state.list.len(), folder_list(&fixture, inbox).len());
}

#[test]
fn first_message_opens_when_list_arrives() {
    let fixture = MockFixture::standard(base());
    let inbox = inbox_of(&fixture, 0).id;
    let mut state = state_with(&fixture, ViewKey::Folder { id: inbox });
    let out = state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: folder_list(&fixture, inbox),
            kind: EnvelopeListKind::Folder(inbox),
        },
        &base(),
    );
    let first = state.list.get(0).unwrap().id;
    assert_eq!(state.open_id(), Some(first));
    assert!(sent(&out, UiCommand::OpenMessage(first)));
    assert_eq!(reader_patch(&out).map(|r| r.id), Some(first));
}

#[test]
fn opening_a_message_marks_it_read_and_prefetches_the_next() {
    let (_, mut state, _) = inbox_state();
    let unread = (0..state.list.len())
        .map(|i| state.list.get(i).unwrap().clone())
        .find(|envelope| !envelope.seen && Some(envelope.id) != state.open_id())
        .expect("fixture has another unread message");
    let index = state.list.position(unread.id).unwrap();
    let out = state.apply_intent(click(unread.id), &base()).unwrap();
    assert!(sent(
        &out,
        UiCommand::SetFlag {
            id: unread.id,
            seen: Some(true),
            flagged: None,
        }
    ));
    assert!(state.list.find(unread.id).unwrap().seen);
    let expected_next = state
        .list
        .get(index + 1)
        .or_else(|| state.list.get(index - 1))
        .unwrap()
        .id;
    assert!(sent(&out, UiCommand::PrefetchMessage(expected_next)));
}

#[test]
fn appended_envelopes_merge_in_date_order() {
    let fixture = MockFixture::standard(base());
    let mut state = state_with(&fixture, ViewKey::Everything);
    let first_inbox = inbox_of(&fixture, 0).id;
    let second_inbox = inbox_of(&fixture, 1).id;
    state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: folder_list(&fixture, first_inbox),
            kind: EnvelopeListKind::UnifiedInbox,
        },
        &base(),
    );
    let mut second = folder_list(&fixture, second_inbox);
    // The engine resends the folder's whole list; send it twice to check
    // rows are swapped, not added again.
    for _ in 0..2 {
        state.apply_event(
            SyncEvent::EnvelopesAppended {
                folder: second_inbox,
                envelopes: second.clone(),
            },
            &base(),
        );
    }
    let expected = folder_list(&fixture, first_inbox).len() + second.len();
    assert_eq!(state.list.len(), expected);
    let dates: Vec<_> = (0..state.list.len())
        .map(|i| state.list.get(i).unwrap().date)
        .collect();
    assert!(
        dates.windows(2).all(|pair| pair[0] >= pair[1]),
        "newest first"
    );

    // A newer message arriving in that inbox lands at the top.
    let mut newest = second[0].clone();
    newest.id = MessageId(9_999);
    newest.date = base() + chrono::Duration::minutes(5);
    second.push(newest);
    state.apply_event(
        SyncEvent::EnvelopesAppended {
            folder: second_inbox,
            envelopes: second,
        },
        &base(),
    );
    assert_eq!(state.list.get(0).unwrap().id, MessageId(9_999));
}

#[test]
fn appended_envelopes_of_a_non_inbox_folder_stay_out_of_everything() {
    let fixture = MockFixture::standard(base());
    let mut state = state_with(&fixture, ViewKey::Everything);
    let sent = fixture.folders[0]
        .1
        .iter()
        .find(|f| f.special == SpecialUse::Sent)
        .unwrap()
        .id;
    let out = state.apply_event(
        SyncEvent::EnvelopesAppended {
            folder: sent,
            envelopes: folder_list(&fixture, sent),
        },
        &base(),
    );
    assert!(out.patches.is_empty());
    assert_eq!(state.list.len(), 0);
}

#[test]
fn updated_envelope_patches_row_in_place() {
    let (_, mut state, _) = inbox_state();
    let target = state.list.get(2).unwrap().clone();
    let version = state.list.version();
    let mut changed = target.clone();
    changed.flagged = !target.flagged;
    let out = state.apply_event(SyncEvent::EnvelopeUpdated(changed), &base());
    assert_eq!(
        state.list.position(target.id),
        Some(2),
        "row keeps its place"
    );
    assert_eq!(state.list.get(2).unwrap().flagged, !target.flagged);
    assert!(state.list.version() > version);
    assert!(
        out.patches
            .iter()
            .any(|p| matches!(p, PatchKind::ListChanged { .. }))
    );
}

#[test]
fn removed_envelope_moves_selection_to_neighbour() {
    let (_, mut state, _) = inbox_state();
    let middle = state.list.get(1).unwrap().id;
    let below = state.list.get(2).unwrap().id;
    state.apply_intent(click(middle), &base()).unwrap();
    let out = state.apply_event(SyncEvent::EnvelopeRemoved { id: middle }, &base());
    assert_eq!(state.open_id(), Some(below));
    assert!(sent(&out, UiCommand::OpenMessage(below)));

    // At the bottom, the row above takes over.
    let last = state.list.get(state.list.len() - 1).unwrap().id;
    let above = state.list.get(state.list.len() - 2).unwrap().id;
    state.apply_intent(click(last), &base()).unwrap();
    state.apply_event(SyncEvent::EnvelopeRemoved { id: last }, &base());
    assert_eq!(state.open_id(), Some(above));
}

#[test]
fn unread_counts_update_folder_badges() {
    let fixture = MockFixture::standard(base());
    let mut state = state_with(&fixture, ViewKey::Everything);
    let account = fixture.accounts[0].id;
    let out = state.apply_event(
        SyncEvent::UnreadCounts {
            account,
            inbox: 4,
            total: 9,
        },
        &base(),
    );
    let Some(PatchKind::Unread { unread }) = out.patches.first() else {
        panic!("expected an unread patch, got {:?}", out.patches);
    };
    assert_eq!(unread.len(), 1);
    assert_eq!(
        (unread[0].account, unread[0].inbox, unread[0].total),
        (account, 4, 9)
    );
    // Folder rows take their badge from the folder list the engine sends.
    let mut folders = fixture.folders[0].1.clone();
    folders.iter_mut().for_each(|f| f.unread = 7);
    let out = state.apply_event(SyncEvent::FoldersUpdated { account, folders }, &base());
    let Some(PatchKind::FolderTree { tree }) = out.patches.first() else {
        panic!("expected a folder tree patch");
    };
    assert!(tree.nodes.iter().all(|node| node.unread == 7));
}

#[test]
fn body_for_closed_message_is_ignored() {
    let (_, mut state, _) = inbox_state();
    let open = state.open_id().unwrap();
    let other = state.list.get(3).unwrap().id;
    assert_ne!(open, other);
    let out = state.apply_event(body_ready(other, "<p>prefetched</p>"), &base());
    assert!(out.patches.is_empty() && out.effects.is_empty());
    assert!(state.reader.as_ref().unwrap().body.is_none());
}

#[test]
fn body_for_open_message_stores_document_and_shows_its_address() {
    let (_, mut state, _) = inbox_state();
    let open = state.open_id().unwrap();
    let out = state.apply_event(body_ready(open, "<p>Hello</p>"), &base());
    let reader = reader_patch(&out).expect("reader patch");
    let url = reader.doc_url.as_deref().expect("document address");
    assert!(url.starts_with(&format!("alcedo-mail://localhost/msg/{}?k=", open.0)));
    let Some((message, key, document)) = out.effects.iter().find_map(|effect| match effect {
        Effect::StoreDocument {
            message,
            key,
            document,
        } => Some((message, key, document)),
        _ => None,
    }) else {
        panic!("expected the document to be stored");
    };
    assert_eq!(*message, open);
    assert!(url.ends_with(key.as_str()));
    assert!(document.html.contains("Hello"));
}

#[test]
fn load_remote_images_reprepares_without_engine_reply() {
    let (_, mut state, _) = inbox_state();
    let open = state.open_id().unwrap();
    let newsletter = &rich_standard_mails()[0].body.html;
    let first = state.apply_event(body_ready(open, newsletter), &base());
    let blocked = reader_patch(&first).unwrap().clone();
    assert!(blocked.has_blocked_remote_images);
    assert!(
        !stored_documents(&first)[0]
            .html
            .contains(NEWSLETTER_IMAGE_URL)
    );

    let out = state
        .apply_intent(Intent::LoadRemoteImages { id: open }, &base())
        .unwrap();
    assert!(sent_exactly(&out, vec![UiCommand::LoadRemoteImages(open)]));
    let allowed = reader_patch(&out).expect("new reader patch without engine reply");
    assert!(!allowed.has_blocked_remote_images);
    assert_ne!(allowed.doc_url, blocked.doc_url, "frame must reload");
    let documents = stored_documents(&out);
    assert!(documents[0].allows_remote_images);
    assert!(documents[0].html.contains(NEWSLETTER_IMAGE_URL));
}

#[test]
fn sender_allowed_elsewhere_reloads_the_open_document() {
    let (_, mut state, _) = inbox_state();
    let open = state.open_id().unwrap();
    let sender = state.list.find(open).unwrap().from[0].email.to_uppercase();
    let newsletter = &rich_standard_mails()[0].body.html;
    state.apply_event(body_ready(open, newsletter), &base());
    let out = state.apply_event(
        SyncEvent::RemoteImageSendersChanged {
            emails: vec![sender],
        },
        &base(),
    );
    assert!(!reader_patch(&out).unwrap().has_blocked_remote_images);
    // The same list again changes nothing.
    let sender = state.list.find(open).unwrap().from[0].email.clone();
    let again = state.apply_event(
        SyncEvent::RemoteImageSendersChanged {
            emails: vec![sender],
        },
        &base(),
    );
    assert!(again.effects.is_empty());
}

#[test]
fn always_load_from_asks_the_engine_and_shows_images_at_once() {
    let (_, mut state, _) = inbox_state();
    let open = state.open_id().unwrap();
    let sender = state.list.find(open).unwrap().from[0].email.clone();
    state.apply_event(
        body_ready(open, &rich_standard_mails()[0].body.html),
        &base(),
    );
    let out = state
        .apply_intent(
            Intent::AlwaysLoadFrom {
                emails: vec![format!("  {sender} ")],
            },
            &base(),
        )
        .unwrap();
    assert!(sent_exactly(
        &out,
        vec![UiCommand::SetSenderRemoteImages {
            emails: vec![sender.to_ascii_lowercase()],
            allow: true,
        }]
    ));
    assert!(!reader_patch(&out).unwrap().has_blocked_remote_images);
    assert_eq!(
        state
            .apply_intent(
                Intent::AlwaysLoadFrom {
                    emails: vec![" ".into()]
                },
                &base()
            )
            .unwrap_err(),
        IntentError::NoSenderAddress
    );
}

#[test]
fn attachments_in_body_show_as_chips_and_mark_the_row() {
    let (_, mut state, _) = inbox_state();
    let open = state.open_id().unwrap();
    state.list.edit(open, |e| e.has_attachments = false);
    let mut event = body_ready(open, "<p>files</p>");
    if let SyncEvent::BodyReady { attachments, .. } = &mut event {
        attachments.push(BodyAttachment {
            filename: "contract.pdf".into(),
            mime: "application/pdf".into(),
            sha256: "ab".into(),
            size: 48_213,
        });
    }
    let out = state.apply_event(event, &base());
    let reader = reader_patch(&out).unwrap();
    assert_eq!(reader.attachments[0].name, "contract.pdf");
    // GNOME's reader chips count 1024 to a KB (`format_part_size`).
    assert_eq!(reader.attachments[0].size_label, "47 KB");
    assert_eq!(reader.attachments[0].kind, AttachmentKindDto::Pdf);
    assert!(state.list.find(open).unwrap().has_attachments);
}

#[test]
fn open_link_lets_only_web_and_mail_links_out() {
    let (_, mut state, _) = inbox_state();
    let open = |state: &mut AppState, url: &str| {
        state.apply_intent(Intent::OpenLink { url: url.into() }, &base())
    };
    let out = open(&mut state, "https://example.com/a?b=c").unwrap();
    assert!(
        matches!(&out.effects[..], [Effect::OpenExternal { url }] if url == "https://example.com/a?b=c")
    );
    // A mail link starts a message instead: nothing is left to the host.
    let out = open(&mut state, "mailto:ada@example.com").unwrap();
    assert!(out.effects.is_empty());
    for refused in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "alcedo-mail://localhost/msg/1",
    ] {
        assert!(matches!(
            open(&mut state, refused),
            Err(IntentError::LinkSchemeRefused { .. })
        ));
    }
    assert_eq!(
        open(&mut state, "not a url").unwrap_err(),
        IntentError::InvalidLink
    );
}

/// A state with a mail open that has one honest and one misleading link.
fn state_with_a_misleading_link() -> AppState {
    let (_, mut state, _) = inbox_state();
    let open = state.open_id().unwrap();
    let html = r#"<p><a href="https://shop.example/">shop.example</a>
        <a href="https://evil.example/in?a=1&amp;b=x|y">bank.example</a>
        <a href="mailto:thief@evil.example">help@bank.example</a></p>"#;
    state.apply_event(body_ready(open, html), &base());
    state
}

fn open_link(state: &mut AppState, url: &str) -> Outcome {
    state
        .apply_intent(Intent::OpenLink { url: url.into() }, &base())
        .unwrap()
}

fn answer(state: &mut AppState, id: u32, accept: bool) -> Outcome {
    let intent = Intent::AnswerConfirm {
        id,
        accept,
        date: None,
        other: false,
    };
    state.apply_intent(intent, &base()).unwrap()
}

#[test]
fn link_naming_another_address_is_asked_about_with_the_real_one() {
    let mut state = state_with_a_misleading_link();
    // As the webview reports it, with the bar escaped.
    let out = open_link(&mut state, "https://evil.example/in?a=1&b=x%7Cy");
    assert!(out.effects.is_empty(), "nothing opens before the answer");
    let question = state.confirm_dto().expect("asked");
    assert_eq!(
        question.body,
        "The link’s text says bank.example, but it goes to evil.example."
    );
    assert_eq!(
        question.detail.as_deref(),
        Some("https://evil.example/in?a=1&b=x%7Cy")
    );
    assert!(!question.is_destructive);
}

/// Review finding 10: a link written with an internationalised host and
/// escapes still asks, whichever way the webview reports it.
#[test]
fn a_link_with_an_idn_host_and_odd_escapes_still_asks() {
    let (_, mut state, _) = inbox_state();
    let open = state.open_id().unwrap();
    let html = "<p><a href=\"https://b\u{fc}cher.example/%7Euser/a%2fb?q=%C3%A9\">www.shop.invalid</a></p>";
    state.apply_event(body_ready(open, html), &base());
    for reported in [
        // Punycode host, `~` and upper-case escapes, as a webview may say it.
        "https://xn--bcher-kva.example/~user/a%2Fb?q=%C3%A9",
        "https://xn--bcher-kva.example/%7Euser/a%2fb?q=%C3%A9",
        "https://b\u{fc}cher.example/%7Euser/a%2fb?q=%C3%A9",
    ] {
        let out = open_link(&mut state, reported);
        assert!(out.effects.is_empty(), "{reported} opened without asking");
        let question = state.confirm_dto().expect("asked");
        assert!(question.body.contains("goes to"), "{}", question.body);
        answer(&mut state, question.id, false);
    }
}

#[test]
fn cancelled_link_question_opens_nothing() {
    let mut state = state_with_a_misleading_link();
    open_link(&mut state, "https://evil.example/in?a=1&b=x%7Cy");
    let id = state.confirm_dto().unwrap().id;
    let out = answer(&mut state, id, false);
    assert!(out.effects.is_empty());
    assert!(state.confirm_dto().is_none());
}

#[test]
fn accepted_link_question_opens_the_address_asked_about() {
    let mut state = state_with_a_misleading_link();
    open_link(&mut state, "mailto:thief@evil.example");
    let question = state.confirm_dto().unwrap();
    assert!(question.body.contains("goes to thief@evil.example"));
    let out = answer(&mut state, question.id, true);
    assert!(out.effects.is_empty());
    assert_eq!(to_chips(&state), ["thief@evil.example"]);
}

/// The chips in To of the composer on screen.
fn to_chips(state: &AppState) -> Vec<String> {
    let composer = state.snapshot(0, &base()).composer.expect("a composer");
    assert!(composer.is_shown);
    composer
        .to
        .chips
        .into_iter()
        .map(|chip| chip.text)
        .collect()
}

#[test]
fn a_mail_link_starts_a_message_to_its_address() {
    let (_, mut state, _) = inbox_state();
    state
        .apply_intent(
            Intent::OpenLink {
                url: "mailto:ada@example.com?subject=Hi".into(),
            },
            &base(),
        )
        .unwrap();
    assert_eq!(to_chips(&state), ["ada@example.com"]);
}

#[test]
fn link_whose_text_matches_opens_without_a_question() {
    let mut state = state_with_a_misleading_link();
    let out = open_link(&mut state, "https://shop.example/");
    assert!(matches!(&out.effects[..], [Effect::OpenExternal { .. }]));
    assert!(state.confirm_dto().is_none());
}

#[test]
fn select_view_asks_for_the_list_and_remembers_it() {
    let (fixture, mut state, _) = inbox_state();
    let out = state
        .apply_intent(
            Intent::SelectView {
                view: ViewKey::Everything,
            },
            &base(),
        )
        .unwrap();
    assert!(matches!(
        out.commands[..],
        [UiCommand::SelectUnifiedInbox {
            mode: MessageListMode::Flat
        }]
    ));
    assert_eq!(state.list.len(), 0);
    assert!(state.reader.is_none());
    assert!(out.effects.iter().any(|e| matches!(
        e,
        Effect::SaveSettings { settings } if settings.last_folder == Some(LastFolder::Everything)
    )));
    let _ = fixture;
    assert_eq!(
        state
            .apply_intent(
                Intent::SelectView {
                    view: ViewKey::Folder {
                        id: FolderId(424_242)
                    }
                },
                &base()
            )
            .unwrap_err(),
        IntentError::UnknownFolder
    );
}

#[test]
fn arrow_keys_open_the_next_and_previous_rows() {
    let (_, mut state, _) = inbox_state();
    assert_eq!(state.selected_index(), Some(0));
    run(&mut state, "win.mail-next-message");
    assert_eq!(state.selected_index(), Some(1));
    run(&mut state, "win.mail-previous-message");
    assert_eq!(state.selected_index(), Some(0));
    // Already at the top: nothing to open.
    let out = run(&mut state, "win.mail-previous-message");
    assert!(out.commands.is_empty());
    assert_eq!(state.selected_index(), Some(0));
}

#[test]
fn a_removed_account_is_no_longer_the_chosen_one() {
    let (fixture, mut state, _) = inbox_state();
    let removed = fixture.accounts[0].id;
    state
        .apply_intent(
            Intent::SelectView {
                view: ViewKey::Everything,
            },
            &base(),
        )
        .unwrap();
    assert_eq!(state.settings.last_account, Some(removed));

    let out = state.apply_event(SyncEvent::AccountRemoved(removed), &base());

    assert_eq!(state.settings.last_account, None);
    assert!(out.effects.iter().any(|effect| matches!(
        effect,
        Effect::SaveSettings { settings } if settings.last_account.is_none()
    )));
}

#[test]
fn choosing_a_folder_saves_its_account_with_the_view_once() {
    let (fixture, mut state, _) = inbox_state();
    let second = inbox_of(&fixture, 1);
    let out = state
        .apply_intent(
            Intent::SelectView {
                view: ViewKey::Folder { id: second.id },
            },
            &base(),
        )
        .unwrap();
    let saves: Vec<&SettingsDto> = out
        .effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::SaveSettings { settings } => Some(settings.as_ref()),
            _ => None,
        })
        .collect();
    assert_eq!(saves.len(), 1);
    assert_eq!(saves[0].last_account, Some(second.account_id));
}

#[test]
fn account_removed_leaves_its_folder() {
    let (fixture, mut state, _) = inbox_state();
    let out = state.apply_event(SyncEvent::AccountRemoved(fixture.accounts[0].id), &base());
    assert_eq!(state.view, ViewKey::Everything);
    assert!(
        out.commands
            .iter()
            .any(|c| matches!(c, UiCommand::SelectUnifiedInbox { .. }))
    );
    assert!(
        out.patches
            .iter()
            .any(|p| matches!(p, PatchKind::FolderTreeRemoved { .. }))
    );
}

/// GNOME lists every account in the folder pane, folders or not: an account
/// whose login the server refused has none, and its heading still shows.
#[test]
fn an_account_added_with_no_folders_is_in_the_folder_pane() {
    let fixture = MockFixture::standard(base());
    let mut state = state_with(&fixture, ViewKey::Everything);
    let mut account = fixture.accounts[0].clone();
    account.id = AccountId(uuid::Uuid::from_u128(0xada));
    account.email = "ada@mail.example".into();

    let out = state.apply_event(SyncEvent::AccountAdded(account.clone()), &base());

    let tree = out.patches.iter().find_map(|patch| match patch {
        PatchKind::FolderTree { tree } if tree.account == account.id => Some(tree),
        _ => None,
    });
    let tree = tree.expect("a tree for the new account");
    assert!(tree.nodes.is_empty());
    assert!(!tree.collapsed);
    // The same as a new window would draw from the snapshot.
    let snapshot = state.snapshot(0, &base());
    assert!(snapshot.folder_trees.contains(tree));

    // A changed account sends no tree: its folders are as they were.
    let out = state.apply_event(SyncEvent::AccountUpdated(account), &base());
    assert!(
        !out.patches
            .iter()
            .any(|patch| matches!(patch, PatchKind::FolderTree { .. }))
    );
}

#[test]
fn collapsing_a_folder_hides_its_children_and_is_saved() {
    let fixture = MockFixture::standard(base());
    let mut state = state_with(&fixture, ViewKey::Everything);
    let (account, folders) = &fixture.folders[0];
    let parent = folders
        .iter()
        .find(|f| {
            folders.iter().any(|c| {
                c.imap_name
                    .starts_with(&format!("{}{}", f.imap_name, f.delimiter))
            })
        })
        .expect("fixture has a nested folder");
    let visible_before = state.folder_tree_dto(*account).nodes.len();
    let out = state
        .apply_intent(
            Intent::ToggleFolder {
                account: *account,
                path: parent.imap_name.clone(),
            },
            &base(),
        )
        .unwrap();
    let Some(PatchKind::FolderTree { tree }) = out.patches.first() else {
        panic!("expected a folder tree patch");
    };
    assert!(tree.nodes.len() < visible_before);
    assert!(
        out.effects
            .iter()
            .any(|e| matches!(e, Effect::SaveSettings { .. }))
    );
}

#[test]
fn sign_in_notice_shows_until_the_account_syncs_again() {
    let fixture = MockFixture::standard(base());
    let mut state = state_with(&fixture, ViewKey::Everything);
    let account = fixture.accounts[0].id;
    let out = state.apply_event(
        SyncEvent::AuthRequired {
            account,
            message: "Sign in again".into(),
        },
        &base(),
    );
    assert!(
        matches!(&out.patches[..], [PatchKind::AuthRequired { notices }, PatchKind::Toasts { toasts }, PatchKind::AuthBanner { banner: Some(_) }, PatchKind::AccountPicker { picker: Some(_) }]
            if notices.len() == 1 && toasts[0].text.ends_with("is offline — reconnect required"))
    );
    let out = state.apply_event(
        SyncEvent::Status {
            account,
            text: "IDLE".into(),
        },
        &base(),
    );
    assert!(
        out.patches
            .iter()
            .any(|p| matches!(p, PatchKind::AuthRequired { notices } if notices.is_empty()))
    );
    assert!(
        out.patches
            .iter()
            .any(|p| matches!(p, PatchKind::AuthBanner { banner: None }))
    );
    assert_eq!(state.status_dto().last_sync_text, "Last sync just now");
}

#[test]
fn window_beyond_end_is_clamped() {
    let (_, state, inbox) = inbox_state();
    let total = state.list.len() as u32;
    let view = ViewKey::Folder { id: inbox };
    let tail = state.list_window(view, total - 2, 50, &base());
    assert_eq!(tail.rows.len(), 2);
    let past = state.list_window(view, total + 10, 50, &base());
    assert!(past.rows.is_empty());
    assert_eq!(past.total, total);
    let stale = state.list_window(ViewKey::Everything, 0, 50, &base());
    assert!(stale.rows.is_empty(), "rows only for the view on screen");
    assert_eq!(stale.view, view);
}

#[test]
fn list_window_of_200_rows_is_fast_on_a_50000_message_folder() {
    let fixture = MockFixture::large(50_000, base());
    let inbox = inbox_of(&fixture, 0).id;
    let mut state = state_with(&fixture, ViewKey::Folder { id: inbox });
    state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: fixture.envelopes.clone(),
            kind: EnvelopeListKind::Folder(inbox),
        },
        &base(),
    );
    let view = ViewKey::Folder { id: inbox };
    let started = Instant::now();
    let window = state.list_window(view, 25_000, 200, &base());
    let took = started.elapsed();
    assert_eq!(window.rows.len(), 200);
    // The plan's budget is 5 ms in release builds; debug builds get slack.
    let budget_ms = if cfg!(debug_assertions) { 50 } else { 5 };
    assert!(took.as_millis() < budget_ms, "took {took:?}");
    println!("50,000 rows, newest first: window of 200 {took:?}");

    // A sort is done once, when it changes; a window of it costs the same.
    for column in [
        crate::contract::SortColumn::From,
        crate::contract::SortColumn::Subject,
        crate::contract::SortColumn::Size,
        crate::contract::SortColumn::Date,
    ] {
        let started = Instant::now();
        let intent = Intent::SortBy { column };
        state.apply_intent(intent, &base()).unwrap();
        let sorting = started.elapsed();
        let started = Instant::now();
        let window = state.list_window(view, 25_000, 200, &base());
        let took = started.elapsed();
        assert_eq!(window.rows.len(), 200);
        assert!(took.as_millis() < budget_ms, "{column:?}: took {took:?}");
        println!("sorted by {column:?}: sort {sorting:?}, window of 200 {took:?}");
    }
}

#[test]
fn window_size_is_saved_only_when_it_changes() {
    let mut state = AppState::new(config(), SettingsDto::default());
    let resized = crate::window_state::WindowChanges {
        size: Some((1600, 900)),
        ..Default::default()
    };
    let out = state.remember_window(resized);
    assert!(matches!(
        &out.effects[..],
        [Effect::SaveSettings { settings }] if (settings.window_width, settings.window_height) == (1600, 900)
    ));
    assert!(state.remember_window(resized).effects.is_empty());
}

#[test]
fn account_chip_falls_back_to_initials_of_the_label() {
    let mut fixture = MockFixture::standard(base());
    fixture.accounts[0].avatar_text = String::new();
    fixture.accounts[1].avatar_text = "zq".into();
    let state = state_with(&fixture, ViewKey::Everything);
    let snapshot = state.snapshot(0, &base());
    let label = fixture.accounts[0].label().to_string();
    assert_eq!(
        snapshot.accounts[0].avatar_text,
        alcedo_core::avatar_from_label(&label)
    );
    assert!(!snapshot.accounts[0].avatar_text.is_empty());
    assert_eq!(snapshot.accounts[1].avatar_text, "ZQ");
}

/// The first row of the first account's inbox, after `change` is announced for
/// that account.
fn first_row_after(change: impl FnOnce(&mut Account)) -> serde_json::Value {
    let (fixture, mut state, inbox) = inbox_state();
    let mut account = fixture.accounts[0].clone();
    change(&mut account);
    state.apply_event(SyncEvent::AccountUpdated(account), &base());
    let window = state.list_window(ViewKey::Folder { id: inbox }, 0, 1, &base());
    serde_json::to_value(&window.rows[0]).unwrap()
}

#[test]
fn row_chip_shows_the_accounts_photo() {
    let row = first_row_after(|account| account.avatar_image = vec![1, 2, 3]);
    assert!(
        row["account_chip"]["photo_url"].is_string(),
        "no photo in {row}"
    );
}

#[test]
fn row_chip_follows_a_changed_account_colour() {
    let row = first_row_after(|account| account.accent_color = "#c01c28".into());
    assert_eq!(row["account_chip"]["accent"], "#c01c28", "in {row}");
}

/// A fresh state restoring `view` from settings, before any engine event.
fn restoring(view: ViewKey) -> AppState {
    let settings = SettingsDto {
        message_list_mode: crate::contract::MessageListMode::Flat,
        last_folder: Some(saved(view)),
        ..SettingsDto::default()
    };
    AppState::new(config(), settings)
}

fn announce_accounts(state: &mut AppState, fixture: &MockFixture) {
    for account in &fixture.accounts {
        state.apply_event(SyncEvent::AccountAdded(account.clone()), &base());
    }
}

fn announce_folders(state: &mut AppState, fixture: &MockFixture, index: usize) -> Outcome {
    let (account, folders) = &fixture.folders[index];
    state.apply_event(
        SyncEvent::FoldersUpdated {
            account: *account,
            folders: folders.clone(),
        },
        &base(),
    )
}

#[test]
fn restored_folder_that_no_longer_exists_falls_back_to_everything() {
    let fixture = MockFixture::standard(base());
    let mut state = restoring(ViewKey::Folder {
        id: FolderId(424_242),
    });
    announce_accounts(&mut state, &fixture);
    let mut last = Outcome::default();
    for index in 0..fixture.folders.len() {
        last = announce_folders(&mut state, &fixture, index);
    }
    assert_eq!(state.view, ViewKey::Everything);
    assert!(sent(
        &last,
        UiCommand::SelectUnifiedInbox {
            mode: MessageListMode::Flat
        }
    ));
}

#[test]
fn restored_folder_waits_until_every_account_sent_its_folders() {
    let fixture = MockFixture::standard(base());
    assert!(fixture.folders.len() > 1, "fixture has two accounts");
    let second_inbox = inbox_of(&fixture, 1).id;
    let mut state = restoring(ViewKey::Folder { id: second_inbox });
    announce_accounts(&mut state, &fixture);
    announce_folders(&mut state, &fixture, 0);
    assert_eq!(state.view, ViewKey::Folder { id: second_inbox });
    let out = announce_folders(&mut state, &fixture, 1);
    assert_eq!(state.view, ViewKey::Folder { id: second_inbox });
    assert!(
        out.commands.is_empty(),
        "no second select for a found folder"
    );
}

#[test]
fn a_viewed_folder_deleted_later_gives_way_to_its_accounts_default() {
    let fixture = MockFixture::standard(base());
    let inbox = inbox_of(&fixture, 0).id;
    let mut state = restoring(ViewKey::Folder { id: inbox });
    announce_accounts(&mut state, &fixture);
    for index in 0..fixture.folders.len() {
        announce_folders(&mut state, &fixture, index);
    }
    // Later the folder disappears (deleted here or elsewhere). GNOME shows
    // the account's default folder, not "Everything".
    let (account, folders) = &fixture.folders[0];
    let without: Vec<_> = folders.iter().filter(|f| f.id != inbox).cloned().collect();
    let fallback = find_default_folder(&without).expect("another folder");
    state.apply_event(
        SyncEvent::FoldersUpdated {
            account: *account,
            folders: without,
        },
        &base(),
    );
    assert_eq!(state.view, ViewKey::Folder { id: fallback });
}

#[test]
fn choosing_a_view_ends_the_restore_check() {
    let fixture = MockFixture::standard(base());
    let first_inbox = inbox_of(&fixture, 0).id;
    let mut state = restoring(ViewKey::Folder {
        id: FolderId(424_242),
    });
    announce_accounts(&mut state, &fixture);
    announce_folders(&mut state, &fixture, 0);
    state
        .apply_intent(
            Intent::SelectView {
                view: ViewKey::Folder { id: first_inbox },
            },
            &base(),
        )
        .unwrap();
    for index in 1..fixture.folders.len() {
        announce_folders(&mut state, &fixture, index);
    }
    assert_eq!(state.view, ViewKey::Folder { id: first_inbox });
}

#[test]
fn always_load_from_accepts_only_the_open_message_sender() {
    let (_, mut state, _) = inbox_state();
    let open = state.open_id().unwrap();
    let sender = state.list.find(open).unwrap().from[0].email.clone();
    let out = state
        .apply_intent(
            Intent::AlwaysLoadFrom {
                emails: vec![sender.clone(), "stranger@elsewhere.invalid".into()],
            },
            &base(),
        )
        .unwrap();
    assert!(sent_exactly(
        &out,
        vec![UiCommand::SetSenderRemoteImages {
            emails: vec![sender.to_ascii_lowercase()],
            allow: true,
        }]
    ));
    assert!(!state.remote_senders.contains("stranger@elsewhere.invalid"));
    assert_eq!(
        state
            .apply_intent(
                Intent::AlwaysLoadFrom {
                    emails: vec!["stranger@elsewhere.invalid".into()]
                },
                &base()
            )
            .unwrap_err(),
        IntentError::NoSenderAddress
    );
}

#[test]
fn only_web_links_are_offered_as_websites() {
    for (url, is_website) in [
        ("https://example.com/a?b=1", true),
        ("HTTP://example.com", true),
        ("mailto:help@example.com", false),
        ("javascript:alert(1)", false),
        ("file:///etc/passwd", false),
        ("about:blank#section", false),
        ("not a link", false),
    ] {
        assert_eq!(super::is_website_link(url), is_website, "{url}");
    }
}
