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
fn removing_the_composers_account_moves_it_and_the_last_one_closes_it() {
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
    assert!(composer(&session).is_none());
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
        session.state.settings.compose_format = general.into();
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
    // Until the HTML editor arrives (task 3.4) such a message is plain text.
    assert_eq!(start("html", None), BodyFormat::Plain);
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
