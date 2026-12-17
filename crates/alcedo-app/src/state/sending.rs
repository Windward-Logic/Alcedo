//! Sending the message being written, as GNOME does (`mail/send.rs`,
//! `mail/send_guard.rs`, `mail/sync_events/send.rs`): the checks before it
//! goes, the delay with its Undo, the engine's answer, and the sends a crash
//! left behind.
//!
//! **One send at a time.** The engine's `SendProgress` names no message (its
//! id is always the placeholder `0`), so, as in GNOME, a second Send while one
//! is held or with the engine is refused and its message stays open. Progress
//! is applied only while a send has been handed to the engine; at any other
//! time it is about nothing of ours.
//!
//! **The message leaves the screen** as soon as it is queued, as in GNOME, and
//! is kept here, whole, until the engine answers. Undo within the delay, or a
//! send the server refuses, puts that same message back.
//!
//! **A crash** during the delay or before the answer: the queued copy
//! (`PersistQueuedSend`) is what the next start offers ("Finish sending this
//! message?"). The file on this computer is removed when the message is
//! queued, as GNOME does, so one message is not offered twice.
//!
//! The delay itself is the owner's: [`Effect::HoldSend`] asks for it and
//! [`AppState::send_delay_elapsed`] ends it. Each send is numbered, so a delay
//! that ends after its send was taken back does nothing.
//!
//! **A message a rule made** (an invite reply, [`queue_made`]) takes the same
//! path: the same one-at-a-time rule, delay, Undo and queued copy, as GNOME's
//! `queue_outgoing_send`. It goes exactly as made (no tracking or read
//! receipt added), and Undo or a refusal opens it in a composer, as GNOME's
//! `restore_unsent_draft` does, after telling the area that made it.
//!
//! **An extension's Send menu** ([`send_for_extension`]): the message passes
//! the same checks and questions, then leaves the screen as a queued one does,
//! but goes to the extension whole ([`ExtensionRules::send_with_draft`]):
//! no queued copy, no delay, no Undo and nothing sent here. A message that
//! does not get that far is the extension's to forget
//! ([`ExtensionRules::send_cancelled`]). With no extension none of this runs.
//!
//! [`ExtensionRules::send_with_draft`]: crate::extension_rules::ExtensionRules::send_with_draft
//! [`ExtensionRules::send_cancelled`]: crate::extension_rules::ExtensionRules::send_cancelled

use std::collections::HashMap;

use alcedo_core::compose_status::{delayed_send_toast_title, undo_delayed_send_toast};
use alcedo_core::{
    AccountId, ComposeDraft, MessageId, QueuedSend, QueuedSendId, SendState, ThreadId, UiCommand,
    resolve_compose_from_text,
};
use alcedo_i18n::{ntr, tr, trf, trs};
use chrono::{DateTime, TimeZone};

use super::asking::{self, Ask};
use super::composer_pgp;
use super::composing::{self, Composer, Place, Was, WindowTitle};
use super::deleting::{self, toasts_patch};
use super::drafting;
use super::reader_extras::reactions;
use super::{AppState, Effect, IntentError, Outcome, extensions, invites, notices};
use crate::activity_log::{ActivityOutcome, KIND_MAIL, account_debug, format_send_detail};
use crate::contract::ToastDto;
use crate::draft_rules::RecoveryChoice;
use crate::extension_rules::{ComposerSend, SentFacts};
use crate::send_privacy::SendOptions;
use crate::send_rules::{
    UnsentDraftRestore, new_queued_send_id, pre_send_question,
    send_from_mismatches_selected_account, sent_toast_title, unsent_draft_restore,
};

#[derive(Debug, Default)]
pub(super) struct Sending {
    /// The one send under way: held for the delay, or with the engine.
    current: Option<Outgoing>,
    /// The toast about it: the countdown with Undo, then "Sending…".
    toast: Option<ToastDto>,
    /// Numbers each send.
    last_token: u32,
    /// Sends a crash left, until the person answers.
    recovered: Vec<QueuedSend>,
    is_asked: bool,
    /// Messages, by composer, whose Send an extension took over, while a
    /// question before the send is open. Always empty without extensions.
    handovers: HashMap<u32, Handover>,
}

/// The extension a message goes to once the questions before its send are
/// answered, and what it gave to be handed back.
#[derive(Debug)]
struct Handover {
    extension: &'static str,
    payload: serde_json::Value,
}

