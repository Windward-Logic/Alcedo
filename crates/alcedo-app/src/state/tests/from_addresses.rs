//! The account page's From addresses, envelope policy, catch-all domains and
//! signature, through the mock engine; and the composer as they change.

use alcedo_core::{
    AccountSignature, ComposeFormat, ComposeInline, IdentityId, SyncEvent, UiCommand,
};

use super::session::Session;
use super::*;
use crate::attachment_reader::ReadFile;
use crate::contract::{
    AccountPasswords, AccountSettingsChange, AccountSettingsDto, ComposerChange, ComposerDto,
    FromAddressChange, MenuTarget, PreferencesDto, SignatureDialogDto,
};
use crate::mock::mock_compose_events;

/// The demo, with what the engine tells a window at start-up about writing
/// mail (Alice's signature and From addresses).
fn session() -> Session {
    let mut session = Session::inbox();
    for event in mock_compose_events(&session.state.accounts) {
        session.state.apply_event(event, &base());
    }
    session
}

fn account_named(session: &Session, email: &str) -> AccountId {
    session
        .state
        .accounts
        .iter()
        .find(|account| account.email == email)
        .expect("a demo account")
        .id
}

fn alice(session: &Session) -> AccountId {
    account_named(session, "alice@gmail.com")
}

fn carol(session: &Session) -> AccountId {
    account_named(session, "carol@yahoo.com")
}

fn prefs(session: &Session) -> Option<PreferencesDto> {
    session
        .state
        .snapshot(0, &base())
        .preferences
        .map(|dto| *dto)
}

fn page(session: &Session) -> AccountSettingsDto {
    prefs(session)
        .and_then(|prefs| prefs.page)
        .expect("an account page")
}

fn toast(session: &Session) -> Option<String> {
    prefs(session).and_then(|prefs| prefs.toast).map(|t| t.text)
}

fn signature_dialog(session: &Session) -> SignatureDialogDto {
    page(session)
        .signature_dialog
        .expect("the signature dialog")
}

fn composer(session: &Session) -> ComposerDto {
    session
        .state
        .snapshot(0, &base())
        .composer
        .expect("a composer")
}

/// The page of `account`, opened from the folder pane, without the engine's
/// answer to its policy question yet.
fn open_page(session: &mut Session, account: AccountId) -> Outcome {
    session.apply(Intent::OpenFolderMenu {
        target: MenuTarget::Account { account },
    });
    session.apply(Intent::RunAction {
        id: crate::folder_menu::FOLDER_ACCOUNT_SETTINGS.into(),
    })
}

fn add_address(session: &mut Session, name: &str, email: &str) -> Outcome {
    let id = page(session).id;
    session.apply(Intent::OpenIdentityDialog {
        page: id,
        identity: None,
    });
    let dialog = page(session).identity_dialog.expect("the dialog").id;
    session.apply(Intent::SaveIdentity {
        page: id,
        dialog,
        name: name.into(),
        email: email.into(),
    })
}

fn emails(session: &Session) -> Vec<String> {
    page(session)
        .from_addresses
        .into_iter()
        .map(|address| address.email)
        .collect()
}

fn save(session: &mut Session) -> Outcome {
    let id = page(session).id;
    session.apply(Intent::SaveAccountSettings {
        page: id,
        passwords: AccountPasswords::default(),
    })
}

fn edit_rows(session: &mut Session, change: FromAddressChange) {
    let id = page(session).id;
    session.apply(Intent::EditFromAddresses { page: id, change });
}

fn open_signature(session: &mut Session) -> Outcome {
    let id = page(session).id;
    session.apply(Intent::OpenSignatureDialog { page: id })
}

fn save_signature(session: &mut Session, html: &str) -> Outcome {
    let dialog = signature_dialog(session).id;
    session.apply(Intent::SaveSignature {
        dialog,
        html: html.into(),
    })
}

