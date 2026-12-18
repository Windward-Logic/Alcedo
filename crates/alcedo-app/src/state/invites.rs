//! Meeting invites in the reader (Phase 7, tasks 7.4 and 7.7): the banner,
//! the replies and Add to calendar, as GNOME's `meeting_invite.rs` and
//! `mail/invite_response.rs`. The rules (the banner's words, who the reply
//! goes to, its calendar file and text) are `alcedo-app`'s
//! [`crate::invite_banner`] and [`crate::invite_reply`], shared with GNOME.
//!
//! **What the banner shows** comes from the calendar part the message's body
//! brought, by message, so a message window has its own. Every word is plain
//! text; the invite's description is not shown (GNOME shows none), so no
//! HTML from the invite reaches the page.
//!
//! **A reply** goes through the send path like any message
//! ([`sending::queue_made`]: one at a time, the delay with Undo, the queued
//! copy). Accept and Tentative also add the meeting to a calendar, as
//! "Add to Calendar" does: each extension is offered it first
//! (`ExtensionRules::add_invite_to_calendar`), and when none takes it the
//! invitation file opens with the system's calendar app, as in GNOME. The
//! file goes through the attachment Open path (its checks, a private copy,
//! the opener seam).

use std::collections::{HashMap, HashSet};

use alcedo_core::{
    BodyAttachment, CidInline, MessageId, ParsedInvite, ParticipationStatus, ReplyPlanner,
    SelfAddresses, SpecialUse, build_ics, is_calendar_part, parse_ics_with_method,
    reply_in_reply_to, reply_references,
};
use alcedo_i18n::{tr, trf};

use super::reader_extras::{envelope_of_message, readers_changed};
use super::sending::{self, Made};
use super::{AppState, IntentError, Outcome, composing, desktop, extensions, notices};
use crate::contract::{
    AttachmentAction, InviteAddDto, InviteAnsweredDto, InviteBannerDto, InviteButtonDto,
    InviteStatus, MessageAction,
};
use crate::extension_rules::{INVITE_ICS_MAX_BYTES, InviteFacts, InviteFile, InviteFileRef};
use crate::invite_banner::{
    ClockStyle, InviteText, WhenFormat, invitation_title, invite_text, loading_text,
    response_summary, rsvp_available, unreadable_text, write_date_plain,
};
use crate::invite_reply::{InviteReply, InviteReplyFacts, build_invite_reply};

/// The desktop writes times on a 24-hour clock: GNOME's when it cannot read
/// the desktop's setting, and the activity log's.
const CLOCK: ClockStyle = ClockStyle::TwentyFourHour;

/// What the banners keep between intents, by message.
#[derive(Debug, Default)]
pub(super) struct Invites {
    /// The calendar part of each message a reader shows, as its body brought
    /// it.
    parts: HashMap<MessageId, CalendarPart>,
    /// The reply each message got this run (GNOME keeps them while it runs).
    answered: HashMap<MessageId, InviteStatus>,
    /// Messages whose "Change" was pressed: the buttons show again.
    changing: HashSet<MessageId>,
    /// The reply on its way.
    pending: Option<PendingReply>,
}

#[derive(Debug)]
struct CalendarPart {
    sha256: String,
    /// The file's name, as the message gives it.
    filename: String,
    /// `None` while its bytes are not here.
    file: Option<CalendarFile>,
}

#[derive(Debug)]
struct CalendarFile {
    ics: Vec<u8>,
    /// `None` when it is not a calendar this app reads, or holds no event.
    invite: Option<ParsedInvite>,
}

#[derive(Debug)]
struct PendingReply {
    message: MessageId,
    status: InviteStatus,
    /// Who the "Response sent to …" toast names.
    organizer: String,
}

/// The body of message `id` arrived for a reader that shows it: note its
/// calendar part (the first, as GNOME), and forget those of messages no
/// reader shows any more.
pub(super) fn body_arrived(
    state: &mut AppState,
    id: MessageId,
    attachments: &[BodyAttachment],
    cids: &[CidInline],
) {
    let gone: Vec<MessageId> = state
        .invites
        .parts
        .keys()
        .filter(|shown| **shown != id && state.reader_of(**shown).is_none())
        .copied()
        .collect();
    let parts = &mut state.invites.parts;
    for message in gone {
        parts.remove(&message);
    }
    let Some(part) = attachments
        .iter()
        .find(|attachment| is_calendar_part(&attachment.mime, &attachment.filename))
    else {
        parts.remove(&id);
        return;
    };
    let file = cids
        .iter()
        .find(|cid| cid.sha256 == part.sha256)
        .map(|cid| CalendarFile {
            ics: cid.bytes.clone(),
            invite: parse_ics_with_method(&cid.bytes)
                .ok()
                .filter(|invite| !invite.drafts.is_empty()),
        });
    parts.insert(
        id,
        CalendarPart {
            sha256: part.sha256.clone(),
            filename: part.filename.clone(),
            file,
        },
    );
}

