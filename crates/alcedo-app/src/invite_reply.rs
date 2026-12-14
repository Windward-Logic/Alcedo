//! The reply to a meeting invite (Accept, Tentative, Decline), shared by the
//! GNOME reader (`mail/invite_response.rs`) and the desktop's
//! (`state/invites.rs`): who answers and from which address, the
//! `METHOD:REPLY` calendar file, and the message that carries it, with
//! GNOME's subject and text.
//!
//! No I/O and no screen types: the message, the account and a reply planner
//! in, the message to send out. Sending it, the toasts and opening the
//! calendar file are each front end's.

use alcedo_core::{
    Account, AccountId, AccountIdentity, CalendarEventDraft, ComposeAttachment, ComposeDraft,
    ComposeFormat, Envelope, ParticipationStatus, ReplyFrom, ReplyMode, ReplyPlan, ReplyPlanner,
    apply_participation, build_reply_ics, calendar_invite_reply_subject, format_mailbox,
    parse_ics_with_method, rsvp_responder_email,
};
use alcedo_i18n::{tr, trs};

/// What a reply to an invite is made from.
pub struct InviteReplyFacts<'a> {
    /// The message that brought the invite.
    pub envelope: &'a Envelope,
    /// The account it reached.
    pub account: &'a Account,
    pub identities: &'a [AccountIdentity],
    /// Knows the account's own addresses and plans a reply to the sender.
    pub planner: &'a ReplyPlanner<'a>,
    /// The invite's calendar file, as the message carried it.
    pub ics: &'a [u8],
    pub status: ParticipationStatus,
    /// Threading of the invite message (`reply_in_reply_to`,
    /// `reply_references`).
    pub in_reply_to: Option<String>,
    pub references: Option<String>,
}

/// The reply, ready for the send path.
#[derive(Clone, Debug)]
pub struct InviteReply {
    pub draft: ComposeDraft,
    /// Who the "Response sent to …" toast names: the organizer's name, else
    /// address.
    pub organizer: String,
    /// The invite's events with the person's answer in them, for a calendar
    /// that takes them.
    pub answered: Vec<CalendarEventDraft>,
}

/// Why no reply could be made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum InviteReplyError {
    /// The calendar file is not one this app can read, or holds no event.
    #[error("the calendar file cannot be read")]
    Unreadable,
}

impl InviteReplyError {
    /// The toast's words.
    pub fn user_message(self) -> String {
        match self {
            Self::Unreadable => tr!("Could not read this calendar invitation"),
        }
    }
}

/// The reply to the invite in `facts`. GNOME's rules: the reply goes from the
/// address the invite reached when it is the account's, else from the reply
/// planner's choice; the responder is the attendee among the message's
/// recipients that is the account's own.
pub fn build_invite_reply(facts: InviteReplyFacts<'_>) -> Result<InviteReply, InviteReplyError> {
    let InviteReplyFacts {
        envelope,
        account,
        identities,
        planner,
        ics,
        status,
        in_reply_to,
        references,
    } = facts;
    let drafts = parse_ics_with_method(ics)
        .map_err(|_| InviteReplyError::Unreadable)?
        .drafts;
    if drafts.is_empty() {
        return Err(InviteReplyError::Unreadable);
    }
    let plan = planner.plan(ReplyMode::Sender);
    let fallback = reply_from_address(&plan.from, &account.email, identities);
    let recipients = invitation_recipient_addresses(envelope);
    let responder_email = rsvp_responder_email(&drafts, &recipients, &fallback, |email| {
        planner.address_is_self(email)
    });
    let responder_name =
        (!account.display_name.trim().is_empty()).then_some(account.display_name.as_str());
    let organizer = organizer_label(&drafts);

    let mut answered = drafts.clone();
    for draft in &mut answered {
        apply_participation(draft, &responder_email, responder_name, status);
    }
    let reply_ics = build_reply_ics(&answered, &responder_email, responder_name, status);
    let responder_display = responder_name.unwrap_or(account.email.as_str());
    let mut draft = build_invite_reply_draft(InviteReplyDraft {
        envelope,
        account_id: account.id,
        plan: &plan,
        status,
        drafts: &drafts,
        in_reply_to,
        references,
        reply_ics: reply_ics.into_bytes(),
        responder_display_name: responder_display,
    });
    apply_reply_from(&mut draft, &plan.from, account);
    if !responder_email.eq_ignore_ascii_case(&fallback) {
        apply_reply_from(&mut draft, &ReplyFrom::Alias(responder_email), account);
    }
    Ok(InviteReply {
        draft,
        organizer,
        answered,
    })
}