fn compose_in_inbox_of(session: &mut Session, account: AccountId) -> ComposerDto {
    let inbox = session
        .state
        .account_folders(account)
        .iter()
        .find(|folder| folder.special == alcedo_core::SpecialUse::Inbox)
        .expect("an inbox")
        .id;
    session.apply(Intent::SelectView {
        view: ViewKey::Folder { id: inbox },
    });
    session.apply(Intent::ComposeNew { to: None });
    composer(session)
}

fn upserted_signature(out: &Outcome) -> AccountSignature {
    out.commands
        .iter()
        .find_map(|command| match command {
            UiCommand::UpsertSignature(signature) => Some(signature.clone()),
            _ => None,
        })
        .expect("the signature went to the engine")
}

// From addresses

#[test]
fn the_page_lists_the_accounts_from_addresses_and_asks_for_its_policy() {
    let mut session = session();
    let account = alice(&session);
    let out = open_page(&mut session, account);
    assert!(
        out.commands
            .iter()
            .any(|command| matches!(command, UiCommand::RefreshSmtpEnvelopePolicy { account: a } if *a == account))
    );
    let shown = page(&session);
    assert_eq!(
        emails(&session),
        ["alice.work@gmail.com", "bookclub@gmail.com"]
    );
    assert_eq!(shown.from_addresses[0].name, "Alice at Work");
    assert_eq!(
        shown.from_addresses[0].label,
        "From address alice.work@gmail.com"
    );
    assert!(shown.labels.from_addresses_detail.contains("Gmail"));
    assert_eq!(
        shown.signature, "Alice",
        "the row names the signature at once"
    );
}

