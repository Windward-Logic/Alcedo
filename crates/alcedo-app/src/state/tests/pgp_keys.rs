//! The account page's OpenPGP group: GNOME's rows and dialogs, generate and
//! import through the mock engine, export, sign outgoing, remove, "Use key"
//! on an Autocrypt offer, and the rule that a passphrase or a secret key
//! never leaves Rust except in the one engine command.

use alcedo_core::{SecretText, UiCommand};

use super::preferences::{carol, open_page, prefs, session};
use super::session::Session;
use super::*;
use crate::contract::{
    AccountPgpDto, FormSecret, MessageAction, PassphraseKind, PgpAction, RemoveAnswer,
};
use crate::key_file::{KeyFileRefusal, MAX_KEY_FILE_BYTES, key_text};
use crate::mock_extras::DEMO_PUBLIC_KEY_BLOCK;

/// A passphrase and a key text no patch, snapshot, effect, `{:?}` or error
/// may ever hold (test values only).
const PASSPHRASE: &str = "pgp-pass-7.3-test-only-3f91";
const SECRET_KEY: &str = "-----BEGIN PGP PRIVATE KEY BLOCK-----\n\ntest-only-key-7.3-c0de\n-----END PGP PRIVATE KEY BLOCK-----\n";

fn pgp(session: &Session) -> AccountPgpDto {
    *prefs(session)
        .and_then(|prefs| prefs.page)
        .and_then(|page| page.pgp)
        .expect("the OpenPGP group")
}

fn page_id(session: &Session) -> u32 {
    prefs(session)
        .and_then(|prefs| prefs.page)
        .expect("a page")
        .id
}

fn act(session: &mut Session, action: PgpAction) -> Outcome {
    let page = page_id(session);
    session.apply(Intent::Pgp { page, action })
}

fn try_act(session: &mut Session, action: PgpAction) -> Result<Outcome, IntentError> {
    let page = page_id(session);
    session
        .state
        .apply_intent(Intent::Pgp { page, action }, &base())
}

fn generate(dialog: u32, passphrase: &str, confirm: &str) -> PgpAction {
    PgpAction::Generate {
        dialog,
        passphrase: FormSecret::new(passphrase),
        confirm: FormSecret::new(confirm),
    }
}

fn dialog_id(session: &Session) -> u32 {
    pgp(session).dialog.expect("a passphrase dialog").id
}

fn toast(session: &Session) -> Option<String> {
    prefs(session).and_then(|prefs| prefs.toast).map(|t| t.text)
}

/// The page of Carol, who has no key in the demo.
fn carol_page() -> (Session, AccountId) {
    let mut session = session();
    let carol = carol(&session);
    open_page(&mut session, carol);
    session.answer();
    (session, carol)
}

/// Pick a key file and read `read` for it; returns the pick's outcome.
fn pick_and_read(session: &mut Session, read: Result<SecretText, KeyFileRefusal>) -> Outcome {
    let out = act(session, PgpAction::PickKeyFile);
    let Some(Effect::PickKeyFile { page, pick }) = out.effects.last().cloned() else {
        panic!("the file dialog is asked for: {:?}", out.effects);
    };
    session.state.pgp_key_file_read(page, pick, read)
}

fn give_carol_a_key(session: &mut Session) {
    act(session, PgpAction::AskGenerate);
    let dialog = dialog_id(session);
    act(session, generate(dialog, PASSPHRASE, PASSPHRASE));
    session.answer();
    assert!(pgp(session).has_key);
}

/// Everything the webview and the log could get from these outcomes, as text.
fn shown(session: &Session, outs: &[&Outcome]) -> Vec<String> {
    let mut texts = vec![
        serde_json::to_string(&session.state.snapshot(0, &base())).unwrap(),
        format!("{:?}", session.state.pgp_keys),
        format!("{:?}", session.state.preferences),
    ];
    for out in outs {
        texts.push(format!("{out:?}"));
        for patch in &out.patches {
            texts.push(serde_json::to_string(patch).unwrap());
        }
    }
    texts
}

