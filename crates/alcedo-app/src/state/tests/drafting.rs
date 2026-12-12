//! Keeping the message being written: the file on this computer, the copy in
//! the Drafts folder, opening a draft from that folder, and the drafts a crash
//! left.

use alcedo_core::{ComposeDraft, SpecialUse};

use super::session::{Session, shown_windows};
use super::*;
use crate::attachment_reader::{FileRead, ReadFile};
use crate::compose_draft_store::RecoveredDraft;
use crate::contract::{BodyFormat, ComposerChange, ComposerDto};

const ADA: usize = 0;
const BEA: usize = 1;

fn composer(session: &Session) -> Option<ComposerDto> {
    session.state.snapshot(0, &base()).composer
}

fn open(session: &Session) -> ComposerDto {
    composer(session).expect("a composer")
}

fn write(session: &mut Session, subject: &str, text: &str) -> u32 {
    session.apply(Intent::ComposeNew { to: None });
    let id = open(session).id;
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::Subject {
            value: subject.into(),
        },
    });
    session.apply(Intent::ComposerBody {
        id,
        body: text.into(),
        format: BodyFormat::Plain,
    });
    id
}

fn attach(session: &mut Session, id: u32, name: &str, bytes: &[u8]) -> Outcome {
    let files: Vec<FileRead> = vec![Ok(ReadFile {
        name: name.into(),
        bytes: bytes.to_vec(),
    })];
    let out = session.state.files_read(id, false, files);
    session.unsent.extend(out.commands.iter().cloned());
    out
}

fn drafts_view(session: &Session, index: usize) -> ViewKey {
    let account = session.state.accounts[index].id;
    let folder = session.state.folders[&account]
        .iter()
        .find(|folder| folder.special == SpecialUse::Drafts)
        .expect("a Drafts folder");
    ViewKey::Folder { id: folder.id }
}

fn go(session: &mut Session, view: ViewKey) {
    session.apply(Intent::SelectView { view });
    session.answer();
}

fn local_saves(out: &Outcome) -> Vec<&crate::compose_draft_store::LocalDraft> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::SaveLocalDraft { local, .. } => Some(&**local),
            _ => None,
        })
        .collect()
}

fn clears_local(out: &Outcome) -> bool {
    out.effects
        .iter()
        .any(|effect| matches!(effect, Effect::ClearLocalDraft { .. }))
}

fn sent_saves(out: &Outcome) -> Vec<ComposeDraft> {
    out.commands
        .iter()
        .filter_map(|command| match command {
            UiCommand::SaveImapDraft(draft) => Some(draft.clone()),
            _ => None,
        })
        .collect()
}

fn deletes(commands: &[UiCommand]) -> usize {
    commands
        .iter()
        .filter(|command| matches!(command, UiCommand::DeleteImapDraft { .. }))
        .count()
}

/// Run the pause, send the save, and let the engine answer.
fn save_to_drafts(session: &mut Session, id: u32) -> Vec<Outcome> {
    let out = session.state.autosave_imap(id);
    session.unsent.extend(out.commands.iter().cloned());
    session.answer()
}

fn any_clears_local(outcomes: &[Outcome]) -> bool {
    outcomes.iter().any(clears_local)
}

fn status(session: &Session) -> String {
    open(session).status
}

fn stored(draft: &ComposeDraft, session: &Session, index: usize) -> RecoveredDraft {
    let mut draft = draft.clone();
    draft.account_id = session.state.accounts[index].id;
    RecoveredDraft::without_file(draft, Vec::new())
}

fn a_saved_draft(session: &Session, index: usize, subject: &str) -> RecoveredDraft {
    let draft: ComposeDraft = serde_json::from_value(serde_json::json!({
        "account_id": "00000000-0000-0000-0000-000000000001",
        "to": ["sam@client.org"], "cc": [], "bcc": [], "subject": subject,
        "body_text": "Hello Sam", "request_mdn": false, "tracking_pixel_url": null
    }))
    .unwrap();
    stored(&draft, session, index)
}

// --- the pauses and the file on this computer ---