/// The addresses the invite reached: `Delivered-To`, To and Cc.
pub fn invitation_recipient_addresses(envelope: &Envelope) -> Vec<&str> {
    let routing = envelope.routing_headers();
    routing
        .delivered_to
        .iter()
        .map(String::as_str)
        .chain(envelope.to.iter().map(|address| address.email.as_str()))
        .chain(envelope.cc.iter().map(|address| address.email.as_str()))
        .filter(|email| !email.trim().is_empty())
        .collect()
}

/// The address a reply planned `from` goes out from.
pub fn reply_from_address(
    from: &ReplyFrom,
    account_email: &str,
    identities: &[AccountIdentity],
) -> String {
    match from {
        ReplyFrom::AccountDefault => account_email.to_string(),
        ReplyFrom::Alias(email) => email.clone(),
        ReplyFrom::Identity(id) => identities
            .iter()
            .find(|identity| identity.id == *id)
            .map(|identity| identity.email.clone())
            .unwrap_or_else(|| account_email.to_string()),
    }
}

/// The organizer as the "Response sent to …" toast names them.
pub fn organizer_label(drafts: &[CalendarEventDraft]) -> String {
    drafts
        .iter()
        .find_map(|d| d.details.organizer.as_ref())
        .map(|o| {
            o.name
                .clone()
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| o.email.clone())
        })
        .unwrap_or_else(|| "organizer".to_string())
}

/// What the reply message is made of.
pub struct InviteReplyDraft<'a> {
    pub envelope: &'a Envelope,
    pub account_id: AccountId,
    pub plan: &'a ReplyPlan,
    pub status: ParticipationStatus,
    /// The invite's events as they came (the subject names the first).
    pub drafts: &'a [CalendarEventDraft],
    pub in_reply_to: Option<String>,
    pub references: Option<String>,
    /// The `METHOD:REPLY` calendar file.
    pub reply_ics: Vec<u8>,
    pub responder_display_name: &'a str,
}

/// The reply message: to the organizer (else whom the plan names), GNOME's
/// subject and one line of text, the calendar file as `invite.ics`. Plain,
/// with no read receipt, tracking or contact collection.
pub fn build_invite_reply_draft(facts: InviteReplyDraft<'_>) -> ComposeDraft {
    let InviteReplyDraft {
        envelope,
        account_id,
        plan,
        status,
        drafts,
        in_reply_to,
        references,
        reply_ics,
        responder_display_name: who,
    } = facts;
    let summary = drafts
        .first()
        .map(|d| d.summary.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| trs!("Meeting"));
    let subject = calendar_invite_reply_subject(status, summary);
    let organizer = drafts.iter().find_map(|d| d.details.organizer.as_ref());
    let to: Vec<String> = organizer
        .map(|o| vec![o.email.clone()])
        .filter(|v| !v[0].trim().is_empty())
        .unwrap_or_else(|| plan.to.clone());
    let body_text = match status {
        ParticipationStatus::Accepted => format!("{who} has accepted: {summary}"),
        ParticipationStatus::Tentative => format!("{who} has tentatively accepted: {summary}"),
        ParticipationStatus::Declined => format!("{who} has declined: {summary}"),
        _ => format!("{who} has responded: {summary}"),
    };
    ComposeDraft {
        account_id,
        to,
        cc: plan.cc.clone(),
        bcc: Vec::new(),
        subject,
        body_text,
        format: ComposeFormat::Plain,
        request_mdn: false,
        tracking_pixel_url: None,
        attachments: vec![ComposeAttachment {
            filename: "invite.ics".into(),
            mime: "text/calendar; method=REPLY; charset=UTF-8".into(),
            bytes: reply_ics,
        }],
        inlines: Vec::new(),
        collect_outgoing_contacts: false,
        in_reply_to,
        references,
        thread_id: Some(envelope.thread_id),
        approve_contact_email: None,
        sign: false,
        encrypt: false,
        autocrypt_header: None,
        identity_id: None,
        custom_from: None,
        imap_draft: None,
        reaction_emoji: None,
    }
}