fn assert_holds_no_secret(texts: &[String]) {
    for text in texts {
        assert!(!text.contains(PASSPHRASE), "a passphrase in: {text}");
        assert!(
            !text.contains("test-only-key-7.3"),
            "a secret key in: {text}"
        );
        assert!(!text.contains("PRIVATE KEY"), "a secret key in: {text}");
    }
}

#[test]
fn the_group_shows_gnomes_rows_and_no_key_yet() {
    let (session, _) = carol_page();
    let group = pgp(&session);
    assert_eq!(group.labels.title, "OpenPGP");
    assert_eq!(group.labels.generate_title, "Generate key");
    assert_eq!(
        group.labels.export_subtitle,
        "Copy your public key to the clipboard"
    );
    assert_eq!(group.key_subtitle, "No key configured for this account");
    assert!(group.can_generate && !group.can_export && !group.can_remove);
    assert!(!group.can_sign_outgoing && !group.sign_outgoing);
    assert!(group.dialog.is_none() && group.remove_question.is_none());
}

#[test]
fn opening_the_page_asks_the_engine_for_the_accounts_keys() {
    let mut session = session();
    let carol = carol(&session);
    open_page(&mut session, carol);
    assert!(session.unsent.iter().any(
        |command| matches!(command, UiCommand::PgpRefreshState { account } if *account == carol)
    ));
}

#[test]
fn generate_keeps_the_dialog_open_with_rusts_reason_for_an_empty_or_different_pair() {
    let (mut session, _) = carol_page();
    act(&mut session, PgpAction::AskGenerate);
    let dialog = pgp(&session).dialog.expect("the dialog");
    assert_eq!(dialog.kind, PassphraseKind::Generate);
    assert_eq!(dialog.title, "Choose a passphrase");
    assert_eq!(dialog.confirm_label.as_deref(), Some("Confirm passphrase"));
    assert_eq!(dialog.accept_label, "Continue");
    assert_eq!(dialog.error, None);

    for (passphrase, confirm, reason) in [
        ("", "", "Enter a passphrase."),
        ("", PASSPHRASE, "Enter a passphrase."),
        (
            PASSPHRASE,
            "something else",
            "The passphrases do not match.",
        ),
    ] {
        let out = act(&mut session, generate(dialog.id, passphrase, confirm));
        assert!(out.commands.is_empty(), "nothing for the engine");
        let kept = pgp(&session).dialog.expect("the dialog stays");
        assert_eq!(kept.id, dialog.id);
        assert_eq!(kept.error.as_deref(), Some(reason));
        assert_holds_no_secret(&shown(&session, &[&out]));
    }
}

#[test]
fn generate_sends_the_passphrase_once_to_the_engine_and_nowhere_else() {
    let (mut session, carol) = carol_page();
    let asked = act(&mut session, PgpAction::AskGenerate);
    let dialog = dialog_id(&session);
    let intent = Intent::Pgp {
        page: page_id(&session),
        action: generate(dialog, PASSPHRASE, PASSPHRASE),
    };
    let intent_text = format!("{intent:?}");
    let sent = session.apply(intent);

    let [
        UiCommand::PgpGenerate {
            account,
            passphrase,
        },
    ] = sent.commands.as_slice()
    else {
        panic!("one generate command");
    };
    assert_eq!(*account, carol);
    assert_eq!(passphrase.expose(), PASSPHRASE, "the engine gets the text");
    assert!(pgp(&session).dialog.is_none(), "the dialog closes");

    let answers = session.answer();
    let group = pgp(&session);
    assert!(group.has_key && group.can_export && group.can_remove && !group.can_generate);
    assert_eq!(
        group.key_subtitle,
        "Fingerprint a1ce 00a1 ce00 a1ce 00a1 ce00 a1ce 00a1 ce00 a1ce"
    );

    let mut texts = shown(&session, &[&asked, &sent]);
    texts.extend(answers.iter().map(|out| format!("{out:?}")));
    texts.push(intent_text);
    texts.push(format!("{:?}", sent.commands));
    assert_holds_no_secret(&texts);
}