#[test]
fn each_change_to_the_message_asks_for_the_pauses() {
    let mut session = Session::inbox();
    session.apply(Intent::ComposeNew { to: None });
    let id = open(&session).id;

    let out = session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::Subject {
            value: "Plan".into(),
        },
    });

    assert!(
        out.effects
            .iter()
            .any(|e| matches!(e, Effect::AutosaveSoon { composer } if *composer == id))
    );
}

#[test]
fn the_file_holds_the_fields_the_body_and_the_bytes_of_a_file_once() {
    let mut session = Session::inbox();
    let id = write(&mut session, "Plan", "Hello Sam");
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::To {
            value: "sam@client.org".into(),
        },
    });
    attach(&mut session, id, "report.pdf", b"%PDF bytes");

    let first = session.state.autosave_local(id);
    let second = session.state.autosave_local(id);

    let saved = local_saves(&first);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].draft.subject, "Plan");
    assert_eq!(saved[0].draft.body_text, "Hello Sam");
    assert_eq!(saved[0].draft.to, ["sam@client.org"]);
    assert_eq!(saved[0].files.len(), 1);
    assert_eq!(saved[0].files[0].filename, "report.pdf");
    assert_eq!(saved[0].fresh.len(), 1);
    assert_eq!(saved[0].fresh[0].bytes, b"%PDF bytes");
    assert!(
        local_saves(&second)[0].fresh.is_empty(),
        "the store has the bytes already"
    );
}

#[test]
fn a_message_with_nothing_in_it_has_no_file() {
    let mut session = Session::inbox();
    session.apply(Intent::ComposeNew { to: None });
    let id = open(&session).id;

    let out = session.state.autosave_local(id);

    assert!(local_saves(&out).is_empty());
    assert!(clears_local(&out));
    assert_eq!(status(&session), "");
}

#[test]
fn the_file_shows_on_the_title_as_kept_on_this_computer() {
    let mut session = Session::inbox();
    let id = write(&mut session, "Plan", "x");

    session.state.autosave_local(id);

    assert_eq!(status(&session), "Draft saved on this computer");
}

#[test]
fn a_pause_that_ends_after_the_message_is_gone_does_nothing() {
    let mut session = Session::inbox();
    let id = write(&mut session, "Plan", "x");
    session.apply(Intent::Delete);
    session.reply(true);

    assert!(session.state.autosave_local(id).effects.is_empty());
    assert!(session.state.autosave_imap(id).commands.is_empty());
}

// --- the Drafts folder ---

#[test]
fn the_message_is_saved_to_drafts_and_the_file_goes_once_the_server_has_it() {
    let mut session = Session::inbox();
    let id = write(&mut session, "Plan", "Hello Sam");
    session.state.autosave_local(id);

    let answers = save_to_drafts(&mut session, id);

    assert!(
        any_clears_local(&answers),
        "the server copy covers the file"
    );
    assert_eq!(status(&session), "Draft saved to Drafts");
    let drafts = drafts_view(&session, ADA);
    go(&mut session, drafts);
    let subjects: Vec<String> = session
        .ids()
        .iter()
        .map(|id| session.state.list.find(*id).unwrap().subject.clone())
        .collect();
    assert_eq!(subjects, ["Plan"]);
}

#[test]
fn a_message_with_nothing_in_it_is_not_saved_to_drafts() {
    let mut session = Session::inbox();
    session.apply(Intent::ComposeNew { to: None });
    let id = open(&session).id;

    assert!(sent_saves(&session.state.autosave_imap(id)).is_empty());
}

#[test]
fn a_refused_save_is_shown_and_the_file_is_kept() {
    let mut session = Session::inbox();
    let id = write(&mut session, "Plan", "Hello");
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::To {
            value: "x@fail.example".into(),
        },
    });
    session.state.autosave_local(id);

    let answers = save_to_drafts(&mut session, id);

    assert!(
        session
            .toast_texts()
            .iter()
            .any(|text| text.starts_with("Couldn't save to Drafts"))
    );
    assert_eq!(
        status(&session),
        "Couldn't save to Drafts — kept on this computer"
    );
    assert!(!any_clears_local(&answers), "the file is all there is");
}

