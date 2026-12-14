//! Unsubscribe, the verification-code box and reactions (task 7.6), against
//! the extras demo and the mock engine, which only records what would leave.

use alcedo_core::{Address, Envelope, SendState};

use super::session::Session;
use super::*;
use crate::contract::{
    ConfirmDto, MessageAction, ReactionsDto, ReaderDto, SettingChange, ToastDto, UnsubscribeState,
};
use crate::mock_engine::{MockRecord, MockRecorder};
use crate::mock_extras::{
    CODE_MAIL_SUBJECT, MAILTO_MAIL_SUBJECT, ONE_CLICK_MAIL_SUBJECT, REACTION_MAIL_SUBJECT,
};
use crate::state::desktop::PlatformCall;
use crate::state::desktop::notifying::{NotificationRequest, NotifyCall};
use crate::state::desktop::window_state::MainWindowEvent;

const PRIYA: &str = "Priya Shah";
const REACTED_TO: &str = "Re: Design review feedback";
const OFFER_SUBJECT: &str = "Quick question about the API";

fn extras_session() -> (Session, MockRecorder) {
    let fixture = MockFixture::extras(base());
    let recorder = fixture.reader_demo.recorder.clone();
    let inbox = inbox_of(&fixture, 0).id;
    (
        Session::new(fixture, ViewKey::Folder { id: inbox }),
        recorder,
    )
}

/// A message of the extras demo that is not in the inbox (the one a reaction
/// points at is in Sent).
fn fixture_id(subject: &str) -> MessageId {
    MockFixture::extras(base())
        .envelopes
        .iter()
        .find(|envelope| envelope.subject == subject)
        .map(|envelope| envelope.id)
        .expect("a demo message")
}

fn id_of(session: &Session, subject: &str) -> MessageId {
    session
        .ids()
        .into_iter()
        .find(|id| session.state.list.find(*id).unwrap().subject == subject)
        .unwrap_or_else(|| panic!("{subject} is listed"))
}

/// Open the message as a click does, and let the engine answer.
fn open(session: &mut Session, subject: &str) -> (MessageId, Vec<Outcome>) {
    let id = id_of(session, subject);
    let mut outcomes = vec![session.apply(click(id))];
    outcomes.extend(session.answer());
    (id, outcomes)
}

fn message(session: &mut Session, id: MessageId, action: MessageAction) -> Outcome {
    session.apply(Intent::Message { id, action })
}

fn reader(session: &Session) -> ReaderDto {
    session.state.reader_dto(&base()).expect("an open message")
}

fn question(session: &Session) -> ConfirmDto {
    session.question().expect("a question")
}

fn toast_texts(session: &Session) -> Vec<String> {
    session.toast_texts()
}

fn documents_of(outcomes: &[Outcome], id: MessageId) -> Vec<String> {
    outcomes
        .iter()
        .flat_map(|out| out.effects.iter())
        .filter_map(|effect| match effect {
            Effect::StoreDocument {
                message, document, ..
            } if *message == id => Some(document.html.clone()),
            _ => None,
        })
        .collect()
}

fn sends(recorder: &MockRecorder) -> Vec<crate::mock_engine::RecordedSend> {
    recorder
        .records()
        .into_iter()
        .filter_map(|record| match record {
            MockRecord::Send(send) => Some(send),
            _ => None,
        })
        .collect()
}

// ---------------------------------------------------------------- unsubscribe

#[test]
fn one_click_unsubscribe_asks_first_then_only_the_engine_hears_of_it() {
    let (mut session, recorder) = extras_session();
    let (id, _) = open(&mut session, ONE_CLICK_MAIL_SUBJECT);
    assert_eq!(
        reader(&session).extras.unsubscribe.state,
        UnsubscribeState::Available
    );

    let asked = message(&mut session, id, MessageAction::Unsubscribe);
    assert!(
        asked.commands.is_empty(),
        "nothing is sent before the answer"
    );
    let confirm = question(&session);
    assert_eq!(confirm.title, "Unsubscribe from Northwind Deals?");
    assert!(
        confirm
            .body
            .starts_with("Alcedo will send an unsubscribe request")
    );
    assert!(!confirm.is_destructive);

    let accepted = session.reply(true);
    assert!(sent(&accepted, UiCommand::OneClickUnsubscribe(id)));
    assert_eq!(
        reader(&session).extras.unsubscribe.state,
        UnsubscribeState::Running
    );
    session.answer();

    assert_eq!(
        reader(&session).extras.unsubscribe.state,
        UnsubscribeState::Done
    );
    assert_eq!(reader(&session).extras.unsubscribe.label, "Unsubscribed");
    assert_eq!(
        toast_texts(&session),
        ["Unsubscribed from Northwind Deals."]
    );
    assert_eq!(
        recorder.records(),
        [MockRecord::OneClickUnsubscribe { message: id }]
    );
    // Done: pressing again asks nothing.
    message(&mut session, id, MessageAction::Unsubscribe);
    assert!(session.question().is_none());
}