#[test]
fn an_address_added_on_the_page_reaches_the_open_composer_and_a_new_one() {
    let mut session = session();
    let account = alice(&session);
    session.apply(Intent::ComposeNew { to: None });
    assert_eq!(composer(&session).from_choices.len(), 3);
    open_page(&mut session, account);
    session.answer();

    let out = add_address(&mut session, " Alice Home ", " alice.home@gmail.com ");
    let sent: Vec<_> = out
        .commands
        .iter()
        .filter_map(|command| match command {
            UiCommand::UpsertIdentity(identity) => Some(identity.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].email, "alice.home@gmail.com");
    assert_eq!(sent[0].display_name, "Alice Home");
    assert!(
        page(&session).identity_dialog.is_none(),
        "GNOME's dialog goes at once"
    );
    session.answer();

    assert_eq!(emails(&session).len(), 3);
    let wanted = "Alice Home <alice.home@gmail.com>".to_string();
    assert!(
        composer(&session).from_choices.contains(&wanted),
        "the open message's From list follows"
    );
    let id = composer(&session).id;
    session.apply(Intent::Discard { id });
    session.apply(Intent::ComposeNew { to: None });
    assert!(composer(&session).from_choices.contains(&wanted));
}

#[test]
fn the_dialog_refuses_in_gnomes_words_and_stays_open() {
    let mut session = session();
    let account = carol(&session);
    open_page(&mut session, account);
    session.answer();

    for (typed, words) in [
        ("  ", "Email is required"),
        ("carol.work", "Email must contain @"),
        (
            "Carol@Yahoo.com",
            "This address is already the account address",
        ),
        ("carol@", "Email is invalid"),
    ] {
        let out = add_address(&mut session, "", typed);
        assert!(out.commands.is_empty(), "{typed}: nothing sent");
        assert_eq!(toast(&session).as_deref(), Some(words));
        assert!(
            page(&session).identity_dialog.is_some(),
            "{typed}: it stays"
        );
        let id = page(&session).id;
        session.apply(Intent::CloseIdentityDialog { page: id });
        assert!(page(&session).identity_dialog.is_none());
    }
}

#[test]
fn an_address_the_account_has_is_refused_by_the_engine_in_the_window() {
    let mut session = session();
    let account = alice(&session);
    open_page(&mut session, account);
    session.answer();
    let before = toast(&session);

    add_address(&mut session, "", "ALICE.WORK@gmail.com");
    session.answer();

    let said = toast(&session);
    assert_ne!(said, before, "the window says why");
    assert!(said.is_some());
    assert_eq!(emails(&session).len(), 2, "nothing added");
}

#[test]
fn an_address_is_changed_where_it_is() {
    let mut session = session();
    let account = alice(&session);
    open_page(&mut session, account);
    session.answer();
    let first = page(&session).from_addresses[0].clone();

    let id = page(&session).id;
    session.apply(Intent::OpenIdentityDialog {
        page: id,
        identity: Some(first.identity),
    });
    let dialog = page(&session).identity_dialog.expect("the dialog");
    assert!(dialog.is_edit);
    assert_eq!(dialog.labels.accept, "Save");
    assert_eq!(
        (dialog.name.as_str(), dialog.email.as_str()),
        ("Alice at Work", "alice.work@gmail.com")
    );
    session.apply(Intent::SaveIdentity {
        page: id,
        dialog: dialog.id,
        name: "Alice (Office)".into(),
        email: "alice.work@gmail.com".into(),
    });
    session.answer();

    let shown = page(&session).from_addresses;
    assert_eq!(shown.len(), 2);
    assert_eq!(shown[0].identity, first.identity);
    assert_eq!(shown[0].name, "Alice (Office)");
}

#[test]
fn an_address_the_account_does_not_have_cannot_be_opened_or_deleted() {
    let mut session = session();
    let account = alice(&session);
    open_page(&mut session, account);
    let id = page(&session).id;
    let stranger = IdentityId(uuid::Uuid::from_u128(404));
    let opened = session.state.apply_intent(
        Intent::OpenIdentityDialog {
            page: id,
            identity: Some(stranger),
        },
        &base(),
    );
    assert!(matches!(opened, Err(IntentError::UnknownIdentity)));
    let deleted = session.state.apply_intent(
        Intent::DeleteIdentity {
            page: id,
            identity: stranger,
        },
        &base(),
    );
    assert!(matches!(deleted, Err(IntentError::UnknownIdentity)));
}

#[test]
fn delete_asks_nothing_and_a_message_from_that_address_keeps_its_text() {
    let mut session = session();
    let account = alice(&session);
    session.apply(Intent::ComposeNew { to: None });
    let chosen = composer(&session).from_choices[2].clone();
    let id = composer(&session).id;
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::From {
            value: chosen.clone(),
        },
    });
    open_page(&mut session, account);
    session.answer();
    let club = page(&session).from_addresses[1].identity;

    let page_id = page(&session).id;
    let out = session.apply(Intent::DeleteIdentity {
        page: page_id,
        identity: club,
    });
    assert!(
        out.commands
            .iter()
            .any(|command| matches!(command, UiCommand::DeleteIdentity { id } if *id == club))
    );
    assert!(session.question().is_none(), "GNOME asks nothing");
    session.answer();

    assert_eq!(emails(&session), ["alice.work@gmail.com"]);
    let open = composer(&session);
    assert!(!open.from_choices.contains(&chosen));
    // As in GNOME, the From field keeps what it holds; it is sent through the
    // account as a typed address.
    assert_eq!(open.from, chosen);
}

// The switch and the catch-all row

#[test]
fn the_switch_shows_the_engines_policy_and_counts_only_once_it_came() {
    let mut session = session();
    let account = carol(&session);
    open_page(&mut session, account);
    edit_rows(
        &mut session,
        FromAddressChange::SameDomainSender { on: true },
    );
    assert!(!page(&session).can_save, "the policy is not known yet");

    session.answer();
    let shown = page(&session);
    assert!(
        shown.same_domain_sender,
        "a password account starts with it on"
    );
    assert!(!shown.can_save);
    edit_rows(
        &mut session,
        FromAddressChange::SameDomainSender { on: false },
    );
    assert!(page(&session).can_save);
}

