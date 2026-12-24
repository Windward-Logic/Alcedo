//! Reply, Reply All, Reply to List and Forward: a new message made from the
//! open mail. Who it goes to and which address it is sent from come from
//! `alcedo_core::ReplyPlanner`, the words from [`crate::reply_draft`], so both
//! apps agree; this only gathers what they need from the screen's state.
//!
//! The mail's body is held for the open message only, so a reply asked for
//! before the body arrived waits for it (GNOME would quote nothing).

use alcedo_core::{
    ComposeFormat, ComposeFromChoice, Envelope, ListUnsubscribe, MessageId, ReplyFrom, ReplyMode,
    ReplyPlanner, SelfAddresses, SpecialUse, reply_in_reply_to, reply_references,
};
use chrono::{DateTime, TimeZone};

use super::asking::Ask;
use super::composing::Place;
use super::reader::LoadedBody;
use super::reader_extras::envelope_of_message;
use super::{AppState, IntentError, Outcome, asking, composing, extensions};
use crate::compose_attachments::strip_cid_images;
use crate::compose_rules::from_label;
use crate::contract::ComposerFocus;
use crate::reply_draft::{DraftText, forward_text, quote_source, reply_text};
use crate::signature_rules::has_text;

/// What the user asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reply {
    To(ReplyMode),
    Forward,
}

/// The headers that tie a reply to the mail it answers, and the thread it
/// belongs to. Sending (3.8) writes them into the message.
#[derive(Debug)]
pub(super) struct Threading {
    pub in_reply_to: Option<String>,
    pub references: Option<String>,
    /// `None` for a draft that was saved without one.
    pub thread: Option<alcedo_core::ThreadId>,
}

/// What a new reply or forward starts with.
pub(super) struct Prepared {
    pub account: alcedo_core::AccountId,
    pub from: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub text: DraftText,
    pub format: ComposeFormat,
    pub threading: Threading,
    pub focus: ComposerFocus,
    /// The text carries the account's signature.
    pub has_signature: bool,
    /// The sender to approve once the reply is sent, when an extension says
    /// so. A forward approves nobody.
    pub approve_contact: Option<String>,
}

/// The user asked to reply to, or forward, the open message `id`, at `place`.
/// In the main window, a message being written there that holds something is
/// asked about first, as Discard is; a window of its own leaves it alone.
pub(super) fn start<Tz: TimeZone>(
    state: &mut AppState,
    id: MessageId,
    reply: Reply,
    place: Place,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    // The main reader's message, or one in a window of its own.
    if envelope_of_message(state, id).is_none() || state.reader_of(id).is_none() {
        return Err(IntentError::UnknownMessage);
    }
    if place == Place::Inline
        && let Some(composer) = composing::unfinished(state)
    {
        asking::ask(
            state,
            Ask::ReplaceDraft {
                composer,
                message: id,
                reply,
            },
            out,
        );
        return Ok(());
    }
    open(state, id, reply, place, now, out)
}

/// Open the composer for `reply` at `place`, or note that it waits for the
/// body. Does nothing when the user has moved to another message meanwhile.
pub(super) fn open<Tz: TimeZone>(
    state: &mut AppState,
    id: MessageId,
    reply: Reply,
    place: Place,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let Some(reader) = state.reader_of_mut(id) else {
        return Ok(());
    };
    if reader.body.is_none() {
        reader.pending_reply = Some((reply, place));
        return Ok(());
    }
    let prepared = prepare(state, id, reply, now)?;
    composing::open_prepared(state, prepared, place, out);
    Ok(())
}

/// The body of `id` came: carry out the reply that waited for it.
pub(super) fn body_arrived<Tz: TimeZone>(
    state: &mut AppState,
    id: MessageId,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    let waiting = state
        .reader_of_mut(id)
        .and_then(|reader| reader.pending_reply.take());
    if let Some((reply, place)) = waiting
        && let Err(error) = start(state, id, reply, place, now, out)
    {
        tracing::debug!(%error, "a reply that waited for its body was dropped");
    }
}

