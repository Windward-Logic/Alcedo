//! The composer: opening it, what stays in it, when the reader takes its
//! place, and discarding it.

use alcedo_core::ComposeFormat;

use super::session::{Session, select_rows};
use super::*;
use crate::compose_rules::encode_format_overrides;
use crate::contract::{
    BodyFormat, ComposerChange, ComposerDto, RecipientField, RecipientFieldDto,
    RecipientSuggestionKind, Target,
};
use crate::mock::mock_identities;

const ADA: usize = 0;
const BEA: usize = 1;

fn composer(session: &Session) -> Option<ComposerDto> {
    session.state.snapshot(0, &base()).composer
}

fn open(session: &Session) -> ComposerDto {
    composer(session).expect("a composer")
}

fn compose(session: &mut Session) -> ComposerDto {
    session.apply(Intent::ComposeNew { to: None });
    open(session)
}

fn edit(session: &mut Session, change: ComposerChange) {
    let id = open(session).id;
    session.apply(Intent::ComposerEdit { id, change });
}

fn subject(session: &mut Session, value: &str) {
    edit(
        session,
        ComposerChange::Subject {
            value: value.into(),
        },
    );
}

fn body(session: &mut Session, text: &str, format: BodyFormat) {
    let id = open(session).id;
    session.apply(Intent::ComposerBody {
        id,
        body: text.into(),
        format,
    });
}

/// The text of each chip in a field of the open composer.
fn chips(session: &Session, field: RecipientField) -> Vec<String> {
    let composer = open(session);
    let field = match field {
        RecipientField::To => composer.to,
        RecipientField::Cc => composer.cc,
        RecipientField::Bcc => composer.bcc,
    };
    field.chips.into_iter().map(|chip| chip.text).collect()
}

fn recipients(session: &mut Session, make: impl FnOnce(u32) -> Intent) {
    let id = open(session).id;
    session.apply(make(id));
}

fn add_text(session: &mut Session, field: RecipientField, text: &str) {
    recipients(session, |id| Intent::RecipientAdd {
        id,
        field,
        text: text.into(),
    });
}

fn with_the_demo_address_book(session: &mut Session) {
    let (contacts, groups) = crate::mock::mock_contacts(base().to_utc());
    session
        .state
        .apply_event(SyncEvent::ContactsChanged { contacts, groups }, &base());
}

fn discard(session: &mut Session) {
    let id = open(session).id;
    session.apply(Intent::Discard { id });
}

fn account(session: &Session, index: usize) -> AccountId {
    session.state.accounts[index].id
}

fn email(session: &Session, index: usize) -> String {
    session.state.accounts[index].email.clone()
}

fn inbox_view(session: &Session, index: usize) -> ViewKey {
    let folders = &session.state.folders[&account(session, index)];
    let inbox = folders
        .iter()
        .find(|folder| folder.special == SpecialUse::Inbox)
        .expect("an inbox");
    ViewKey::Folder { id: inbox.id }
}

fn go(session: &mut Session, view: ViewKey) {
    session.apply(Intent::SelectView { view });
    session.answer();
}

fn is_unread(session: &Session, id: MessageId) -> bool {
    !session.state.list.find(id).expect("listed").seen
}

fn has_composer_patch(out: &Outcome) -> bool {
    out.patches
        .iter()
        .any(|patch| matches!(patch, PatchKind::Composer { .. }))
}

#[test]
fn compose_opens_a_new_message_from_the_folders_account() {
    let mut session = Session::inbox();
    let view = inbox_view(&session, BEA);
    go(&mut session, view);

    let out = session.apply(Intent::RunAction {
        id: "app.compose".into(),
    });

    let opened = open(&session);
    assert!(has_composer_patch(&out));
    assert!(opened.is_shown);
    assert_eq!(opened.account, account(&session, BEA));
    assert_eq!(opened.from, email(&session, BEA));
    assert_eq!(opened.from_choices, [email(&session, BEA)]);
    assert_eq!(opened.accounts.len(), session.state.accounts.len());
    assert_eq!(opened.to, RecipientFieldDto::default());
    assert_eq!(opened.subject, "");
}

/// Settings that reopen Everything with `last_account` chosen.
fn everything_with(last_account: Option<AccountId>) -> SettingsDto {
    SettingsDto {
        message_list_mode: crate::contract::MessageListMode::Flat,
        last_folder: Some(LastFolder::Everything),
        last_account,
        ..SettingsDto::default()
    }
}