#[derive(Debug)]
struct Outgoing {
    token: u32,
    /// What is being sent.
    held: Held,
    /// Its copy in the engine's queue, which a crash brings back.
    queued: QueuedSendId,
    /// Handed to the engine: the delay is over and Undo is not offered.
    is_released: bool,
}

/// What a send holds until the engine answers.
#[derive(Debug)]
enum Held {
    /// A message written in a composer.
    Written {
        /// The message as it was on screen; Undo or a refusal puts it back.
        composer: Box<Composer>,
        /// Where it was written, which decides where it comes back.
        was: Was,
        /// What the settings said when Send was pressed. The queued copy and
        /// the copy sent when the delay is over both carry these, so a
        /// setting changed during the delay cannot make them differ.
        options: SendOptions,
    },
    /// A message a rule made whole; it goes as made.
    Made {
        draft: Box<ComposeDraft>,
        made: Made,
    },
}

/// Which area made a message, to hear how its send ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Made {
    /// The reply to the invitation in `message`, whose window (if it has
    /// one) shows the toasts about the send.
    InviteReply { message: MessageId },
}

impl Made {
    fn message(self) -> MessageId {
        match self {
            Made::InviteReply { message } => message,
        }
    }
}

impl Held {
    /// The mail this send is about, when it is the reply to one.
    fn message(&self) -> Option<MessageId> {
        match self {
            Held::Written { .. } => None,
            Held::Made { made, .. } => Some(made.message()),
        }
    }

    fn account(&self) -> AccountId {
        match self {
            Held::Written { composer, .. } => composer.account,
            Held::Made { draft, .. } => draft.account_id,
        }
    }

    /// The thread of the mail this one replies to or forwards.
    fn thread(&self) -> Option<ThreadId> {
        match self {
            Held::Written { composer, .. } => composer.thread(),
            Held::Made { draft, .. } => draft.thread_id,
        }
    }
}

/// The questions before a send that were answered "send" already.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Confirmed {
    Nothing,
    OtherAccount,
    Unfinished,
}

/// A message is held for its delay or with the engine.
pub(super) fn is_busy(state: &AppState) -> bool {
    state.sending.current.is_some()
}

impl Sending {
    /// The toast about the send under way, if it shows.
    pub(super) fn toast(&self) -> Option<&ToastDto> {
        self.toast.as_ref()
    }

    /// The message held for the delay or with the engine. A save to Drafts
    /// that was on its way when Send was pressed is answered for it.
    pub(super) fn held_composer_mut(&mut self) -> Option<&mut Composer> {
        match &mut self.current.as_mut()?.held {
            Held::Written { composer, .. } => Some(composer),
            Held::Made { .. } => None,
        }
    }
}

/// Send was pressed. What is typed in a recipient field becomes chips first,
/// so it is checked and sent with the rest.
pub(super) fn send(state: &mut AppState, id: u32, out: &mut Outcome) -> Result<(), IntentError> {
    if composing::known(state, id)?.commit_typed_recipients() {
        composing::patch(state, id, out);
    }
    // Send now takes the place of an extension's way still being asked about.
    cancel_handover(state, id, out);
    go_on(state, id, Confirmed::Nothing, out);
    Ok(())
}

/// An extension asks for the message in `send.composer` to be sent its way:
/// the checks and questions of Send, then [`hand_over`]. A composer that is
/// gone is cancelled for the extension at once.
pub(super) fn send_for_extension(
    state: &mut AppState,
    extension: &'static str,
    send: ComposerSend,
    out: &mut Outcome,
) {
    let ComposerSend {
        composer: id,
        payload,
    } = send;
    // A second choice for the same message replaces the first.
    cancel_handover(state, id, out);
    let Ok(composer) = composing::known(state, id) else {
        tracing::info!(extension, "extension send for a composer that is gone");
        let origin = extensions::composer_origin(state, id);
        extensions::send_cancelled(state, extension, payload, origin, out);
        return;
    };
    if composer.commit_typed_recipients() {
        composing::patch(state, id, out);
    }
    state
        .sending
        .handovers
        .insert(id, Handover { extension, payload });
    go_on(state, id, Confirmed::Nothing, out);
}