#[test]
fn a_refused_save_is_not_tried_again_until_something_changes() {
    let mut session = Session::inbox();
    let id = write(&mut session, "Plan", "Hello");
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::To {
            value: "x@fail.example".into(),
        },
    });
    session.state.autosave_local(id);

    let answers = save_to_drafts(&mut session, id);

    // Another pause would save to Drafts again, be refused again, and so on.
    assert!(
        !answers
            .iter()
            .flat_map(|out| &out.effects)
            .any(|effect| matches!(effect, Effect::AutosaveSoon { .. })),
        "no new save to Drafts is started by the refusal"
    );
    assert!(
        answers.iter().flat_map(|out| &out.effects).any(
            |effect| matches!(effect, Effect::SaveLocalDraft { composer, .. } if *composer == id)
        ),
        "the file is written once more"
    );
    assert_eq!(
        status(&session),
        "Couldn't save to Drafts — kept on this computer"
    );
}

#[test]
fn a_refused_save_is_written_in_the_activity_log() {
    let mut session = Session::inbox();
    let id = write(&mut session, "Plan", "Hello");
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::To {
            value: "x@fail.example".into(),
        },
    });

    save_to_drafts(&mut session, id);

    session.apply(Intent::OpenActivityLog);
    let log = session
        .state
        .snapshot(0, &base())
        .activity
        .expect("the log");
    assert!(
        log.entries
            .iter()
            .any(|entry| entry.title.starts_with("Couldn't save to Drafts"))
    );
}

#[test]
fn an_edit_made_while_a_save_is_on_its_way_keeps_the_file() {
    let mut session = Session::inbox();
    let id = write(&mut session, "Plan", "Hello");
    session.state.autosave_local(id);
    let sent = session.state.autosave_imap(id);
    session.unsent.extend(sent.commands.iter().cloned());
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::Subject {
            value: "Plan B".into(),
        },
    });
    let newer = session.state.autosave_local(id);
    assert_eq!(local_saves(&newer).len(), 1);

    let answers = session.answer();

    assert!(
        !any_clears_local(&answers),
        "the file holds an edit the server copy lacks"
    );
}

#[test]
fn the_second_save_names_the_first_copy_so_it_is_replaced() {
    let mut session = Session::inbox();
    let id = write(&mut session, "Plan", "Hello");
    save_to_drafts(&mut session, id);
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::Subject {
            value: "Plan B".into(),
        },
    });

    let out = session.state.autosave_imap(id);
    session.unsent.extend(out.commands.iter().cloned());
    session.answer();

    let saves = sent_saves(&out);
    assert!(saves[0].imap_draft.as_ref().is_some_and(|r| r.uid != 0));
    let drafts = drafts_view(&session, ADA);
    go(&mut session, drafts);
    assert_eq!(session.ids().len(), 1, "one copy, not two");
}

#[test]
fn discarding_deletes_the_copy_in_drafts_and_the_file() {
    let mut session = Session::inbox();
    let id = write(&mut session, "Plan", "Hello");
    session.state.autosave_local(id);
    save_to_drafts(&mut session, id);

    session.apply(Intent::Discard { id });
    let out = session.reply(true);

    assert_eq!(deletes(&out.commands), 1);
    assert!(clears_local(&out));
    assert!(composer(&session).is_none());
    session.answer();
    let drafts = drafts_view(&session, ADA);
    go(&mut session, drafts);
    assert!(session.ids().is_empty());
}

#[test]
fn a_late_save_after_a_discard_does_not_bring_the_message_back() {
    let mut session = Session::inbox();
    let id = write(&mut session, "Plan", "Hello");
    session.apply(Intent::Discard { id });
    session.reply(true);

    assert!(session.state.autosave_imap(id).commands.is_empty());
    assert!(composer(&session).is_none());
}