#[test]
fn after_a_restart_on_everything_a_new_message_is_from_the_saved_account() {
    let fixture = MockFixture::standard(base());
    let bea = fixture.accounts[BEA].id;
    let mut session = Session::restarted(fixture, everything_with(Some(bea)));

    let opened = compose(&mut session);

    assert_eq!(session.state.view, ViewKey::Everything);
    assert_eq!(opened.account, bea);
    assert_eq!(opened.from, email(&session, BEA));
}

#[test]
fn a_saved_account_that_is_gone_gives_a_new_message_from_the_first() {
    let gone = AccountId(uuid::Uuid::from_u128(0xdead));
    let mut session =
        Session::restarted(MockFixture::standard(base()), everything_with(Some(gone)));

    let opened = compose(&mut session);

    let first = session.state.ordered_accounts()[0].id;
    assert_eq!(opened.account, first);
    assert!(!opened.from.is_empty());
    assert!(!opened.from_choices.is_empty());
}

#[test]
fn a_new_message_from_everything_is_from_the_last_folders_account() {
    let mut session = Session::inbox();
    let view = inbox_view(&session, BEA);
    go(&mut session, view);
    go(&mut session, ViewKey::Everything);

    let opened = compose(&mut session);

    assert_eq!(opened.account, account(&session, BEA));
}

#[test]
fn compose_is_off_without_an_account_and_comes_on_with_the_first() {
    let fixture = MockFixture::standard(base());
    let mut state = AppState::new(config(), SettingsDto::default());
    let can_compose = |header: &crate::contract::HeaderDto| {
        header
            .mail
            .iter()
            .find(|button| button.action == "app.compose")
            .map(|button| button.enabled)
    };
    assert_eq!(can_compose(&state.list_meta().header), Some(false));

    let out = state.apply_event(
        SyncEvent::AccountAdded(fixture.accounts[ADA].clone()),
        &base(),
    );

    // The toolbar only changes with a list patch.
    let patched = out.patches.iter().find_map(|patch| match patch {
        PatchKind::ListChanged { list } => can_compose(&list.header),
        _ => None,
    });
    assert_eq!(patched, Some(true));
}

#[test]
fn what_was_written_stays_after_reading_a_mail_and_composing_again() {
    let mut session = Session::inbox();
    let first = compose(&mut session);
    edit(
        &mut session,
        ComposerChange::To {
            value: "sam@client.org".into(),
        },
    );
    subject(&mut session, "Plan");
    body(&mut session, "Hello Sam", BodyFormat::Plain);

    select_rows(&mut session, &[2]);
    assert!(!open(&session).is_shown, "the mail takes its place");
    let again = compose(&mut session);

    assert_eq!(again.id, first.id);
    assert!(again.is_shown);
    assert!(again.focus_request > first.focus_request);
    assert_eq!(
        (
            again.to.pending.as_str(),
            again.subject.as_str(),
            again.body.as_str()
        ),
        ("sam@client.org", "Plan", "Hello Sam")
    );
}

#[test]
fn an_empty_message_covered_by_a_mail_starts_afresh_from_the_account_on_screen() {
    let mut session = Session::inbox();
    let first = compose(&mut session);
    select_rows(&mut session, &[0]);
    let view = inbox_view(&session, BEA);
    go(&mut session, view);

    let fresh = compose(&mut session);

    assert_ne!(fresh.id, first.id);
    assert_eq!(fresh.account, account(&session, BEA));
    assert_eq!(fresh.from, email(&session, BEA));
}

#[test]
fn picking_a_mail_that_is_not_listed_leaves_the_composer_on_screen() {
    let mut session = Session::inbox();
    compose(&mut session);
    let stale = MessageId(999_999);

    let select = session.state.apply_intent(
        Intent::Select {
            ids: vec![stale],
            mode: SelectMode::Replace,
        },
        &base(),
    );
    assert!(select.is_err());
    assert!(open(&session).is_shown, "after Select");

    let menu = session
        .state
        .apply_intent(Intent::OpenRowMenu { id: stale }, &base());
    assert!(menu.is_err());
    assert!(open(&session).is_shown, "after OpenRowMenu");
}

#[test]
fn changing_views_keeps_the_composer_on_screen() {
    let mut session = Session::inbox();
    compose(&mut session);
    subject(&mut session, "Plan");

    go(&mut session, ViewKey::Everything);
    go(&mut session, inbox_view(&Session::inbox(), ADA));

    let kept = open(&session);
    assert!(kept.is_shown);
    assert_eq!(kept.subject, "Plan");
}