/// The checks not yet passed, then the send. A message closed while a
/// question was open is not sent.
pub(super) fn go_on(state: &mut AppState, id: u32, confirmed: Confirmed, out: &mut Outcome) {
    // Held only while a question is open; put back below when one is asked.
    let handover = state.sending.handovers.remove(&id);
    let Some(composer) = state.composing.get(id) else {
        cancel(state, id, handover, out);
        return;
    };
    if let Some(reason) = refusal(state, composer) {
        notices::say_about(state, id, reason, out);
        cancel(state, id, handover, out);
        return;
    }
    let other_account = send_from_mismatches_selected_account(
        composer.account,
        composing::account_of(state, state.view),
    );
    let unfinished = pre_send_question(
        composer.subject(),
        &composer.body,
        composer.parts.attachments().len(),
    )
    .is_some();
    if confirmed < Confirmed::OtherAccount && other_account {
        keep_handover(state, id, handover);
        asking::ask(state, Ask::SendFromOtherAccount(id), out);
    } else if confirmed < Confirmed::Unfinished && unfinished {
        keep_handover(state, id, handover);
        asking::ask(state, Ask::SendUnfinished(id), out);
    } else if let Some(handover) = handover {
        hand_over(state, id, handover, out);
    } else {
        queue(state, id, out);
    }
}

fn keep_handover(state: &mut AppState, id: u32, handover: Option<Handover>) {
    if let Some(handover) = handover {
        state.sending.handovers.insert(id, handover);
    }
}

/// The message leaves the screen as [`queue`] takes it, and goes whole to the
/// extension that took its Send over. Nothing is queued, held or sent here,
/// so nothing comes back if the extension's own send fails. Its file on this
/// computer goes; its copy in the Drafts folder stays named in the message,
/// for the extension to remove.
fn hand_over(state: &mut AppState, id: u32, handover: Handover, out: &mut Outcome) {
    // The message is built before its composer is taken, so a message that
    // cannot be built stays on screen.
    let Some(draft) = composing::draft_of(state, id, true) else {
        return cancel(state, id, Some(handover), out);
    };
    let Some((mut composer, was)) = state.composing.take(id) else {
        return cancel(state, id, Some(handover), out);
    };
    let Handover { extension, payload } = handover;
    drafting::clear_local(&mut composer, out);
    match was {
        Was::Inline => composing::patch_inline(state, out),
        Was::Window => composing::close_window(state, id, out),
    }
    tracing::info!(extension, "message handed to an extension to send");
    extensions::send_with_draft(state, extension, payload, draft, out);
}

/// The extension of `handover`, if any, hears its message will not be handed
/// over; it hears it in the composer's window while that is open.
fn cancel(state: &mut AppState, id: u32, handover: Option<Handover>, out: &mut Outcome) {
    let Some(Handover { extension, payload }) = handover else {
        return;
    };
    tracing::info!(extension, "extension send cancelled");
    let origin = extensions::composer_origin(state, id);
    extensions::send_cancelled(state, extension, payload, origin, out);
}

fn cancel_handover(state: &mut AppState, id: u32, out: &mut Outcome) {
    let handover = state.sending.handovers.remove(&id);
    cancel(state, id, handover, out);
}

/// Extension sends whose question is no longer asked are cancelled: it was
/// declined, replaced by another, or its composer closed. Run after every
/// change, so no way of ending a question can leave one waiting.
pub(super) fn settle_handovers(state: &mut AppState, out: &mut Outcome) {
    if state.sending.handovers.is_empty() {
        return;
    }
    let stale: Vec<u32> = state
        .sending
        .handovers
        .keys()
        .copied()
        .filter(|id| !asking::asks_before_send(state, *id))
        .collect();
    for id in stale {
        cancel_handover(state, id, out);
    }
}

