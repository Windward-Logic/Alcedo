//! Reply, Reply All, Reply to List and Forward. The recipient cases are
//! GNOME's own reply tests (`alcedo-ui/src/mail/reply.rs`) run through the
//! state on the demo data: the account's address there is `alice@gmail.com`
//! where GNOME's tests say `me@example.com`, and the answers are the same.

use alcedo_core::{
    AccountIdentity, Address, Envelope, MessageId, RoutingHeaders, SpecialUse, SyncEvent,
};

use super::session::{Session, select_rows};
use super::*;
use crate::contract::{
    BodyFormat, ComposerChange, ComposerDto, ComposerFocus, RecipientField, ReplyMode,
};
use crate::mock::mock_identities;

const ME: &str = "alice@gmail.com";
const ADA: usize = 0;

/// A mail as the cases of GNOME's tests describe it.
struct Mail {
    from: &'static str,
    reply_to: &'static [&'static str],
    to: &'static [&'static str],
    cc: &'static [&'static str],
    /// It sits in the account's Sent folder.
    is_sent: bool,
    routing: Option<RoutingHeaders>,
}

impl Mail {
    fn new(from: &'static str, to: &'static [&'static str], cc: &'static [&'static str]) -> Self {
        Self {
            from,
            reply_to: &[],
            to,
            cc,
            is_sent: false,
            routing: None,
        }
    }

    fn reply_to(self, reply_to: &'static [&'static str]) -> Self {
        Self { reply_to, ..self }
    }

    fn sent(self) -> Self {
        Self {
            is_sent: true,
            ..self
        }
    }

    fn routed(self, routing: RoutingHeaders) -> Self {
        Self {
            routing: Some(routing),
            ..self
        }
    }
}

fn addresses(emails: &[&str]) -> Vec<Address> {
    emails
        .iter()
        .map(|email| Address {
            name: None,
            email: (*email).to_string(),
        })
        .collect()
}

fn composer(session: &Session) -> Option<ComposerDto> {
    session.state.snapshot(0, &base()).composer
}

fn chips(composer: &ComposerDto, field: RecipientField) -> Vec<String> {
    let field = match field {
        RecipientField::To => &composer.to,
        RecipientField::Cc => &composer.cc,
        RecipientField::Bcc => &composer.bcc,
    };
    field.chips.iter().map(|chip| chip.text.clone()).collect()
}

/// The demo's first account has these From addresses.
fn with_identities(session: &mut Session) -> Vec<AccountIdentity> {
    let identities = mock_identities(&session.state.accounts);
    session.state.apply_event(
        SyncEvent::IdentitiesUpdated {
            account: session.state.accounts[ADA].id,
            identities: identities.clone(),
        },
        &base(),
    );
    identities
}

/// The demo's first account with the open mail changed into `mail`.
fn session_with(mail: &Mail) -> (Session, MessageId) {
    let mut session = Session::inbox();
    let id = session.row(0);
    let sent = session
        .state
        .folders
        .values()
        .flatten()
        .find(|folder| {
            folder.special == SpecialUse::Sent
                && folder.account_id == session.state.accounts[ADA].id
        })
        .expect("a Sent folder")
        .id;
    session.state.list.edit(id, |envelope: &mut Envelope| {
        envelope.from = addresses(&[mail.from]);
        envelope.reply_to = addresses(mail.reply_to);
        envelope.to = addresses(mail.to);
        envelope.cc = addresses(mail.cc);
        envelope.routing = mail.routing.clone();
        if mail.is_sent {
            envelope.folder_id = sent;
        }
    });
    (session, id)
}

fn answered(mail: &Mail, mode: ReplyMode) -> ComposerDto {
    let (mut session, id) = session_with(mail);
    session.apply(Intent::Reply { id, mode });
    composer(&session).expect("a reply")
}

fn reply_all(mail: &Mail) -> (Vec<String>, Vec<String>) {
    let reply = answered(mail, ReplyMode::All);
    (
        chips(&reply, RecipientField::To),
        chips(&reply, RecipientField::Cc),
    )
}

// GNOME's `reply_to_*` and `reply_all_*` tests.

#[test]
fn reply_to_inbound_uses_from() {
    let reply = answered(
        &Mail::new("alice2@example.com", &[ME], &[]),
        ReplyMode::Sender,
    );
    assert_eq!(chips(&reply, RecipientField::To), ["alice2@example.com"]);
    assert!(chips(&reply, RecipientField::Cc).is_empty());
}

#[test]
fn reply_to_inbound_uses_reply_to_header() {
    let mail = Mail::new("noreply@codeinfusion.com", &["test@codeinfusion.com"], &[])
        .reply_to(&["admin@windwardlogic.com"]);
    // GNOME's test is the other way round (the account is the Reply-To), the
    // rule is the same: Reply-To beats From, and every other recipient is
    // left to Reply All.
    let mail = Mail {
        to: &[ME],
        reply_to: &["admin@windwardlogic.com"],
        ..mail
    };
    let reply = answered(&mail, ReplyMode::Sender);
    assert_eq!(
        chips(&reply, RecipientField::To),
        ["admin@windwardlogic.com"]
    );
}

#[test]
fn reply_all_excludes_from_and_self() {
    let mail = Mail::new(
        "noreply@example.com",
        &[ME, "bob@example.com"],
        &["carol@example.com"],
    )
    .reply_to(&["human@example.com"]);
    let (to, cc) = reply_all(&mail);
    assert_eq!(to, ["human@example.com"]);
    assert_eq!(cc, ["bob@example.com", "carol@example.com"]);
}

#[test]
fn reply_to_sent_ignores_reply_to_header() {
    let mail = Mail::new(ME, &["other@example.com"], &[])
        .reply_to(&["bob@example.com"])
        .sent();
    let reply = answered(&mail, ReplyMode::Sender);
    assert_eq!(chips(&reply, RecipientField::To), ["other@example.com"]);
}

#[test]
fn reply_to_inbound_reply_to_same_emails_as_from() {
    let mail = Mail::new("noreply@example.com", &[ME], &[]).reply_to(&["noreply@example.com"]);
    let reply = answered(&mail, ReplyMode::Sender);
    assert_eq!(chips(&reply, RecipientField::To), ["noreply@example.com"]);
}

#[test]
fn reply_to_multiple_reply_to_addresses_keep_their_order() {
    let mail = Mail::new("noreply@example.com", &[ME], &[])
        .reply_to(&["first@example.com", "second@example.com"]);
    let reply = answered(&mail, ReplyMode::Sender);
    assert_eq!(
        chips(&reply, RecipientField::To),
        ["first@example.com", "second@example.com"]
    );
}

#[test]
fn reply_to_sent_uses_original_recipients() {
    let mail = Mail::new(ME, &["bob@example.com"], &["cc@example.com"]).sent();
    let reply = answered(&mail, ReplyMode::Sender);
    assert_eq!(chips(&reply, RecipientField::To), ["bob@example.com"]);
    assert!(chips(&reply, RecipientField::Cc).is_empty());
}

#[test]
fn reply_to_self_sent_falls_back_to_to_without_a_sent_folder() {
    let reply = answered(&Mail::new(ME, &["bob@example.com"], &[]), ReplyMode::Sender);
    assert_eq!(chips(&reply, RecipientField::To), ["bob@example.com"]);
}

#[test]
fn reply_all_inbound_puts_other_recipients_in_cc() {
    let mail = Mail::new(
        "alice2@example.com",
        &[ME, "bob@example.com"],
        &["cc@example.com"],
    );
    let (to, cc) = reply_all(&mail);
    assert_eq!(to, ["alice2@example.com"]);
    assert_eq!(cc, ["bob@example.com", "cc@example.com"]);
}

#[test]
fn reply_all_cc_skips_the_accounts_other_addresses() {
    let mail = Mail::new(
        "alice2@example.com",
        &["alice.work@gmail.com", "bob@example.com"],
        &["cc@example.com"],
    );
    let (mut session, id) = session_with(&mail);
    with_identities(&mut session);

    session.apply(Intent::Reply {
        id,
        mode: ReplyMode::All,
    });

    let reply = composer(&session).expect("a reply");
    assert_eq!(chips(&reply, RecipientField::To), ["alice2@example.com"]);
    assert_eq!(
        chips(&reply, RecipientField::Cc),
        ["bob@example.com", "cc@example.com"]
    );
}

#[test]
fn reply_all_sent_keeps_original_cc_minus_self() {
    let mail = Mail::new(ME, &["bob@example.com"], &["cc@example.com"]).sent();
    let (to, cc) = reply_all(&mail);
    assert_eq!(to, ["bob@example.com"]);
    assert_eq!(cc, ["cc@example.com"]);
}

#[test]
fn reply_all_sent_drops_cc_already_in_to() {
    let mail = Mail::new(
        ME,
        &["bob@example.com"],
        &["bob@example.com", "cc@example.com"],
    )
    .sent();
    let (to, cc) = reply_all(&mail);
    assert_eq!(to, ["bob@example.com"]);
    assert_eq!(cc, ["cc@example.com"]);
}

#[test]
fn reply_all_sent_with_no_to_does_not_duplicate_cc() {
    let (to, cc) = reply_all(&Mail::new(ME, &[], &["cc@example.com"]).sent());
    assert_eq!(to, ["cc@example.com"]);
    assert!(cc.is_empty());
}

#[test]
fn reply_all_follows_mail_followup_to() {
    let routing = RoutingHeaders {
        mail_followup_to: addresses(&["group@example.com"]),
        ..RoutingHeaders::default()
    };
    let mail = Mail::new("alice2@example.com", &[ME, "bob@example.com"], &[]).routed(routing);
    let (to, cc) = reply_all(&mail);
    assert_eq!(to, ["group@example.com"]);
    assert!(cc.is_empty());
}

// The From of a reply, and of a forward.

#[test]
fn reply_is_from_the_identity_the_mail_was_sent_to() {
    let mail = Mail::new("alice2@example.com", &["alice.work@gmail.com"], &[]);
    let (mut session, id) = session_with(&mail);
    with_identities(&mut session);

    session.apply(Intent::Reply {
        id,
        mode: ReplyMode::Sender,
    });

    let reply = composer(&session).expect("a reply");
    assert_eq!(reply.from, "Alice at Work <alice.work@gmail.com>");
    assert_eq!(reply.account, session.state.accounts[ADA].id);
}

#[test]
fn reply_to_a_catch_all_address_is_from_that_address() {
    let mail = Mail::new("alice2@example.com", &["anything@catchall.example"], &[]);
    let (mut session, id) = session_with(&mail);
    session.state.apply_event(
        SyncEvent::CatchAllDomainsUpdated {
            account: session.state.accounts[ADA].id,
            domains: vec!["catchall.example".to_string()],
        },
        &base(),
    );

    session.apply(Intent::Reply {
        id,
        mode: ReplyMode::All,
    });

    let reply = composer(&session).expect("a reply");
    assert_eq!(reply.from, "Alice Gmail <anything@catchall.example>");
    assert!(
        !chips(&reply, RecipientField::Cc).contains(&"anything@catchall.example".to_string()),
        "the user's own catch-all address is not written to"
    );
}

#[test]
fn reply_to_the_account_address_is_from_the_account() {
    let reply = answered(
        &Mail::new("alice2@example.com", &[ME], &[]),
        ReplyMode::Sender,
    );
    assert_eq!(reply.from, ME);
}

// Reply to List.

#[test]
fn reply_to_list_goes_to_the_lists_address() {
    let routing = RoutingHeaders {
        list_post: Some("list@lists.example".to_string()),
        ..RoutingHeaders::default()
    };
    let mail = Mail::new("poster@example.com", &["list@lists.example"], &[]).routed(routing);
    let reply = answered(&mail, ReplyMode::List);
    assert_eq!(chips(&reply, RecipientField::To), ["list@lists.example"]);
    assert!(chips(&reply, RecipientField::Cc).is_empty());
}

fn reply_menu_actions(session: &mut Session) -> Vec<(String, bool)> {
    session.apply(Intent::OpenReplyMenu);
    session
        .state
        .snapshot(0, &base())
        .menu
        .expect("the Reply menu")
        .items()
        .map(|item| (item.label.clone(), item.enabled))
        .collect()
}

#[test]
fn the_reply_menu_offers_reply_to_list_only_for_mail_from_a_list() {
    let listed =
        Mail::new("poster@example.com", &["list@lists.example"], &[]).routed(RoutingHeaders {
            list_post: Some("list@lists.example".to_string()),
            ..RoutingHeaders::default()
        });
    let (mut from_list, _) = session_with(&listed);
    let (mut plain, _) = session_with(&Mail::new("alice2@example.com", &[ME], &[]));

    let in_windows = [
        ("Reply in New Window".to_string(), true),
        ("Reply All in New Window".to_string(), true),
    ];
    assert_eq!(
        reply_menu_actions(&mut from_list),
        [
            [
                ("Reply All".to_string(), true),
                ("Reply to List".to_string(), true)
            ]
            .as_slice(),
            &in_windows
        ]
        .concat()
    );
    assert_eq!(
        reply_menu_actions(&mut plain),
        [[("Reply All".to_string(), true)].as_slice(), &in_windows].concat()
    );
}

#[test]
fn reply_to_list_from_the_menu_replies_to_the_list() {
    let mail =
        Mail::new("poster@example.com", &["list@lists.example"], &[]).routed(RoutingHeaders {
            list_post: Some("list@lists.example".to_string()),
            ..RoutingHeaders::default()
        });
    let (mut session, _) = session_with(&mail);
    session.apply(Intent::OpenReplyMenu);

    session.apply(Intent::RunAction {
        id: "win.mail-reply-list".into(),
    });

    let reply = composer(&session).expect("a reply");
    assert_eq!(chips(&reply, RecipientField::To), ["list@lists.example"]);
    assert!(
        session.state.snapshot(0, &base()).menu.is_none(),
        "the menu closed"
    );
}

#[test]
fn reply_to_list_does_nothing_for_mail_that_is_not_from_a_list() {
    let (mut session, _) = session_with(&Mail::new("alice2@example.com", &[ME], &[]));

    session.apply(Intent::RunAction {
        id: "win.mail-reply-list".into(),
    });

    assert!(composer(&session).is_none());
}

// What a reply says.

#[test]
fn a_reply_has_re_the_quote_and_the_keyboard_in_the_body() {
    let (mut session, id) = session_with(&Mail::new("alice2@example.com", &[ME], &[]));
    let subject = session.state.list.find(id).unwrap().subject.clone();

    session.apply(Intent::Reply {
        id,
        mode: ReplyMode::Sender,
    });

    let reply = composer(&session).expect("a reply");
    assert!(reply.is_shown);
    assert_eq!(reply.subject, format!("Re: {subject}"));
    assert_eq!(reply.focus, ComposerFocus::Body);
    assert!(
        reply.body.contains("alice2@example.com wrote:"),
        "{}",
        reply.body
    );
}

#[test]
fn a_reply_to_a_plain_text_mail_is_plain_with_each_line_quoted() {
    let mut session = Session::inbox();
    let plain = session
        .ids()
        .into_iter()
        .find(|id| {
            session
                .engine
                .handle(UiCommand::OpenMessage(*id))
                .iter()
                .any(|event| matches!(event, SyncEvent::BodyReady { html, .. } if html.is_empty()))
        })
        .expect("a plain demo mail");
    session.apply(click(plain));
    session.answer();

    session.apply(Intent::Reply {
        id: plain,
        mode: ReplyMode::Sender,
    });

    let reply = composer(&session).expect("a reply");
    assert_eq!(reply.format, BodyFormat::Plain);
    assert!(
        reply.body.lines().any(|line| line.starts_with("> ")),
        "{}",
        reply.body
    );
}

#[test]
fn a_forward_has_no_recipient_fwd_the_header_block_and_the_keyboard_in_to() {
    let (mut session, id) =
        session_with(&Mail::new("alice2@example.com", &[ME], &["cc@example.com"]));
    let subject = session.state.list.find(id).unwrap().subject.clone();

    session.apply(Intent::Forward { id });

    let forward = composer(&session).expect("a forward");
    assert_eq!(forward.subject, format!("Fwd: {subject}"));
    assert!(chips(&forward, RecipientField::To).is_empty());
    assert!(chips(&forward, RecipientField::Cc).is_empty());
    assert_eq!(forward.focus, ComposerFocus::To);
    assert!(
        forward
            .body
            .contains("---------- Forwarded message ---------")
    );
    assert!(forward.body.contains("From: alice2@example.com"));
    assert!(forward.body.contains("Cc: cc@example.com"));
}

#[test]
fn a_forward_leaves_the_attachments_of_the_original_behind() {
    // GNOME's `build_forward_draft` makes a draft with no attachments.
    let mut session = Session::inbox();
    let with_files = session
        .ids()
        .into_iter()
        .find(|id| {
            session
                .state
                .list
                .find(*id)
                .is_some_and(|e| e.has_attachments)
        })
        .expect("a demo mail with an attachment");
    session.apply(click(with_files));
    session.answer();
    let shown = session.state.snapshot(0, &base()).reader.expect("open");
    assert!(!shown.attachments.is_empty(), "the demo mail has a file");

    session.apply(Intent::Forward { id: with_files });

    let forward = composer(&session).expect("a forward");
    assert!(forward.attachments.is_empty());
    assert!(forward.inline_images.is_empty());
}

#[test]
fn a_reply_carries_the_threading_headers_of_the_mail() {
    let (mut session, id) = session_with(&Mail::new("alice2@example.com", &[ME], &[]));
    session.state.apply_event(
        SyncEvent::BodyReady {
            id,
            html: String::new(),
            text: "Hi".into(),
            cids: Vec::new(),
            attachments: Vec::new(),
            allow_remote_images: false,
            list_unsubscribe: None,
            message_id_hdr: Some("<m2@example.com>".into()),
            in_reply_to: Some("<m1@example.com>".into()),
            references_hdr: Some("<m0@example.com> <m1@example.com>".into()),
            pgp: alcedo_core::PgpStatus::default(),
            attachments_pending: false,
            attachments_failed: false,
        },
        &base(),
    );

    session.apply(Intent::Reply {
        id,
        mode: ReplyMode::Sender,
    });

    let threading = super::super::composing::threading_of_open(&session.state).expect("threading");
    assert_eq!(threading.in_reply_to.as_deref(), Some("<m2@example.com>"));
    assert_eq!(
        threading.references.as_deref(),
        Some("<m0@example.com> <m1@example.com> <m2@example.com>")
    );
}

#[test]
fn a_forward_is_not_in_reply_to_anything_but_stays_in_the_thread() {
    let (mut session, id) = session_with(&Mail::new("alice2@example.com", &[ME], &[]));
    let thread = session.state.list.find(id).unwrap().thread_id;

    session.apply(Intent::Forward { id });

    let threading = super::super::composing::threading_of_open(&session.state).expect("threading");
    assert_eq!(threading.in_reply_to, None);
    assert_eq!(threading.references, None);
    assert_eq!(threading.thread, Some(thread));
}

// When the mail's body is not there yet, and what happens to a message being
// written.

#[test]
fn a_reply_asked_for_before_the_body_arrived_waits_for_it() {
    let mut session = Session::inbox();
    // A different row: its body is still to come.
    session.apply(click(session.row(1)));
    let id = session.row(1);
    assert!(composer(&session).is_none());

    session.apply(Intent::Reply {
        id,
        mode: ReplyMode::Sender,
    });
    assert!(
        composer(&session).is_none(),
        "no body yet, so nothing to quote"
    );
    session.answer();

    let reply = composer(&session).expect("the reply opened with the body");
    assert!(
        reply.body.contains("> "),
        "the body is quoted: {}",
        reply.body
    );
}

#[test]
fn a_reply_that_waited_is_dropped_when_another_mail_is_opened() {
    let mut session = Session::inbox();
    session.apply(click(session.row(1)));
    let waiting = session.row(1);
    session.apply(Intent::Reply {
        id: waiting,
        mode: ReplyMode::Sender,
    });
    session.apply(click(session.row(2)));
    session.answer();
    // Back to the first: its body is shown again, and no reply starts.
    session.apply(click(waiting));
    session.answer();

    assert!(composer(&session).is_none());
}

#[test]
fn a_reply_to_a_mail_that_is_not_open_is_refused() {
    let mut session = Session::inbox();
    let other = session.row(3);

    let refused = session.state.apply_intent(
        Intent::Reply {
            id: other,
            mode: ReplyMode::Sender,
        },
        &base(),
    );

    assert_eq!(refused.unwrap_err(), IntentError::UnknownMessage);
}

/// What stands between `<` and `>` in `html`: tag names and attributes, not
/// the text a mail's subject or words may happen to hold.
fn inside_tags(html: &str) -> String {
    html.split('<')
        .skip(1)
        .map(|tag| format!("<{}", tag.split('>').next().unwrap_or("")))
        .collect()
}

fn write_something(session: &mut Session) {
    session.apply(Intent::ComposeNew { to: None });
    let id = composer(session).expect("a composer").id;
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::Subject {
            value: "Lunch".into(),
        },
    });
    session.apply(Intent::ComposerBody {
        id,
        body: "See you".into(),
        format: BodyFormat::Plain,
    });
}