#[test]
fn cancelling_the_unsubscribe_question_does_nothing() {
    let (mut session, recorder) = extras_session();
    let (id, _) = open(&mut session, ONE_CLICK_MAIL_SUBJECT);
    message(&mut session, id, MessageAction::Unsubscribe);
    let out = session.reply(false);
    assert!(out.commands.is_empty() && out.effects.is_empty());
    assert!(recorder.records().is_empty());
    assert_eq!(
        reader(&session).extras.unsubscribe.state,
        UnsubscribeState::Available
    );
}

#[test]
fn a_mailto_unsubscribe_starts_a_message_to_the_list() {
    let (mut session, recorder) = extras_session();
    session.state.page_ready();
    let (id, _) = open(&mut session, MAILTO_MAIL_SUBJECT);
    message(&mut session, id, MessageAction::Unsubscribe);
    let confirm = question(&session);
    assert!(confirm.body.contains("unsubscribe@club.example.invalid"));
    session.reply(true);
    let composer = session
        .state
        .composing
        .composer
        .as_ref()
        .expect("a composer");
    assert_eq!(
        composer.first_recipient_email().as_deref(),
        Some("unsubscribe@club.example.invalid")
    );
    assert_eq!(composer.subject(), "unsubscribe");
    assert!(recorder.records().is_empty(), "nothing is sent by itself");
}

#[test]
fn a_web_unsubscribe_goes_to_the_opener_after_the_question() {
    // The standard demo's first mail offers an https page only.
    let fixture = MockFixture::standard(base());
    let first = fixture.envelopes[0].clone();
    let mut session = Session::new(
        fixture,
        ViewKey::Folder {
            id: first.folder_id,
        },
    );
    let (id, _) = open(&mut session, &first.subject);
    assert_eq!(
        reader(&session).extras.unsubscribe.state,
        UnsubscribeState::Available
    );
    message(&mut session, id, MessageAction::Unsubscribe);
    assert!(question(&session).body.contains("unsubscribe page"));
    let out = session.reply(true);
    assert!(out.effects.iter().any(|effect| matches!(
        effect,
        Effect::OpenExternal { url } if url == "https://example.com/unsubscribe"
    )));
}

#[test]
fn a_message_that_offers_nothing_refuses_unsubscribe() {
    let (mut session, _) = extras_session();
    let (id, _) = open(&mut session, CODE_MAIL_SUBJECT);
    assert_eq!(
        reader(&session).extras.unsubscribe.state,
        UnsubscribeState::Unavailable
    );
    let refused = session.state.apply_intent(
        Intent::Message {
            id,
            action: MessageAction::Unsubscribe,
        },
        &base(),
    );
    assert!(refused.is_err());
    assert!(session.question().is_none());
}

// ----------------------------------------------------------------- code box