/// Why the message cannot go now, in the toast's words; GNOME's checks, plus
/// addresses that are not addresses (which Gmail, Thunderbird and Apple Mail
/// refuse before sending; GNOME leaves them to the server).
fn refusal(state: &AppState, composer: &Composer) -> Option<String> {
    if composer.reads_pending > 0 {
        return Some(tr!("Still attaching files. Try again in a moment."));
    }
    let Some(account_email) = state
        .accounts
        .iter()
        .find(|account| account.id == composer.account)
        .map(|account| account.email.as_str())
    else {
        // Its account was removed (the last one): there is nothing to send
        // with. GNOME's engine gives these words at the delay's end.
        return Some(tr!("Could not queue message for sending"));
    };
    let (identities, _) = composing::own_addresses(state, composer.account);
    if resolve_compose_from_text(&composer.from, account_email, identities).is_err() {
        return Some(tr!("Email is invalid"));
    }
    if !composer.has_recipients() {
        return Some(tr!("Add at least one recipient"));
    }
    if let Some(address) = composer.first_invalid_recipient() {
        return Some(trf!(
            // TRANSLATORS: {address} is what was typed in To, Cc or Bcc.
            "Not an email address: {address}",
            address = address
        ));
    }
    if let Some(note) = composer_pgp::send_refusal(state, composer) {
        return Some(note);
    }
    if state.sending.current.is_some() || state.extras.reactions.is_sending() {
        return Some(tr!("A message is already sending"));
    }
    None
}

/// The message leaves the screen and goes to the engine's queue; it is sent
/// when the delay is over, or now when there is none.
fn queue(state: &mut AppState, id: u32, out: &mut Outcome) {
    let Some(draft) = composing::draft_of(state, id, true) else {
        return;
    };
    let Some((mut composer, was)) = state.composing.take(id) else {
        return;
    };
    let queued = new_queued_send_id();
    out.commands
        .push(UiCommand::PersistQueuedSend { id: queued, draft });
    // The queued copy is what a crash brings back now.
    drafting::clear_local(&mut composer, out);
    composer.shown = false;
    // Its window closes, as GNOME's does once the message is queued.
    match was {
        Was::Inline => composing::patch_inline(state, out),
        Was::Window => composing::close_window(state, id, out),
    }
    let held = Held::Written {
        composer: Box::new(composer),
        was,
        options: SendOptions::from_settings(&state.settings),
    };
    hold(state, held, queued, out);
}

/// Send `draft`, which a rule made whole (an invite reply), on the same path
/// as a written message: refused while another is sending or without a
/// recipient (GNOME's `queue_outgoing_send`), else queued, held for the
/// delay and sent. False when refused; the person was told why.
pub(super) fn queue_made(
    state: &mut AppState,
    draft: ComposeDraft,
    made: Made,
    out: &mut Outcome,
) -> bool {
    if is_busy(state) || state.extras.reactions.is_sending() {
        say_about_send(
            state,
            Some(made.message()),
            tr!("A message is already sending"),
            out,
        );
        return false;
    }
    let has_recipients = [&draft.to, &draft.cc, &draft.bcc]
        .into_iter()
        .flatten()
        .any(|address| !address.trim().is_empty());
    if !has_recipients {
        say_about_send(
            state,
            Some(made.message()),
            tr!("Add at least one recipient"),
            out,
        );
        return false;
    }
    let queued = new_queued_send_id();
    out.commands.push(UiCommand::PersistQueuedSend {
        id: queued,
        draft: draft.clone(),
    });
    let held = Held::Made {
        draft: Box::new(draft),
        made,
    };
    hold(state, held, queued, out);
    true
}

/// `held` is the send under way: held for the delay, or sent now when there
/// is none.
fn hold(state: &mut AppState, held: Held, queued: QueuedSendId, out: &mut Outcome) {
    state.sending.last_token = state.sending.last_token.wrapping_add(1);
    let token = state.sending.last_token;
    state.sending.current = Some(Outgoing {
        token,
        held,
        queued,
        is_released: false,
    });
    let seconds = u32::from(state.settings.send_delay_seconds);
    if seconds == 0 {
        release(state, out);
        return;
    }
    show_toast(state, delayed_send_toast_title(seconds), true, out);
    out.effects.push(Effect::HoldSend {
        send: token,
        seconds,
    });
}

impl AppState {
    /// The delay of send `send` is over: it goes to the engine. A send that
    /// was taken back, or a later one, is not this one, and nothing happens.
    pub fn send_delay_elapsed(&mut self, send: u32) -> Outcome {
        let mut out = Outcome::default();
        if self
            .sending
            .current
            .as_ref()
            .is_some_and(|outgoing| outgoing.token == send && !outgoing.is_released)
        {
            release(self, &mut out);
        }
        out
    }
}