#[test]
fn save_sends_the_policy_and_domains_before_the_account() {
    let mut session = session();
    let account = carol(&session);
    open_page(&mut session, account);
    session.answer();
    edit_rows(
        &mut session,
        FromAddressChange::SameDomainSender { on: false },
    );
    edit_rows(
        &mut session,
        FromAddressChange::CatchAllDomains {
            value: "Example.org, @mail.example.net".into(),
        },
    );

    let out = save(&mut session);

    let order: Vec<&str> = out
        .commands
        .iter()
        .map(|command| match command {
            UiCommand::SetSmtpEnvelopePolicy { .. } => "policy",
            UiCommand::SetCatchAllDomains { .. } => "domains",
            UiCommand::UpdateAccount { .. } => "account",
            _ => "other",
        })
        .collect();
    assert_eq!(order, ["policy", "domains", "account"]);
    session.answer();

    let shown = page(&session);
    assert_eq!(toast(&session).as_deref(), Some("Account saved"));
    assert_eq!(shown.catch_all, "example.org, mail.example.net");
    assert!(!shown.same_domain_sender);
    assert!(!shown.can_save, "nothing left to save");

    // The page opened again shows what was saved.
    let id = page(&session).id;
    session.apply(Intent::LeaveAccountPage { page: id });
    open_page(&mut session, account);
    session.answer();
    let again = page(&session);
    assert!(!again.same_domain_sender);
    assert_eq!(again.catch_all, "example.org, mail.example.net");
}

#[test]
fn a_changed_switch_asks_before_leaving() {
    let mut session = session();
    let account = carol(&session);
    open_page(&mut session, account);
    session.answer();
    edit_rows(
        &mut session,
        FromAddressChange::SameDomainSender { on: false },
    );
    let id = page(&session).id;
    session.apply(Intent::LeaveAccountPage { page: id });
    assert!(prefs(&session).and_then(|p| p.question).is_some());
}

#[test]
fn a_refused_account_update_sends_nothing_of_the_group() {
    let mut session = session();
    let account = carol(&session);
    open_page(&mut session, account);
    session.answer();
    edit_rows(
        &mut session,
        FromAddressChange::CatchAllDomains {
            value: "example.org".into(),
        },
    );
    let id = page(&session).id;
    session.apply(Intent::EditAccountSettings {
        page: id,
        change: AccountSettingsChange::Email {
            value: String::new(),
        },
    });
    let out = save(&mut session);
    assert!(
        out.commands.is_empty(),
        "GNOME checks first: {:?}",
        out.commands
    );
    assert!(page(&session).can_save, "the domains are still to save");
}

// The signature

#[test]
fn a_signature_saved_on_the_page_is_the_one_a_new_message_gets() {
    let mut session = session();
    let account = carol(&session);
    open_page(&mut session, account);
    session.answer();
    assert_eq!(page(&session).signature, "None");

    open_signature(&mut session);
    let dialog = signature_dialog(&session);
    assert_eq!(dialog.html, "");
    assert_eq!(dialog.preview, "Hi,");
    session.apply(Intent::TypeSignature {
        dialog: dialog.id,
        html: "<p>carol at home</p>".into(),
    });
    assert_eq!(
        signature_dialog(&session).preview,
        "Hi,\n-- \ncarol at home"
    );

    let out = save_signature(&mut session, "<p>carol at home</p><p>yahoo</p>");
    let sent = upserted_signature(&out);
    assert_eq!(sent.account_id, account);
    assert_eq!(sent.format, ComposeFormat::Html);
    assert!(page(&session).signature_dialog.is_none(), "it goes at once");
    session.answer();
    assert_eq!(page(&session).signature, "carol at home");

    let id = page(&session).id;
    session.apply(Intent::LeaveAccountPage { page: id });
    let window = prefs(&session).expect("the window").id;
    session.apply(Intent::ClosePreferences { id: window });
    let message = compose_in_inbox_of(&mut session, account);
    assert_eq!(message.account, account);
    assert!(message.body.contains("carol at home"), "{}", message.body);
    assert!(message.body.contains("yahoo"), "{}", message.body);
}