#[test]
fn a_mail_that_opens_behind_the_composer_stays_unread_until_it_is_picked() {
    let mut session = Session::inbox();
    let view = inbox_view(&session, BEA);
    go(&mut session, view);
    let first = session.row(0);
    session.apply(Intent::SetSeen {
        target: Target::Message { id: first },
        seen: false,
    });
    session.answer();
    let back = inbox_view(&session, ADA);
    go(&mut session, back);
    compose(&mut session);
    go(&mut session, view);
    assert_eq!(session.state.open_id(), Some(first), "open behind");
    assert!(is_unread(&session, first), "nobody has seen it");

    select_rows(&mut session, &[0]);

    assert!(!open(&session).is_shown);
    assert!(!is_unread(&session, first));
}

#[test]
fn choosing_a_folder_of_another_account_moves_from_there_and_keeps_the_text() {
    let mut session = Session::inbox();
    let first = compose(&mut session);
    subject(&mut session, "Plan");

    let view = inbox_view(&session, BEA);
    go(&mut session, view);

    let moved = open(&session);
    assert_eq!(moved.account, account(&session, BEA));
    assert_eq!(moved.from, email(&session, BEA));
    assert!(
        moved.revision > first.revision,
        "the page takes the new From"
    );
    assert_eq!(moved.subject, "Plan");
}

#[test]
fn another_account_can_be_chosen_and_an_unknown_one_is_refused() {
    let mut session = Session::inbox();
    compose(&mut session);
    let other = account(&session, BEA);

    edit(&mut session, ComposerChange::Account { account: other });

    assert_eq!(open(&session).from, email(&session, BEA));
    let id = open(&session).id;
    let refused = session.state.apply_intent(
        Intent::ComposerEdit {
            id,
            change: ComposerChange::Account {
                account: AccountId(uuid::Uuid::from_u128(1)),
            },
        },
        &base(),
    );
    assert_eq!(refused.unwrap_err(), IntentError::UnknownAccount);
}

#[test]
fn identities_fill_the_from_list_and_a_chosen_address_is_kept() {
    let mut session = Session::inbox();
    compose(&mut session);
    let identities = mock_identities(&session.state.accounts);
    session.state.apply_event(
        SyncEvent::IdentitiesUpdated {
            account: account(&session, ADA),
            identities,
        },
        &base(),
    );

    let listed = open(&session).from_choices;
    assert_eq!(listed.len(), 3);
    assert_eq!(listed[1], "Alice at Work <alice.work@gmail.com>");

    edit(
        &mut session,
        ComposerChange::From {
            value: listed[1].clone(),
        },
    );
    assert_eq!(open(&session).from, listed[1]);
}

#[test]
fn removing_the_composers_account_moves_it_and_the_last_one_leaves_it_open() {
    let mut session = Session::inbox();
    compose(&mut session);
    subject(&mut session, "Plan");
    let ids: Vec<AccountId> = session.state.accounts.iter().map(|a| a.id).collect();

    session
        .state
        .apply_event(SyncEvent::AccountRemoved(ids[0]), &base());

    let moved = open(&session);
    assert_eq!(moved.account, ids[1]);
    assert_eq!(moved.subject, "Plan");
    for id in &ids[1..] {
        session
            .state
            .apply_event(SyncEvent::AccountRemoved(*id), &base());
    }
    // GNOME keeps the message on the account it was on.
    let kept = open(&session);
    assert_eq!(kept.account, ids[ids.len() - 1]);
    assert_eq!(kept.subject, "Plan");
}

#[test]
fn discarding_an_empty_message_closes_it_without_asking() {
    let mut session = Session::inbox();
    compose(&mut session);
    body(&mut session, "  \n", BodyFormat::Plain);

    discard(&mut session);

    assert!(session.question().is_none());
    assert!(composer(&session).is_none());
}

#[test]
fn discarding_asks_when_there_is_something_to_lose() {
    let mut session = Session::inbox();
    compose(&mut session);
    body(&mut session, "Hello", BodyFormat::Plain);

    discard(&mut session);

    let question = session.question().expect("a question");
    assert_eq!(question.title, "Discard draft?");
    assert_eq!(question.body, "Your message has not been sent.");
    assert_eq!(question.cancel_label, "Keep editing");
    assert_eq!(question.accept_label, "Discard");
    assert!(question.is_destructive);
    session.reply(false);
    assert_eq!(open(&session).body, "Hello");

    discard(&mut session);
    let out = session.reply(true);

    assert!(has_composer_patch(&out));
    assert!(composer(&session).is_none());
    assert!(out.commands.is_empty(), "no mail is touched");
}

#[test]
fn a_typed_recipient_is_something_to_lose() {
    let mut session = Session::inbox();
    compose(&mut session);
    edit(
        &mut session,
        ComposerChange::Bcc {
            value: "sam@".into(),
        },
    );

    discard(&mut session);

    assert!(session.question().is_some());
}