/// Send from what the plan chose (GNOME `mail/reply.rs`).
fn apply_reply_from(draft: &mut ComposeDraft, from: &ReplyFrom, account: &Account) {
    match from {
        ReplyFrom::AccountDefault => {}
        ReplyFrom::Identity(identity_id) => draft.identity_id = Some(*identity_id),
        ReplyFrom::Alias(email) => {
            draft.identity_id = None;
            draft.custom_from = Some(format_mailbox(Some(account.display_name.as_str()), email));
        }
    }
}

#[cfg(test)]
mod tests {
    use alcedo_core::{
        Address, EventDetails, EventPerson, FolderId, MessageId, SelfAddresses, ThreadId,
    };
    use chrono::{TimeZone, Utc};
    use uuid::Uuid;

    use super::*;

    fn envelope(to: &[&str]) -> Envelope {
        Envelope {
            id: MessageId(1),
            account_id: AccountId(Uuid::nil()),
            folder_id: FolderId(0),
            uid: 0,
            thread_id: ThreadId(Uuid::nil()),
            date: Utc.with_ymd_and_hms(2026, 6, 1, 9, 0, 0).unwrap(),
            subject: "Invitation: Design sync".into(),
            from: vec![Address {
                name: None,
                email: "o@x.com".into(),
            }],
            to: to
                .iter()
                .map(|email| Address {
                    name: None,
                    email: (*email).into(),
                })
                .collect(),
            cc: vec![],
            reply_to: vec![],
            sender: vec![],
            routing: None,
            snippet: String::new(),
            seen: false,
            flagged: false,
            answered: false,
            draft: false,
            has_attachments: false,
            size_bytes: 0,
            deleted_at: None,
            account_accent: String::new(),
            account_avatar: String::new(),
        }
    }

    fn design_sync() -> CalendarEventDraft {
        CalendarEventDraft {
            uid: "u".into(),
            summary: "Design sync".into(),
            location: None,
            description: None,
            start: Utc::now(),
            end: Utc::now(),
            all_day: false,
            recurrence_id: None,
            rrule: None,
            source_message_id: None,
            cancelled: false,
            details: EventDetails {
                organizer: Some(EventPerson {
                    email: "org@meet.com".into(),
                    name: Some("Pat".into()),
                }),
                ..Default::default()
            },
        }
    }

    /// Moved from GNOME's `mail/invite_response.rs` with the function; the
    /// nine arguments are a struct now, the facts and checks are the same.
    #[test]
    fn draft_has_organizer_subject_and_ics_attachment() {
        let env = envelope(&[]);
        let plan = ReplyPlan {
            to: vec!["fallback@x.com".into()],
            cc: vec![],
            from: alcedo_core::ReplyFrom::AccountDefault,
        };
        let drafts = vec![design_sync()];
        let d = build_invite_reply_draft(InviteReplyDraft {
            envelope: &env,
            account_id: AccountId(Uuid::nil()),
            plan: &plan,
            status: ParticipationStatus::Accepted,
            drafts: &drafts,
            in_reply_to: None,
            references: None,
            reply_ics: b"ICS".to_vec(),
            responder_display_name: "Ada",
        });
        assert_eq!(d.to, vec!["org@meet.com".to_string()]);
        assert!(d.subject.starts_with("Accepted:"));
        assert_eq!(d.body_text, "Ada has accepted: Design sync");
        assert_eq!(d.attachments.len(), 1);
        assert_eq!(d.attachments[0].filename, "invite.ics");
        assert!(
            d.attachments[0]
                .mime
                .to_ascii_lowercase()
                .contains("method=reply")
        );
    }

    fn account(email: &str, display_name: &str) -> Account {
        let mut account = crate::mock_engine::MockFixture::standard(Utc::now()).accounts[0].clone();
        account.email = email.into();
        account.display_name = display_name.into();
        account
    }

