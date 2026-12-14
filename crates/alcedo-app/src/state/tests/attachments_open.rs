//! The reader's attachments in the state (6.7a): which files an action may
//! name, the risky question and its "Enable", what each outcome tells the
//! person, and which bytes go to the desktop.

use super::*;
use crate::attachment_save::{CorruptReason, SaveError, SaveSummary};
use crate::compose_parts::sha256_of;
use crate::contract::{AttachmentAction, ConfirmDto, SaveAllDto};
use crate::state::desktop::PlatformCall;
use crate::state::desktop::PlatformEvent;
use crate::state::desktop::attachments_open::{
    AttachmentCall, AttachmentEvent, AttachmentOutcome, FileBytes, FileRef,
};
use alcedo_core::{BodyAttachment, CidInline};

const PDF: &[u8] = b"%PDF-1.4 contract";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nphoto";
const DOCX: &[u8] = b"PK\x03\x04brief";

fn attachment(name: &str, mime: &str, bytes: &[u8]) -> BodyAttachment {
    BodyAttachment {
        filename: name.into(),
        mime: mime.into(),
        sha256: sha256_of(bytes),
        size: bytes.len() as u64,
    }
}

fn part(mime: &str, bytes: &[u8], cid: Option<&str>) -> CidInline {
    CidInline {
        sha256: sha256_of(bytes),
        mime: mime.into(),
        bytes: bytes.to_vec(),
        cid: cid.map(Into::into),
    }
}

/// The body of `id` with `attachments` listed and `parts` (files' bytes
/// among them) sent.
fn body_with(id: MessageId, parts: Vec<CidInline>, attachments: Vec<BodyAttachment>) -> SyncEvent {
    let SyncEvent::BodyReady {
        id,
        html,
        text,
        allow_remote_images,
        list_unsubscribe,
        message_id_hdr,
        in_reply_to,
        references_hdr,
        pgp,
        attachments_pending,
        attachments_failed,
        ..
    } = body_ready(id, "<p>Files</p>")
    else {
        unreachable!()
    };
    SyncEvent::BodyReady {
        id,
        html,
        text,
        cids: parts,
        attachments,
        allow_remote_images,
        list_unsubscribe,
        message_id_hdr,
        in_reply_to,
        references_hdr,
        pgp,
        attachments_pending,
        attachments_failed,
    }
}

/// The first account's inbox, first row open, with `risky` as the risky
/// types.
fn open_state(risky: &[&str]) -> (AppState, MessageId) {
    let fixture = MockFixture::standard(base());
    let inbox = inbox_of(&fixture, 0).id;
    let settings = SettingsDto {
        message_list_mode: crate::contract::MessageListMode::Flat,
        last_folder: Some(LastFolder::Folder { id: inbox }),
        risky_attachment_extensions: risky.iter().map(|ext| ext.to_string()).collect(),
        ..SettingsDto::default()
    };
    let mut state = state_from(&fixture, settings);
    state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: folder_list(&fixture, inbox),
            kind: EnvelopeListKind::Folder(inbox),
        },
        &base(),
    );
    let open = state.open_id().expect("the first row is open");
    (state, open)
}

/// The body of `id` with a PDF and a picture attached, both here, and an
/// inline picture besides.
fn files_arrive(state: &mut AppState, id: MessageId) -> Outcome {
    let event = body_with(
        id,
        vec![
            part("image/png", b"\x89PNG\r\n\x1a\ninline", Some("logo")),
            part("application/pdf", PDF, None),
            part("image/png", PNG, None),
        ],
        vec![
            attachment("contract.pdf", "application/pdf", PDF),
            attachment("photo.png", "image/png", PNG),
        ],
    );
    state.apply_event(event, &base())
}

fn act(state: &mut AppState, action: AttachmentAction) -> Outcome {
    state
        .apply_intent(Intent::Attachment { action }, &base())
        .unwrap()
}

fn open(message: MessageId, bytes: &[u8]) -> AttachmentAction {
    AttachmentAction::Open {
        message,
        sha256: sha256_of(bytes),
    }
}

fn file(name: &str, bytes: &[u8]) -> FileRef {
    FileRef {
        sha256: sha256_of(bytes),
        name: name.into(),
    }
}