/// The banner of message `id`, when its body brought a calendar part.
pub(super) fn banner_dto(state: &AppState, id: MessageId) -> Option<InviteBannerDto> {
    let part = state.invites.parts.get(&id)?;
    let Some(file) = &part.file else {
        return Some(waiting_banner(loading_text(), loading_text()));
    };
    let Some(text) = read_invite(state, id, file) else {
        return Some(waiting_banner(String::new(), unreadable_text()));
    };
    Some(invite_banner(state, id, text))
}

/// The banner before the file is read, or of one that cannot be: a title,
/// and "Add to Calendar" off with why.
fn waiting_banner(when: String, why: String) -> InviteBannerDto {
    InviteBannerDto {
        title: invitation_title(),
        when,
        location: None,
        is_cancelled: false,
        buttons: Vec::new(),
        is_busy: false,
        answered: None,
        add_to_calendar: Some(InviteAddDto {
            label: tr!("Add to Calendar"),
            tooltip: why,
            is_enabled: false,
        }),
    }
}

fn invite_banner(state: &AppState, id: MessageId, text: InviteText) -> InviteBannerDto {
    let area = &state.invites;
    let sent = area.answered.get(&id).copied();
    let shows_answer = text.offers_reply && sent.is_some() && !area.changing.contains(&id);
    let buttons = if text.offers_reply && !shows_answer {
        reply_buttons(sent)
    } else {
        Vec::new()
    };
    let answered = sent
        .filter(|_| shows_answer)
        .map(|status| InviteAnsweredDto {
            text: response_summary(participation(status)),
            // TRANSLATORS: button (verb) after an invitation reply was sent; shows Accept / Tentative / Decline again.
            change_label: tr!("Change"),
            change_tooltip: tr!("Send a different response"),
        });
    let add_to_calendar = (!text.offers_reply).then(|| InviteAddDto {
        label: tr!("Add to Calendar"),
        tooltip: text.add_tooltip,
        is_enabled: true,
    });
    InviteBannerDto {
        title: text.title,
        when: text.when,
        location: text.location,
        is_cancelled: text.is_cancelled,
        buttons,
        is_busy: area
            .pending
            .as_ref()
            .is_some_and(|pending| pending.message == id),
        answered,
        add_to_calendar,
    }
}

/// GNOME's Accept, Tentative and Decline, with the last reply marked.
fn reply_buttons(sent: Option<InviteStatus>) -> Vec<InviteButtonDto> {
    [
        (
            InviteStatus::Accepted,
            tr!("Accept"),
            tr!("Reply that you will attend and add the meeting to your calendar"),
        ),
        (
            InviteStatus::Tentative,
            tr!("Tentative"),
            tr!("Reply that you might attend and add the meeting to your calendar"),
        ),
        (
            InviteStatus::Declined,
            tr!("Decline"),
            tr!("Reply that you won't attend"),
        ),
    ]
    .into_iter()
    .map(|(status, label, tooltip)| InviteButtonDto {
        status,
        label,
        tooltip,
        is_current: sent == Some(status),
    })
    .collect()
}

/// The banner's words for the file of message `id`.
fn read_invite(state: &AppState, id: MessageId, file: &CalendarFile) -> Option<InviteText> {
    let invite = file.invite.as_ref()?;
    let account_email = account_email(state, id);
    let look = WhenFormat {
        viewer: viewer_zone(state),
        clock: CLOCK,
        write_date: &write_date_plain,
    };
    invite_text(invite.method.clone(), &invite.drafts, &account_email, &look)
}

/// The user's zone, else UTC (as GNOME).
fn viewer_zone(state: &AppState) -> chrono_tz::Tz {
    state
        .config
        .time_zone
        .as_deref()
        .and_then(|name| name.parse().ok())
        .unwrap_or(chrono_tz::Tz::UTC)
}