#[test]
fn delete_over_the_composer_discards_the_message_and_no_mail() {
    let mut session = Session::inbox();
    compose(&mut session);
    subject(&mut session, "Plan");
    let rows = session.ids();

    let out = session.apply(Intent::Delete);

    assert_eq!(session.question().expect("asked").title, "Discard draft?");
    assert!(out.commands.is_empty());
    assert_eq!(session.ids(), rows);
}

#[test]
fn an_answer_or_an_edit_for_a_closed_composer_does_nothing() {
    let mut session = Session::inbox();
    let gone = compose(&mut session).id;
    discard(&mut session);

    let refused = session
        .state
        .apply_intent(Intent::Discard { id: gone }, &base());

    assert_eq!(refused.unwrap_err(), IntentError::UnknownComposer);
    assert!(compose(&mut session).id > gone);
}

#[test]
fn compose_to_someone_adds_them_and_keeps_what_was_written() {
    let mut session = Session::inbox();
    session.apply(Intent::RunAction {
        id: "compose-to:pat@example.com".into(),
    });
    assert_eq!(chips(&session, RecipientField::To), ["pat@example.com"]);
    subject(&mut session, "Plan");
    edit(
        &mut session,
        ComposerChange::To {
            value: "half a na".into(),
        },
    );

    session.apply(Intent::ComposeNew {
        to: Some("sam@client.org".into()),
    });

    let after = open(&session);
    assert_eq!(
        chips(&session, RecipientField::To),
        ["pat@example.com", "sam@client.org"]
    );
    assert_eq!(after.to.pending, "half a na", "what is typed is left alone");
    assert_eq!(after.subject, "Plan");
}

#[test]
fn a_new_message_starts_in_the_chosen_format_of_its_account() {
    let start = |general: &str, own: Option<ComposeFormat>| {
        let mut session = Session::inbox();
        session.state.settings.compose_format = ComposeFormat::from_gsettings(general).into();
        if let Some(format) = own {
            let entry = [(account(&session, ADA), format)].into();
            session.state.settings.compose_format_by_account = encode_format_overrides(&entry);
        }
        compose(&mut session).format
    };

    assert_eq!(start("plain", None), BodyFormat::Plain);
    assert_eq!(start("markdown", None), BodyFormat::Markdown);
    assert_eq!(
        start("plain", Some(ComposeFormat::Markdown)),
        BodyFormat::Markdown
    );
    assert_eq!(start("html", None), BodyFormat::Html);
}

#[test]
fn a_body_left_over_from_the_html_editor_is_not_taken_as_text() {
    let mut session = Session::inbox();
    compose(&mut session);
    body(&mut session, "typed", BodyFormat::Plain);

    body(&mut session, "<p>late</p>", BodyFormat::Html);
    assert_eq!(open(&session).body, "typed");

    body(&mut session, "# also text", BodyFormat::Markdown);
    assert_eq!(open(&session).body, "# also text");
}

#[test]
fn typed_text_becomes_chips_on_commit() {
    let mut session = Session::inbox();
    compose(&mut session);
    edit(
        &mut session,
        ComposerChange::To {
            value: "pat@example.com".into(),
        },
    );
    assert!(chips(&session, RecipientField::To).is_empty());

    recipients(&mut session, |id| Intent::RecipientCommit {
        id,
        field: RecipientField::To,
    });

    let after = open(&session);
    assert_eq!(chips(&session, RecipientField::To), ["pat@example.com"]);
    assert_eq!(after.to.pending, "");
}

#[test]
fn a_pasted_list_becomes_one_chip_each_and_a_bad_one_is_marked() {
    let mut session = Session::inbox();
    compose(&mut session);
    edit(
        &mut session,
        ComposerChange::Cc {
            value: "half".into(),
        },
    );

    add_text(
        &mut session,
        RecipientField::Cc,
        r#"a@x.org, "B" <b@y.org>; c@z.org, not an address, A@X.org"#,
    );

    let cc = open(&session).cc;
    let shown: Vec<_> = cc
        .chips
        .iter()
        .map(|chip| (chip.label.as_str(), chip.is_valid))
        .collect();
    assert_eq!(
        shown,
        [
            ("a@x.org", true),
            ("B", true),
            ("c@z.org", true),
            ("not an address", false)
        ],
        "the repeat is not added twice"
    );
    assert_eq!(cc.chips[1].tooltip.as_deref(), Some("B <b@y.org>"));
    assert_eq!(cc.chips[0].tooltip, None);
    assert_eq!(cc.pending, "", "a pick or a paste replaces what was typed");
}