#[test]
fn html_from_the_page_is_cleaned_before_it_is_kept_or_shown() {
    let mut session = session();
    let account = carol(&session);
    open_page(&mut session, account);
    open_signature(&mut session);
    let id = signature_dialog(&session).id;
    let hostile = r#"<p onmouseover="steal()">carol</p><script>alert(1)</script><img src="https://tracker.example/p.gif"><iframe src="https://evil.example"></iframe>"#;

    session.apply(Intent::LeaveSignatureSource {
        dialog: id,
        html: hostile.into(),
    });
    let shown = signature_dialog(&session);
    assert_eq!(shown.revision, 1, "the editor loads the cleaned HTML");
    let out = save_signature(&mut session, hostile);
    let kept = upserted_signature(&out).body;

    for html in [&shown.html, &kept] {
        assert!(html.contains("carol"), "{html}");
        for bad in [
            "onmouseover",
            "script",
            "tracker.example",
            "iframe",
            "evil.example",
        ] {
            assert!(!html.contains(bad), "{bad} in {html}");
        }
    }
}

#[test]
fn a_signature_core_refuses_stays_open_with_the_reason() {
    let mut session = session();
    let account = carol(&session);
    open_page(&mut session, account);
    open_signature(&mut session);
    let long = format!("<p>{}</p>", "x".repeat(40_000));
    let out = save_signature(&mut session, &long);
    assert!(out.commands.is_empty());
    let dialog = signature_dialog(&session);
    assert_eq!(
        dialog.toast.map(|t| t.text).as_deref(),
        Some("Signature body is too long")
    );
}

#[test]
fn an_open_message_keeps_its_signature_until_the_switch_is_used() {
    let mut session = session();
    let account = alice(&session);
    session.apply(Intent::ComposeNew { to: None });
    let before = composer(&session).body;
    assert!(before.contains("Sent from Alcedo"), "{before}");
    open_page(&mut session, account);
    session.answer();
    open_signature(&mut session);
    save_signature(&mut session, "<p>alice, new</p>");
    session.answer();
    assert_eq!(page(&session).signature, "alice, new");

    // GNOME leaves open messages as they are.
    assert_eq!(composer(&session).body, before);
    let id = composer(&session).id;
    session.apply(Intent::ComposerSignature { id, include: false });
    session.apply(Intent::ComposerSignature { id, include: true });
    let after = composer(&session).body;
    assert!(after.contains("alice, new"), "{after}");
    assert!(!after.contains("Sent from Alcedo"), "{after}");
}

#[test]
fn a_signature_picture_survives_opening_and_saving() {
    let mut session = session();
    let account = carol(&session);
    let logo = ComposeInline {
        content_id: "logo@alcedo.mail".into(),
        filename: "logo.png".into(),
        mime: "image/png".into(),
        bytes: b"\x89PNG\r\n\x1a\nlogo".to_vec(),
    };
    session.state.apply_event(
        SyncEvent::SignaturesUpdated {
            account,
            signature: Some(AccountSignature {
                account_id: account,
                format: ComposeFormat::Html,
                body: r#"<p>carol</p><img src="cid:logo@alcedo.mail">"#.into(),
                inlines: vec![logo.clone()],
            }),
        },
        &base(),
    );
    open_page(&mut session, account);

    let out = open_signature(&mut session);
    let stored = out
        .effects
        .iter()
        .any(|effect| matches!(effect, Effect::StoreInlineImages { images } if images.len() == 1));
    assert!(stored, "the editor can show the picture");
    let html = signature_dialog(&session).html;
    assert!(html.contains("alcedo-cid://"), "{html}");

    // The editor gives back what it was given.
    let saved = upserted_signature(&save_signature(&mut session, &html));
    assert_eq!(saved.inlines, vec![logo]);
    assert!(
        saved.body.contains("cid:logo@alcedo.mail"),
        "{}",
        saved.body
    );
}

