//! The mock's answers to the Phase 7 commands: keys, raw source, reactions,
//! one-click unsubscribe, Autocrypt offers, and what it records.

use super::*;
use crate::mock_extras::{
    BAD_SIGNATURE_SUBJECT, CODE_MAIL_SUBJECT, ONE_CLICK_MAIL_SUBJECT, REACTION_MAIL_SUBJECT,
};

fn extras_engine() -> EngineState {
    EngineState::new(MockFixture::extras(base()))
}

fn id_of(state: &EngineState, subject: &str) -> MessageId {
    state
        .fixture
        .envelopes
        .iter()
        .find(|envelope| envelope.subject == subject)
        .unwrap_or_else(|| panic!("a demo mail"))
        .id
}

fn first_account(state: &EngineState) -> AccountId {
    state.fixture.accounts[0].id
}

#[test]
fn the_extras_demo_starts_with_a_key_for_the_first_account_only() {
    let mut state = extras_engine();
    let account = first_account(&state);
    let keyed: Vec<_> = state
        .startup_events()
        .into_iter()
        .filter_map(|event| match event {
            SyncEvent::PgpState(pgp) => Some(pgp),
            _ => None,
        })
        .collect();
    assert_eq!(keyed.len(), 1);
    assert_eq!(keyed[0].account_id, account);
    assert!(keyed[0].own.is_some());
    assert!(
        !engine()
            .startup_events()
            .iter()
            .any(|event| matches!(event, SyncEvent::PgpState(_))),
        "the standard demo sends no key"
    );
}

#[test]
fn generating_a_key_gives_the_account_a_key_and_records_no_passphrase() {
    let mut state = engine();
    let account = first_account(&state);
    let events = state.handle(UiCommand::PgpGenerate {
        account,
        passphrase: alcedo_core::SecretText::new("correct horse battery staple"),
    });
    assert!(matches!(
        events.as_slice(),
        [SyncEvent::PgpState(pgp)] if pgp.own.is_some()
    ));
    let recorded = format!(
        "{:?}{:?}",
        state.fixture.reader_demo.recorder.records(),
        events
    );
    assert!(!recorded.contains("horse"));
    assert_eq!(
        state.fixture.reader_demo.recorder.records(),
        vec![MockRecord::PgpGenerate { account }]
    );
}

#[test]
fn deleting_the_key_turns_signing_off_with_it() {
    let mut state = extras_engine();
    let account = first_account(&state);
    state.handle(UiCommand::PgpSetSignOutgoing {
        account,
        enabled: true,
    });
    let events = state.handle(UiCommand::PgpDeleteKey { account });
    let [SyncEvent::PgpState(pgp)] = events.as_slice() else {
        panic!("one state event");
    };
    assert!(pgp.own.is_none() && !pgp.sign_outgoing);
}

#[test]
fn a_contact_key_is_added_when_an_autocrypt_offer_is_accepted() {
    let mut state = engine();
    let account = first_account(&state);
    let events = state.handle(UiCommand::PgpAcceptPeer {
        account,
        email: "hr@company.io".to_string(),
        armored: "not a key".to_string(),
    });
    let [SyncEvent::PgpState(pgp)] = events.as_slice() else {
        panic!("one state event");
    };
    assert!(pgp.peers.iter().any(|peer| peer.email == "hr@company.io"));
    assert!(!format!("{:?}", state.fixture.reader_demo.recorder.records()).contains("not a key"));
}

#[test]
fn the_offer_comes_with_every_fetch_until_its_key_is_accepted() {
    let mut state = engine();
    let account = first_account(&state);
    let id = state
        .fixture
        .reader_demo
        .demos
        .iter()
        .find(|(_, demo)| demo.autocrypt.is_some())
        .map(|(id, _)| *id)
        .expect("an offer mail");
    let offers = |events: &[SyncEvent]| {
        events
            .iter()
            .filter(|event| matches!(event, SyncEvent::PgpAutocryptOffer { message_id, .. } if *message_id == id))
            .count()
    };
    assert_eq!(offers(&state.handle(UiCommand::PrefetchMessage(id))), 1);
    assert_eq!(offers(&state.handle(UiCommand::OpenMessage(id))), 1);
    state.handle(UiCommand::PgpAcceptPeer {
        account,
        email: "hr@company.io".to_string(),
        armored: String::new(),
    });
    assert_eq!(offers(&state.handle(UiCommand::OpenMessage(id))), 0);
}