#[test]
fn moving_from_to_another_account_deletes_the_old_accounts_copy() {
    let mut session = Session::inbox();
    let id = write(&mut session, "Plan", "Hello");
    save_to_drafts(&mut session, id);
    let other = session.state.accounts[BEA].id;

    let out = session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::Account { account: other },
    });

    assert_eq!(deletes(&out.commands), 1);
    let next = session.state.autosave_imap(id);
    assert_eq!(sent_saves(&next)[0].account_id, other);
    assert!(
        sent_saves(&next)[0]
            .imap_draft
            .as_ref()
            .is_some_and(|r| r.uid == 0),
        "a new copy, not the old one"
    );
}

#[test]
fn another_accounts_error_leaves_the_file_and_the_title_alone() {
    let mut session = Session::inbox();
    let id = write(&mut session, "Plan", "Hello");
    session.state.autosave_local(id);
    let other = session.state.accounts[BEA].id;

    let out = session.state.apply_event(
        SyncEvent::Error {
            account: Some(other),
            message: "Could not reach the server".into(),
        },
        &base(),
    );

    assert!(!clears_local(&out));
    assert_eq!(status(&session), "Draft saved on this computer");
}

#[test]
fn a_newer_copy_on_the_server_is_told_to_the_person() {
    let mut session = Session::inbox();
    let id = write(&mut session, "Plan", "Hello");
    let out = session.state.autosave_imap(id);
    let mut draft = sent_saves(&out).remove(0);
    draft.imap_draft.as_mut().unwrap().uid = 7;

    session.state.apply_event(
        SyncEvent::ImapDraftSaved {
            account: draft.account_id,
            draft,
            replaced_newer: false,
            removed_missing: false,
            kept_newer: true,
            save_detail: String::new(),
        },
        &base(),
    );

    assert_eq!(session.toast_texts().len(), 1);
}

// --- opening a draft ---

fn with_a_saved_draft() -> (Session, u32) {
    let mut session = Session::inbox();
    let id = write(&mut session, "Plan", "Hello Sam");
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::To {
            value: "sam@client.org".into(),
        },
    });
    attach(&mut session, id, "report.pdf", b"%PDF bytes");
    session.state.autosave_local(id);
    save_to_drafts(&mut session, id);
    session.apply(Intent::Discard { id });
    // Keep the server copy: only the page's composer goes.
    session.state.composing.composer = None;
    session.unsent.clear();
    (session, id)
}

#[test]
fn picking_a_draft_in_the_drafts_folder_opens_it_in_the_composer() {
    let (mut session, _) = with_a_saved_draft();
    let drafts = drafts_view(&session, ADA);
    go(&mut session, drafts);
    assert!(
        composer(&session).is_none(),
        "drawing the list opens nothing"
    );
    let row = session.row(0);

    session.apply(Intent::Select {
        ids: vec![row],
        mode: SelectMode::Replace,
    });
    let placeholder = session.state.list_meta().selection.placeholder;
    assert_eq!(placeholder.as_deref(), Some("Opening draft…"));
    session.answer();

    let opened = open(&session);
    assert_eq!(opened.subject, "Plan");
    assert_eq!(opened.body, "Hello Sam");
    assert_eq!(opened.to.chips[0].text, "sam@client.org");
    assert_eq!(opened.attachments[0].name, "report.pdf");
    assert!(opened.is_shown);
    assert_eq!(opened.status, "Draft saved to Drafts");
    assert_eq!(session.state.list_meta().selection.placeholder, None);
}

#[test]
fn opening_a_saved_draft_does_not_put_a_signature_into_it() {
    let (mut session, _) = with_a_saved_draft();
    for event in crate::mock::mock_compose_events(&session.state.accounts) {
        session.state.apply_event(event, &base());
    }
    let drafts = drafts_view(&session, ADA);
    go(&mut session, drafts);
    let row = session.row(0);
    session.apply(Intent::Select {
        ids: vec![row],
        mode: SelectMode::Replace,
    });
    session.answer();

    assert_eq!(open(&session).body, "Hello Sam");
}

#[test]
fn an_answer_for_a_draft_that_was_not_asked_for_opens_nothing() {
    let (mut session, _) = with_a_saved_draft();
    let drafts = drafts_view(&session, ADA);
    go(&mut session, drafts);
    let row = session.row(0);
    let draft = a_saved_draft(&session, ADA, "Prefetched").draft;

    session.state.apply_event(
        SyncEvent::ImapDraftReady {
            message_id: row,
            draft,
        },
        &base(),
    );

    assert!(composer(&session).is_none());
}

