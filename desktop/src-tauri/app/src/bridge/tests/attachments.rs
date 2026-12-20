//! The desktop's attachment area (6.7a) through an idle bridge: each file is
//! checked before it is opened or saved, Open writes a private copy in this
//! run's folder and opens that, Save All never writes over a file. The
//! opener is the recording fake, and dialogs answer a temporary folder.

#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use alcedo_app::attachment_save::{CorruptReason, SaveError, SaveSummary};
use alcedo_app::compose_parts::sha256_of;
use alcedo_app::state::desktop::attachments_open::{
    AttachmentCall, AttachmentEvent, AttachmentOutcome, DesktopFileEvent, FileBytes, FileRef,
};
use alcedo_app::state::desktop::{PlatformCall, PlatformEvent};
use alcedo_core::MessageId;

use super::platform::{Idle, effects, idle_bridge_with};
use crate::bridge::Request;
use crate::platform::fakes::{Call, Recording};
use crate::platform::{PathChosen, SaveDialog, SavePurpose};

const PDF: &[u8] = b"%PDF-1.4 the contract";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nthe photo";

/// A save dialog the person answers at once with `answer` (a folder, or a
/// file in it named as suggested), keeping what it was asked.
struct AnswersIn {
    answer: Option<PathBuf>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl SaveDialog for AnswersIn {
    fn choose_file(&mut self, purpose: SavePurpose, suggested_name: &str, done: PathChosen) {
        let asked = format!("{purpose:?}: {suggested_name}");
        self.asked.lock().unwrap().push(asked);
        done(
            self.answer
                .as_ref()
                .map(|folder| folder.join(suggested_name)),
        );
    }
    fn choose_folder(&mut self, done: PathChosen) {
        self.asked.lock().unwrap().push("<folder>".into());
        done(self.answer.clone());
    }
}

struct Area {
    idle: Idle,
    recording: Recording,
    asked: Arc<Mutex<Vec<String>>>,
    opened_folder: PathBuf,
    _dir: tempfile::TempDir,
}

/// An idle bridge whose copies go to a fresh `opened-attachments` folder and
/// whose dialogs answer `answer`.
fn area(answer: Option<PathBuf>) -> Area {
    let dir = tempfile::tempdir().unwrap();
    let opened_folder = dir.path().join("config/opened-attachments");
    let recording = Recording::default();
    let asked = Arc::default();
    let mut platform = recording.platform();
    platform.save_dialog = Box::new(AnswersIn {
        answer,
        asked: Arc::clone(&asked),
    });
    Area {
        idle: idle_bridge_with(platform, Some(opened_folder.clone())),
        recording,
        asked,
        opened_folder,
        _dir: dir,
    }
}

fn kept(name_bytes: &[(&str, &[u8])]) -> FileBytes {
    let (mime, bytes) = name_bytes[0];
    FileBytes {
        sha256: sha256_of(bytes),
        mime: mime.into(),
        bytes: bytes.to_vec(),
    }
}

fn file(name: &str, bytes: &[u8]) -> FileRef {
    FileRef {
        sha256: sha256_of(bytes),
        name: name.into(),
    }
}

impl Area {
    fn call(&mut self, calls: impl IntoIterator<Item = AttachmentCall>) {
        let calls = calls.into_iter().map(PlatformCall::Attachment);
        self.idle.bridge.carry_out(effects(calls));
    }

    fn keep(&mut self, files: Vec<FileBytes>) {
        self.call([AttachmentCall::Keep {
            message: MessageId(1),
            files,
        }]);
    }

    /// The next thing the area tells itself or the state, handed on to the
    /// bridge as its task would.
    async fn step(&mut self) -> AttachmentEvent {
        let request = tokio::time::timeout(Duration::from_secs(10), self.idle.replies.recv())
            .await
            .expect("the area answers")
            .expect("the bridge is there");
        let Request::Platform(PlatformEvent::Attachment(event)) = &request else {
            panic!("only the attachment area answers");
        };
        let event = event.clone();
        self.idle.bridge.on_request(request);
        event
    }