/// The calls the outcome asks of the desktop's attachment area.
fn calls(out: &Outcome) -> Vec<AttachmentCall> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Platform(PlatformCall::Attachment(call)) => Some(call.clone()),
            _ => None,
        })
        .collect()
}

fn question(state: &AppState) -> Option<ConfirmDto> {
    state.snapshot(0, &base()).confirm
}

fn answer(state: &mut AppState, accept: bool) -> Outcome {
    let id = question(state).expect("a question").id;
    state
        .apply_intent(
            Intent::AnswerConfirm {
                id,
                accept,
                date: None,
                other: false,
            },
            &base(),
        )
        .unwrap()
}

fn toast_texts(state: &AppState) -> Vec<String> {
    state
        .snapshot(0, &base())
        .toasts
        .into_iter()
        .map(|toast| toast.text)
        .collect()
}

fn done(state: &mut AppState, outcome: AttachmentOutcome) -> Outcome {
    state.platform_event(
        PlatformEvent::Attachment(AttachmentEvent::Done(outcome)),
        &base(),
    )
}

fn chip_risky(state: &AppState, name: &str) -> bool {
    let reader = state.reader_dto(&base()).unwrap();
    let chip = reader.attachments.iter().find(|a| a.name == name).unwrap();
    chip.is_risky
}

#[test]
fn the_files_bytes_go_to_the_desktop_and_pictures_stay_inline() {
    let (mut state, id) = open_state(&[]);
    let out = files_arrive(&mut state, id);
    let kept = calls(&out);
    let [AttachmentCall::Keep { message, files }] = kept.as_slice() else {
        panic!("one Keep: {kept:?}");
    };
    assert_eq!(*message, id);
    let hashes: Vec<&str> = files.iter().map(|f| f.sha256.as_str()).collect();
    assert_eq!(hashes, [sha256_of(PDF), sha256_of(PNG)]);
    assert_eq!(
        files[0],
        FileBytes {
            sha256: sha256_of(PDF),
            mime: "application/pdf".into(),
            bytes: PDF.to_vec(),
        }
    );
    // The inline picture, and the attached picture for `/cid/` too.
    let inline: Vec<&str> = out
        .effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::StoreInlineImages { images } => Some(images),
            _ => None,
        })
        .flatten()
        .map(|image| image.sha256.as_str())
        .collect();
    assert_eq!(
        inline,
        [sha256_of(b"\x89PNG\r\n\x1a\ninline"), sha256_of(PNG)]
    );
}

#[test]
fn chips_say_their_type_size_and_what_a_click_does_once_ready() {
    let (mut state, id) = open_state(&[]);
    let out = files_arrive(&mut state, id);
    let reader = reader_patch(&out).expect("the reader is drawn");
    let pdf = &reader.attachments[0];
    assert_eq!(pdf.details, format!("PDF · {}", pdf.size_label));
    assert!(pdf.is_ready && !pdf.is_risky);
    assert_eq!(
        pdf.tooltip.as_deref(),
        Some(
            format!(
                "contract.pdf ({})\nClick to open, right-click to save",
                pdf.details
            )
            .as_str()
        )
    );
    assert_eq!(
        reader.save_all,
        SaveAllDto::Ready {
            tooltip: "Save all 2 attachments to a folder".into()
        }
    );
}

#[test]
fn chip_sizes_read_as_gnomes_chips() {
    let (mut state, id) = open_state(&[]);
    let big = vec![b'x'; 1500];
    let event = body_with(
        id,
        vec![
            part("application/pdf", PDF, None),
            part("text/plain", &big, None),
        ],
        vec![
            attachment("contract.pdf", "application/pdf", PDF),
            attachment("notes.txt", "text/plain", &big),
        ],
    );
    let out = state.apply_event(event, &base());
    let reader = reader_patch(&out).expect("the reader is drawn");
    let sizes: Vec<&str> = reader
        .attachments
        .iter()
        .map(|chip| chip.size_label.as_str())
        .collect();
    // GNOME's reader chips (`format_part_size`): 1024 to a KB, "B" for bytes.
    assert_eq!(sizes, [format!("{} B", PDF.len()).as_str(), "1 KB"]);
}

