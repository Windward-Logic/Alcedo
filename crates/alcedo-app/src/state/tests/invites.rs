//! Meeting invites (task 7.4): the banner's words, the replies through the
//! send path, Add to calendar through the attachment Open path. The demo
//! engine only records what would leave; nothing reaches a host or a
//! calendar app.

use alcedo_core::{BodyAttachment, CidInline, SendState};

use super::session::Session;
use super::*;
use crate::contract::{InviteBannerDto, InviteStatus, MessageAction};
use crate::mock_engine::{MockRecord, MockRecorder, RecordedSend};
use crate::state::desktop::PlatformCall;
use crate::state::desktop::attachments_open::AttachmentCall;

const MEETING: &str = "Meeting moved to Thursday";

/// The first account's inbox with the invite mail open, and the record of
/// what the engine was asked.
pub(super) fn meeting_open(delay: u8) -> (Session, MockRecorder, MessageId) {
    let fixture = MockFixture::standard(base());
    let recorder = fixture.reader_demo.recorder.clone();
    let inbox = inbox_of(&fixture, 0).id;
    let mut session = Session::new(fixture, ViewKey::Folder { id: inbox });
    session.state.settings.send_delay_seconds = delay;
    let id = session
        .ids()
        .into_iter()
        .find(|id| session.state.list.find(*id).unwrap().subject == MEETING)
        .expect("the invite mail is listed");
    session.apply(click(id));
    session.answer();
    (session, recorder, id)
}

fn banner(session: &Session) -> InviteBannerDto {
    session
        .state
        .reader_dto(&base())
        .expect("an open message")
        .extras
        .invite
        .expect("an invite banner")
}

fn act(session: &mut Session, id: MessageId, action: MessageAction) -> Outcome {
    session.apply(Intent::Message { id, action })
}

fn reply(session: &mut Session, id: MessageId, status: InviteStatus) -> Outcome {
    act(session, id, MessageAction::InviteReply { status })
}

fn recorded_sends(recorder: &MockRecorder) -> Vec<RecordedSend> {
    recorder
        .records()
        .into_iter()
        .filter_map(|record| match record {
            MockRecord::Send(send) => Some(send),
            _ => None,
        })
        .collect()
}

/// The files `out` asks the desktop to open.
fn opened(out: &Outcome) -> Vec<String> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Platform(PlatformCall::Attachment(AttachmentCall::Open { file })) => {
                Some(file.name.clone())
            }
            _ => None,
        })
        .collect()
}

fn persisted(out: &Outcome) -> usize {
    out.commands
        .iter()
        .filter(|command| matches!(command, UiCommand::PersistQueuedSend { .. }))
        .count()
}

#[test]
fn the_invite_shows_its_meeting_and_the_three_replies() {
    let (session, _, _) = meeting_open(0);
    let banner = banner(&session);
    assert_eq!(banner.title, "Team standup");
    // The demo meeting is the next Thursday after the base day, 15:00 UTC;
    // with no zone known the times are UTC, as GNOME.
    assert_eq!(banner.when, "Thu, Sep 10, 15:00 – 16:00 · UTC");
    assert_eq!(banner.location.as_deref(), Some("Conference Room B"));
    assert!(!banner.is_cancelled);
    let labels: Vec<_> = banner.buttons.iter().map(|b| b.label.as_str()).collect();
    assert_eq!(labels, ["Accept", "Tentative", "Decline"]);
    assert!(banner.buttons.iter().all(|button| !button.is_current));
    assert_eq!(
        banner.buttons[2].tooltip, "Reply that you won't attend",
        "GNOME's tooltips"
    );
    assert!(
        banner.add_to_calendar.is_none(),
        "GNOME hides Add to Calendar beside the replies"
    );
    assert!(!banner.is_busy);
    assert!(banner.answered.is_none());
}

#[test]
fn the_invite_is_shown_in_the_users_zone() {
    let fixture = MockFixture::standard(base());
    let inbox = inbox_of(&fixture, 0).id;
    let mut session = Session::new(fixture, ViewKey::Folder { id: inbox });
    session.state.config.time_zone = Some("America/New_York".into());
    let id = session
        .ids()
        .into_iter()
        .find(|id| session.state.list.find(*id).unwrap().subject == MEETING)
        .unwrap();
    session.apply(click(id));
    session.answer();
    assert_eq!(banner(&session).when, "Thu, Sep 10, 11:00 – 12:00 · EDT");
}