#[test]
fn moving_on_while_a_draft_opens_drops_its_answer() {
    let (mut session, _) = with_a_saved_draft();
    let drafts = drafts_view(&session, ADA);
    go(&mut session, drafts);
    let row = session.row(0);
    session.apply(Intent::Select {
        ids: vec![row],
        mode: SelectMode::Replace,
    });
    let inbox = {
        let account = session.state.accounts[ADA].id;
        let folder = session.state.folders[&account]
            .iter()
            .find(|f| f.special == SpecialUse::Inbox)
            .unwrap()
            .id;
        ViewKey::Folder { id: folder }
    };
    session.apply(Intent::SelectView { view: inbox });

    session.answer();

    assert!(composer(&session).is_none());
}

#[test]
fn opening_a_draft_while_writing_saves_what_was_being_written() {
    let (mut session, _) = with_a_saved_draft();
    let current = write(&mut session, "Other", "Half a thought");
    let drafts = drafts_view(&session, ADA);
    go(&mut session, drafts);
    let row = session.row(0);

    session.apply(Intent::Select {
        ids: vec![row],
        mode: SelectMode::Replace,
    });
    session.answer();

    assert_eq!(open(&session).subject, "Plan");
    assert_ne!(open(&session).id, current);
    go(&mut session, drafts);
    let subjects: Vec<String> = session
        .ids()
        .iter()
        .map(|id| session.state.list.find(*id).unwrap().subject.clone())
        .collect();
    assert!(subjects.contains(&"Other".to_string()), "{subjects:?}");
}

// --- the drafts a crash left ---

fn session_without_accounts() -> AppState {
    AppState::new(config(), SettingsDto::default())
}

#[test]
fn the_question_waits_for_an_account() {
    let fixture = MockFixture::standard(base());
    let mut state = session_without_accounts();
    let session = Session::inbox();
    let found = a_saved_draft(&session, ADA, "Plan");
    state.recovered_drafts(vec![found]);
    assert!(state.snapshot(0, &base()).confirm.is_none());

    state.apply_event(
        SyncEvent::AccountAdded(fixture.accounts[ADA].clone()),
        &base(),
    );

    let question = state.snapshot(0, &base()).confirm.expect("a question");
    assert_eq!(question.title, "Restore unsent message?");
    assert_eq!(question.accept_label, "Restore");
    assert_eq!(question.other_label.as_deref(), Some("Discard"));
    assert_eq!(question.cancel_label, "");
}

fn answer(session: &mut Session, accept: bool, other: bool) -> Outcome {
    let id = session.question().expect("a question").id;
    session.apply(Intent::AnswerConfirm {
        id,
        accept,
        date: None,
        other,
    })
}

fn forgotten(out: &Outcome) -> usize {
    out.effects
        .iter()
        .map(|effect| match effect {
            Effect::ForgetRecoveredDrafts { drafts } => drafts.len(),
            _ => 0,
        })
        .sum()
}

#[test]
fn restoring_opens_the_first_here_and_each_other_in_a_window() {
    let mut session = Session::inbox();
    let one = a_saved_draft(&session, ADA, "Plan");
    let two = a_saved_draft(&session, ADA, "Second");
    let three = a_saved_draft(&session, BEA, "Third");
    session.state.recovered_drafts(vec![one, two, three]);

    let out = answer(&mut session, true, false);

    // As in GNOME: the first in the main window, the rest each in its own.
    let opened = open(&session);
    assert_eq!(opened.subject, "Plan");
    assert_eq!(opened.body, "Hello Sam");
    assert_eq!(opened.to.chips[0].text, "sam@client.org");
    let windows = session.windows();
    let subjects: Vec<&str> = windows.iter().map(|w| w.subject.as_str()).collect();
    assert_eq!(subjects, ["Second", "Third"]);
    assert_eq!(shown_windows(&out).len(), 2);
    assert_eq!(
        forgotten(&out),
        3,
        "each is written again under its own file"
    );
    assert!(
        !session
            .toast_texts()
            .iter()
            .any(|text| text.contains("more saved draft")),
        "nothing waits for the next start"
    );
}