#[test]
fn a_reply_replaces_an_empty_composer_without_asking() {
    let mut session = Session::inbox();
    session.apply(Intent::ComposeNew { to: None });
    let id = session.row(0);
    session.apply(click(id));

    session.apply(Intent::Reply {
        id,
        mode: ReplyMode::Sender,
    });

    assert!(session.question().is_none());
    assert!(
        composer(&session)
            .expect("a reply")
            .subject
            .starts_with("Re: ")
    );
}

#[test]
fn a_reply_asks_before_it_replaces_a_message_being_written() {
    let mut session = Session::inbox();
    write_something(&mut session);
    let written = composer(&session).expect("a composer").id;
    let id = session.row(0);
    session.apply(click(id));

    session.apply(Intent::Reply {
        id,
        mode: ReplyMode::Sender,
    });

    let question = session.question().expect("a question");
    assert_eq!(question.title, "Discard draft?");
    assert_eq!(question.cancel_label, "Keep editing");
    assert_eq!(composer(&session).expect("still there").id, written);
    assert_eq!(composer(&session).unwrap().subject, "Lunch");
}

#[test]
fn keep_editing_keeps_the_message_and_discard_opens_the_reply() {
    let mut session = Session::inbox();
    write_something(&mut session);
    let written = composer(&session).expect("a composer").id;
    let id = session.row(0);
    session.apply(click(id));
    session.apply(Intent::Forward { id });
    session.reply(false);
    assert_eq!(composer(&session).unwrap().id, written);

    session.apply(Intent::Forward { id });
    session.reply(true);
    let forward = composer(&session).expect("the forward");
    assert_ne!(forward.id, written);
    assert!(forward.subject.starts_with("Fwd: "));
}