/// Hand the held message to the engine.
fn release(state: &mut AppState, out: &mut Outcome) {
    let draft = state
        .sending
        .current
        .as_ref()
        .and_then(|outgoing| match &outgoing.held {
            Held::Written {
                composer, options, ..
            } => {
                let mut draft = composing::draft_from(state, composer, true)?;
                options.apply(&mut draft);
                Some(draft)
            }
            Held::Made { draft, .. } => Some(draft.as_ref().clone()),
        });
    let Some(draft) = draft else {
        // Its account went away during the delay.
        return failed(state, &tr!("Could not queue message for sending"), out);
    };
    if let Some(outgoing) = state.sending.current.as_mut() {
        outgoing.is_released = true;
    }
    out.commands.push(UiCommand::Send(draft));
    show_toast(state, tr!("Sending…"), false, out);
}

/// Say `text` about a send: in the window of the mail a reply answers (so a
/// reply pressed in a message window hears of it there, with the main window
/// closed too), else in the main window.
fn say_about_send(
    state: &mut AppState,
    message: Option<MessageId>,
    text: String,
    out: &mut Outcome,
) {
    match message {
        Some(message) => notices::say_for_message(state, message, text, out),
        None => notices::say(state, text, out),
    }
}

fn show_toast(state: &mut AppState, text: String, undo: bool, out: &mut Outcome) {
    let message_window = state
        .sending
        .current
        .as_ref()
        .and_then(|outgoing| outgoing.held.message())
        .filter(|message| state.window_readers.contains_key(message));
    // Stays until the send moves on: the countdown must not go before Undo
    // stops being possible.
    state.sending.toast = Some(ToastDto {
        id: state.removals.next_id(),
        text,
        undo,
        undo_label: if undo { tr!("Undo") } else { String::new() },
        action_label: None,
        timeout_ms: None,
        window: None,
        message_window,
    });
    out.patch(toasts_patch(state));
}

/// The Undo button of toast `id`: each toast takes back only what it is
/// about. A toast that is gone, or whose moment has passed, does nothing.
pub(super) fn undo_toast<Tz: TimeZone>(
    state: &mut AppState,
    id: u32,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    if state
        .sending
        .toast
        .as_ref()
        .is_some_and(|toast| toast.id == id && toast.undo)
    {
        return take_back(state, out);
    }
    if state.removals.offers_undo(id) {
        deleting::undo(state, now, out);
    }
}

/// Undo within the delay: the message comes back as it was, and is not sent.
fn take_back(state: &mut AppState, out: &mut Outcome) {
    let Some(outgoing) = state
        .sending
        .current
        .take_if(|outgoing| !outgoing.is_released)
    else {
        return;
    };
    out.commands.push(UiCommand::ForgetQueuedSend {
        id: outgoing.queued,
    });
    state.sending.toast = None;
    out.patch(toasts_patch(state));
    say_about_send(
        state,
        outgoing.held.message(),
        undo_delayed_send_toast().to_string(),
        out,
    );
    put_back(state, outgoing, out);
}

/// A toast was closed or timed out. The send toast only hides: the send goes
/// on, as in GNOME.
pub(super) fn dismiss(state: &mut AppState, id: u32) -> bool {
    state
        .sending
        .toast
        .take_if(|toast| toast.id == id)
        .is_some()
}

/// The message comes back on screen, where GNOME puts it: in the main window
/// when it was written there and that place is free, else in a window of its
/// own, beside the one being written meanwhile.
fn put_back(state: &mut AppState, outgoing: Outgoing, out: &mut Outcome) {
    let (composer, was) = match outgoing.held {
        Held::Written { composer, was, .. } => (composer, was),
        Held::Made { draft, made } => return put_back_made(state, *draft, made, out),
    };
    let place = restore_place(state, was == Was::Window, WindowTitle::Compose, out);
    let id = composer.id;
    composing::reopen(state, *composer, place, out);
    // Its account may be gone: it moves to another first, as a message does,
    // since a file is written only for a message of a known account.
    composing::accounts_changed(state, out);
    // Its queued copy is being forgotten and its file went when it was
    // queued: the file is written now, not after the next pause, so a crash
    // in between does not lose the message.
    out.append(state.autosave_local(id));
}

/// Where a message that did not go comes back: GNOME's
/// `unsent_draft_restore` (its window closed when it was queued).
fn restore_place(
    state: &mut AppState,
    was_window: bool,
    title: WindowTitle,
    out: &mut Outcome,
) -> Place {
    let inline_busy = state
        .composing
        .composer
        .as_ref()
        .is_some_and(Composer::has_something_to_lose);
    match unsent_draft_restore(false, was_window, inline_busy) {
        UnsentDraftRestore::Inline => {
            drafting::make_room(state, out);
            Place::Inline
        }
        UnsentDraftRestore::ExistingWindow | UnsentDraftRestore::NewWindow => Place::Window(title),
    }
}

