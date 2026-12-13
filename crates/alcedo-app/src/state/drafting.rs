//! The copies of a message being written: the file on this computer that
//! brings it back after a crash, the copy in the account's Drafts folder, and
//! the drafts an earlier session left behind. This module holds the rules;
//! the pauses, the files and the server belong to the owner of the state
//! (effects) and the engine (commands), as everywhere else.
//!
//! As in GNOME: a change starts two pauses. After the short one the message
//! goes to a file on this computer; after the long one it goes to the Drafts
//! folder, and when the server says it is saved the file is removed. A save
//! the server refuses is shown, and the file stays.

use std::collections::{HashSet, VecDeque};

use crate::activity_log::ActivityOutcome;
use alcedo_core::compose_status::DraftStatus;
use alcedo_core::{AccountId, ComposeDraft, ImapDraftRef, MessageId, UiCommand};
use alcedo_i18n::{ntr, tr, trf, trs};

use super::asking::{self, Ask};
use super::composing::{self, Composer, Place, WindowTitle};
use super::{AppState, Effect, Outcome};
use crate::activity_log::KIND_MAIL;
use crate::compose_draft_store::{FreshFile, LocalDraft, RecoveredDraft, SavedFile};
use crate::draft_rules::{
    RecoveryChoice, compose_message_id_for_email, delete_imap_draft_command,
    imap_draft_may_be_on_server, imap_draft_message_id_eq, imap_draft_needs_identity,
    normalize_message_id, placeholder_imap_draft,
};

/// How many composers that were replaced while their save was on its way are
/// remembered, so the file of each can go when the save is answered.
const MAX_RETIRED: usize = 8;

/// Where a message being written is saved.
#[derive(Debug)]
pub(super) struct DraftCopy {
    /// The copy in the Drafts folder. Before the first save is answered it
    /// holds only the Message-ID the copy will have.
    pub(super) imap: Option<ImapDraftRef>,
    /// The account whose Drafts folder may hold a copy.
    pub(super) saved_to: Option<AccountId>,
    pub(super) status: DraftStatus,
    /// The files already given to the local store, by SHA-256, so each is
    /// given once, not on every save.
    stored: HashSet<String>,
    /// How many times the file was written, and how many when the last save
    /// to the Drafts folder was sent: a file written after that send holds
    /// edits the server copy lacks, so the save's answer must not remove it.
    local_saves: u32,
    local_saves_at_send: u32,
}

impl Default for DraftCopy {
    fn default() -> Self {
        Self {
            imap: None,
            saved_to: None,
            status: DraftStatus::New,
            stored: HashSet::new(),
            local_saves: 0,
            local_saves_at_send: 0,
        }
    }
}

impl DraftCopy {
    /// A message opened from a copy in the Drafts folder (or from a file that
    /// held a reference to one).
    pub(super) fn of_saved(imap: Option<ImapDraftRef>, account: AccountId) -> Self {
        let on_server = imap.as_ref().is_some_and(imap_draft_may_be_on_server);
        Self {
            saved_to: on_server.then_some(account),
            imap,
            ..Self::default()
        }
    }
}

/// A message that was replaced while its save to the Drafts folder was
/// unanswered.
#[derive(Debug)]
struct Retired {
    /// Normalised Message-ID of its copy.
    message_id: String,
    composer: u32,
}

#[derive(Debug, Default)]
pub(super) struct Drafting {
    /// The row of a Drafts folder that was asked for, to be written.
    pending_open: Option<MessageId>,
    /// Drafts of the last session, until the person has answered.
    recovered: Vec<RecoveredDraft>,
    is_asked: bool,
    retired: VecDeque<Retired>,
}

/// Something in the message changed.
pub(super) fn changed(state: &AppState, id: u32, out: &mut Outcome) {
    if state.composing.get(id).is_some() {
        out.effects.push(Effect::AutosaveSoon { composer: id });
    }
}

fn composer_of(state: &mut AppState, id: u32) -> Option<&mut Composer> {
    state.composing.get_mut(id)
}

impl AppState {
    /// The short pause ended: keep the message in the file that brings it
    /// back after a crash. A message that holds nothing has no file.
    pub fn autosave_local(&mut self, composer: u32) -> Outcome {
        let mut out = Outcome::default();
        let Some(light) = composing::draft_of(self, composer, false) else {
            return out;
        };
        let Some(open) = composer_of(self, composer) else {
            return out;
        };
        if !open.has_something_to_lose() {
            clear_local(open, &mut out);
            return out;
        }
        open.copy.local_saves += 1;
        let (files, fresh) = local_files(open);
        out.effects.push(Effect::SaveLocalDraft {
            composer,
            local: Box::new(LocalDraft {
                draft: light,
                files,
                fresh,
            }),
        });
        set_status(self, composer, DraftStatus::SavedLocally, &mut out);
        out
    }