#[test]
fn the_bad_signature_mail_opens_with_its_failed_check() {
    let mut state = extras_engine();
    let id = id_of(&state, BAD_SIGNATURE_SUBJECT);
    let events = state.handle(UiCommand::OpenMessage(id));
    let SyncEvent::BodyReady { pgp, .. } = &events[0] else {
        panic!("a body");
    };
    assert!(matches!(
        pgp.signature,
        alcedo_core::PgpSignatureState::Invalid { .. }
    ));
}

#[test]
fn raw_source_is_the_same_bytes_every_time() {
    let mut state = extras_engine();
    let id = id_of(&state, CODE_MAIL_SUBJECT);
    let ask = |state: &mut EngineState| match state.handle(UiCommand::FetchRawMessage(id)).remove(0)
    {
        SyncEvent::RawMessageReady { raw, .. } => String::from_utf8(raw).unwrap(),
        other => panic!("raw source, not {other:?}"),
    };
    let raw = ask(&mut state);
    assert!(raw.contains("Subject: Your verification code"));
    assert!(raw.contains("482913"));
    assert_eq!(raw, ask(&mut state));
}

#[test]
fn a_reaction_mail_names_its_original_and_the_original_lists_the_reaction() {
    let mut state = extras_engine();
    let reaction = id_of(&state, REACTION_MAIL_SUBJECT);
    let events = state.handle(UiCommand::LoadReactionOriginal { id: reaction });
    let Some(SyncEvent::ReactionOriginalReady {
        target_id, html, ..
    }) = events.last()
    else {
        panic!("the original");
    };
    // Demo data: the page only ever sees it through the sanitiser.
    assert!(html.contains("<script>"));
    let reactions = state.handle(UiCommand::LoadReactions {
        target_id: *target_id,
    });
    assert!(matches!(
        reactions.as_slice(),
        [SyncEvent::ReactionsLoaded { people, .. }] if !people.is_empty()
    ));
    let plain = id_of(&state, CODE_MAIL_SUBJECT);
    assert!(
        state
            .handle(UiCommand::LoadReactionOriginal { id: plain })
            .is_empty()
    );
}

#[test]
fn one_click_unsubscribe_succeeds_only_for_a_mail_that_offers_it_and_posts_nothing() {
    let mut state = extras_engine();
    let offers = id_of(&state, ONE_CLICK_MAIL_SUBJECT);
    let events = state.handle(UiCommand::OneClickUnsubscribe(offers));
    assert!(matches!(
        events.as_slice(),
        [SyncEvent::UnsubscribeFinished { ok: true, .. }]
    ));
    let other = id_of(&state, CODE_MAIL_SUBJECT);
    assert!(matches!(
        state
            .handle(UiCommand::OneClickUnsubscribe(other))
            .as_slice(),
        [SyncEvent::UnsubscribeFinished { ok: false, .. }]
    ));
    assert_eq!(state.fixture.reader_demo.recorder.records().len(), 2);
}

#[test]
fn a_send_with_sign_encrypt_or_a_reaction_is_recorded_with_those_flags() {
    let mut state = engine();
    let account = first_account(&state);
    let mut draft = super::compose::draft_for(account, "sam@client.org", "Signed");
    draft.sign = true;
    draft.encrypt = true;
    draft.reaction_emoji = Some("\u{1f44d}".to_string());
    state.handle(UiCommand::Send(draft));
    let records = state.fixture.reader_demo.recorder.records();
    let [MockRecord::Send(sent)] = records.as_slice() else {
        panic!("one send");
    };
    assert!(sent.sign && sent.encrypt);
    assert_eq!(sent.reaction_emoji.as_deref(), Some("\u{1f44d}"));
}
