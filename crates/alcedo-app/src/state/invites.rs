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
//! copy). Accept and Tentative also open the invitation file with the
//! system's calendar app, as GNOME does when no calendar extension takes it;
//! "Add to Calendar" does only that. Both go through the attachment Open
//! path (its checks, a private copy, the opener seam).

use std::collections::{HashMap, HashSet};

use alcedo_core::{
    BodyAttachment, CidInline, MessageId, ParsedInvite, ParticipationStatus, ReplyPlanner,
    SelfAddresses, SpecialUse, is_calendar_part, parse_ics_with_method, reply_in_reply_to,
    reply_references,
};
use alcedo_i18n::{tr, trf};

use super::reader_extras::{envelope_of_message, readers_changed};
use super::sending::{self, Made};
use super::{AppState, IntentError, Outcome, composing, desktop, notices};
use crate::contract::{
    AttachmentAction, InviteAddDto, InviteAnsweredDto, InviteBannerDto, InviteButtonDto,
    InviteStatus, MessageAction,
};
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
        MessageAction::AddToCalendar => {
            let sha256 = readable_part(state, id)?.0.to_string();
            add_to_calendar(state, id, sha256, out)
        }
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
    let reply = match make_reply(state, id, status) {
        Ok(reply) => reply,
        Err(reason) => {
            notices::say_for_message(state, id, reason, out);
            return Ok(());
        }
    };
    tracing::info!(message = id.0, ?status, "sending a reply to an invitation");
    if matches!(status, InviteStatus::Accepted | InviteStatus::Tentative) {
        // GNOME adds the meeting before the reply goes; a file that cannot
        // be opened from here does not stop the reply.
        if let Err(err) = add_to_calendar(state, id, sha256, out) {
            tracing::debug!(%err, "the invitation file was not opened");
        }
    }
    state.invites.pending = Some(PendingReply {
        message: id,
        status,
        organizer: reply.organizer,
    });
    if !sending::queue_made(state, reply.draft, Made::InviteReply { message: id }, out) {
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

/// Open the invitation file with the system's calendar app, through the
/// attachment Open path (GNOME's `open_invitation_file`).
fn add_to_calendar(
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