#[test]
fn the_code_box_shows_the_code_and_copy_puts_it_on_the_clipboard() {
    let (mut session, _) = extras_session();
    let (id, _) = open(&mut session, CODE_MAIL_SUBJECT);
    let code = reader(&session).extras.code.expect("a code box");
    assert_eq!(code.text, "482 913");

    let out = message(&mut session, id, MessageAction::CopyCode);
    let copied: Vec<_> = out
        .effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::CopyText { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(copied, ["482913"]);
    assert_eq!(toast_texts(&session), ["Code copied"]);
    assert!(out.commands.is_empty(), "the message stays");
}

#[test]
fn copying_with_clean_up_on_moves_the_message_to_trash_with_undo() {
    let (mut session, _) = extras_session();
    session.apply(Intent::SetSetting {
        change: SettingChange::CleanupVerificationCodes(true),
    });
    let (id, _) = open(&mut session, CODE_MAIL_SUBJECT);
    let out = message(&mut session, id, MessageAction::CopyCode);
    assert!(sent(&out, UiCommand::DeleteMessages { ids: vec![id] }));
    session.answer();
    let toast: ToastDto = session.toasts().into_iter().next().expect("a toast");
    assert_eq!(toast.text, "Code copied. Moved to Trash.");
    assert!(toast.undo);
}

#[test]
fn with_show_verification_codes_off_there_is_no_box_and_nothing_to_copy() {
    let (mut session, _) = extras_session();
    session.apply(Intent::SetSetting {
        change: SettingChange::ShowVerificationCodes(false),
    });
    let (id, _) = open(&mut session, CODE_MAIL_SUBJECT);
    assert!(reader(&session).extras.code.is_none());
    assert!(
        session
            .state
            .apply_intent(
                Intent::Message {
                    id,
                    action: MessageAction::CopyCode
                },
                &base()
            )
            .is_err()
    );
}

// ----------------------------------------------------------------- reactions

fn reactions_of(session: &Session) -> ReactionsDto {
    reader(session).extras.reactions
}

#[test]
fn chips_group_who_reacted_and_the_button_is_on_for_a_plain_message() {
    let (mut session, _) = extras_session();
    open(&mut session, OFFER_SUBJECT);
    let reactions = reactions_of(&session);
    let chips: Vec<_> = reactions
        .chips
        .iter()
        .map(|chip| (chip.emoji.as_str(), chip.count, chip.is_mine))
        .collect();
    assert_eq!(
        chips,
        [("\u{1f44d}", 2, false), ("\u{2764}\u{fe0f}", 1, false)]
    );
    assert_eq!(reactions.chips[0].tooltip, "Priya Shah\nSam Rivera");
    let button = reactions.button.expect("a button");
    assert!(button.is_enabled);
    assert_eq!(button.emoji.len(), 6);
}

#[test]
fn the_button_says_why_it_is_off() {
    let (mut session, _) = extras_session();
    // A reaction mail, a mailing list, an encrypted message.
    for (subject, reason) in [
        (REACTION_MAIL_SUBJECT, "You can't react to a reaction"),
        (
            ONE_CLICK_MAIL_SUBJECT,
            "Reactions aren't available on mailing lists",
        ),
        (
            "Fwd: Conference registration",
            "You can't react to an encrypted message",
        ),
    ] {
        open(&mut session, subject);
        let button = reactions_of(&session).button.expect("a button");
        assert!(!button.is_enabled, "{subject}");
        assert_eq!(button.tooltip.as_deref(), Some(reason), "{subject}");
    }
}

#[test]
fn sending_a_reaction_shows_its_chip_then_says_it_was_sent() {
    let (mut session, recorder) = extras_session();
    let (id, _) = open(&mut session, OFFER_SUBJECT);

    let out = message(
        &mut session,
        id,
        MessageAction::React {
            emoji: "\u{1f389}".into(),
        },
    );
    let draft = out
        .commands
        .iter()
        .find_map(|command| match command {
            UiCommand::Send(draft) => Some(draft),
            _ => None,
        })
        .expect("the reaction goes to the engine");
    assert_eq!(draft.reaction_emoji.as_deref(), Some("\u{1f389}"));
    assert!(draft.in_reply_to.is_some() && !draft.to.is_empty());
    let mine: Vec<_> = reactions_of(&session)
        .chips
        .into_iter()
        .filter(|chip| chip.is_mine)
        .map(|chip| chip.emoji)
        .collect();
    assert_eq!(mine, ["\u{1f389}"], "the chip is there before the answer");

    session.answer();
    assert_eq!(toast_texts(&session), ["Sent reaction \u{1f389}"]);
    assert!(
        reactions_of(&session)
            .chips
            .iter()
            .all(|chip| !chip.is_mine)
    );
    let recorded = sends(&recorder);
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].reaction_emoji.as_deref(), Some("\u{1f389}"));
    assert!(!recorded[0].sign && !recorded[0].encrypt);
}

#[test]
fn a_second_reaction_waits_for_the_first_and_a_text_is_not_an_emoji() {
    let (mut session, recorder) = extras_session();
    let (id, _) = open(&mut session, OFFER_SUBJECT);
    let react = |session: &mut Session, emoji: &str| {
        message(
            session,
            id,
            MessageAction::React {
                emoji: emoji.into(),
            },
        )
    };
    react(&mut session, "\u{1f389}");
    let second = react(&mut session, "\u{1f622}");
    assert!(second.commands.is_empty());
    assert!(
        toast_texts(&session)
            .contains(&"Wait until the current message finishes sending.".to_string())
    );
    session.answer();
    assert_eq!(sends(&recorder).len(), 1);

    let wrong = react(&mut session, "ab");
    assert!(wrong.commands.is_empty());
    assert!(toast_texts(&session).contains(&"That emoji can't be sent as a reaction.".to_string()));
}