/// What the planner and the text writer decided, before the From is made a
/// label.
struct Planned {
    text: DraftText,
    to: Vec<String>,
    cc: Vec<String>,
    from: ReplyFrom,
    in_reply_to: Option<String>,
    references: Option<String>,
    focus: ComposerFocus,
}

#[expect(clippy::too_many_lines)]
fn prepare<Tz: TimeZone>(
    state: &AppState,
    id: MessageId,
    reply: Reply,
    now: &DateTime<Tz>,
) -> Result<Prepared, IntentError> {
    let envelope = envelope_of_message(state, id).ok_or(IntentError::UnknownMessage)?;
    let body = state
        .reader_of(id)
        .and_then(|reader| reader.body.as_ref())
        .ok_or(IntentError::UnknownMessage)?;
    let account = state
        .accounts
        .iter()
        .find(|account| account.id == envelope.account_id)
        .ok_or(IntentError::UnknownAccount)?;
    let (identities, catch_all) = composing::own_addresses(state, account.id);
    let is_sent = state
        .folder(envelope.folder_id)
        .is_some_and(|folder| folder.special == SpecialUse::Sent);
    let planner = ReplyPlanner::new(
        envelope,
        SelfAddresses::new(&account.email, identities, catch_all),
        is_sent,
    );

    let (format, quoted) = quote_source(Some(&body.mail.html), &body.mail.text);
    // The quoted mail's pictures are not parts of the new message, so a
    // `cid:` picture would only show as a broken one.
    let quoted = if format == ComposeFormat::Html {
        strip_cid_images(&quoted)
    } else {
        quoted
    };
    // `reply_text` and `forward_text` clean the signature for the format it
    // goes into, as for a new message.
    let signature = state.composing.signing.signature_of(account.id);
    let zone = now.timezone();
    let parent = body.message_id_header.as_deref();
    let planned = match reply {
        Reply::To(mode) => {
            let plan = planner.plan(mode);
            Planned {
                text: reply_text(envelope, &quoted, format, signature, &zone),
                to: plan.to,
                cc: plan.cc,
                from: plan.from,
                in_reply_to: reply_in_reply_to(parent),
                references: reply_references(body.references_header.as_deref(), parent),
                focus: ComposerFocus::Body,
            }
        }
        Reply::Forward => Planned {
            text: forward_text(envelope, &quoted, format, signature, &zone),
            to: Vec::new(),
            cc: Vec::new(),
            from: planner.from_choice(),
            in_reply_to: None,
            references: None,
            focus: ComposerFocus::To,
        },
    };
    let choice = match planned.from {
        ReplyFrom::AccountDefault => ComposeFromChoice::Account,
        ReplyFrom::Identity(identity) => ComposeFromChoice::Identity(identity),
        ReplyFrom::Alias(email) => ComposeFromChoice::Custom {
            display_name: account.display_name.clone(),
            email,
        },
    };
    Ok(Prepared {
        account: account.id,
        from: from_label(&choice, account, identities),
        to: planned.to,
        cc: planned.cc,
        text: planned.text,
        format,
        threading: Threading {
            in_reply_to: planned.in_reply_to,
            references: planned.references,
            thread: Some(envelope.thread_id),
        },
        focus: planned.focus,
        has_signature: has_text(signature),
        approve_contact: match reply {
            Reply::To(_) => approved_on_reply(state, envelope, body),
            Reply::Forward => None,
        },
    })
}

/// GNOME's `reply_draft_for`: the sender, when an extension wants them
/// approved. The rules read a missing header as "not known", so a loaded mail
/// without one is passed as an empty header.
fn approved_on_reply(state: &AppState, envelope: &Envelope, body: &LoadedBody) -> Option<String> {
    let from = &envelope.from.first()?.email;
    let no_header = ListUnsubscribe {
        https: None,
        mailto: None,
        one_click: false,
    };
    let header = body.list_unsubscribe.as_ref().unwrap_or(&no_header);
    extensions::approves_on_reply(state, from, header).then(|| from.clone())
}
