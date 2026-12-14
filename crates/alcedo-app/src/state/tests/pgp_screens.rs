//! The reader's OpenPGP banner and the composer's Sign and Encrypt switches
//! (task 7.5), against the extras demo (Alice has a key and knows Jordan's).

use alcedo_core::{PgpAccountState, SyncEvent, UiCommand};

use super::session::Session;
use super::*;
use crate::contract::{
    ComposerChange, ComposerDto, MessageAction, PgpBannerDto, PgpBannerKind, RecipientField,
};
use crate::mock_engine::{MockRecord, MockRecorder};
use crate::mock_extras::{BAD_SIGNATURE_SUBJECT, DEMO_PUBLIC_KEY_BLOCK, demo_pgp_state};

const SIGNED: &str = "Welcome to Alcedo mock mode";
const ENCRYPTED: &str = "Fwd: Conference registration";
const OFFER: &str = "Quick question about the API";

fn extras() -> (Session, MockRecorder) {
    let fixture = MockFixture::extras(base());
    let recorder = fixture.reader_demo.recorder.clone();
    let inbox = inbox_of(&fixture, 0).id;
    let mut session = Session::new(fixture, ViewKey::Folder { id: inbox });
    // What the engine tells the window at start-up (the test session does not run it).
    let account = session.state.accounts[0].id;
    session
        .state
        .apply_event(SyncEvent::PgpState(demo_pgp_state(account)), &base());
    (session, recorder)
}

fn open(session: &mut Session, subject: &str) -> MessageId {
    let id = session
        .ids()
        .into_iter()
        .find(|id| session.state.list.find(*id).unwrap().subject == subject)
        .unwrap_or_else(|| panic!("{subject} is listed"));
    session.apply(click(id));
    session.answer();
    id
}

fn banner(session: &Session) -> Option<PgpBannerDto> {
    session
        .state
        .reader_dto(&base())
        .expect("an open message")
        .extras
        .pgp
}

fn message(session: &mut Session, id: MessageId, action: MessageAction) -> Outcome {
    session.apply(Intent::Message { id, action })
}

// ---- the reader's banner ----

#[test]
fn a_signed_mail_says_what_gnome_says_and_has_details() {
    let (mut session, _) = extras();
    let id = open(&mut session, SIGNED);

    let shown = banner(&session).expect("a banner");
    assert_eq!(shown.kind, PgpBannerKind::Status);
    assert_eq!(
        shown.title,
        "Signed by jordan@example.com. The signature is valid."
    );
    assert!(!shown.is_warning);
    assert_eq!(shown.details_label.as_deref(), Some("Show details"));
    assert!(shown.details.is_none(), "closed until asked");

    message(&mut session, id, MessageAction::ShowPgpDetails);
    let details = banner(&session).and_then(|b| b.details).expect("details");
    assert_eq!(details.title, "OpenPGP Details");
    assert_eq!(details.verdict, "Valid signature");
    assert_eq!(details.signer, "jordan@example.com");
    assert_eq!(
        details.fingerprint,
        "5160 e551 60e5 5160 e551 60e5 5160 e551 60e5 5160"
    );

    message(&mut session, id, MessageAction::ClosePgpDetails);
    assert!(banner(&session).unwrap().details.is_none());
}

#[test]
fn an_encrypted_and_signed_mail_names_both() {
    let (mut session, _) = extras();
    open(&mut session, ENCRYPTED);
    let shown = banner(&session).expect("a banner");
    assert_eq!(
        shown.title,
        "This message is encrypted and signed by sam@client.org. The signature is valid."
    );
    assert!(!shown.is_warning);
}

#[test]
fn a_bad_signature_is_a_warning_with_nothing_to_detail() {
    let (mut session, _) = extras();
    let id = open(&mut session, BAD_SIGNATURE_SUBJECT);
    let shown = banner(&session).expect("a banner");
    assert_eq!(
        shown.title,
        "This message is signed, but the signature is not valid."
    );
    assert!(shown.is_warning);
    assert_eq!(shown.details_label, None);

    let refused = session.state.apply_intent(
        Intent::Message {
            id,
            action: MessageAction::ShowPgpDetails,
        },
        &base(),
    );
    assert!(refused.is_err(), "there is no key to describe");
}

