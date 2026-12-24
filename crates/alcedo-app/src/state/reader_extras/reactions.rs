//! Reaction chips, the react button and a reaction mail's original (Phase 7,
//! task 7.6), by GNOME's rules (`mail/reactions.rs`, `mail/sync_events/
//! reader.rs`; the pure parts are in [`crate::reaction_rules`]).
//!
//! **A reaction mail's original** is added to the mail's own body with
//! `reaction_reader_body` and the result goes through the same mail
//! sanitiser as any body, so the page loads it from `/msg/<id>` in the
//! sandboxed frame and nothing is drawn from it in TypeScript. The reaction's
//! own body is kept apart (while a reader shows it) because the demo engine
//! sends the original each time it is asked, and merging in place would add
//! it twice.
//!
//! **A reaction is sent straight to the engine**, as GNOME does (no undo
//! delay: a held composer and a reaction are different things to take back),
//! one send at a time. Its chip shows at once ("You") and is dropped when the
//! engine answers; a failure drops it with a toast.

use std::collections::{HashMap, HashSet};

use alcedo_core::{
    Account, Envelope, GroupedReaction, MessageId, ReactionPerson, ReplyMode, ReplyPlan,
    ReplyPlanner, SelfAddresses, SendState, SpecialUse, UiCommand, group_reactions,
    is_single_reaction_emoji, reply_in_reply_to, reply_references, you_label,
};
use alcedo_i18n::{tr, trf, trs};

use super::{envelope_of_message, now, readers_changed};
use crate::activity_log::{ActivityOutcome, KIND_MAIL};
use crate::contract::{ReactButtonDto, ReactionChipDto, ReactionOriginalDto, ReactionsDto};
use crate::mail_document::MailBody;
use crate::reaction_rules::{ReactionFacts, ReactionTarget, build_reaction_draft, reaction_block};
use crate::state::desktop::notifying;
use crate::state::{AppState, IntentError, Outcome, composing, notices, sending};

/// GNOME's quick reactions.
const QUICK_EMOJI: [&str; 6] = [
    "\u{1f44d}",
    "\u{2764}\u{fe0f}",
    "\u{1f602}",
    "\u{1f389}",
    "\u{1f62e}",
    "\u{1f622}",
];

/// What reactions each message has, and which reaction mails are known.
#[derive(Debug, Default)]
pub struct Reactions {
    /// Who reacted to each message, as the engine listed it. One list per
    /// message opened this run.
    people: HashMap<MessageId, Vec<ReactionPerson>>,
    /// Reactions sent and not yet confirmed, by message (GNOME's optimistic
    /// chips).
    optimistic: HashMap<MessageId, Vec<GroupedReaction>>,
    /// Mails the engine said are reactions.
    marked: HashSet<MessageId>,
    /// What each reaction mail points at.
    originals: HashMap<MessageId, Original>,
    /// The bodies the open readers' mail came with, before an original was
    /// added.
    own_bodies: HashMap<MessageId, MailBody>,
    /// The reaction the engine is sending.
    pending: Option<Pending>,
}

#[derive(Debug)]
struct Original {
    target: MessageId,
    subject: String,
    text: String,
    html: String,
}

#[derive(Debug)]
struct Pending {
    target: MessageId,
    emoji: String,
}

impl Reactions {
    /// The engine says this mail is a reaction (it never gets the new-mail
    /// notification).
    pub(in crate::state) fn is_reaction(&self, id: MessageId) -> bool {
        self.marked.contains(&id)
    }

    /// A reaction is with the engine; no other message goes out beside it.
    pub(in crate::state) fn is_sending(&self) -> bool {
        self.pending.is_some()
    }
}