    const INVITE: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:REQUEST\r\nPRODID:-//T//EN\r\n\
        BEGIN:VEVENT\r\nUID:sync@x\r\nSUMMARY:Design sync\r\n\
        ORGANIZER;CN=Pat:mailto:org@meet.com\r\n\
        ATTENDEE;CN=Ada;PARTSTAT=NEEDS-ACTION:mailto:ada.alias@x.com\r\n\
        DTSTART:20260615T120000Z\r\nDTEND:20260615T130000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    fn reply_to(
        env: &Envelope,
        account: &Account,
        ics: &[u8],
        status: ParticipationStatus,
    ) -> Result<InviteReply, InviteReplyError> {
        let catch_all = Vec::new();
        let planner = ReplyPlanner::new(
            env,
            SelfAddresses::new(&account.email, &[], &catch_all),
            false,
        );
        build_invite_reply(InviteReplyFacts {
            envelope: env,
            account,
            identities: &[],
            planner: &planner,
            ics,
            status,
            in_reply_to: Some("<invite@x>".into()),
            references: None,
        })
    }

    #[test]
    fn a_reply_goes_to_the_organizer_with_the_answer_in_its_calendar_file() {
        let account = account("ada@x.com", "Ada");
        let env = envelope(&["ada@x.com"]);
        let reply = reply_to(
            &env,
            &account,
            INVITE.as_bytes(),
            ParticipationStatus::Declined,
        )
        .unwrap();
        assert_eq!(reply.organizer, "Pat");
        assert_eq!(reply.draft.to, vec!["org@meet.com".to_string()]);
        assert_eq!(reply.draft.in_reply_to.as_deref(), Some("<invite@x>"));
        let ics = String::from_utf8(reply.draft.attachments[0].bytes.clone()).unwrap();
        assert!(ics.contains("METHOD:REPLY"), "{ics}");
        assert!(ics.contains("PARTSTAT=DECLINED"), "{ics}");
        assert_eq!(reply.draft.body_text, "Ada has declined: Design sync");
        assert_eq!(reply.draft.custom_from, None, "the account's own address");
        assert!(!reply.answered.is_empty());
    }

    #[test]
    fn a_reply_from_an_address_the_invite_named_goes_from_that_address() {
        let account = account("ada@x.com", "Ada");
        let env = envelope(&["ada.alias@x.com"]);
        let catch_all = vec!["x.com".to_string()];
        let planner = ReplyPlanner::new(
            &env,
            SelfAddresses::new(&account.email, &[], &catch_all),
            false,
        );
        let reply = build_invite_reply(InviteReplyFacts {
            envelope: &env,
            account: &account,
            identities: &[],
            planner: &planner,
            ics: INVITE.as_bytes(),
            status: ParticipationStatus::Accepted,
            in_reply_to: None,
            references: None,
        })
        .unwrap();
        assert_eq!(
            reply.draft.custom_from.as_deref(),
            Some("Ada <ada.alias@x.com>")
        );
        let ics = String::from_utf8(reply.draft.attachments[0].bytes.clone()).unwrap();
        assert!(ics.contains("mailto:ada.alias@x.com"), "{ics}");
    }

    #[test]
    fn a_file_that_is_no_calendar_gives_no_reply() {
        let account = account("ada@x.com", "Ada");
        let env = envelope(&["ada@x.com"]);
        for ics in [
            &b"not a calendar"[..],
            b"BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n",
            b"\xff\xfe",
        ] {
            assert_eq!(
                reply_to(&env, &account, ics, ParticipationStatus::Accepted).unwrap_err(),
                InviteReplyError::Unreadable
            );
        }
    }

    #[test]
    fn the_organizer_is_named_by_name_else_address() {
        let mut draft = design_sync();
        assert_eq!(organizer_label(std::slice::from_ref(&draft)), "Pat");
        draft.details.organizer.as_mut().unwrap().name = Some("  ".into());
        assert_eq!(
            organizer_label(std::slice::from_ref(&draft)),
            "org@meet.com"
        );
        draft.details.organizer = None;
        assert_eq!(organizer_label(&[draft]), "organizer");
    }
}