// Which account a reply is from, and the actions.

#[test]
fn a_reply_stays_with_its_account_when_another_folder_is_opened() {
    let mut session = Session::inbox();
    let id = session.row(0);
    session.apply(Intent::Reply {
        id,
        mode: ReplyMode::Sender,
    });
    let reply = composer(&session).expect("a reply");
    let other = session.state.accounts[1].id;
    let inbox = session.state.folders[&other]
        .iter()
        .find(|folder| folder.special == SpecialUse::Inbox)
        .expect("an inbox")
        .id;

    session.apply(Intent::SelectView {
        view: ViewKey::Folder { id: inbox },
    });
    session.answer();

    let now = composer(&session).expect("still there");
    assert_eq!(now.account, reply.account);
    assert_eq!(now.from, reply.from);
}

#[test]
fn the_account_of_a_reply_can_still_be_changed_by_hand() {
    let mut session = Session::inbox();
    let id = session.row(0);
    session.apply(Intent::Reply {
        id,
        mode: ReplyMode::Sender,
    });
    let reply = composer(&session).expect("a reply");
    let other = session.state.accounts[1].id;

    session.apply(Intent::ComposerEdit {
        id: reply.id,
        change: ComposerChange::Account { account: other },
    });

    assert_eq!(composer(&session).unwrap().account, other);
}