/// A made message that did not go: its area hears of it, and the message
/// opens in a composer (GNOME), written down at once.
fn put_back_made(state: &mut AppState, draft: ComposeDraft, made: Made, out: &mut Outcome) {
    match made {
        Made::InviteReply { .. } => invites::reply_not_sent(state, out),
    }
    let place = restore_place(state, false, WindowTitle::Reply, out);
    if let Some(id) = composing::open_from_draft(state, draft, place, out) {
        out.append(state.autosave_local(id));
    }
}

/// `account` was removed. A message of that account waiting in its delay
/// cannot go: it fails now and comes back, written down at once. Waiting for
/// the delay's end (GNOME's moment, when the engine finds no worker) would
/// leave it nowhere meanwhile: the store took its queued copy with the
/// account. A message already with the engine gets its answer as usual.
pub(super) fn account_removed(state: &mut AppState, account: AccountId, out: &mut Outcome) {
    let is_held_for_it = state
        .sending
        .current
        .as_ref()
        .is_some_and(|outgoing| !outgoing.is_released && outgoing.held.account() == account);
    if is_held_for_it {
        tracing::info!(account = ?account, "account removed during a send delay: the send fails");
        failed(state, &tr!("Could not queue message for sending"), out);
    }
}

/// What the engine says about the send it was given.
pub(super) fn progress(state: &mut AppState, progress: SendState, out: &mut Outcome) {
    // A reaction is sent beside no composer's message; its answer is its own.
    if reactions::send_progress(state, &progress, out) {
        return;
    }
    let with_engine = state
        .sending
        .current
        .as_ref()
        .is_some_and(|outgoing| outgoing.is_released);
    if !with_engine {
        return;
    }
    match progress {
        SendState::Queued | SendState::Sending => {}
        SendState::Sent { message_id_hdr } => sent(state, message_id_hdr, out),
        SendState::Failed(reason) => failed(state, &reason, out),
    }
}

fn sent(state: &mut AppState, message_id_hdr: String, out: &mut Outcome) {
    let Some(outgoing) = state.sending.current.take() else {
        return;
    };
    out.commands.push(UiCommand::ForgetQueuedSend {
        id: outgoing.queued,
    });
    state.sending.toast = None;
    let email = account_email(state, &outgoing.held);
    let detail = send_detail(state, &outgoing.held, None);
    let title = match outgoing.held {
        Held::Written { .. } => trs!("Message sent"),
        Held::Made {
            made: Made::InviteReply { .. },
            ..
        } => trs!("Invite response sent"),
    };
    state.record_activity_detail(
        KIND_MAIL,
        ActivityOutcome::Success,
        title,
        detail,
        &email,
        String::new(),
    );
    out.patch(toasts_patch(state));
    say_sent(state, &outgoing.held, message_id_hdr, &email, out);
    if let Held::Made {
        made: Made::InviteReply { .. },
        ..
    } = outgoing.held
    {
        invites::reply_sent(state, out);
    }
}

/// "Message sent", with an extension's button when one offers it.
fn say_sent(
    state: &mut AppState,
    held: &Held,
    message_id_hdr: String,
    email: &str,
    out: &mut Outcome,
) {
    let facts = SentFacts {
        account: held.account(),
        message_id_hdr,
        thread_id: held.thread(),
    };
    let text = sent_toast_title(Some(email));
    match extensions::sent_toast_action(state, &facts) {
        Some(action) => {
            notices::say_with_action_for(state, held.message(), text, action, out);
        }
        None => say_about_send(state, held.message(), text, out),
    }
}