fn account_email(state: &AppState, id: MessageId) -> String {
    envelope_of_message(state, id)
        .and_then(|envelope| {
            state
                .accounts
                .iter()
                .find(|account| account.id == envelope.account_id)
        })
        .map(|account| account.email.clone())
        .unwrap_or_default()
}

fn participation(status: InviteStatus) -> ParticipationStatus {
    match status {
        InviteStatus::Accepted => ParticipationStatus::Accepted,
        InviteStatus::Tentative => ParticipationStatus::Tentative,
        InviteStatus::Declined => ParticipationStatus::Declined,
    }
}

pub(super) fn act(
    state: &mut AppState,
    id: MessageId,
    action: MessageAction,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if state.reader_of(id).is_none() {
        return Err(IntentError::UnknownMessage);
    }
    match action {
        MessageAction::InviteReply { status } => reply(state, id, status, out),
        MessageAction::ChangeInviteReply => change(state, id, out),
        MessageAction::AddToCalendar => add_from_banner(state, id, out),
        _ => Err(IntentError::UnknownAction),
    }
}

/// The calendar part of `id` and its invite, once read. Anything else was
/// not offered on screen.
fn readable_part(
    state: &AppState,
    id: MessageId,
) -> Result<(&str, &[u8], &ParsedInvite), IntentError> {
    let part = state
        .invites
        .parts
        .get(&id)
        .ok_or(IntentError::UnknownAction)?;
    let file = part.file.as_ref().ok_or(IntentError::UnknownAction)?;
    let invite = file.invite.as_ref().ok_or(IntentError::UnknownAction)?;
    Ok((part.sha256.as_str(), file.ics.as_slice(), invite))
}

/// Accept, Tentative or Decline: the reply goes to the send path. Refused,
/// with GNOME's words, while another message sends.
fn reply(
    state: &mut AppState,
    id: MessageId,
    status: InviteStatus,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let (sha256, _, invite) = readable_part(state, id)?;
    if !rsvp_available(
        invite.method.clone(),
        &invite.drafts,
        &account_email(state, id),
    ) {
        return Err(IntentError::UnknownAction);
    }
    let sha256 = sha256.to_string();
    if state.invites.pending.is_some()
        || sending::is_busy(state)
        || state.extras.reactions.is_sending()
    {
        notices::say_for_message(
            state,
            id,
            tr!("Wait until the current message finishes sending."),
            out,
        );
        return Ok(());
    }
    let InviteReply {
        draft,
        organizer,
        answered,
    } = match make_reply(state, id, status) {
        Ok(reply) => reply,
        Err(reason) => {
            notices::say_for_message(state, id, reason, out);
            return Ok(());
        }
    };
    tracing::info!(message = id.0, ?status, "sending a reply to an invitation");
    if matches!(status, InviteStatus::Accepted | InviteStatus::Tentative) {
        // GNOME adds the meeting before the reply goes, with the answer in
        // it and no file to open elsewhere; a file that cannot be opened from
        // here does not stop the reply.
        let invite = InviteFacts {
            message: id,
            ics: answered.iter().map(build_ics).collect(),
            drafts: answered,
            file: None,
        };
        if !offered(state, &invite, out)
            && let Err(err) = open_file(state, id, sha256, out)
        {
            tracing::debug!(%err, "the invitation file was not opened");
        }
    }
    state.invites.pending = Some(PendingReply {
        message: id,
        status,
        organizer,
    });
    if !sending::queue_made(state, draft, Made::InviteReply { message: id }, out) {
        state.invites.pending = None;
    }
    readers_changed(state, id, out);
    Ok(())
}

/// The reply to the invite of `id`, or the toast's words for why there is
/// none.
fn make_reply(
    state: &AppState,
    id: MessageId,
    status: InviteStatus,
) -> Result<InviteReply, String> {
    let cannot = || tr!("Couldn't send a response to this invitation");
    let (_, ics, _) = readable_part(state, id).map_err(|_| cannot())?;
    let envelope = envelope_of_message(state, id).ok_or_else(cannot)?;
    let account = state
        .accounts
        .iter()
        .find(|account| account.id == envelope.account_id)
        .ok_or_else(cannot)?;
    let body = state.reader_of(id).and_then(|reader| reader.body.as_ref());
    let parent = body.and_then(|body| body.message_id_header.as_deref());
    let references = body.and_then(|body| body.references_header.as_deref());
    let (identities, catch_all) = composing::own_addresses(state, account.id);
    let is_sent = state
        .folder(envelope.folder_id)
        .is_some_and(|folder| folder.special == SpecialUse::Sent);
    let planner = ReplyPlanner::new(
        envelope,
        SelfAddresses::new(&account.email, identities, catch_all),
        is_sent,
    );
    build_invite_reply(InviteReplyFacts {
        envelope,
        account,
        identities,
        planner: &planner,
        ics,
        status: participation(status),
        in_reply_to: reply_in_reply_to(parent),
        references: reply_references(references, parent),
    })
    .map_err(|err| err.user_message())
}