#[test]
fn accept_sends_a_method_reply_to_the_organizer_and_opens_the_invitation() {
    let (mut session, recorder, id) = meeting_open(0);
    let out = reply(&mut session, id, InviteStatus::Accepted);
    assert_eq!(opened(&out), ["invite.ics"], "Accept adds it, as GNOME");
    assert!(banner(&session).is_busy, "the buttons wait for the send");
    session.answer();

    let sends = recorded_sends(&recorder);
    assert_eq!(sends.len(), 1);
    let send = &sends[0];
    assert_eq!(send.to, ["organizer@example.com"]);
    assert_eq!(send.subject, "Accepted: Team standup");
    assert!(!send.sign && !send.encrypt && send.reaction_emoji.is_none());
    assert_eq!(send.attachments.len(), 1);
    assert_eq!(send.attachments[0].filename, "invite.ics");
    let ics = send.attachments[0]
        .calendar_text
        .as_deref()
        .expect("a calendar part");
    assert!(ics.contains("METHOD:REPLY"), "{ics}");
    assert!(ics.contains("PARTSTAT=ACCEPTED"), "{ics}");

    assert!(
        session
            .toast_texts()
            .contains(&"Response sent to Alex".to_string()),
        "{:?}",
        session.toast_texts()
    );
    let banner = banner(&session);
    assert!(!banner.is_busy);
    assert!(banner.buttons.is_empty());
    let answered = banner.answered.expect("the reply line");
    assert_eq!(answered.text, "You accepted · reply sent");
    assert_eq!(answered.change_label, "Change");
}