/// The engine could not send it: say why, and put the message back so
/// nothing is lost.
fn failed(state: &mut AppState, reason: &str, out: &mut Outcome) {
    let Some(outgoing) = state.sending.current.take() else {
        return;
    };
    out.commands.push(UiCommand::ForgetQueuedSend {
        id: outgoing.queued,
    });
    state.sending.toast = None;
    let email = account_email(state, &outgoing.held);
    let detail = send_detail(state, &outgoing.held, Some(reason));
    let debug = state
        .accounts
        .iter()
        .find(|account| account.id == outgoing.held.account())
        .map(|account| account_debug(account, reason))
        .unwrap_or_else(|| format!("status: {reason}"));
    state.record_activity_detail(
        KIND_MAIL,
        ActivityOutcome::Failure,
        trs!("Send failed"),
        detail,
        &email,
        debug,
    );
    out.patch(toasts_patch(state));
    say_about_send(
        state,
        outgoing.held.message(),
        trf!("Send failed: {reason}", reason = reason),
        out,
    );
    put_back(state, outgoing, out);
}

fn account_email(state: &AppState, held: &Held) -> String {
    state
        .accounts
        .iter()
        .find(|account| account.id == held.account())
        .map(|account| account.email.clone())
        .unwrap_or_default()
}

/// The activity log's line about a send, as GNOME writes it.
fn send_detail(state: &AppState, held: &Held, error: Option<&str>) -> String {
    let email = account_email(state, held);
    let written = match held {
        Held::Written { composer, .. } => composing::draft_from(state, composer, false)
            .ok_or_else(|| composer.subject().to_string()),
        Held::Made { draft, .. } => Ok(draft.as_ref().clone()),
    };
    let draft = match written {
        Ok(draft) => draft,
        Err(subject) => {
            return format_send_detail(Some(&email), &[], &[], &[], &subject, error);
        }
    };
    format_send_detail(
        Some(&email),
        &draft.to,
        &draft.cc,
        &draft.bcc,
        &draft.subject,
        error,
    )
}

// --- the sends a crash left ---

/// The engine found sends that never finished. They are asked about once an
/// account is known and no other question is open.
pub(super) fn recovered(state: &mut AppState, sends: Vec<QueuedSend>, out: &mut Outcome) {
    state.sending.recovered = sends;
    ask_about_queued(state, out);
}

pub(super) fn ask_about_queued(state: &mut AppState, out: &mut Outcome) {
    let sending = &state.sending;
    if sending.is_asked
        || sending.recovered.is_empty()
        || state.accounts.is_empty()
        || asking::is_asking(state)
    {
        return;
    }
    state.sending.is_asked = true;
    asking::ask(state, Ask::FinishSending, out);
}

impl AppState {
    pub(super) fn queued_recovered_count(&self) -> usize {
        self.sending.recovered.len()
    }
}

/// The answer about the sends a crash left. Restore opens the first, as a
/// message to check and send again (it may have gone out already); Discard
/// forgets them all; Escape keeps them for the next start. Those not opened
/// stay in the queue and are offered at the next start.
pub(super) fn answer_queued(state: &mut AppState, choice: RecoveryChoice, out: &mut Outcome) {
    let recovered = std::mem::take(&mut state.sending.recovered);
    match choice {
        RecoveryChoice::Discard => {
            out.commands.extend(
                recovered
                    .iter()
                    .map(|send| UiCommand::ForgetQueuedSend { id: send.id }),
            );
            return;
        }
        RecoveryChoice::DecideLater => {
            state.sending.recovered = recovered;
            return;
        }
        RecoveryChoice::Restore => {}
    }
    // As in GNOME, each comes back in a window of its own, to be checked
    // and sent again; those of an account that is gone wait for the next
    // start.
    let mut kept = Vec::new();
    for send in recovered {
        if !restore(state, &send, out) {
            kept.push(send);
        }
    }
    if !kept.is_empty() {
        let text = ntr!(
            "{n} more saved draft is still on this computer; it comes back at the next start",
            "{n} more saved drafts are still on this computer; they come back at the next start",
            kept.len()
        );
        notices::say(state, text, out);
    }
    state.sending.recovered = kept;
}

/// Open `send` in a window of its own, to be checked and sent again; the
/// queued copy goes once the composer holds it (the bridge writes the file
/// that covers it before the engine forgets the queue's). False when it
/// could not be opened, so it is kept for the next start.
fn restore(state: &mut AppState, send: &QueuedSend, out: &mut Outcome) -> bool {
    let place = Place::Window(WindowTitle::Compose);
    let Some(id) = composing::open_from_draft(state, send.draft.clone(), place, out) else {
        return false;
    };
    out.commands
        .push(UiCommand::ForgetQueuedSend { id: send.id });
    out.append(state.autosave_local(id));
    out.effects.push(Effect::AutosaveSoon { composer: id });
    true
}