#[test]
fn a_plain_mail_has_no_banner() {
    let (mut session, _) = extras();
    open(&mut session, "Your verification code");
    assert!(banner(&session).is_none());
}

#[test]
fn an_offer_is_the_whole_banner_of_an_unsigned_mail_and_use_key_takes_it() {
    let (mut session, recorder) = extras();
    let id = open(&mut session, OFFER);

    let shown = banner(&session).expect("the offer");
    assert_eq!(shown.kind, PgpBannerKind::AutocryptOffer);
    assert_eq!(
        shown.title,
        "hr@company.io shared an OpenPGP key via Autocrypt."
    );
    assert_eq!(shown.accept_label.as_deref(), Some("Use key"));
    assert_eq!(shown.details_label, None);

    let out = message(&mut session, id, MessageAction::AcceptAutocrypt);
    assert!(matches!(
        out.commands.as_slice(),
        [UiCommand::PgpAcceptPeer { .. }]
    ));
    session.answer();
    assert!(banner(&session).is_none(), "the offer is taken");
    assert!(recorder.records().iter().any(
        |record| matches!(record, MockRecord::PgpAcceptPeer { email, .. } if email == "hr@company.io")
    ));
}

#[test]
fn an_offer_on_a_signed_mail_adds_use_key_to_the_status() {
    let (mut session, _) = extras();
    let id = open(&mut session, SIGNED);
    let out = session.state.apply_event(
        SyncEvent::PgpAutocryptOffer {
            message_id: id,
            email: "jordan@example.com".into(),
            fingerprint: "b0b0".into(),
            armored: DEMO_PUBLIC_KEY_BLOCK.into(),
        },
        &base(),
    );
    assert!(
        out.patches
            .iter()
            .any(|patch| matches!(patch, PatchKind::Reader { .. })),
        "the reader is drawn again when an offer arrives"
    );
    let shown = banner(&session).expect("a banner");
    assert_eq!(shown.kind, PgpBannerKind::Status);
    assert_eq!(shown.accept_label.as_deref(), Some("Use key"));
    assert_eq!(shown.details_label.as_deref(), Some("Show details"));
}

#[test]
fn use_key_redraws_the_other_message_that_offered_the_same_address() {
    let (mut session, _) = extras();
    let first = open(&mut session, SIGNED);
    let second = open(&mut session, OFFER);
    session.state.apply_event(
        SyncEvent::PgpAutocryptOffer {
            message_id: first,
            email: "hr@company.io".into(),
            fingerprint: "b0b0".into(),
            armored: DEMO_PUBLIC_KEY_BLOCK.into(),
        },
        &base(),
    );
    session.apply(click(first));
    session.answer();
    assert_eq!(
        banner(&session).unwrap().accept_label.as_deref(),
        Some("Use key")
    );

    // Pressed on the other message: the open one loses its button too.
    let out = message(&mut session, second, MessageAction::AcceptAutocrypt);
    assert!(
        out.patches
            .iter()
            .any(|patch| matches!(patch, PatchKind::Reader { .. })),
        "the open reader is drawn again"
    );
    assert_eq!(banner(&session).unwrap().accept_label, None);
}

// ---- the composer's switches ----

fn composer(session: &Session) -> ComposerDto {
    session
        .state
        .snapshot(0, &base())
        .composer
        .expect("a composer")
}

fn compose(session: &mut Session) -> ComposerDto {
    session.apply(Intent::ComposeNew { to: None });
    composer(session)
}

fn add(session: &mut Session, field: RecipientField, text: &str) {
    let id = composer(session).id;
    session.apply(Intent::RecipientAdd {
        id,
        field,
        text: text.into(),
    });
}

fn switch(session: &mut Session, change: ComposerChange) {
    let id = composer(session).id;
    session.apply(Intent::ComposerEdit { id, change });
}

fn sent_flags(recorder: &MockRecorder) -> Vec<(bool, bool)> {
    recorder
        .records()
        .iter()
        .filter_map(|record| match record {
            MockRecord::Send(sent) => Some((sent.sign, sent.encrypt)),
            _ => None,
        })
        .collect()
}