#[test]
fn the_reply_goes_as_made_whatever_the_privacy_settings() {
    let (mut session, recorder, id) = meeting_open(0);
    let settings = &mut session.state.settings;
    settings.request_mdn = true;
    settings.insert_tracking_pixel = true;
    settings.tracking_pixel_url = "https://pixel.example/p.gif".into();
    settings.collect_outgoing_contacts = true;
    let out = reply(&mut session, id, InviteStatus::Declined);
    let sends: Vec<_> = out
        .commands
        .iter()
        .filter_map(|command| match command {
            UiCommand::Send(draft) => Some(draft.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(sends.len(), 1, "no delay: it goes at once");
    assert!(!sends[0].request_mdn);
    assert!(sends[0].tracking_pixel_url.is_none());
    assert!(!sends[0].collect_outgoing_contacts);
    session.answer();
    assert_eq!(recorded_sends(&recorder).len(), 1);
}

#[test]
fn decline_opens_nothing() {
    let (mut session, _, id) = meeting_open(0);
    let out = reply(&mut session, id, InviteStatus::Declined);
    assert!(opened(&out).is_empty());
    session.answer();
    assert_eq!(
        banner(&session).answered.unwrap().text,
        "You declined · reply sent"
    );
}

#[test]
fn change_shows_the_replies_again_with_the_last_one_marked() {
    let (mut session, _, id) = meeting_open(0);
    let refused = session.state.apply_intent(
        Intent::Message {
            id,
            action: MessageAction::ChangeInviteReply,
        },
        &base(),
    );
    assert_eq!(
        refused.err(),
        Some(IntentError::UnknownAction),
        "nothing to change before a reply"
    );
    reply(&mut session, id, InviteStatus::Tentative);
    session.answer();
    act(&mut session, id, MessageAction::ChangeInviteReply);
    let banner = banner(&session);
    assert!(banner.answered.is_none());
    let current: Vec<_> = banner
        .buttons
        .iter()
        .filter(|button| button.is_current)
        .map(|button| button.status)
        .collect();
    assert_eq!(current, [InviteStatus::Tentative]);
}

#[test]
fn a_reply_waits_for_the_delay_and_undo_gives_the_buttons_back() {
    let (mut session, recorder, id) = meeting_open(5);
    let out = reply(&mut session, id, InviteStatus::Declined);
    assert_eq!(persisted(&out), 1, "a crash brings it back, as any send");
    assert!(
        out.effects
            .iter()
            .any(|effect| matches!(effect, Effect::HoldSend { seconds: 5, .. }))
    );
    assert!(banner(&session).is_busy);

    let countdown = session
        .toasts()
        .into_iter()
        .find(|toast| toast.undo)
        .expect("the countdown with Undo");
    let out = session.apply(Intent::UndoToast { id: countdown.id });
    assert!(
        out.commands
            .iter()
            .any(|command| matches!(command, UiCommand::ForgetQueuedSend { .. }))
    );
    session.answer();
    assert!(recorded_sends(&recorder).is_empty(), "nothing went");
    let banner = banner(&session);
    assert!(!banner.is_busy, "the buttons can be pressed again");
    assert_eq!(banner.buttons.len(), 3);
    // As GNOME's `restore_unsent_draft`: the reply comes back in a composer.
    let composer = session
        .state
        .snapshot(0, &base())
        .composer
        .expect("the reply is back in a composer");
    assert_eq!(composer.subject, "Declined: Team standup");
}

#[test]
fn a_refused_reply_gives_the_buttons_back() {
    let (mut session, _, id) = meeting_open(0);
    reply(&mut session, id, InviteStatus::Accepted);
    session.unsent.clear();
    session.state.apply_event(
        SyncEvent::SendProgress {
            id: MessageId(0),
            state: SendState::Failed("550 no".into()),
        },
        &base(),
    );
    let banner = banner(&session);
    assert!(!banner.is_busy);
    assert_eq!(banner.buttons.len(), 3);
    assert!(banner.answered.is_none());
    assert!(
        session
            .toast_texts()
            .contains(&"Send failed: 550 no".to_string())
    );
}

#[test]
fn a_second_reply_while_one_is_held_is_refused() {
    let (mut session, _, id) = meeting_open(5);
    reply(&mut session, id, InviteStatus::Accepted);
    let out = reply(&mut session, id, InviteStatus::Declined);
    assert_eq!(persisted(&out), 0);
    assert!(opened(&out).is_empty());
    assert!(
        session
            .toast_texts()
            .contains(&"Wait until the current message finishes sending.".to_string())
    );
}

#[test]
fn add_to_calendar_opens_the_invitation_and_sends_nothing() {
    let (mut session, recorder, id) = meeting_open(0);
    let out = act(&mut session, id, MessageAction::AddToCalendar);
    assert_eq!(opened(&out), ["invite.ics"]);
    assert!(out.commands.is_empty());
    session.answer();
    assert!(recorded_sends(&recorder).is_empty());
}

#[test]
fn invite_actions_need_an_invite_on_screen() {
    let (mut session, _, meeting) = meeting_open(0);
    let other = session.ids().into_iter().find(|id| *id != meeting).unwrap();
    for action in [
        MessageAction::InviteReply {
            status: InviteStatus::Accepted,
        },
        MessageAction::AddToCalendar,
    ] {
        let refused = session.state.apply_intent(
            Intent::Message {
                id: other,
                action: action.clone(),
            },
            &base(),
        );
        assert_eq!(
            refused.err(),
            Some(IntentError::UnknownMessage),
            "not open: {action:?}"
        );
    }
    session.apply(click(other));
    session.answer();
    let refused = session.state.apply_intent(
        Intent::Message {
            id: other,
            action: MessageAction::InviteReply {
                status: InviteStatus::Accepted,
            },
        },
        &base(),
    );
    assert_eq!(refused.err(), Some(IntentError::UnknownAction), "no invite");
}

/// The invite mail's body with its calendar part's bytes as given (`None`:
/// still on its way).
pub(super) fn invite_body(session: &mut Session, id: MessageId, bytes: Option<&[u8]>) {
    let sha = "c".repeat(64);
    let mut event = body_ready(id, "<p>Join us</p>");
    if let SyncEvent::BodyReady {
        attachments, cids, ..
    } = &mut event
    {
        attachments.push(BodyAttachment {
            filename: "invite.ics".into(),
            mime: "text/calendar".into(),
            size: 10,
            sha256: sha.clone(),
        });
        if let Some(bytes) = bytes {
            cids.push(CidInline {
                sha256: sha,
                mime: "text/calendar".into(),
                bytes: bytes.to_vec(),
                cid: None,
            });
        }
    }
    session.state.apply_event(event, &base());
}

#[test]
fn the_banner_waits_for_the_file_and_says_when_it_cannot_read_it() {
    let (mut session, _, id) = meeting_open(0);
    invite_body(&mut session, id, None);
    let loading = banner(&session);
    assert_eq!(loading.title, "Calendar invitation");
    assert_eq!(loading.when, "Loading calendar file…");
    assert!(loading.buttons.is_empty());
    let add = loading.add_to_calendar.expect("the Add button, off");
    assert!(!add.is_enabled);

    invite_body(
        &mut session,
        id,
        Some(b"BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n"),
    );
    let unreadable = banner(&session);
    assert_eq!(unreadable.title, "Calendar invitation");
    assert_eq!(unreadable.when, "");
    let add = unreadable.add_to_calendar.expect("the Add button, off");
    assert!(!add.is_enabled);
    assert_eq!(add.tooltip, "Could not read this calendar invitation");
    let refused = session.state.apply_intent(
        Intent::Message {
            id,
            action: MessageAction::AddToCalendar,
        },
        &base(),
    );
    assert_eq!(refused.err(), Some(IntentError::UnknownAction));
}

#[test]
fn a_published_or_cancelled_meeting_offers_add_to_calendar_only() {
    let (mut session, _, id) = meeting_open(0);
    let cancelled = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:CANCEL\r\nPRODID:-//T//EN\r\n\
        BEGIN:VEVENT\r\nUID:x\r\nSUMMARY:Retro\r\nSTATUS:CANCELLED\r\n\
        ORGANIZER:mailto:organizer@example.com\r\n\
        DTSTART:20260910T150000Z\r\nDTEND:20260910T160000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    invite_body(&mut session, id, Some(cancelled.as_bytes()));
    let banner = banner(&session);
    assert_eq!(banner.title, "Retro");
    assert!(banner.is_cancelled);
    assert!(banner.buttons.is_empty());
    let add = banner.add_to_calendar.expect("Add to Calendar");
    assert!(add.is_enabled);
    assert_eq!(add.tooltip, "Add this cancelled meeting to a calendar");
    let refused = session.state.apply_intent(
        Intent::Message {
            id,
            action: MessageAction::InviteReply {
                status: InviteStatus::Accepted,
            },
        },
        &base(),
    );
    assert_eq!(refused.err(), Some(IntentError::UnknownAction));
}

fn close_main_window(session: &mut Session) {
    use crate::state::desktop::PlatformEvent;
    use crate::state::desktop::window_state::MainWindowEvent;
    session
        .state
        .platform_event(PlatformEvent::Window(MainWindowEvent::Closed), &base());
}

#[test]
fn invite_toasts_show_in_the_mails_own_window_when_the_main_window_is_closed() {
    let (mut session, _, id) = meeting_open(0);
    act(&mut session, id, MessageAction::OpenWindow);
    session.answer();
    close_main_window(&mut session);

    reply(&mut session, id, InviteStatus::Accepted);
    session.answer();

    let toasts = session.toasts();
    let sent = toasts
        .iter()
        .find(|toast| toast.text.starts_with("Response sent to"))
        .expect("the response toast is not dropped");
    assert_eq!(sent.message_window, Some(id));
}

#[test]
fn a_refused_invite_reply_says_why_in_the_mails_own_window() {
    let (mut session, _, id) = meeting_open(5);
    act(&mut session, id, MessageAction::OpenWindow);
    session.answer();
    reply(&mut session, id, InviteStatus::Accepted);

    // The first reply waits out its delay; a second press is refused.
    reply(&mut session, id, InviteStatus::Declined);

    let toast = session
        .toasts()
        .into_iter()
        .find(|toast| toast.text == "Wait until the current message finishes sending.")
        .expect("the refusal is shown");
    assert_eq!(toast.message_window, Some(id));
}

#[test]
fn the_undo_countdown_of_an_invite_reply_shows_in_the_mails_own_window() {
    let (mut session, _, id) = meeting_open(5);
    act(&mut session, id, MessageAction::OpenWindow);
    session.answer();
    reply(&mut session, id, InviteStatus::Accepted);

    let toast = session
        .toasts()
        .into_iter()
        .find(|toast| toast.undo)
        .expect("the countdown toast");
    assert_eq!(toast.message_window, Some(id));
}