#[test]
fn insert_image_reads_one_picture_and_puts_it_at_the_caret() {
    let mut session = session();
    let account = carol(&session);
    session.apply(Intent::ComposeNew { to: None });
    let message = composer(&session).id;
    open_page(&mut session, account);
    open_signature(&mut session);
    let dialog = signature_dialog(&session);
    assert_ne!(dialog.id, message, "its editor page is no message's");
    assert!(!dialog.editor_url.ends_with(&format!("/compose/{message}")));

    let out = session.apply(Intent::InsertSignatureImage { dialog: dialog.id });
    assert!(out.effects.iter().any(
        |effect| matches!(effect, Effect::PickFiles { composer, images_only: true, .. } if *composer == dialog.id)
    ));
    let picked = session.state.files_picked(
        dialog.id,
        vec!["/tmp/a.png".into(), "/tmp/b.png".into()],
        true,
    );
    let read: Vec<_> = picked
        .effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::ReadFiles {
                composer, paths, ..
            } if *composer == dialog.id => Some(paths.len()),
            _ => None,
        })
        .collect();
    assert_eq!(read, [1], "GNOME takes one picture");

    let out = session.state.files_read(
        dialog.id,
        true,
        vec![Ok(ReadFile {
            name: "logo.png".into(),
            bytes: b"\x89PNG\r\n\x1a\nlogo".to_vec(),
        })],
    );
    assert!(
        out.effects
            .iter()
            .any(|effect| matches!(effect, Effect::StoreInlineImages { .. }))
    );
    session
        .state
        .apply_intent(Intent::RefreshClock, &base())
        .unwrap();
    let shown = signature_dialog(&session);
    assert_eq!(shown.inline_request, 1);
    assert_eq!(shown.inline_images.len(), 1);
    assert!(
        composer(&session).attachments.is_empty(),
        "the message got nothing"
    );
}