    /// The long pause ended: save the message in its account's Drafts folder.
    /// A message whose account is gone has none; its file keeps it.
    pub fn autosave_imap(&mut self, composer: u32) -> Outcome {
        let mut out = Outcome::default();
        let has_account = self.composing.get(composer).is_some_and(|open| {
            self.accounts
                .iter()
                .any(|account| account.id == open.account)
        });
        if !has_account {
            return out;
        }
        let Some(open) = composer_of(self, composer) else {
            return out;
        };
        if !open.has_something_to_lose() {
            return out;
        }
        // Chosen before the first save, so the copy can be found and deleted
        // even if the save has not answered yet.
        if imap_draft_needs_identity(open.copy.imap.as_ref()) {
            let email = open.sender_email();
            open.copy.imap = Some(placeholder_imap_draft(compose_message_id_for_email(&email)));
        }
        let Some(draft) = composing::draft_of(self, composer, true) else {
            return out;
        };
        if let Some(open) = composer_of(self, composer) {
            open.copy.saved_to = Some(draft.account_id);
            open.copy.local_saves_at_send = open.copy.local_saves;
        }
        out.commands.push(UiCommand::SaveImapDraft(draft));
        out
    }

    /// The Drafts folder holds this copy now.
    pub(super) fn imap_draft_saved(
        &mut self,
        account: AccountId,
        draft: &ComposeDraft,
        notes: SaveNotes,
        out: &mut Outcome,
    ) {
        let Some(saved) = draft.imap_draft.as_ref() else {
            return;
        };
        let target = self
            .composing
            .all()
            .find(|c| copy_is(&c.copy, saved))
            .map(|c| c.id);
        if let Some(id) = target {
            self.stamp_saved_copy(id, account, saved, out);
        } else if let Some(held) = self
            .sending
            .held_composer_mut()
            .filter(|held| copy_is(&held.copy, saved) && held.account == account)
        {
            // Saved while it waits to be sent: the send, or the message Undo
            // brings back, names this copy, so the engine removes it.
            held.copy.imap = Some(saved.clone());
            held.copy.saved_to = Some(account);
        } else if let Some(at) = self
            .composing
            .drafting
            .retired
            .iter()
            .position(|r| r.message_id == normalize_message_id(&saved.message_id))
            && let Some(retired) = self.composing.drafting.retired.remove(at)
        {
            // The message that was saved is gone; the file of it is not needed.
            out.effects.push(Effect::ClearLocalDraft {
                composer: retired.composer,
            });
        }
        for text in notes.texts() {
            self.record_activity(
                KIND_MAIL,
                ActivityOutcome::Info,
                text.clone(),
                "",
                String::new(),
            );
            super::notices::say(self, text, out);
        }
    }

    /// The composer `id` is the one that was saved: it knows its copy now, and
    /// the file that covered it is not needed.
    fn stamp_saved_copy(
        &mut self,
        id: u32,
        account: AccountId,
        saved: &ImapDraftRef,
        out: &mut Outcome,
    ) {
        let Some(open) = composer_of(self, id) else {
            return;
        };
        // From moved to another account while the save was on its way: that
        // account's copy was retired by the move.
        if open.account != account {
            return;
        }
        open.copy.imap = Some(saved.clone());
        open.copy.saved_to = Some(account);
        if open.copy.local_saves == open.copy.local_saves_at_send {
            open.copy.stored.clear();
            out.effects.push(Effect::ClearLocalDraft { composer: id });
        }
        set_status(self, id, DraftStatus::SavedToServer, out);
    }

    /// A save to the Drafts folder was refused. The event does not say which
    /// message, so every one that holds something shows it. The file on this
    /// computer stays: it is all there is of the message.
    pub(super) fn imap_draft_save_failed(&mut self, reason: &str, out: &mut Outcome) {
        let title = trf!("Couldn't save to Drafts: {reason}", reason = reason);
        self.record_activity(
            KIND_MAIL,
            ActivityOutcome::Failure,
            title.clone(),
            "",
            String::new(),
        );
        super::notices::say(self, title, out);
        let holding: Vec<u32> = self
            .composing
            .all()
            .filter(|c| c.has_something_to_lose())
            .map(|c| c.id)
            .collect();
        for id in holding {
            // The file was written after the last change; write it once more
            // so it is what is on screen now. Not through the pauses: they
            // would save to Drafts again, be refused again, and so on every
            // few seconds while nothing changes. As in GNOME, the next change
            // tries the Drafts folder again.
            out.append(self.autosave_local(id));
            set_status(self, id, DraftStatus::ServerSaveFailed, out);
        }
    }
}