#[test]
fn chips_wait_for_their_bytes_and_say_so_when_used_early() {
    let (mut state, id) = open_state(&[]);
    let event = body_with(
        id,
        Vec::new(),
        vec![
            attachment("contract.pdf", "application/pdf", PDF),
            attachment("photo.png", "image/png", PNG),
        ],
    );
    let out = state.apply_event(event, &base());
    assert_eq!(
        calls(&out),
        [AttachmentCall::Keep {
            message: id,
            files: Vec::new()
        }],
        "no bytes to keep, and the last message's are dropped"
    );
    let reader = reader_patch(&out).unwrap();
    assert!(
        reader
            .attachments
            .iter()
            .all(|a| !a.is_ready && a.tooltip.is_none())
    );
    assert_eq!(
        reader.save_all,
        SaveAllDto::Loading {
            tooltip: "Attachments are still loading".into()
        }
    );
    let out = act(&mut state, open(id, PDF));
    assert!(calls(&out).is_empty());
    let asked = question(&state).expect("GNOME's Can't open");
    assert_eq!(asked.title, "Can’t open attachment");
    assert_eq!(asked.body, "“contract.pdf” is still downloading");
    answer(&mut state, true);
    let out = act(&mut state, AttachmentAction::SaveAll { message: id });
    assert!(calls(&out).is_empty());
    assert_eq!(toast_texts(&state), ["“contract.pdf” is still downloading"]);
}

#[test]
fn an_action_names_only_the_open_messages_files() {
    let (mut state, id) = open_state(&[]);
    files_arrive(&mut state, id);
    let other = MessageId(id.0 + 1000);
    for action in [
        open(other, PDF),
        AttachmentAction::SaveAll { message: other },
    ] {
        assert_eq!(
            state
                .apply_intent(Intent::Attachment { action }, &base())
                .err(),
            Some(IntentError::UnknownMessage)
        );
    }
    assert_eq!(
        state
            .apply_intent(
                Intent::Attachment {
                    action: open(id, b"not attached")
                },
                &base()
            )
            .err(),
        Some(IntentError::UnknownAttachment)
    );
}

#[test]
fn one_file_has_no_save_all() {
    let (mut state, id) = open_state(&[]);
    state.apply_event(
        body_with(
            id,
            vec![part("application/pdf", PDF, None)],
            vec![attachment("contract.pdf", "application/pdf", PDF)],
        ),
        &base(),
    );
    assert_eq!(
        state.reader_dto(&base()).unwrap().save_all,
        SaveAllDto::Hidden
    );
    assert_eq!(
        state
            .apply_intent(
                Intent::Attachment {
                    action: AttachmentAction::SaveAll { message: id }
                },
                &base()
            )
            .err(),
        Some(IntentError::UnknownAttachment)
    );
}

#[test]
fn a_safe_file_opens_and_saves_at_once_by_the_mails_name() {
    let (mut state, id) = open_state(&[]);
    files_arrive(&mut state, id);
    let out = act(&mut state, open(id, PDF));
    assert_eq!(
        calls(&out),
        [AttachmentCall::Open {
            file: file("contract.pdf", PDF)
        }]
    );
    let out = act(
        &mut state,
        AttachmentAction::Save {
            message: id,
            sha256: sha256_of(PNG),
        },
    );
    assert_eq!(
        calls(&out),
        [AttachmentCall::Save {
            file: file("photo.png", PNG)
        }]
    );
    let out = act(&mut state, AttachmentAction::SaveAll { message: id });
    assert_eq!(
        calls(&out),
        [AttachmentCall::SaveAll {
            files: vec![file("contract.pdf", PDF), file("photo.png", PNG)]
        }]
    );
    assert!(question(&state).is_none());
}