#[test]
fn a_file_that_is_not_a_picture_is_refused_in_the_dialog() {
    let mut session = session();
    let account = carol(&session);
    open_page(&mut session, account);
    open_signature(&mut session);
    let id = signature_dialog(&session).id;
    session.state.files_read(
        id,
        true,
        vec![Ok(ReadFile {
            name: "notes.txt".into(),
            bytes: b"hello".to_vec(),
        })],
    );
    session
        .state
        .apply_intent(Intent::RefreshClock, &base())
        .unwrap();
    let dialog = signature_dialog(&session);
    assert_eq!(
        dialog.toast.map(|t| t.text).as_deref(),
        Some("Could not read file")
    );
    assert_eq!(dialog.inline_request, 0);
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n pixels";

/// The signature dialog of Carol's page, open.
fn open_carols_dialog(session: &mut Session) -> SignatureDialogDto {
    let account = carol(session);
    open_page(session, account);
    open_signature(session);
    signature_dialog(session)
}

fn dialog_patch(out: &Outcome) -> Option<SignatureDialogDto> {
    out.patches.iter().find_map(|kind| match kind {
        PatchKind::Preferences {
            preferences: Some(preferences),
        } => preferences.page.as_ref()?.signature_dialog.clone(),
        _ => None,
    })
}

#[test]
fn a_picture_pasted_into_the_signature_dialog_goes_in_at_the_caret() {
    let mut session = session();
    let dialog = open_carols_dialog(&mut session).id;

    let out = session.state.paste_image(dialog, PNG.to_vec()).unwrap();

    let stored = out
        .effects
        .iter()
        .any(|effect| matches!(effect, Effect::StoreInlineImages { images } if images.len() == 1 && images[0].bytes == PNG));
    assert!(stored, "the editor can show the picture");
    let shown = dialog_patch(&out).expect("the dialog is sent again at once");
    assert_eq!(shown.inline_request, 1);
    assert_eq!(shown.inline_images.len(), 1);
    assert_eq!(shown.inline_images[0].name, "image.png");
    assert!(shown.toast.is_none());
}

#[test]
fn a_pasted_signature_picture_is_kept_when_the_signature_is_saved() {
    let mut session = session();
    let dialog = open_carols_dialog(&mut session).id;
    session.state.paste_image(dialog, PNG.to_vec()).unwrap();
    let shown = signature_dialog(&session).inline_images[0].clone();

    let html = format!(r#"<p>carol</p><img src="cid:{}">"#, shown.content_id);
    let saved = upserted_signature(&save_signature(&mut session, &html));
    assert_eq!(saved.inlines.len(), 1);
    assert_eq!(saved.inlines[0].bytes, PNG);
}

#[test]
fn a_signature_picture_over_the_limit_is_refused_with_the_size_in_the_dialogs_toast() {
    let mut session = session();
    let dialog = open_carols_dialog(&mut session).id;
    let mut huge = PNG.to_vec();
    huge.resize(crate::compose_parts::MAX_PASTED_IMAGE_BYTES + 1, 0);

    let out = session.state.paste_image(dialog, huge).unwrap();

    assert!(
        !out.effects
            .iter()
            .any(|effect| matches!(effect, Effect::StoreInlineImages { .. }))
    );
    let shown = dialog_patch(&out).expect("the toast is sent at once");
    let text = shown.toast.expect("a toast").text;
    assert!(
        text.contains("too large to paste") && text.contains("10"),
        "{text}"
    );
    assert_eq!(shown.inline_request, 0);
    assert!(shown.inline_images.is_empty());
}

#[test]
fn the_page_can_report_a_signature_picture_it_did_not_send_because_it_was_too_big() {
    let mut session = session();
    let dialog = open_carols_dialog(&mut session).id;
    session.apply(Intent::PastedImageTooLarge { id: dialog });
    let toast = signature_dialog(&session).toast.expect("a toast").text;
    assert!(toast.contains("too large to paste"), "{toast}");
}

#[test]
fn pasted_bytes_that_are_not_a_picture_are_refused_in_the_signature_dialog() {
    let mut session = session();
    let dialog = open_carols_dialog(&mut session).id;
    session
        .state
        .paste_image(dialog, b"<svg onload=alert(1)>".to_vec())
        .unwrap();
    let shown = signature_dialog(&session);
    assert_eq!(
        shown.toast.map(|t| t.text).as_deref(),
        Some("Could not paste that image")
    );
    assert!(shown.inline_images.is_empty());
}

#[test]
fn a_paste_for_a_closed_signature_dialog_is_refused() {
    let mut session = session();
    let dialog = open_carols_dialog(&mut session).id;
    session.apply(Intent::CloseSignatureDialog { dialog });
    assert!(session.state.paste_image(dialog, PNG.to_vec()).is_err());
}

#[test]
fn a_signature_takes_ten_pasted_pictures_and_says_so_for_the_eleventh() {
    let mut session = session();
    let dialog = open_carols_dialog(&mut session).id;
    // Each picture differs, so each is its own; the page puts each in the
    // editor, which is what counts them.
    let mut html = String::from("<p>carol</p>");
    for n in 0..10u8 {
        let mut picture = PNG.to_vec();
        picture.push(n);
        session.state.paste_image(dialog, picture).unwrap();
        let shown = signature_dialog(&session).inline_images[0].clone();
        html.push_str(&format!(r#"<img src="cid:{}">"#, shown.content_id));
        session.apply(Intent::TypeSignature {
            dialog,
            html: html.clone(),
        });
    }
    let mut eleventh = PNG.to_vec();
    eleventh.push(99);
    session.state.paste_image(dialog, eleventh).unwrap();
    let shown = signature_dialog(&session);
    assert_eq!(
        shown.toast.map(|t| t.text).as_deref(),
        Some("Too many inline images (max 10)")
    );
}

#[test]
fn cancel_sends_nothing_and_leaving_the_page_closes_the_dialogs() {
    let mut session = session();
    let account = carol(&session);
    open_page(&mut session, account);
    open_signature(&mut session);
    let dialog = signature_dialog(&session).id;
    let out = session.apply(Intent::CloseSignatureDialog { dialog });
    assert!(out.commands.is_empty());
    assert!(page(&session).signature_dialog.is_none());

    open_signature(&mut session);
    let id = page(&session).id;
    session.apply(Intent::OpenIdentityDialog {
        page: id,
        identity: None,
    });
    session.apply(Intent::LeaveAccountPage { page: id });
    assert!(prefs(&session).expect("the window").page.is_none());
    let stale = signature_dialog_id_after_leaving(&mut session, dialog);
    assert!(matches!(stale, Err(IntentError::NoSignatureDialog)));
}

fn signature_dialog_id_after_leaving(
    session: &mut Session,
    dialog: u32,
) -> Result<Outcome, IntentError> {
    session.state.apply_intent(
        Intent::TypeSignature {
            dialog,
            html: "<p>late</p>".into(),
        },
        &base(),
    )
}

// Engine answers that cross

#[test]
fn the_policy_answer_does_not_take_back_typed_rows() {
    let mut session = session();
    let account = carol(&session);
    open_page(&mut session, account);
    let before = page(&session).revision;
    session.state.apply_event(
        SyncEvent::SmtpEnvelopePolicy {
            account,
            policy: alcedo_core::SmtpEnvelopePolicy::Mailbox,
        },
        &base(),
    );
    let after = page(&session);
    assert!(!after.same_domain_sender, "the switch follows the engine");
    assert_eq!(after.revision, before, "typed rows are left alone");

    // Domains the row already shows take nothing back either.
    session.state.apply_event(
        SyncEvent::CatchAllDomainsUpdated {
            account,
            domains: Vec::new(),
        },
        &base(),
    );
    assert_eq!(page(&session).revision, before);
}

#[test]
fn a_refusal_belongs_to_what_its_text_answers() {
    let mut session = session();
    let account = carol(&session);
    open_page(&mut session, account);
    session.answer();
    edit_rows(
        &mut session,
        FromAddressChange::SameDomainSender { on: false },
    );
    save(&mut session);
    add_address(&mut session, "", "carol.work@yahoo.com");
    let refusal = |message: &str| SyncEvent::Error {
        account: Some(account),
        message: message.into(),
    };

    // A From-address refusal (the store's) is the dialog's, said in the
    // window; the Save still waits.
    session
        .state
        .apply_event(refusal("store: identity email already exists"), &base());
    assert_eq!(
        toast(&session).as_deref(),
        Some("carol@yahoo.com: store: identity email already exists")
    );
    // The account update's refusal is the Save's.
    session
        .state
        .apply_event(refusal("Another account already uses this email"), &base());
    assert_eq!(
        toast(&session).as_deref(),
        Some("carol@yahoo.com: Another account already uses this email")
    );

    // Nothing waits any more: a later store error is not the page's.
    session
        .state
        .apply_event(refusal("store: sync broke"), &base());
    assert_ne!(
        toast(&session).as_deref(),
        Some("carol@yahoo.com: store: sync broke")
    );
}

#[test]
fn a_delete_the_engine_does_not_answer_blocks_nothing() {
    // The engine only logs a delete of an address it cannot find
    // (`alcedo-sync/src/runtime.rs:735`); a later refusal of a Save is the
    // Save's, and the Save's "leave" ends with it.
    let mut session = session();
    let account = alice(&session);
    open_page(&mut session, account);
    session.answer();
    let club = page(&session).from_addresses[1].identity;
    let id = page(&session).id;
    session.apply(Intent::DeleteIdentity {
        page: id,
        identity: club,
    });
    session.unsent.clear(); // never answered

    // Save and leave, with an address another account has: refused.
    session.apply(Intent::EditAccountSettings {
        page: id,
        change: AccountSettingsChange::Email {
            value: "carol@yahoo.com".into(),
        },
    });
    session.apply(Intent::LeaveAccountPage { page: id });
    session.apply(Intent::AnswerLeaveAccountPage {
        page: id,
        answer: crate::contract::LeaveAnswer::Save,
        passwords: AccountPasswords::default(),
    });
    session.answer();
    assert_eq!(
        toast(&session).as_deref(),
        Some("alice@gmail.com: Another account already uses this email")
    );

    // A later save of the account (from elsewhere) does not take the page
    // away: the refused Save's leave is over.
    let saved = session
        .state
        .accounts
        .iter()
        .find(|known| known.id == account)
        .cloned()
        .unwrap();
    session
        .state
        .apply_event(SyncEvent::AccountUpdated(saved), &base());
    assert!(
        prefs(&session).and_then(|prefs| prefs.page).is_some(),
        "the page stays"
    );
}