#[test]
fn import_reads_the_key_in_rust_and_holds_it_redacted_until_the_dialog_answers() {
    let (mut session, carol) = carol_page();
    let read = pick_and_read(&mut session, Ok(SecretText::new(SECRET_KEY)));
    let dialog = pgp(&session).dialog.expect("the import dialog");
    assert_eq!(dialog.kind, PassphraseKind::Import);
    assert_eq!(dialog.title, "Import OpenPGP key");
    assert_eq!(
        dialog.body,
        "Leave the passphrase blank if the key is not encrypted."
    );
    assert_eq!(dialog.confirm_label, None);
    assert_eq!(dialog.accept_label, "Import");
    assert_holds_no_secret(&shown(&session, &[&read]));

    let sent = act(
        &mut session,
        PgpAction::Import {
            dialog: dialog.id,
            passphrase: FormSecret::new(PASSPHRASE),
        },
    );
    let [
        UiCommand::PgpImport {
            account,
            armored,
            passphrase,
        },
    ] = sent.commands.as_slice()
    else {
        panic!("one import command");
    };
    assert_eq!(*account, carol);
    assert_eq!(armored.expose(), SECRET_KEY);
    assert_eq!(
        passphrase.as_ref().map(SecretText::expose),
        Some(PASSPHRASE)
    );
    assert_holds_no_secret(&shown(&session, &[&read, &sent]));

    session.answer();
    assert!(pgp(&session).has_key);
}

#[test]
fn a_blank_import_passphrase_means_the_key_is_not_encrypted() {
    let (mut session, _) = carol_page();
    pick_and_read(&mut session, Ok(SecretText::new(SECRET_KEY)));
    let dialog = dialog_id(&session);
    let sent = act(
        &mut session,
        PgpAction::Import {
            dialog,
            passphrase: FormSecret::new(""),
        },
    );
    assert!(matches!(
        sent.commands.as_slice(),
        [UiCommand::PgpImport {
            passphrase: None,
            ..
        }]
    ));
}

#[test]
fn cancel_drops_the_held_key() {
    let (mut session, _) = carol_page();
    pick_and_read(&mut session, Ok(SecretText::new(SECRET_KEY)));
    let dialog = dialog_id(&session);

    act(&mut session, PgpAction::CancelDialog { dialog });

    assert!(pgp(&session).dialog.is_none());
    assert!(!session.state.pgp_keys.has_dialog(), "the key is gone");
    let late = try_act(
        &mut session,
        PgpAction::Import {
            dialog,
            passphrase: FormSecret::new(""),
        },
    );
    assert_eq!(late.unwrap_err(), IntentError::NoPassphraseDialog);
}

#[test]
fn leaving_the_page_closing_the_window_or_removing_the_account_drops_the_held_key() {
    let (mut session, carol) = carol_page();
    pick_and_read(&mut session, Ok(SecretText::new(SECRET_KEY)));
    let page = page_id(&session);
    session.apply(Intent::LeaveAccountPage { page });
    assert!(!session.state.pgp_keys.has_dialog(), "back drops it");

    open_page(&mut session, carol);
    pick_and_read(&mut session, Ok(SecretText::new(SECRET_KEY)));
    let window = prefs(&session).expect("the window").id;
    session.apply(Intent::ClosePreferences { id: window });
    assert!(prefs(&session).is_none(), "the window closed");
    assert!(!session.state.pgp_keys.has_dialog(), "closing drops it");

    open_page(&mut session, carol);
    pick_and_read(&mut session, Ok(SecretText::new(SECRET_KEY)));
    assert!(session.state.pgp_keys.has_dialog());
    session
        .state
        .apply_event(SyncEvent::AccountRemoved(carol), &base());
    assert!(!session.state.pgp_keys.has_dialog(), "removal drops it");
}