fn ready_to_send(session: &mut Session, to: &str) {
    compose(session);
    add(session, RecipientField::To, to);
    let id = composer(session).id;
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::Subject {
            value: "Hello".into(),
        },
    });
    session.apply(Intent::ComposerBody {
        id,
        body: "text".into(),
        format: crate::contract::BodyFormat::Plain,
    });
}

#[test]
fn the_switches_show_only_when_the_account_has_a_key() {
    // Alice has a key in the extras demo; the standard demo has none.
    let (mut session, _) = extras();
    let shown = compose(&mut session).pgp.expect("switches");
    assert_eq!(shown.sign_label, "Sign this message");
    assert_eq!(shown.encrypt_label, "Encrypt this message");
    assert!(!shown.sign && !shown.encrypt);

    let mut plain = Session::inbox();
    assert!(compose(&mut plain).pgp.is_none());
}

#[test]
fn encrypt_needs_a_key_for_every_recipient_and_says_who_misses() {
    let (mut session, _) = extras();
    compose(&mut session);
    add(&mut session, RecipientField::To, "jordan@example.com");
    let ready = composer(&session).pgp.unwrap();
    assert!(ready.can_encrypt);
    assert_eq!(ready.note, None);

    add(&mut session, RecipientField::Cc, "nokey@example.org");
    let missing = composer(&session).pgp.unwrap();
    assert!(!missing.can_encrypt);
    assert_eq!(
        missing.note.as_deref(),
        Some("Missing public keys for: nokey@example.org")
    );

    // The disabled switch does nothing.
    switch(&mut session, ComposerChange::Encrypt { on: true });
    assert!(!composer(&session).pgp.unwrap().encrypt);
}

#[test]
fn encrypt_stays_on_when_a_keyless_recipient_comes_and_can_be_turned_off() {
    let (mut session, _) = extras();
    compose(&mut session);
    add(&mut session, RecipientField::To, "jordan@example.com");
    switch(&mut session, ComposerChange::Encrypt { on: true });
    add(&mut session, RecipientField::Cc, "nokey@example.org");

    let shown = composer(&session).pgp.unwrap();
    assert!(
        shown.encrypt,
        "the choice is not changed behind the user's back"
    );
    assert!(shown.can_encrypt, "so it can be turned off");
    assert!(shown.note.is_some());

    switch(&mut session, ComposerChange::Encrypt { on: false });
    let off = composer(&session).pgp.unwrap();
    assert!(!off.encrypt);
    assert!(!off.can_encrypt);
}

#[test]
fn a_message_goes_out_signed_and_encrypted_as_the_switches_say() {
    let (mut session, recorder) = extras();
    ready_to_send(&mut session, "jordan@example.com");
    switch(&mut session, ComposerChange::Sign { on: true });
    switch(&mut session, ComposerChange::Encrypt { on: true });
    let shown = composer(&session).pgp.unwrap();
    assert!(shown.sign && shown.encrypt);

    let id = composer(&session).id;
    let out = session.apply(Intent::Send { id });
    // The delay passes, as the owner's timer ends it, and the engine takes it.
    for effect in &out.effects {
        if let Effect::HoldSend { send, .. } = effect {
            let over = session.state.send_delay_elapsed(*send);
            session.unsent.extend(over.commands.iter().cloned());
        }
    }
    session.answer();
    assert_eq!(sent_flags(&recorder), vec![(true, true)]);
}

#[test]
fn a_typed_address_without_a_key_stops_an_encrypted_send_instead_of_sending_in_clear() {
    let (mut session, recorder) = extras();
    ready_to_send(&mut session, "jordan@example.com");
    switch(&mut session, ComposerChange::Encrypt { on: true });
    let id = composer(&session).id;
    // Typed after the chips, not yet a chip: the page still shows Encrypt on.
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::Cc {
            value: "stranger@example.org".into(),
        },
    });
    assert!(composer(&session).pgp.unwrap().encrypt);

    session.apply(Intent::Send { id });

    assert!(
        session
            .toast_texts()
            .iter()
            .any(|text| text == "Missing public keys for: stranger@example.org")
    );
    assert!(
        session.state.snapshot(0, &base()).composer.is_some(),
        "the message stays open"
    );
    session.answer();
    assert!(sent_flags(&recorder).is_empty(), "nothing was sent");
}