#[test]
fn the_keys_reply_to_the_one_selected_message_and_do_nothing_for_several() {
    let mut session = Session::inbox();
    select_rows(&mut session, &[0, 2]);
    for action in ["win.mail-reply", "win.mail-reply-all", "win.mail-forward"] {
        session.apply(Intent::RunAction { id: action.into() });
        assert!(composer(&session).is_none(), "{action} with two selected");
    }

    select_rows(&mut session, &[2]);
    session.apply(Intent::RunAction {
        id: "win.mail-reply-all".into(),
    });

    assert!(composer(&session).is_some());
}

#[test]
fn the_row_menu_replies_to_the_row_it_was_opened_on() {
    let mut session = Session::inbox();
    let row = session.row(3);
    session.apply(Intent::OpenRowMenu { id: row });
    session.answer();

    session.apply(Intent::RunAction {
        id: "win.mail-forward".into(),
    });

    let subject = session.state.list.find(row).unwrap().subject.clone();
    assert_eq!(
        composer(&session).expect("a forward").subject,
        format!("Fwd: {subject}")
    );
}

// Mail from outside is untrusted: what reaches the editor is made safe.

#[test]
fn replying_to_every_hostile_mail_puts_nothing_active_in_the_editor() {
    let fixture = MockFixture::hostile(base());
    let inbox = inbox_of(&fixture, 0).id;
    let mut session = Session::new(fixture, ViewKey::Folder { id: inbox });
    let ids = session.ids();
    assert!(ids.len() > 5, "the hostile set is listed");
    for id in ids {
        session.apply(click(id));
        session.answer();
        for intent in [
            Intent::Reply {
                id,
                mode: ReplyMode::All,
            },
            Intent::Forward { id },
        ] {
            session.apply(intent);
            let body = composer(&session)
                .expect("a composer")
                .body
                .to_ascii_lowercase();
            let tags = inside_tags(&body);
            for danger in [
                "<script",
                "<iframe",
                "<object",
                "<style",
                "javascript:",
                "url(",
                "srcset",
            ] {
                assert!(!tags.contains(danger), "{danger} in {body}");
            }
            let id = composer(&session).unwrap().id;
            session.apply(Intent::Discard { id });
            if session.question().is_some() {
                session.reply(true);
            }
        }
    }
}