/// The body of `id` came for a reader. The first time, the engine is asked
/// who reacted to it and whether it is itself a reaction (GNOME asks when a
/// reader opens). Returns the body the reader keeps.
pub(in crate::state) fn compose_body(
    state: &mut AppState,
    id: MessageId,
    mail: MailBody,
    out: &mut Outcome,
) -> MailBody {
    let area = &mut state.extras.reactions;
    let first = area.own_bodies.insert(id, mail.clone()).is_none();
    let mut kept = std::mem::take(&mut state.extras.reactions.own_bodies);
    kept.retain(|message, _| state.reader_of(*message).is_some() || *message == id);
    state.extras.reactions.own_bodies = kept;
    if first {
        out.commands
            .push(UiCommand::LoadReactions { target_id: id });
        out.commands.push(UiCommand::LoadReactionOriginal { id });
    }
    match state.extras.reactions.originals.get(&id) {
        Some(original) => with_original(&mail, original),
        None => mail,
    }
}

/// The reaction's own text, then the subject and body of what it points at.
fn with_original(mail: &MailBody, original: &Original) -> MailBody {
    let original_html = non_blank(&original.html);
    let (html, text) = alcedo_core::reaction_reader_body(
        non_blank(&mail.html),
        &mail.text,
        &original.subject,
        original_html,
        &original.text,
    );
    MailBody {
        html,
        text,
        cid_to_sha: mail.cid_to_sha.clone(),
    }
}

/// A body arrived for `target`, shown or only fetched: a reaction waiting for
/// its original takes it.
pub(in crate::state) fn target_body_arrived(
    state: &mut AppState,
    target: MessageId,
    html: &str,
    text: &str,
    out: &mut Outcome,
) {
    let waiting: Vec<MessageId> = state
        .extras
        .reactions
        .originals
        .iter()
        .filter(|(_, original)| original.target == target && is_blank(original))
        .map(|(reaction, _)| *reaction)
        .collect();
    for reaction in waiting {
        if let Some(original) = state.extras.reactions.originals.get_mut(&reaction) {
            original.html = html.to_string();
            original.text = text.to_string();
        }
        recompose(state, reaction, out);
    }
}

fn non_blank(text: &str) -> Option<&str> {
    (!text.trim().is_empty()).then_some(text)
}

fn is_blank(original: &Original) -> bool {
    original.text.trim().is_empty() && original.html.trim().is_empty()
}

/// Make the readers of `reaction` hold its body with the original added, and
/// prepare their documents again.
fn recompose(state: &mut AppState, reaction: MessageId, out: &mut Outcome) {
    let area = &state.extras.reactions;
    let (Some(own), Some(original)) = (
        area.own_bodies.get(&reaction),
        area.originals.get(&reaction),
    ) else {
        return;
    };
    let merged = with_original(own, original);
    let has_remote_images = merged.has_remote_images();
    for reader in state.readers_of_mut(reaction) {
        if let Some(body) = reader.body.as_mut() {
            body.mail = merged.clone();
            body.has_remote_images = has_remote_images;
        }
    }
    let now = now(state);
    state.refresh_document(&now, out);
}

pub(in crate::state) fn dto(state: &AppState, id: MessageId) -> ReactionsDto {
    let Some(envelope) = envelope_of_message(state, id) else {
        return ReactionsDto::default();
    };
    let area = &state.extras.reactions;
    let own = own_emojis(state, id, envelope);
    let chips = chips(state, id, envelope)
        .into_iter()
        .map(|chip| ReactionChipDto {
            is_mine: own.contains(&chip.emoji),
            emoji: chip.emoji,
            count: chip.count,
            tooltip: chip.names.join("\n"),
        })
        .collect();
    let button = state
        .accounts
        .iter()
        .any(|account| account.id == envelope.account_id)
        .then(|| {
            let reason = block_reason(state, id, envelope);
            ReactButtonDto {
                label: tr!("Add reaction"),
                is_enabled: reason.is_none(),
                tooltip: Some(reason.map_or_else(|| tr!("Add reaction"), str::to_string)),
                emoji: QUICK_EMOJI.iter().map(ToString::to_string).collect(),
                more_label: tr!("More reactions…"),
            }
        });
    let original = area.originals.get(&id).map(|original| ReactionOriginalDto {
        subject: original.subject.clone(),
        doc_url: state
            .reader_of(id)
            .and_then(|reader| reader.body.as_ref())
            .and_then(|body| body.document.as_ref())
            .map(|document| document.url.clone()),
    });
    ReactionsDto {
        chips,
        button,
        line: None,
        original,
    }
}