/// What a save said besides "saved".
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct SaveNotes {
    pub kept_newer: bool,
    pub replaced_newer: bool,
    pub removed_missing: bool,
}

impl SaveNotes {
    fn texts(self) -> Vec<String> {
        let mut texts = Vec::new();
        if self.kept_newer {
            texts.push(
                trs!("Kept the newer copy of this draft from the other mail program.").to_string(),
            );
        }
        if self.replaced_newer {
            texts.push(trs!("Replaced a newer copy of this draft on the server.").to_string());
        }
        if self.removed_missing {
            texts.push(trs!("Original draft was removed; saved a new copy.").to_string());
        }
        texts
    }
}

fn copy_is(copy: &DraftCopy, saved: &ImapDraftRef) -> bool {
    copy.imap
        .as_ref()
        .is_some_and(|own| imap_draft_message_id_eq(&own.message_id, &saved.message_id))
}

/// Show where the message is saved; the page is told only of a change.
fn set_status(state: &mut AppState, id: u32, status: DraftStatus, out: &mut Outcome) {
    let Some(open) = composer_of(state, id) else {
        return;
    };
    if std::mem::replace(&mut open.copy.status, status) != status {
        composing::patch(state, id, out);
    }
}

/// Remove the message's file on this computer; the next save writes every
/// file of it again.
pub(super) fn clear_local(composer: &mut Composer, out: &mut Outcome) {
    composer.copy.stored.clear();
    out.effects.push(Effect::ClearLocalDraft {
        composer: composer.id,
    });
    if composer.copy.status == DraftStatus::SavedLocally {
        composer.copy.status = DraftStatus::New;
    }
}

/// Every file of the message, and the bytes of those the store has not been
/// given. What is no longer in the message is dropped from the set, as the
/// store drops it from the folder.
fn local_files(composer: &mut Composer) -> (Vec<SavedFile>, Vec<FreshFile>) {
    let mut files = Vec::new();
    let mut fresh = Vec::new();
    let mut named = HashSet::new();
    let shas = composer.parts.shas();
    let attached = composer.parts.attachments().iter().map(|a| {
        (
            a.sha256.clone(),
            a.part.filename.clone(),
            a.part.mime.clone(),
            None,
            &a.part.bytes,
        )
    });
    let shown = composer.parts.live_inlines().into_iter().map(|p| {
        (
            shas.get(&p.content_id).cloned().unwrap_or_default(),
            p.filename.clone(),
            p.mime.clone(),
            Some(p.content_id.clone()),
            &p.bytes,
        )
    });
    for (sha256, filename, mime, content_id, bytes) in attached.chain(shown) {
        if sha256.is_empty() {
            continue;
        }
        if !composer.copy.stored.contains(&sha256) && named.insert(sha256.clone()) {
            fresh.push(FreshFile {
                sha256: sha256.clone(),
                bytes: bytes.clone(),
            });
        }
        named.insert(sha256.clone());
        files.push(SavedFile {
            sha256,
            filename,
            mime,
            content_id,
        });
    }
    composer.copy.stored = named;
    (files, fresh)
}

impl Composer {
    /// The address the message is from, for naming its copy.
    fn sender_email(&self) -> String {
        crate::recipients::Recipient::read(&self.from)
            .address
            .map(|address| address.email)
            .unwrap_or_default()
    }
}

/// The message goes: its copy in the Drafts folder is deleted and so is its
/// file. Used when it is discarded, or replaced by another.
pub(super) fn delete_copies(composer: &Composer, out: &mut Outcome) {
    let account = composer.copy.saved_to.unwrap_or(composer.account);
    if let Some(command) = composer
        .copy
        .imap
        .as_ref()
        .and_then(|imap| delete_imap_draft_command(account, imap))
    {
        out.commands.push(command);
    }
    out.effects.push(Effect::ClearLocalDraft {
        composer: composer.id,
    });
}