#[test]
fn an_emoji_the_person_already_sent_is_not_sent_again() {
    let (mut session, recorder) = extras_session();
    let (id, _) = open(&mut session, OFFER_SUBJECT);
    let account = session.state.accounts[0].email.clone();
    session.state.apply_event(
        SyncEvent::ReactionsLoaded {
            target_id: id,
            people: vec![alcedo_core::ReactionPerson {
                emoji: "\u{1f389}".into(),
                from_name: String::new(),
                from_email: account,
                message_id_hdr: Some("sent@x".into()),
                row_id: 1,
            }],
        },
        &base(),
    );
    assert!(
        reactions_of(&session)
            .chips
            .iter()
            .any(|chip| chip.is_mine && chip.emoji == "\u{1f389}")
    );
    let out = message(
        &mut session,
        id,
        MessageAction::React {
            emoji: "\u{1f389}".into(),
        },
    );
    assert!(out.commands.is_empty());
    assert!(recorder.records().is_empty());
}

#[test]
fn a_blocked_message_refuses_a_reaction_with_the_reason() {
    let (mut session, recorder) = extras_session();
    let (id, _) = open(&mut session, ONE_CLICK_MAIL_SUBJECT);
    let out = message(
        &mut session,
        id,
        MessageAction::React {
            emoji: "\u{1f44d}".into(),
        },
    );
    assert!(out.commands.is_empty());
    assert_eq!(
        toast_texts(&session),
        ["Reactions aren't available on mailing lists"]
    );
    assert!(recorder.records().is_empty());
}

#[test]
fn a_failed_reaction_takes_its_chip_back_and_says_why() {
    let mut fixture = MockFixture::extras(base());
    fixture.compose.refuse_sends = true;
    let inbox = inbox_of(&fixture, 0).id;
    let mut session = Session::new(fixture, ViewKey::Folder { id: inbox });
    let (id, _) = open(&mut session, OFFER_SUBJECT);
    message(
        &mut session,
        id,
        MessageAction::React {
            emoji: "\u{1f389}".into(),
        },
    );
    session.answer();
    assert!(
        toast_texts(&session)
            .iter()
            .any(|text| text.starts_with("Send failed: "))
    );
    assert!(
        reactions_of(&session)
            .chips
            .iter()
            .all(|chip| !chip.is_mine)
    );
    // The next send is not held up.
    let out = session.state.apply_event(
        SyncEvent::SendProgress {
            id: MessageId(0),
            state: SendState::Queued,
        },
        &base(),
    );
    assert!(out.patches.is_empty());
}

// ------------------------------------------------------- reaction original

#[test]
fn a_reaction_mail_shows_its_original_through_the_sanitiser() {
    let (mut session, _) = extras_session();
    // It is the first row, so it is open already: leave it and come back.
    open(&mut session, CODE_MAIL_SUBJECT);
    let (id, outcomes) = open(&mut session, REACTION_MAIL_SUBJECT);
    let documents = documents_of(&outcomes, id);
    let shown = documents.last().expect("a document was prepared");
    // The original is there (the proof that it was added at all) ...
    assert!(shown.contains("Thanks for the review. I will fix the three comments today."));
    assert!(shown.contains("Re: Design review feedback"));
    // ... and the script that came with it is not.
    assert!(!shown.to_ascii_lowercase().contains("<script"));
    assert!(!shown.contains("reaction-original-script"));
    // Its remote picture is held back like any mail's.
    assert!(!shown.contains("tracker.invalid/original.png\" "));
    assert!(reader(&session).has_blocked_remote_images);
    assert_eq!(
        reactions_of(&session)
            .original
            .map(|original| original.subject),
        Some(REACTED_TO.to_string())
    );
}

#[test]
fn the_original_is_added_once_whichever_comes_first() {
    // The engine may answer before the body (the mock answers the commands in
    // order, so here the body is the first). Send it twice, as the mock does
    // on every load: the text must not double.
    let (mut session, _) = extras_session();
    let id = id_of(&session, REACTION_MAIL_SUBJECT);
    let again = session
        .engine
        .handle(UiCommand::LoadReactionOriginal { id });
    let mut outcomes = Vec::new();
    for event in again {
        outcomes.push(session.state.apply_event(event, &base()));
    }
    let documents = documents_of(&outcomes, id);
    let shown = documents.last().map(String::as_str).unwrap_or_default();
    // Unchanged documents are not stored again; if one was, it has one copy.
    assert!(
        shown
            .matches("I will fix the three comments today.")
            .count()
            <= 1
    );
    assert!(session.state.reader_dto(&base()).unwrap().doc_url.is_some());
}