#[test]
fn a_chip_with_a_bad_address_does_not_stop_anything() {
    let mut session = Session::inbox();
    compose(&mut session);
    add_text(&mut session, RecipientField::To, "nobody");

    discard(&mut session);

    // It counts as something written, so closing asks; no other rule changes.
    assert!(session.question().is_some());
}

#[test]
fn a_chip_is_something_to_lose() {
    let mut session = Session::inbox();
    compose(&mut session);
    add_text(&mut session, RecipientField::To, "pat@example.com");

    discard(&mut session);

    assert!(session.question().is_some());
}

#[test]
fn removing_a_chip_that_is_gone_changes_nothing() {
    let mut session = Session::inbox();
    compose(&mut session);
    add_text(&mut session, RecipientField::To, "a@x.org, b@x.org");
    let remove = |session: &mut Session, text: &str| {
        recipients(session, |id| Intent::RecipientRemove {
            id,
            field: RecipientField::To,
            text: text.into(),
        });
    };

    remove(&mut session, "a@x.org");
    remove(&mut session, "a@x.org");

    assert_eq!(chips(&session, RecipientField::To), ["b@x.org"]);
}

#[test]
fn editing_a_chip_puts_its_text_back_and_keeps_what_was_typed() {
    let mut session = Session::inbox();
    compose(&mut session);
    add_text(
        &mut session,
        RecipientField::To,
        "Ada <ada@x.org>, bob@x.org",
    );
    edit(
        &mut session,
        ComposerChange::To {
            value: "kim@x.org".into(),
        },
    );
    let before = open(&session).pending_revision;

    recipients(&mut session, |id| Intent::RecipientEdit {
        id,
        field: RecipientField::To,
        text: "Ada <ada@x.org>".into(),
    });

    let after = open(&session);
    assert_eq!(after.to.pending, "Ada <ada@x.org>");
    assert_eq!(
        chips(&session, RecipientField::To),
        ["bob@x.org", "kim@x.org"]
    );
    assert!(after.pending_revision > before, "the page takes the text");
}

#[test]
fn a_group_adds_its_members_and_a_system_group_is_refused() {
    let mut session = Session::inbox();
    with_the_demo_address_book(&mut session);
    compose(&mut session);
    let id = open(&session).id;
    let add = |session: &mut Session, group: i64| {
        session.state.apply_intent(
            Intent::RecipientAddGroup {
                id,
                field: RecipientField::Bcc,
                group: alcedo_core::GroupId(group),
            },
            &base(),
        )
    };

    add(&mut session, 3).unwrap();
    assert_eq!(
        chips(&session, RecipientField::Bcc),
        ["Alice <alice@example.com>", "Carol <carol@example.com>"]
    );
    assert_eq!(add(&mut session, 1).unwrap_err(), IntentError::UnknownGroup);
    assert_eq!(
        add(&mut session, 99).unwrap_err(),
        IntentError::UnknownGroup
    );
}

#[test]
fn a_recipient_intent_for_a_closed_composer_is_refused() {
    let mut session = Session::inbox();
    let gone = compose(&mut session).id;
    discard(&mut session);

    let refused = session.state.apply_intent(
        Intent::RecipientAdd {
            id: gone,
            field: RecipientField::To,
            text: "a@x.org".into(),
        },
        &base(),
    );

    assert_eq!(refused.unwrap_err(), IntentError::UnknownComposer);
}

#[test]
fn suggestions_come_from_contacts_groups_and_people_written_to() {
    let mut session = Session::inbox();
    with_the_demo_address_book(&mut session);
    session.state.apply_event(
        SyncEvent::SentRecipientsChanged {
            addresses: vec![alcedo_core::Address {
                name: Some("Sam Rivera".into()),
                email: "sam@client.org".into(),
            }],
        },
        &base(),
    );
    let shown = |label: &[crate::contract::LabelPartDto]| {
        label
            .iter()
            .map(|part| part.text.as_str())
            .collect::<String>()
    };

    let for_a = session.state.recipient_suggestions("al");
    assert_eq!(for_a.len(), 1);
    assert_eq!(shown(&for_a[0].label), "Alice <alice@example.com>");
    assert!(for_a[0].label[0].matched && for_a[0].label[0].text == "Al");
    assert_eq!(
        for_a[0].kind,
        RecipientSuggestionKind::Person {
            text: "Alice <alice@example.com>".into()
        }
    );

    let for_family = session.state.recipient_suggestions("fam");
    assert_eq!(shown(&for_family[0].label), "Family");
    assert_eq!(for_family[0].subtitle.as_deref(), Some("2 members"));
    assert!(matches!(
        for_family[0].kind,
        RecipientSuggestionKind::Group { .. }
    ));

    let for_sam = session.state.recipient_suggestions("sam");
    assert_eq!(shown(&for_sam[0].label), "Sam Rivera <sam@client.org>");
    assert!(session.state.recipient_suggestions("").is_empty());
    assert!(
        session
            .state
            .recipient_suggestions(&"x".repeat(500))
            .is_empty()
    );
}