/// From moves to `account`: the copy the old account holds is deleted, and the
/// next save makes one in the new account.
pub(super) fn retire_copy(composer: &mut Composer, account: AccountId, out: &mut Outcome) {
    let Some(left) = crate::draft_rules::account_left_by_draft(composer.copy.saved_to, account)
    else {
        return;
    };
    if let Some(command) = composer
        .copy
        .imap
        .as_ref()
        .and_then(|imap| delete_imap_draft_command(left, imap))
    {
        out.commands.push(command);
    }
    composer.copy.imap = None;
    composer.copy.saved_to = None;
}

/// The message is replaced by another while it holds something: it goes to
/// the Drafts folder first, so nothing is lost, and its file goes when that
/// save is answered.
pub(super) fn retire(state: &mut AppState, out: &mut Outcome) {
    let Some(id) = state.composing.composer.as_ref().map(|c| c.id) else {
        return;
    };
    let saves = state
        .composing
        .composer
        .as_ref()
        .is_some_and(Composer::has_something_to_lose);
    if saves {
        out.append(state.autosave_imap(id));
    }
    let Some(old) = state.composing.composer.take() else {
        return;
    };
    match old.copy.imap.as_ref().filter(|_| saves) {
        Some(imap) => {
            let retired = &mut state.composing.drafting.retired;
            retired.push_back(Retired {
                message_id: normalize_message_id(&imap.message_id),
                composer: id,
            });
            while retired.len() > MAX_RETIRED {
                retired.pop_front();
            }
        }
        None => out.effects.push(Effect::ClearLocalDraft { composer: id }),
    }
}

// --- opening a draft from the Drafts folder ---

/// Whether a row of the list is a draft: flagged so, or in a Drafts folder.
pub(super) fn is_draft_row(state: &AppState, id: MessageId) -> bool {
    state.list.find(id).is_some_and(|envelope| {
        envelope.draft
            || state
                .folder(envelope.folder_id)
                .is_some_and(|folder| matches!(folder.special, alcedo_core::SpecialUse::Drafts))
    })
}

/// The person picked the draft `id` in the list (a list that was drawn again
/// does not come here): ask the engine for it. The reader has nothing to
/// show for it.
pub(super) fn open_chosen(state: &mut AppState, id: MessageId, out: &mut Outcome) {
    if state.composing.drafting.pending_open == Some(id) {
        return;
    }
    if let Some(open) = open_copy_of(state, id) {
        // The message is open already, as it was saved: show it again.
        show_again(state, open, out);
        return;
    }
    state.composing.drafting.pending_open = Some(id);
    out.commands.push(UiCommand::OpenMessage(id));
}

/// The message being written, in the main window or in one of its own, whose
/// saved copy row `id` is.
fn open_copy_of(state: &AppState, id: MessageId) -> Option<u32> {
    let envelope = state.list.find(id)?;
    state
        .composing
        .all()
        .find(|open| {
            open.copy.imap.as_ref().is_some_and(|imap| {
                crate::draft_rules::composer_draft_is_in_folder(imap, envelope.folder_id)
                    && imap.uid != 0
                    && imap.uid == envelope.uid
            })
        })
        .map(|open| open.id)
}

/// The message `id`, open already, is shown again: in the main window over
/// the reader, or its own window is brought forward.
fn show_again(state: &mut AppState, id: u32, out: &mut Outcome) {
    if state.composing.is_window(id) {
        if let Err(error) = composing::pop_out(state, id, out) {
            tracing::debug!(%error, "a composer window to bring forward was gone");
        }
        return;
    }
    if let Some(open) = state.composing.composer.as_mut() {
        open.shown = true;
    }
    composing::patch_inline(state, out);
}

impl AppState {
    /// The row being fetched for the composer is the placeholder's text.
    pub(super) fn opening_draft_text(&self) -> Option<String> {
        let pending = self.composing.drafting.pending_open?;
        (self.selection.single() == Some(pending)).then(|| tr!("Opening draft…"))
    }
}

/// The engine sent the draft the person asked for.
pub(super) fn draft_ready(
    state: &mut AppState,
    message: MessageId,
    draft: ComposeDraft,
    out: &mut Outcome,
) {
    // A prefetch, a second answer, or one the person has moved on from.
    if state.composing.drafting.pending_open != Some(message) {
        return;
    }
    state.composing.drafting.pending_open = None;
    if state.selection.single() != Some(message) {
        return;
    }
    let same_as_open = draft.imap_draft.as_ref().and_then(|saved| {
        state
            .composing
            .all()
            .find(|open| copy_is(&open.copy, saved))
            .map(|open| open.id)
    });
    if let Some(open) = same_as_open {
        show_again(state, open, out);
        return;
    }
    // As in GNOME, the message being written in the main window is saved to
    // Drafts and the chosen one takes its place.
    make_room(state, out);
    if let Some(opened) = composing::open_from_draft(state, draft, Place::Inline, out) {
        set_status(state, opened, DraftStatus::SavedToServer, out);
    }
    out.patch(crate::contract::PatchKind::ListChanged {
        list: state.list_meta(),
    });
}