/// The addresses that are the person's own on the message's account, as
/// GNOME's `self_emails_for`.
fn self_emails(state: &AppState, account: &Account) -> Vec<String> {
    let (identities, _) = composing::own_addresses(state, account.id);
    std::iter::once(account.email.clone())
        .chain(identities.iter().map(|identity| identity.email.clone()))
        .collect()
}

fn chips(state: &AppState, id: MessageId, envelope: &Envelope) -> Vec<GroupedReaction> {
    let Some(account) = state
        .accounts
        .iter()
        .find(|account| account.id == envelope.account_id)
    else {
        return Vec::new();
    };
    let area = &state.extras.reactions;
    let mut chips = group_reactions(
        area.people.get(&id).map(Vec::as_slice).unwrap_or(&[]),
        &self_emails(state, account),
    );
    for chip in area.optimistic.get(&id).into_iter().flatten() {
        if !chips.iter().any(|existing| existing.emoji == chip.emoji) {
            chips.push(chip.clone());
        }
    }
    chips
}

/// The emoji the person already sent, each once (a reaction is told apart by
/// its Message-ID, else its row).
fn own_emojis(state: &AppState, id: MessageId, envelope: &Envelope) -> Vec<String> {
    let area = &state.extras.reactions;
    let mut emojis = Vec::new();
    let mut seen = HashSet::new();
    if let Some(account) = state
        .accounts
        .iter()
        .find(|account| account.id == envelope.account_id)
    {
        let own = self_emails(state, account);
        for person in area.people.get(&id).into_iter().flatten() {
            if !own
                .iter()
                .any(|email| email.eq_ignore_ascii_case(&person.from_email))
            {
                continue;
            }
            let key = person.message_id_hdr.as_ref().map_or_else(
                || format!("row:{}", person.row_id),
                |hdr| format!("hdr:{hdr}"),
            );
            if seen.insert(key) && !emojis.contains(&person.emoji) {
                emojis.push(person.emoji.clone());
            }
        }
    }
    for chip in area.optimistic.get(&id).into_iter().flatten() {
        if !emojis.contains(&chip.emoji) {
            emojis.push(chip.emoji.clone());
        }
    }
    emojis
}

/// Who a reply to everyone would go to.
fn reply_all(state: &AppState, envelope: &Envelope, account: &Account) -> ReplyPlan {
    let (identities, catch_all) = composing::own_addresses(state, account.id);
    let is_sent = state
        .folder(envelope.folder_id)
        .is_some_and(|folder| folder.special == SpecialUse::Sent);
    ReplyPlanner::new(
        envelope,
        SelfAddresses::new(&account.email, identities, catch_all),
        is_sent,
    )
    .plan(ReplyMode::All)
}

/// Why a reaction to `id` cannot be sent, for the button's tooltip and the
/// send path alike.
fn block_reason(state: &AppState, id: MessageId, envelope: &Envelope) -> Option<&'static str> {
    let account = state
        .accounts
        .iter()
        .find(|account| account.id == envelope.account_id)?;
    let body = state.reader_of(id).and_then(|reader| reader.body.as_ref());
    let to_cc_count = envelope
        .to
        .iter()
        .chain(envelope.cc.iter())
        .map(|address| address.email.to_ascii_lowercase())
        .collect::<HashSet<_>>()
        .len();
    let plan = reply_all(state, envelope, account);
    reaction_block(&ReactionFacts {
        is_draft: envelope.draft,
        is_reaction: state.extras.reactions.is_reaction(id),
        has_message_id: body
            .and_then(|body| body.message_id_header.as_deref())
            .is_some_and(|header| !header.trim().is_empty()),
        list_has_action: body.is_some_and(|body| body.list_unsubscribe.is_some()),
        to_cc_count,
        reply_all_recipient_count: plan.to.len() + plan.cc.len(),
        own_reaction_count: own_emojis(state, id, envelope).len(),
        is_loaded: body.is_some(),
        is_encrypted: body.is_some_and(|body| body.pgp.encrypted),
    })
}