    fn opened(&self) -> Vec<PathBuf> {
        self.recording
            .calls()
            .into_iter()
            .filter_map(|call| match call {
                Call::Opened(path) => Some(path),
                _ => None,
            })
            .collect()
    }
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// "Add to Calendar" and Accept (task 7.4) open a meeting invite as any
/// file: checked, copied into this run's folder, the copy opened.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_opens_as_a_private_copy() {
    const ICS: &[u8] = b"BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nEND:VCALENDAR\r\n";
    let mut area = area(None);
    area.keep(vec![kept(&[("text/calendar", ICS)])]);
    area.call([AttachmentCall::Open {
        file: file("invite.ics", ICS),
    }]);
    let AttachmentEvent::Desktop(DesktopFileEvent::Copied { path }) = area.step().await else {
        panic!("the copy is written");
    };
    assert_eq!(path.parent(), Some(area.opened_folder.as_path()));
    assert!(path.to_string_lossy().ends_with("_invite.ics"));
    assert_eq!(std::fs::read(&path).unwrap(), ICS);
    assert_eq!(area.opened(), [path]);
}

#[tokio::test(flavor = "multi_thread")]
async fn open_writes_a_private_copy_then_opens() {
    let mut area = area(None);
    area.keep(vec![kept(&[("application/pdf", PDF)])]);
    area.call([AttachmentCall::Open {
        file: file("../Contract: final.pdf", PDF),
    }]);
    let AttachmentEvent::Desktop(DesktopFileEvent::Copied { path }) = area.step().await else {
        panic!("the copy is written");
    };
    let name = format!("{}_Contract__final.pdf", &sha256_of(PDF)[..8]);
    assert_eq!(
        path,
        area.opened_folder.join(name),
        "a cleaned name in the folder"
    );
    assert_eq!(std::fs::read(&path).unwrap(), PDF);
    #[cfg(unix)]
    {
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(&area.opened_folder), 0o700);
    }
    assert_eq!(
        area.opened(),
        [path],
        "the copy, and nothing else, is opened"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_corrupt_file_is_not_opened() {
    let mut area = area(None);
    // Bytes cut short of their hash, and a PDF never decoded from its
    // transfer text (stored under the hash of that text).
    let truncated = FileBytes {
        bytes: PDF[..8].to_vec(),
        ..kept(&[("application/pdf", PDF)])
    };
    let undecoded: &[u8] = b"JVBERi0xLjQgdGhlIGNvbnRyYWN0IGJ1dCBzdGlsbCBpbiBiYXNlNjQ=";
    area.keep(vec![truncated, kept(&[("application/pdf", undecoded)])]);
    for (name, bytes, reason) in [
        ("contract.pdf", PDF, CorruptReason::HashMismatch),
        ("invoice.pdf", undecoded, CorruptReason::UndecodedBase64),
    ] {
        area.call([AttachmentCall::Open {
            file: file(name, bytes),
        }]);
        let refused = AttachmentOutcome::NotOpened(SaveError::Corrupt {
            filename: name.into(),
            reason,
        });
        assert_eq!(area.step().await, AttachmentEvent::Done(refused));
    }
    assert!(area.opened().is_empty());
    assert!(!area.opened_folder.exists(), "no copy written");
    let question = area
        .idle
        .bridge
        .state
        .snapshot(0, &super::fixed_now())
        .confirm;
    assert_eq!(question.unwrap().title, "Can’t open attachment");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_not_kept_is_still_downloading() {
    let mut area = area(None);
    area.call([AttachmentCall::Open {
        file: file("contract.pdf", PDF),
    }]);
    let not_loaded = SaveError::NotLoaded {
        filename: "contract.pdf".into(),
    };
    assert_eq!(
        area.step().await,
        AttachmentEvent::Done(AttachmentOutcome::NotOpened(not_loaded))
    );
    assert!(area.opened().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn save_asks_with_a_clean_name_then_writes_the_checked_bytes() {
    let saved = tempfile::tempdir().unwrap();
    let mut area = area(Some(saved.path().to_path_buf()));
    area.keep(vec![kept(&[("application/pdf", PDF)])]);
    area.call([AttachmentCall::Save {
        file: file("..\\con.pdf", PDF),
    }]);
    let AttachmentEvent::Desktop(DesktopFileEvent::Checked { .. }) = area.step().await else {
        panic!("checked first");
    };
    // An attachment is titled as one, not as a whole message.
    assert_eq!(*area.asked.lock().unwrap(), ["Attachment: _con.pdf"]);
    let AttachmentEvent::Desktop(DesktopFileEvent::SavePathChosen { .. }) = area.step().await
    else {
        panic!("then the dialog");
    };
    assert_eq!(
        area.step().await,
        AttachmentEvent::Done(AttachmentOutcome::Saved)
    );
    assert_eq!(std::fs::read(saved.path().join("_con.pdf")).unwrap(), PDF);
    assert!(area.opened().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_closed_dialog_saves_nothing() {
    let mut area = area(None);
    area.keep(vec![kept(&[("application/pdf", PDF)])]);
    area.call([AttachmentCall::Save {
        file: file("contract.pdf", PDF),
    }]);
    area.step().await;
    let AttachmentEvent::Desktop(DesktopFileEvent::SavePathChosen { path: None, .. }) =
        area.step().await
    else {
        panic!("closed");
    };
    // Nothing more: no toast, no write.
    let quiet = tokio::time::timeout(Duration::from_millis(200), area.idle.replies.recv()).await;
    assert!(quiet.is_err(), "nothing after a closed dialog");
    assert!(
        area.idle
            .bridge
            .state
            .snapshot(0, &super::fixed_now())
            .toasts
            .is_empty()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_save_asks_no_dialog() {
    let mut area = area(None);
    area.call([AttachmentCall::SaveAll {
        files: vec![file("contract.pdf", PDF), file("photo.png", PNG)],
    }]);
    let AttachmentEvent::Desktop(DesktopFileEvent::Checked { items, .. }) = area.step().await
    else {
        panic!("checked");
    };
    let not_loaded = SaveError::NotLoaded {
        filename: "contract.pdf".into(),
    };
    assert_eq!(items, Err(not_loaded));
    assert!(area.asked.lock().unwrap().is_empty());
    let toasts = area
        .idle
        .bridge
        .state
        .snapshot(0, &super::fixed_now())
        .toasts;
    assert_eq!(toasts[0].text, "“contract.pdf” is still downloading");
}

#[tokio::test(flavor = "multi_thread")]
async fn save_all_skips_existing_names() {
    let saved = tempfile::tempdir().unwrap();
    std::fs::write(saved.path().join("contract.pdf"), b"mine").unwrap();
    let mut area = area(Some(saved.path().to_path_buf()));
    area.keep(vec![
        kept(&[("application/pdf", PDF)]),
        kept(&[("image/png", PNG)]),
    ]);
    area.call([AttachmentCall::SaveAll {
        files: vec![file("contract.pdf", PDF), file("photo.png", PNG)],
    }]);
    area.step().await;
    area.step().await;
    assert_eq!(*area.asked.lock().unwrap(), ["<folder>"]);
    assert_eq!(
        area.step().await,
        AttachmentEvent::Done(AttachmentOutcome::SavedAll(SaveSummary {
            saved: 2,
            total: 2
        }))
    );
    let folder = saved.path();
    assert_eq!(std::fs::read(folder.join("contract.pdf")).unwrap(), b"mine");
    assert_eq!(std::fs::read(folder.join("contract_1.pdf")).unwrap(), PDF);
    assert_eq!(std::fs::read(folder.join("photo.png")).unwrap(), PNG);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_outside_the_folder_is_never_opened() {
    let mut area = area(None);
    let elsewhere = PlatformEvent::Attachment(AttachmentEvent::Desktop(DesktopFileEvent::Copied {
        path: PathBuf::from("/usr/bin/sh"),
    }));
    area.idle.bridge.on_request(Request::Platform(elsewhere));
    assert!(area.opened().is_empty());
}