/// Another message is about to be the one being written: the one there now
/// goes to the Drafts folder if it holds something (see [`retire`]), else its
/// copies go. Returns whether it held something.
pub(super) fn make_room(state: &mut AppState, out: &mut Outcome) -> bool {
    if state
        .composing
        .composer
        .as_ref()
        .is_some_and(Composer::has_something_to_lose)
    {
        retire(state, out);
        return true;
    }
    if let Some(old) = state.composing.composer.take() {
        delete_copies(&old, out);
    }
    false
}

// --- the drafts of the last session ---

impl AppState {
    /// How many drafts the person is asked about.
    pub(super) fn recovered_count(&self) -> usize {
        self.composing.drafting.recovered.len()
    }

    /// The drafts the last session left on this computer. They are asked
    /// about once an account is known (a draft needs one), and nothing is
    /// removed until the person answers.
    pub fn recovered_drafts(&mut self, drafts: Vec<RecoveredDraft>) -> Outcome {
        let mut out = Outcome::default();
        self.composing.drafting.recovered = drafts;
        ask_about_recovered(self, &mut out);
        out
    }
}

/// An account is known now, or drafts have come: ask, once.
pub(super) fn ask_about_recovered(state: &mut AppState, out: &mut Outcome) {
    let drafting = &state.composing.drafting;
    if drafting.is_asked
        || drafting.recovered.is_empty()
        || state.accounts.is_empty()
        || asking::is_asking(state)
    {
        return;
    }
    state.composing.drafting.is_asked = true;
    asking::ask(state, Ask::RestoreDrafts, out);
}

/// The answer to the question about the last session's drafts. Escape keeps
/// them for the next start; Discard is the only answer that deletes.
pub(super) fn answer_recovery(state: &mut AppState, choice: RecoveryChoice, out: &mut Outcome) {
    let recovered = std::mem::take(&mut state.composing.drafting.recovered);
    match choice {
        RecoveryChoice::Discard => {
            out.effects
                .push(Effect::ForgetRecoveredDrafts { drafts: recovered });
            return;
        }
        RecoveryChoice::DecideLater => {
            state.composing.drafting.recovered = recovered;
            return;
        }
        RecoveryChoice::Restore => {}
    }
    let (restorable, mut kept): (Vec<_>, Vec<_>) = recovered.into_iter().partition(|found| {
        state
            .accounts
            .iter()
            .any(|a| a.id == found.draft.account_id)
    });
    // As in GNOME: the first in the main window, every other in a window of
    // its own. A message being written in the main window stays there, so
    // then the first gets a window too.
    let mut is_inline_free = !state
        .composing
        .composer
        .as_ref()
        .is_some_and(Composer::has_something_to_lose);
    let mut restored = Vec::new();
    let mut missing: Vec<String> = Vec::new();
    for found in restorable {
        let place = if is_inline_free {
            make_room(state, out);
            Place::Inline
        } else {
            Place::Window(WindowTitle::Compose)
        };
        let Some(id) = composing::open_from_draft(state, found.draft.clone(), place, out) else {
            kept.push(found);
            continue;
        };
        is_inline_free = false;
        // Written again under the new message's own file before the old file
        // goes, so a crash in between loses nothing.
        out.append(state.autosave_local(id));
        out.effects.push(Effect::AutosaveSoon { composer: id });
        missing.extend(found.missing_files.iter().cloned());
        restored.push(found);
    }
    if !restored.is_empty() {
        out.effects
            .push(Effect::ForgetRecoveredDrafts { drafts: restored });
    }
    if !missing.is_empty() {
        let text = trf!("Re-attach files: {files}", files = missing.join(", "));
        super::notices::say(state, text, out);
    }
    // Those of an account that is gone wait for it, at the next start.
    if !kept.is_empty() {
        let text = ntr!(
            "{n} more saved draft is still on this computer; it comes back at the next start",
            "{n} more saved drafts are still on this computer; they come back at the next start",
            kept.len()
        );
        super::notices::say(state, text, out);
    }
    state.composing.drafting.recovered = kept;
}