/// A reaction was picked for message `id`.
#[expect(clippy::too_many_lines)]
pub(in crate::state) fn react(
    state: &mut AppState,
    id: MessageId,
    emoji: String,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if sending::is_busy(state) || state.extras.reactions.is_sending() {
        notices::say_for_message(
            state,
            id,
            tr!("Wait until the current message finishes sending."),
            out,
        );
        return Ok(());
    }
    if !is_single_reaction_emoji(&emoji) {
        notices::say_for_message(
            state,
            id,
            tr!("That emoji can't be sent as a reaction."),
            out,
        );
        return Ok(());
    }
    let envelope = envelope_of_message(state, id)
        .cloned()
        .ok_or(IntentError::UnknownMessage)?;
    if let Some(reason) = block_reason(state, id, &envelope) {
        notices::say_for_message(state, id, reason.to_string(), out);
        return Ok(());
    }
    if own_emojis(state, id, &envelope).contains(&emoji) {
        return Ok(());
    }
    let account = state
        .accounts
        .iter()
        .find(|account| account.id == envelope.account_id)
        .cloned()
        .ok_or(IntentError::UnknownAccount)?;
    let plan = reply_all(state, &envelope, &account);
    let body = state
        .reader_of(id)
        .and_then(|reader| reader.body.as_ref())
        .ok_or(IntentError::UnknownMessage)?;
    let parent = body.message_id_header.as_deref();
    let in_reply_to = reply_in_reply_to(parent);
    let references = reply_references(body.references_header.as_deref(), parent);
    let draft = build_reaction_draft(
        ReactionTarget {
            envelope: &envelope,
            account_email: &account.email,
            sender_name: &account.sender_name,
            account_display_name: &account.display_name,
            to: plan.to,
            cc: plan.cc,
            from: &plan.from,
            in_reply_to,
            references,
        },
        emoji.clone(),
    );
    let area = &mut state.extras.reactions;
    area.optimistic
        .entry(id)
        .or_default()
        .push(GroupedReaction {
            emoji: emoji.clone(),
            count: 1,
            names: vec![you_label()],
        });
    area.pending = Some(Pending { target: id, emoji });
    out.commands.push(UiCommand::Send(draft));
    readers_changed(state, id, out);
    Ok(())
}

/// The engine's word on the send under way, when it is a reaction. True when
/// the event was about the reaction (the composer's send ignores it).
pub(in crate::state) fn send_progress(
    state: &mut AppState,
    progress: &SendState,
    out: &mut Outcome,
) -> bool {
    if state.extras.reactions.pending.is_none() {
        return false;
    }
    match progress {
        SendState::Queued | SendState::Sending => {}
        SendState::Sent { .. } => sent(state, out),
        SendState::Failed(reason) => failed(state, reason, out),
    }
    true
}

fn account_email(state: &AppState, target: MessageId) -> String {
    envelope_of_message(state, target)
        .and_then(|envelope| {
            state
                .accounts
                .iter()
                .find(|account| account.id == envelope.account_id)
        })
        .map(|account| account.email.clone())
        .unwrap_or_default()
}