#[test]
fn the_picker_pages_through_groups_and_people_and_marks_where_a_row_came_from() {
    use crate::contract::RecipientPickerTab;
    let mut session = Session::inbox();
    with_the_demo_address_book(&mut session);
    session.state.apply_event(
        SyncEvent::SentRecipientsChanged {
            addresses: vec![alcedo_core::Address {
                name: Some("Sam Rivera".into()),
                email: "sam@client.org".into(),
            }],
        },
        &base(),
    );

    let all = session
        .state
        .recipient_picker_page(RecipientPickerTab::All, "", 0, 100);
    let titles: Vec<_> = all.items.iter().map(|item| item.title.as_str()).collect();
    assert_eq!(titles, ["Family", "Alice", "Carol", "Sam Rivera"]);
    assert_eq!(all.total, 4);
    assert_eq!(all.items[0].subtitle, "2 members");
    assert_eq!(all.items[3].subtitle, "sam@client.org \u{b7} Sent");

    let page = session
        .state
        .recipient_picker_page(RecipientPickerTab::All, "", 1, 2);
    let titles: Vec<_> = page.items.iter().map(|item| item.title.as_str()).collect();
    assert_eq!(titles, ["Alice", "Carol"], "a window, not the whole list");
    assert_eq!(page.total, 4, "the total is the whole list");

    let sent = session
        .state
        .recipient_picker_page(RecipientPickerTab::Sent, "sam", 0, 100);
    assert_eq!(sent.items.len(), 1);
    assert_eq!(
        sent.items[0].subtitle, "sam@client.org",
        "no mark on its own tab"
    );
    assert_eq!(
        sent.items[0].kind,
        RecipientSuggestionKind::Person {
            text: "Sam Rivera <sam@client.org>".into()
        }
    );
}

fn in_format(session: &mut Session, general: &str) -> ComposerDto {
    session.state.settings.compose_format = ComposeFormat::from_gsettings(general).into();
    compose(session)
}

fn choose_format(session: &mut Session, format: BodyFormat, body: &str) -> Outcome {
    let id = open(session).id;
    session.apply(Intent::ComposerFormat {
        id,
        format,
        body: body.into(),
    })
}

fn saves_settings(out: &Outcome) -> bool {
    out.effects
        .iter()
        .any(|effect| matches!(effect, Effect::SaveSettings { .. }))
}

#[test]
fn plain_text_becomes_html_at_once_and_the_account_keeps_that_format() {
    let mut session = Session::inbox();
    let before = in_format(&mut session, "plain");

    let out = choose_format(&mut session, BodyFormat::Html, "one\ntwo <b>");

    let after = open(&session);
    assert!(session.question().is_none());
    assert_eq!(after.format, BodyFormat::Html);
    assert!(after.body.contains("one"), "{}", after.body);
    assert!(after.body.contains("&lt;b&gt;"), "typed marks stay text");
    assert!(
        after.body_revision > before.body_revision,
        "the page loads it"
    );
    assert!(saves_settings(&out));
    discard(&mut session);
    session.reply(true);
    assert_eq!(compose(&mut session).format, BodyFormat::Html, "remembered");
}

#[test]
fn choosing_the_general_format_again_forgets_the_accounts_own() {
    let mut session = Session::inbox();
    in_format(&mut session, "plain");
    choose_format(&mut session, BodyFormat::Markdown, "");
    assert!(!session.state.settings.compose_format_by_account.is_empty());

    choose_format(&mut session, BodyFormat::Plain, "");

    assert!(session.state.settings.compose_format_by_account.is_empty());
}

#[test]
fn leaving_formatted_html_asks_first_and_no_keeps_every_mark() {
    let mut session = Session::inbox();
    in_format(&mut session, "html");
    let bold = "<div><b>Hello</b> there</div>";

    choose_format(&mut session, BodyFormat::Plain, bold);

    let question = session.question().expect("asked");
    assert_eq!(question.title, "Switch to Plain Text?");
    assert_eq!(question.accept_label, "Switch");
    assert_eq!(open(&session).format, BodyFormat::Html, "not yet");
    session.reply(false);
    assert_eq!(open(&session).format, BodyFormat::Html);
    assert_eq!(open(&session).body, bold);

    choose_format(&mut session, BodyFormat::Plain, bold);
    let out = session.reply(true);

    assert!(saves_settings(&out));
    let after = open(&session);
    assert_eq!(after.format, BodyFormat::Plain);
    assert_eq!(after.body.trim(), "Hello there");
}