#[test]
fn risky_asks_once_per_file() {
    let (mut state, id) = open_state(&["pdf"]);
    files_arrive(&mut state, id);
    assert!(chip_risky(&state, "contract.pdf"));
    assert!(!chip_risky(&state, "photo.png"));
    let out = act(&mut state, open(id, PDF));
    assert!(calls(&out).is_empty(), "nothing before the answer");
    let asked = question(&state).expect("the risky question");
    assert_eq!(asked.title, "This attachment may be unsafe");
    assert!(asked.body.starts_with("contract.pdf can run code"));
    assert_eq!(
        (asked.accept_label.as_str(), asked.cancel_label.as_str()),
        ("Enable", "Cancel")
    );
    assert!(asked.is_destructive, "GNOME's red Enable");
    let out = answer(&mut state, true);
    assert_eq!(
        calls(&out),
        [AttachmentCall::Open {
            file: file("contract.pdf", PDF)
        }]
    );
    let chip = &reader_patch(&out).unwrap().attachments[0];
    assert!(!chip.is_risky, "the warning goes once enabled");
    // Opened again, or saved: no question any more this run.
    let out = act(&mut state, open(id, PDF));
    assert_eq!(calls(&out).len(), 1);
    assert!(question(&state).is_none());
    let out = act(
        &mut state,
        AttachmentAction::Save {
            message: id,
            sha256: sha256_of(PDF),
        },
    );
    assert_eq!(calls(&out).len(), 1);
}

#[test]
fn cancel_does_nothing_and_asks_again_next_time() {
    let (mut state, id) = open_state(&["pdf"]);
    files_arrive(&mut state, id);
    act(&mut state, open(id, PDF));
    let out = answer(&mut state, false);
    assert!(calls(&out).is_empty());
    assert!(question(&state).is_none());
    assert!(chip_risky(&state, "contract.pdf"));
    act(&mut state, open(id, PDF));
    assert!(question(&state).is_some(), "asked again");
}

#[test]
fn enable_runs_the_action_that_asked() {
    let (mut state, id) = open_state(&["pdf"]);
    files_arrive(&mut state, id);
    act(
        &mut state,
        AttachmentAction::Save {
            message: id,
            sha256: sha256_of(PDF),
        },
    );
    let out = answer(&mut state, true);
    assert_eq!(
        calls(&out),
        [AttachmentCall::Save {
            file: file("contract.pdf", PDF)
        }]
    );
}

#[test]
fn save_all_with_one_risky_file_asks_about_that_one_then_saves_all() {
    let (mut state, id) = open_state(&["png"]);
    files_arrive(&mut state, id);
    let out = act(&mut state, AttachmentAction::SaveAll { message: id });
    assert!(calls(&out).is_empty());
    let asked = question(&state).unwrap();
    assert_eq!(asked.title, "This attachment may be unsafe");
    assert!(asked.body.starts_with("photo.png can run code"));
    let out = answer(&mut state, true);
    assert_eq!(
        calls(&out),
        [AttachmentCall::SaveAll {
            files: vec![file("contract.pdf", PDF), file("photo.png", PNG)]
        }]
    );
}

#[test]
fn save_all_with_several_risky_files_lists_them_one_a_line() {
    let (mut state, id) = open_state(&["png", "pdf"]);
    files_arrive(&mut state, id);
    act(&mut state, AttachmentAction::SaveAll { message: id });
    let asked = question(&state).unwrap();
    assert_eq!(asked.title, "Some attachments may be unsafe");
    assert!(
        asked.body.ends_with("\n\ncontract.pdf\nphoto.png"),
        "{}",
        asked.body
    );
}

#[test]
fn the_risky_question_goes_when_another_message_opens() {
    let (mut state, id) = open_state(&["pdf"]);
    files_arrive(&mut state, id);
    act(&mut state, open(id, PDF));
    assert!(question(&state).is_some());
    let view = state.snapshot(0, &base()).list.view;
    let next = state
        .list_window(view, 0, 5, &base())
        .rows
        .iter()
        .map(|row| row.id)
        .find(|row| *row != id)
        .expect("another row");
    state.apply_intent(click(next), &base()).unwrap();
    assert!(
        question(&state).is_none(),
        "about a message no longer shown"
    );
}