fn drop_optimistic(state: &mut AppState, pending: &Pending) {
    let optimistic = &mut state.extras.reactions.optimistic;
    if let Some(chips) = optimistic.get_mut(&pending.target) {
        chips.retain(|chip| chip.emoji != pending.emoji);
        if chips.is_empty() {
            optimistic.remove(&pending.target);
        }
    }
}

fn sent(state: &mut AppState, out: &mut Outcome) {
    let Some(pending) = state.extras.reactions.pending.take() else {
        return;
    };
    drop_optimistic(state, &pending);
    let account = account_email(state, pending.target);
    state.record_activity(
        KIND_MAIL,
        ActivityOutcome::Success,
        trs!("Reaction sent"),
        &account,
        String::new(),
    );
    notices::say_for_message(
        state,
        pending.target,
        trf!("Sent reaction {emoji}", emoji = pending.emoji),
        out,
    );
    // The demo's list does not change with a send, so asking again would only
    // take the chip away (GNOME's demo does the same).
    if !state.config.mock {
        out.commands.push(UiCommand::LoadReactions {
            target_id: pending.target,
        });
    }
    readers_changed(state, pending.target, out);
}

fn failed(state: &mut AppState, reason: &str, out: &mut Outcome) {
    let Some(pending) = state.extras.reactions.pending.take() else {
        return;
    };
    drop_optimistic(state, &pending);
    let account = account_email(state, pending.target);
    state.record_activity(
        KIND_MAIL,
        ActivityOutcome::Failure,
        trs!("Send failed"),
        &account,
        String::new(),
    );
    notices::say_for_message(
        state,
        pending.target,
        trf!("Send failed: {reason}", reason = reason),
        out,
    );
    readers_changed(state, pending.target, out);
}

/// The engine listed who reacted to `target`.
pub(in crate::state) fn loaded(
    state: &mut AppState,
    target: MessageId,
    people: Vec<ReactionPerson>,
    out: &mut Outcome,
) {
    state.extras.reactions.people.insert(target, people);
    readers_changed(state, target, out);
}

/// A reaction mail that arrived, as the engine reported it.
#[derive(Debug)]
pub struct ReactionArrived {
    pub reaction: MessageId,
    pub target: Option<MessageId>,
    pub emoji: String,
    pub from_name: String,
    pub subject: String,
    /// The engine asks for a notification when the window is not attended.
    pub notify: bool,
}

/// A reaction mail is known: it gets no new-mail notification, and one
/// already shown for it (the engine lists a new mail before it says what it
/// is) is taken down.
fn mark(state: &mut AppState, reaction: MessageId, out: &mut Outcome) {
    if state.extras.reactions.marked.insert(reaction) {
        notifying::withdraw_message(state, reaction, out);
    }
}

/// A reaction mail arrived. GNOME notifies "{name} reacted {emoji}" instead
/// of the new-mail notification, and asks again who reacted to its target.
pub(in crate::state) fn received(
    state: &mut AppState,
    arrived: ReactionArrived,
    out: &mut Outcome,
) {
    mark(state, arrived.reaction, out);
    if let Some(target) = arrived.target {
        out.commands
            .push(UiCommand::LoadReactions { target_id: target });
        notifying::reaction_arrived(state, &arrived, out);
    }
    readers_changed(state, arrived.reaction, out);
}

/// The engine found the message a reaction points at.
pub(in crate::state) fn original_ready(
    state: &mut AppState,
    reaction: MessageId,
    target: MessageId,
    subject: String,
    text: String,
    html: String,
    out: &mut Outcome,
) {
    mark(state, reaction, out);
    let original = Original {
        target,
        subject,
        text,
        html,
    };
    let is_missing = is_blank(&original);
    state.extras.reactions.originals.insert(reaction, original);
    // The engine has not stored its body yet: fetch it, and fill the original
    // when it comes (a real engine only).
    if is_missing && !state.config.mock {
        out.commands.push(UiCommand::PrefetchMessage(target));
    }
    recompose(state, reaction, out);
    readers_changed(state, reaction, out);
}