// ------------------------------------------------------------ notifications

fn shown_requests(out: &Outcome) -> Vec<&NotificationRequest> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Platform(PlatformCall::Notify(NotifyCall::Show(request))) => Some(request),
            _ => None,
        })
        .collect()
}

fn withdrawn(out: &Outcome) -> Vec<u32> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Platform(PlatformCall::Notify(NotifyCall::Withdraw { notification })) => {
                Some(*notification)
            }
            _ => None,
        })
        .collect()
}

/// A new unread reaction mail in the first inbox, as the engine lists it.
fn new_reaction_mail(session: &Session) -> Envelope {
    let mut mail = session
        .state
        .list
        .find(id_of(session, REACTION_MAIL_SUBJECT))
        .unwrap()
        .clone();
    mail.id = MessageId(90_001);
    mail.seen = false;
    mail.date = base() + chrono::Duration::minutes(5);
    mail.from = vec![Address {
        name: Some(PRIYA.into()),
        email: "priya@company.io".into(),
    }];
    mail
}

fn list_it(session: &mut Session, mail: &Envelope) -> Outcome {
    let inbox = mail.folder_id;
    let mut listed: Vec<Envelope> = session.state.list.messages().cloned().collect();
    listed.push(mail.clone());
    session.state.apply_event(
        SyncEvent::EnvelopesAppended {
            folder: inbox,
            envelopes: listed,
        },
        &base(),
    )
}

fn reaction_received(mail: &Envelope, target: MessageId, notify: bool) -> SyncEvent {
    SyncEvent::ReactionReceived {
        reaction_id: mail.id,
        target_id: Some(target),
        emoji: "\u{1f44d}".into(),
        from_name: PRIYA.into(),
        subject: REACTED_TO.into(),
        notify,
    }
}

#[test]
fn a_reaction_mail_the_engine_marked_first_gets_no_new_mail_notification() {
    let (mut session, _) = extras_session();
    let mail = new_reaction_mail(&session);
    let target = fixture_id(REACTED_TO);
    session
        .state
        .apply_event(reaction_received(&mail, target, false), &base());
    let out = list_it(&mut session, &mail);
    assert!(shown_requests(&out).is_empty(), "{out:?}");
}

#[test]
fn a_reaction_mail_listed_before_its_mark_loses_its_new_mail_notification() {
    // The sync engine lists a mail (`emit_folder_envelopes`) before it looks
    // inside it for a reaction (`peek_reaction_bodies`), so this is the order
    // a live account gives: the new-mail notification shows, then goes, and
    // the reaction's own takes its place.
    let (mut session, _) = extras_session();
    let mail = new_reaction_mail(&session);
    let target = fixture_id(REACTED_TO);
    let listed = list_it(&mut session, &mail);
    let [new_mail] = shown_requests(&listed)[..] else {
        panic!("the new mail notifies first: {listed:?}");
    };

    let marked = session
        .state
        .apply_event(reaction_received(&mail, target, true), &base());
    assert_eq!(withdrawn(&marked), [new_mail.notification]);
    let [reaction] = shown_requests(&marked)[..] else {
        panic!("one reaction notification: {marked:?}");
    };
    assert_eq!(reaction.title, "Priya Shah reacted \u{1f44d}");
    assert_eq!(reaction.body, REACTED_TO);
    assert!(
        reaction.actions.is_empty(),
        "no Delete or Copy on a reaction"
    );
    assert!(sent(
        &marked,
        UiCommand::LoadReactions { target_id: target }
    ));
}

#[test]
fn no_reaction_notification_while_the_window_is_attended_or_when_not_asked_for() {
    let (mut session, _) = extras_session();
    let target = fixture_id(REACTED_TO);
    let mail = new_reaction_mail(&session);
    list_it(&mut session, &mail);
    let quiet = session
        .state
        .apply_event(reaction_received(&mail, target, false), &base());
    assert!(shown_requests(&quiet).is_empty());

    session.state.platform_event(
        crate::state::desktop::PlatformEvent::Window(MainWindowEvent::Focused { focused: true }),
        &base(),
    );
    let attended = session
        .state
        .apply_event(reaction_received(&mail, target, true), &base());
    assert!(shown_requests(&attended).is_empty());
}