#[test]
fn html_from_the_source_view_is_kept_safe_when_the_switch_is_cancelled() {
    let mut session = Session::inbox();
    in_format(&mut session, "html");

    choose_format(
        &mut session,
        BodyFormat::Plain,
        "<div><b>Hello</b><script>steal()</script><img src=\"https://tracker.example/p.gif\"></div>",
    );
    session.reply(false);

    let body = open(&session).body;
    assert!(body.contains("<b>Hello</b>"), "{body}");
    assert!(
        !body.contains("script") && !body.contains("tracker"),
        "{body}"
    );
}

#[test]
fn leaving_html_without_formatting_or_for_markdown_words_asks_nothing() {
    let mut session = Session::inbox();
    in_format(&mut session, "html");

    choose_format(&mut session, BodyFormat::Markdown, "<div>Just words</div>");

    assert!(session.question().is_none());
    let after = open(&session);
    assert_eq!(after.format, BodyFormat::Markdown);
    assert_eq!(after.body.trim(), "Just words");
}

#[test]
fn markdown_becomes_rendered_html_and_plain_text_keeps_the_marks() {
    let mut session = Session::inbox();
    in_format(&mut session, "markdown");

    choose_format(&mut session, BodyFormat::Plain, "**bold**");
    assert_eq!(open(&session).body, "**bold**");
    choose_format(&mut session, BodyFormat::Markdown, "**bold**");
    choose_format(&mut session, BodyFormat::Html, "**bold**");

    assert!(open(&session).body.contains("<strong>bold</strong>"));
}

#[test]
fn a_format_question_waiting_behind_discard_goes_with_the_message() {
    let mut session = Session::inbox();
    in_format(&mut session, "html");
    body(&mut session, "<b>kept</b>", BodyFormat::Html);
    discard(&mut session);
    choose_format(&mut session, BodyFormat::Plain, "<b>kept</b>");
    assert_eq!(session.question().expect("asked").title, "Discard draft?");

    let out = session.reply(true);

    assert!(composer(&session).is_none());
    assert!(session.question().is_none(), "{:?}", session.question());
    let last_confirm = out.patches.iter().rev().find_map(|patch| match patch {
        PatchKind::Confirm { confirm } => Some(confirm.clone()),
        _ => None,
    });
    assert_eq!(
        last_confirm,
        Some(None),
        "the page is told nothing is asked"
    );
}

#[test]
fn a_discard_waits_for_the_format_question_and_a_late_answer_switches_nothing() {
    let mut session = Session::inbox();
    in_format(&mut session, "html");
    choose_format(&mut session, BodyFormat::Plain, "<b>kept</b>");
    let asked = session.question().expect("asked").id;

    discard(&mut session);
    assert_eq!(session.question().expect("asked").id, asked, "it waits");
    session.reply(false);
    assert_eq!(session.question().expect("asked").title, "Discard draft?");
    session.reply(true);
    session.apply(Intent::AnswerConfirm {
        id: asked,
        accept: true,
        date: None,
        other: false,
    });

    assert!(composer(&session).is_none());
    assert!(session.state.settings.compose_format_by_account.is_empty());
}

#[test]
fn a_late_html_body_after_leaving_html_is_not_taken() {
    let mut session = Session::inbox();
    in_format(&mut session, "html");
    choose_format(&mut session, BodyFormat::Plain, "<div>words</div>");

    body(&mut session, "<div>words and more</div>", BodyFormat::Html);

    assert_eq!(open(&session).body.trim(), "words");
}

#[test]
fn an_html_body_of_empty_blocks_has_nothing_to_lose() {
    let mut session = Session::inbox();
    in_format(&mut session, "html");
    body(
        &mut session,
        r#"<div style="margin: 0px; line-height: 1.5;"><br></div>"#,
        BodyFormat::Html,
    );

    discard(&mut session);

    assert!(session.question().is_none());
    assert!(composer(&session).is_none());
}