#[test]
fn enable_after_another_message_opened_does_nothing() {
    let (mut state, id) = open_state(&["pdf"]);
    files_arrive(&mut state, id);
    act(&mut state, open(id, PDF));
    let asked = question(&state).unwrap().id;
    let view = state.snapshot(0, &base()).list.view;
    let next = state
        .list_window(view, 0, 5, &base())
        .rows
        .iter()
        .map(|row| row.id)
        .find(|row| *row != id)
        .expect("another row");
    state.apply_intent(click(next), &base()).unwrap();
    let answered = state.apply_intent(
        Intent::AnswerConfirm {
            id: asked,
            accept: true,
            date: None,
            other: false,
        },
        &base(),
    );
    assert!(answered.as_ref().map_or(true, |out| calls(out).is_empty()));
    state.apply_intent(click(id), &base()).unwrap();
    files_arrive(&mut state, id);
    assert!(
        chip_risky(&state, "contract.pdf"),
        "not enabled by a stale answer"
    );
}

#[test]
fn a_type_hidden_by_an_invisible_character_still_asks() {
    let (mut state, id) = open_state(&["exe"]);
    let event = body_with(
        id,
        vec![part("application/octet-stream", DOCX, None)],
        vec![attachment(
            "report.ex\u{200B}e",
            "application/octet-stream",
            DOCX,
        )],
    );
    state.apply_event(event, &base());
    assert!(chip_risky(&state, "report.ex\u{200B}e"));
    act(&mut state, open(id, DOCX));
    assert!(question(&state).is_some(), "saved as report.exe, so asked");
}

#[test]
fn a_corrupt_file_is_not_opened() {
    let (mut state, id) = open_state(&[]);
    files_arrive(&mut state, id);
    let out = done(
        &mut state,
        AttachmentOutcome::NotOpened(SaveError::Corrupt {
            filename: "contract.pdf".into(),
            reason: CorruptReason::HashMismatch,
        }),
    );
    assert!(calls(&out).is_empty());
    let asked = question(&state).expect("GNOME's Can't open");
    assert_eq!(asked.title, "Can’t open attachment");
    assert!(
        asked.body.contains("didn’t download completely"),
        "{}",
        asked.body
    );
    assert_eq!(asked.accept_label, "OK");
    assert_eq!(asked.cancel_label, "", "one button");
    assert!(!asked.is_destructive);
    let out = answer(&mut state, true);
    assert!(calls(&out).is_empty());
    assert!(question(&state).is_none());
}

#[test]
fn each_outcome_is_told_in_gnomes_words() {
    let (mut state, _) = open_state(&[]);
    for (outcome, said) in [
        (AttachmentOutcome::Saved, "Attachment saved"),
        (AttachmentOutcome::SaveFailed, "Could not save attachment"),
        (AttachmentOutcome::CopyFailed, "Could not open attachment"),
        (
            AttachmentOutcome::SavedAll(SaveSummary { saved: 1, total: 3 }),
            "Saved 1 of 3 attachments",
        ),
        (
            AttachmentOutcome::SavedAll(SaveSummary { saved: 2, total: 2 }),
            "2 attachments saved",
        ),
        (
            AttachmentOutcome::NotSaved(SaveError::NotLoaded {
                filename: "a.pdf".into(),
            }),
            "“a.pdf” is still downloading",
        ),
    ] {
        done(&mut state, outcome);
        assert_eq!(toast_texts(&state).last().map(String::as_str), Some(said));
    }
    assert!(question(&state).is_none());
}

#[test]
fn file_names_never_reach_an_info_log() {
    let secret = "Secret plans.pdf";
    let (mut state, id) = open_state(&["pdf"]);
    let logged = crate::attachment_save::tests::logged_at_info_or_above(|| {
        state.apply_event(
            body_with(
                id,
                vec![part("application/pdf", PDF, None)],
                vec![attachment(secret, "application/pdf", PDF)],
            ),
            &base(),
        );
        act(&mut state, open(id, PDF));
        answer(&mut state, true);
        done(
            &mut state,
            AttachmentOutcome::NotOpened(SaveError::Corrupt {
                filename: secret.into(),
                reason: CorruptReason::HashMismatch,
            }),
        );
        answer(&mut state, true);
        done(&mut state, AttachmentOutcome::Saved);
    });
    assert!(
        logged.contains("risky attachment enabled"),
        "it did log: {logged}"
    );
    assert!(!logged.contains("Secret"), "{logged}");
}