#[test]
fn a_message_being_written_stays_and_the_restored_ones_get_windows() {
    let mut session = Session::inbox();
    session.apply(Intent::ComposeNew { to: None });
    let writing = open(&session).id;
    session.apply(Intent::ComposerEdit {
        id: writing,
        change: ComposerChange::Subject {
            value: "Mine".into(),
        },
    });
    let one = a_saved_draft(&session, ADA, "Plan");
    session.state.recovered_drafts(vec![one]);

    answer(&mut session, true, false);

    assert_eq!(open(&session).id, writing);
    assert_eq!(open(&session).subject, "Mine");
    let [restored] = session.windows().try_into().expect("one window");
    assert_eq!(restored.subject, "Plan");
}

#[test]
fn discarding_forgets_every_recovered_file() {
    let mut session = Session::inbox();
    let one = a_saved_draft(&session, ADA, "Plan");
    let two = a_saved_draft(&session, BEA, "Second");
    session.state.recovered_drafts(vec![one, two]);

    let out = answer(&mut session, false, true);

    assert_eq!(forgotten(&out), 2);
    assert!(composer(&session).is_none());
}

#[test]
fn escape_decides_later_and_removes_nothing() {
    let mut session = Session::inbox();
    let one = a_saved_draft(&session, ADA, "Plan");
    session.state.recovered_drafts(vec![one]);

    let out = answer(&mut session, false, false);

    assert_eq!(forgotten(&out), 0);
    assert!(composer(&session).is_none());
    assert!(session.question().is_none());
}

#[test]
fn a_draft_of_an_account_that_is_not_known_is_kept_not_restored() {
    let mut session = Session::inbox();
    let mut stranger = a_saved_draft(&session, ADA, "Stranger");
    let mut draft = stranger.draft.clone();
    draft.account_id = alcedo_core::AccountId(uuid::Uuid::from_u128(9999));
    stranger = RecoveredDraft::without_file(draft, Vec::new());
    session.state.recovered_drafts(vec![stranger]);

    let out = answer(&mut session, true, false);

    assert!(composer(&session).is_none());
    assert_eq!(forgotten(&out), 0);
}

#[test]
fn files_that_were_lost_are_named_so_the_person_can_attach_them_again() {
    let mut session = Session::inbox();
    let mut found = a_saved_draft(&session, ADA, "Plan");
    found = RecoveredDraft::without_file(found.draft, vec!["report.pdf".into()]);
    session.state.recovered_drafts(vec![found]);

    answer(&mut session, true, false);

    assert!(
        session
            .toast_texts()
            .iter()
            .any(|text| text.contains("Re-attach files: report.pdf"))
    );
}

#[test]
fn a_hostile_html_draft_is_made_safe_before_it_reaches_the_editor() {
    // A Drafts folder can hold mail another program, or a server rule, put
    // there; a file left by a crash is read back from disk.
    let mut session = Session::inbox();
    let draft: ComposeDraft = serde_json::from_value(serde_json::json!({
        "account_id": "00000000-0000-0000-0000-000000000001",
        "to": ["sam@client.org"], "cc": [], "bcc": [], "subject": "Plan",
        "body_text": "<p>Hi</p><script>alert(1)</script><img src=x onerror=alert(2)>\
                      <img src=\"https://tracker.example/p.gif\">",
        "format": "html", "request_mdn": false, "tracking_pixel_url": null
    }))
    .unwrap();
    let found = stored(&draft, &session, ADA);
    let out = session.state.recovered_drafts(vec![found]);
    session.unsent.extend(out.commands);

    answer(&mut session, true, false);

    let body = open(&session).body.to_ascii_lowercase();
    assert!(body.contains("hi"), "{body}");
    for active in ["<script", "onerror", "tracker.example"] {
        assert!(!body.contains(active), "{active} in {body}");
    }
}