#[test]
fn moving_to_an_account_with_another_format_converts_what_loses_nothing() {
    let mut session = Session::inbox();
    let bea = account(&session, BEA);
    session.state.settings.compose_format_by_account =
        encode_format_overrides(&[(bea, ComposeFormat::Plain)].into());
    in_format(&mut session, "html");
    body(&mut session, "<div>plain words</div>", BodyFormat::Html);
    let saved = session.state.settings.compose_format_by_account.clone();

    let view = inbox_view(&session, BEA);
    go(&mut session, view);

    let moved = open(&session);
    assert_eq!(moved.format, BodyFormat::Plain);
    assert_eq!(moved.body.trim(), "plain words");
    assert!(session.question().is_none());
    assert_eq!(
        session.state.settings.compose_format_by_account, saved,
        "a move remembers nothing"
    );
}

#[test]
fn moving_to_another_account_keeps_formatted_html_and_asks_nothing() {
    let mut session = Session::inbox();
    let bea = account(&session, BEA);
    session.state.settings.compose_format_by_account =
        encode_format_overrides(&[(bea, ComposeFormat::Plain)].into());
    in_format(&mut session, "html");
    body(&mut session, "<div><b>bold</b></div>", BodyFormat::Html);

    let view = inbox_view(&session, BEA);
    go(&mut session, view);

    let moved = open(&session);
    assert_eq!(moved.account, bea);
    assert_eq!(moved.format, BodyFormat::Html);
    assert_eq!(moved.body, "<div><b>bold</b></div>");
    assert!(session.question().is_none());
}

#[test]
fn html_source_is_made_safe_and_loaded_again() {
    let mut session = Session::inbox();
    let before = in_format(&mut session, "html");

    session.apply(Intent::ComposerHtmlSource {
        id: before.id,
        html: r#"<p onclick="x()">hi</p><script>x()</script>"#.into(),
    });

    let after = open(&session);
    assert_eq!(after.body, "<p>hi</p>");
    assert!(after.body_revision > before.body_revision);
}

#[test]
fn html_source_for_a_message_no_longer_in_html_is_dropped() {
    let mut session = Session::inbox();
    let id = in_format(&mut session, "plain").id;
    body(&mut session, "typed", BodyFormat::Plain);

    session.apply(Intent::ComposerHtmlSource {
        id,
        html: "<p>old</p>".into(),
    });

    assert_eq!(open(&session).body, "typed");
}

#[test]
fn the_editor_page_is_on_the_mail_origin() {
    let mut session = Session::inbox();
    let composer = compose(&mut session);
    assert_eq!(
        composer.editor_url,
        format!("alcedo-mail://localhost/compose/{}", composer.id)
    );
}

#[test]
fn a_markdown_preview_is_rendered_in_rust_and_hidden_again() {
    let mut session = Session::inbox();
    let id = in_format(&mut session, "markdown").id;
    body(&mut session, "**hi**", BodyFormat::Markdown);
    assert!(open(&session).can_preview);

    let out = session.apply(Intent::ComposerPreview { id, shown: true });

    let url = open(&session).preview_url.expect("a preview");
    assert!(
        url.starts_with(&format!("alcedo-mail://localhost/preview/{id}?k=")),
        "{url}"
    );
    let stored = out.effects.iter().find_map(|effect| match effect {
        Effect::StorePreview {
            composer, document, ..
        } if *composer == id => Some(document),
        _ => None,
    });
    assert!(stored.expect("stored").html.contains("<strong>hi</strong>"));

    session.apply(Intent::ComposerPreview { id, shown: false });
    assert!(open(&session).preview_url.is_none());
}

#[test]
fn plain_text_offers_a_preview_only_while_it_looks_like_markdown() {
    let mut session = Session::inbox();
    let id = in_format(&mut session, "plain").id;
    assert!(!open(&session).can_preview);

    let id_body = |text: &str| Intent::ComposerBody {
        id,
        body: text.into(),
        format: BodyFormat::Plain,
    };
    let out = session.apply(id_body("- one\n- two"));
    assert!(has_composer_patch(&out), "the button shows");
    assert!(open(&session).can_preview);
    let quiet = session.apply(id_body("- one\n- two\n- three"));
    assert!(!has_composer_patch(&quiet), "nothing changed for the page");

    session.apply(id_body("just words"));
    session.apply(Intent::ComposerPreview { id, shown: true });
    assert!(!open(&session).can_preview);
    assert!(open(&session).preview_url.is_none(), "nothing to preview");
}

#[test]
fn switching_format_ends_the_preview() {
    let mut session = Session::inbox();
    let id = in_format(&mut session, "markdown").id;
    body(&mut session, "*hi*", BodyFormat::Markdown);
    session.apply(Intent::ComposerPreview { id, shown: true });

    choose_format(&mut session, BodyFormat::Html, "*hi*");

    assert!(open(&session).preview_url.is_none());
}