/// "Change" after a reply: the buttons show again.
fn change(state: &mut AppState, id: MessageId, out: &mut Outcome) -> Result<(), IntentError> {
    if !state.invites.answered.contains_key(&id) {
        return Err(IntentError::UnknownAction);
    }
    state.invites.changing.insert(id);
    readers_changed(state, id, out);
    Ok(())
}

/// The banner's "Add to Calendar": an extension's calendar when one takes
/// the invite, else the file opens in the system's calendar app (GNOME's
/// `offer_add_to_calendar`).
fn add_from_banner(
    state: &mut AppState,
    id: MessageId,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let part = state
        .invites
        .parts
        .get(&id)
        .ok_or(IntentError::UnknownAction)?;
    let (_, ics, invite) = readable_part(state, id)?;
    let sha256 = part.sha256.clone();
    // Not copied when it is too large to offer.
    let facts = (ics.len() <= INVITE_ICS_MAX_BYTES).then(|| InviteFacts {
        message: id,
        drafts: invite.drafts.clone(),
        ics: String::from_utf8_lossy(ics).into_owned(),
        file: Some(InviteFile {
            name: part.filename.clone(),
            sha256: sha256.clone(),
        }),
    });
    if facts.is_some_and(|facts| offered(state, &facts, out)) {
        return Ok(());
    }
    open_file(state, id, sha256, out)
}

/// Whether an extension took `invite`. One over the size cap is not offered.
fn offered(state: &mut AppState, invite: &InviteFacts, out: &mut Outcome) -> bool {
    if invite.ics.len() > INVITE_ICS_MAX_BYTES {
        tracing::info!(
            message = invite.message.0,
            "an invitation over the size cap is not offered to extensions"
        );
        return false;
    }
    extensions::add_invite_to_calendar(state, invite, out)
}

/// An extension's [`InviteFileRef`]: the calendar file of a message a reader
/// still shows opens as "Add to Calendar" opens it. Anything else is let go,
/// with a log line that names no file.
pub(super) fn open_for_extension(
    state: &mut AppState,
    extension: &str,
    file: InviteFileRef,
    out: &mut Outcome,
) {
    let InviteFileRef { message, sha256 } = file;
    let is_shown_invite = state.reader_of(message).is_some()
        && state
            .invites
            .parts
            .get(&message)
            .is_some_and(|part| part.sha256 == sha256);
    if !is_shown_invite {
        tracing::warn!(
            extension,
            "an extension asked to open a file that is no invitation on screen"
        );
        return;
    }
    if let Err(err) = open_file(state, message, sha256, out) {
        tracing::warn!(extension, %err, "an invitation file an extension asked for was not opened");
    }
}

/// Open the invitation file with the system's calendar app, through the
/// attachment Open path (GNOME's `open_invitation_file`).
fn open_file(
    state: &mut AppState,
    id: MessageId,
    sha256: String,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    tracing::info!(message = id.0, "opening an invitation file");
    let open = AttachmentAction::Open {
        message: id,
        sha256,
    };
    desktop::attachment_intent(state, open, out)
}

/// The engine sent the reply: the banner says so in place of its buttons.
pub(super) fn reply_sent(state: &mut AppState, out: &mut Outcome) {
    let Some(pending) = state.invites.pending.take() else {
        return;
    };
    let area = &mut state.invites;
    area.answered.insert(pending.message, pending.status);
    area.changing.remove(&pending.message);
    notices::say_for_message(
        state,
        pending.message,
        trf!(
            "Response sent to {organizer}",
            organizer = pending.organizer
        ),
        out,
    );
    readers_changed(state, pending.message, out);
}

/// The reply did not go (Undo, a refusal): the buttons can be pressed again.
pub(super) fn reply_not_sent(state: &mut AppState, out: &mut Outcome) {
    if let Some(pending) = state.invites.pending.take() {
        readers_changed(state, pending.message, out);
    }
}