#[test]
fn a_key_file_over_one_mebibyte_is_refused_in_the_windows_toast() {
    let (mut session, _) = carol_page();
    let too_large = key_text(vec![b'a'; MAX_KEY_FILE_BYTES as usize + 1]);
    assert_eq!(too_large, Err(KeyFileRefusal::TooLarge));

    pick_and_read(&mut session, too_large);

    assert!(pgp(&session).dialog.is_none());
    assert_eq!(
        toast(&session).as_deref(),
        Some("This file is too large to be an OpenPGP key.")
    );
}

#[test]
fn only_the_last_picks_read_is_taken() {
    let (mut session, _) = carol_page();
    let first = act(&mut session, PgpAction::PickKeyFile);
    let Some(Effect::PickKeyFile { page, pick }) = first.effects.last().cloned() else {
        panic!("a file dialog");
    };
    act(&mut session, PgpAction::PickKeyFile);

    session
        .state
        .pgp_key_file_read(page, pick, Ok(SecretText::new(SECRET_KEY)));

    assert!(
        !session.state.pgp_keys.has_dialog(),
        "an earlier pick is dropped"
    );
}

#[test]
fn generate_and_import_are_refused_while_the_account_has_a_key() {
    let (mut session, _) = carol_page();
    give_carol_a_key(&mut session);

    act(&mut session, PgpAction::AskGenerate);
    let picked = act(&mut session, PgpAction::PickKeyFile);

    assert!(pgp(&session).dialog.is_none());
    assert!(picked.effects.is_empty(), "no file dialog");
}