#[test]
fn sign_starts_on_when_the_account_signs_outgoing_mail() {
    let (mut session, _) = extras();
    let account = session.state.accounts[0].id;
    session.state.apply_event(
        SyncEvent::PgpState(PgpAccountState {
            sign_outgoing: true,
            ..demo_pgp_state(account)
        }),
        &base(),
    );
    assert!(compose(&mut session).pgp.unwrap().sign);
}

#[test]
fn drafts_keep_both_flags_and_a_lost_key_takes_the_switches_away() {
    let (mut session, _) = extras();
    compose(&mut session);
    add(&mut session, RecipientField::To, "jordan@example.com");
    switch(&mut session, ComposerChange::Sign { on: true });
    switch(&mut session, ComposerChange::Encrypt { on: true });
    let id = composer(&session).id;
    let draft = super::super::composing::draft_of(&session.state, id, false).unwrap();
    assert!(draft.sign && draft.encrypt);

    let account = session.state.accounts[0].id;
    session.state.apply_event(
        SyncEvent::PgpState(PgpAccountState {
            own: None,
            ..demo_pgp_state(account)
        }),
        &base(),
    );
    // Encrypt was on: its switch stays, with the reason, so it can be turned
    // off (the review's fix: Send is refused, not sent in clear).
    let shown = composer(&session)
        .pgp
        .expect("Encrypt stays to be turned off");
    assert!(!shown.sign && shown.encrypt);
    let draft = super::super::composing::draft_of(&session.state, id, false).unwrap();
    assert!(!draft.sign && !draft.encrypt, "and nothing is signed");
    switch(&mut session, ComposerChange::Encrypt { on: false });
    assert!(composer(&session).pgp.is_none(), "no key, no switches");
}

/// Press Send, say yes to "send from this other account?", and let the
/// delay pass, as the owner's timer ends it.
fn send_now(session: &mut Session) {
    let id = composer(session).id;
    let mut out = session.apply(Intent::Send { id });
    if session.question().is_some() {
        out = session.reply(true);
    }
    for effect in &out.effects {
        if let Effect::HoldSend { send, .. } = effect {
            let over = session.state.send_delay_elapsed(*send);
            session.unsent.extend(over.commands.iter().cloned());
        }
    }
    session.answer();
}

#[test]
fn encrypt_on_then_a_from_or_key_without_one_stops_the_send_instead_of_sending_in_clear() {
    for lose_the_key in [false, true] {
        let (mut session, recorder) = extras();
        ready_to_send(&mut session, "jordan@example.com");
        switch(&mut session, ComposerChange::Encrypt { on: true });
        let keyless = session.state.accounts[1].id;
        if lose_the_key {
            let alice = session.state.accounts[0].id;
            session.state.apply_event(
                SyncEvent::PgpState(PgpAccountState {
                    own: None,
                    ..demo_pgp_state(alice)
                }),
                &base(),
            );
        } else {
            switch(&mut session, ComposerChange::Account { account: keyless });
        }

        let shown = composer(&session)
            .pgp
            .expect("the switch stays while it is on, so it can be turned off");
        assert!(shown.encrypt && shown.can_encrypt);
        assert_eq!(
            shown.note.as_deref(),
            Some("Add an OpenPGP key to encrypt messages.")
        );

        send_now(&mut session);
        assert!(
            session
                .toast_texts()
                .iter()
                .any(|text| text == "Add an OpenPGP key to encrypt messages."),
            "lose_the_key: {lose_the_key}"
        );
        assert!(
            sent_flags(&recorder).is_empty(),
            "nothing went out in clear"
        );

        // Turned off by the user, it goes, plain, and the switches go.
        switch(&mut session, ComposerChange::Encrypt { on: false });
        assert!(composer(&session).pgp.is_none());
        send_now(&mut session);
        assert_eq!(sent_flags(&recorder), vec![(false, false)]);
    }
}