#[test]
fn export_copies_the_public_key_with_gnomes_toast() {
    let (mut session, carol) = carol_page();
    let without_key = act(&mut session, PgpAction::Export);
    assert!(without_key.commands.is_empty());
    give_carol_a_key(&mut session);

    let sent = act(&mut session, PgpAction::Export);
    assert!(matches!(
        sent.commands.as_slice(),
        [UiCommand::PgpExportPublic { account }] if *account == carol
    ));
    let answers = session.answer();

    let copied: Vec<&str> = answers
        .iter()
        .flat_map(|out| &out.effects)
        .filter_map(|effect| match effect {
            Effect::CopyText { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(copied, [DEMO_PUBLIC_KEY_BLOCK]);
    assert_eq!(
        toast(&session).as_deref(),
        Some("Public key copied (a1ce 00a1 ce00 a1ce 00a1 ce00 a1ce 00a1 ce00 a1ce)")
    );
}

#[test]
fn sign_outgoing_works_only_with_a_key() {
    let (mut session, carol) = carol_page();
    let refused = act(&mut session, PgpAction::SetSignOutgoing { on: true });
    assert!(refused.commands.is_empty());
    give_carol_a_key(&mut session);

    let sent = act(&mut session, PgpAction::SetSignOutgoing { on: true });

    assert!(matches!(
        sent.commands.as_slice(),
        [UiCommand::PgpSetSignOutgoing { account, enabled: true }] if *account == carol
    ));
    assert!(pgp(&session).sign_outgoing, "the switch stays on at once");
    session.answer();
    assert!(pgp(&session).sign_outgoing);
}

#[test]
fn remove_asks_gnomes_question_first_and_cancel_keeps_the_key() {
    let (mut session, carol) = carol_page();
    give_carol_a_key(&mut session);

    act(&mut session, PgpAction::AskRemove);
    let question = pgp(&session).remove_question.expect("the question");
    assert_eq!(question.title, "Remove OpenPGP key?");
    assert_eq!(
        question.body,
        "The secret key will be deleted from this device. Sent mail is not affected."
    );
    assert_eq!(question.accept_label, "Remove");
    assert_eq!(question.cancel_label, "Cancel");
    assert!(question.is_destructive);

    let cancelled = act(
        &mut session,
        PgpAction::AnswerRemove {
            question: question.id,
            answer: RemoveAnswer::Cancel,
        },
    );
    assert!(cancelled.commands.is_empty());
    assert!(pgp(&session).remove_question.is_none() && pgp(&session).has_key);

    act(&mut session, PgpAction::AskRemove);
    let again = pgp(&session).remove_question.expect("asked again").id;
    let removed = act(
        &mut session,
        PgpAction::AnswerRemove {
            question: again,
            answer: RemoveAnswer::Remove,
        },
    );
    assert!(matches!(
        removed.commands.as_slice(),
        [UiCommand::PgpDeleteKey { account }] if *account == carol
    ));
    session.answer();
    assert!(!pgp(&session).has_key && pgp(&session).can_generate);
}

#[test]
fn an_engine_error_after_a_key_command_shows_in_the_preferences_window() {
    let (mut session, carol) = carol_page();
    let background = SyncEvent::Error {
        account: Some(carol),
        message: "store: a background failure".into(),
    };
    session.state.apply_event(background, &base());
    assert_eq!(toast(&session), None, "no key command waited for it");

    act(&mut session, PgpAction::AskGenerate);
    let dialog = dialog_id(&session);
    act(&mut session, generate(dialog, PASSPHRASE, PASSPHRASE));
    session.unsent.clear();
    let refusal = SyncEvent::Error {
        account: Some(carol),
        message: "pgp: key generation failed".into(),
    };
    session.state.apply_event(refusal, &base());

    assert_eq!(
        toast(&session).as_deref(),
        Some("carol@yahoo.com: pgp: key generation failed")
    );
}

#[test]
fn use_key_sends_the_offered_key_once() {
    let mut session = Session::inbox();
    let message = session.row(0);
    let account = session.state.list.find(message).unwrap().account_id;
    session.state.apply_event(
        SyncEvent::PgpAutocryptOffer {
            message_id: message,
            email: "peer@example.com".into(),
            fingerprint: "b0b0".into(),
            armored: DEMO_PUBLIC_KEY_BLOCK.into(),
        },
        &base(),
    );
    let use_key = || Intent::Message {
        id: message,
        action: MessageAction::AcceptAutocrypt,
    };

    let first = session.apply(use_key());
    let second = session.apply(use_key());

    assert!(matches!(
        first.commands.as_slice(),
        [UiCommand::PgpAcceptPeer { account: to, email, armored }]
            if *to == account && email == "peer@example.com" && armored == DEMO_PUBLIC_KEY_BLOCK
    ));
    assert!(second.commands.is_empty(), "the offer went with the first");
}

#[test]
fn use_key_keeps_another_accounts_offer_of_the_same_address() {
    let fixture = MockFixture::standard(base());
    let mut session = Session::new(fixture, ViewKey::Everything);
    let first = session.row(0);
    let first_account = session.state.list.find(first).unwrap().account_id;
    let other = session
        .ids()
        .into_iter()
        .find(|id| session.state.list.find(*id).unwrap().account_id != first_account)
        .expect("a message of another account");
    for message in [first, other] {
        session.state.apply_event(
            SyncEvent::PgpAutocryptOffer {
                message_id: message,
                email: "peer@example.com".into(),
                fingerprint: "b0b0".into(),
                armored: DEMO_PUBLIC_KEY_BLOCK.into(),
            },
            &base(),
        );
    }

    session.apply(Intent::Message {
        id: first,
        action: MessageAction::AcceptAutocrypt,
    });

    assert_eq!(
        super::super::pgp_keys::offer_email(&session.state, other),
        Some("peer@example.com"),
        "the other account has not taken the key"
    );
    assert_eq!(
        super::super::pgp_keys::offer_email(&session.state, first),
        None
    );
}
