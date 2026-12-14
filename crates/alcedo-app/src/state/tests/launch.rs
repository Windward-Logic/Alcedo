//! A launch from another program (6.6): a `mailto:` link on the command
//! line, from a second start, or from macOS starts a message; anything else
//! starts nothing; a second start brings the window forward.

use alcedo_core::{ComposeFormat, SyncEvent};

use super::session::Session;
use super::*;
use crate::contract::{BodyFormat, ComposerChange, ComposerDto, ComposerFocus, RecipientField};
use crate::state::desktop::PlatformCall;
use crate::state::desktop::PlatformEvent;
use crate::state::desktop::launch::LaunchEvent;
use crate::state::desktop::window_state::WindowCall;

const PROGRAM: &str = "/usr/bin/alcedo-desktop";

fn command_line(items: &[&str]) -> Vec<String> {
    std::iter::once(PROGRAM)
        .chain(items.iter().copied())
        .map(String::from)
        .collect()
}

fn launch(state: &mut AppState, event: LaunchEvent) -> Outcome {
    state.platform_event(PlatformEvent::Launch(event), &base())
}

fn second_launch(state: &mut AppState, items: &[&str]) -> Outcome {
    launch(
        state,
        LaunchEvent::SecondLaunch {
            args: command_line(items),
        },
    )
}

fn started(state: &mut AppState, items: &[&str]) -> Outcome {
    launch(
        state,
        LaunchEvent::Started {
            args: command_line(items),
        },
    )
}

/// The demo's first inbox, the page up.
fn ready() -> Session {
    let mut session = Session::inbox();
    session.state.page_ready();
    session
}

fn composer(state: &AppState) -> Option<ComposerDto> {
    state.snapshot(0, &base()).composer
}

fn chips(composer: &ComposerDto, field: RecipientField) -> Vec<String> {
    let field = match field {
        RecipientField::To => &composer.to,
        RecipientField::Cc => &composer.cc,
        RecipientField::Bcc => &composer.bcc,
    };
    field.chips.iter().map(|chip| chip.text.clone()).collect()
}

fn presents(out: &Outcome) -> bool {
    out.effects.iter().any(|effect| {
        matches!(
            effect,
            Effect::Platform(PlatformCall::Window(WindowCall::Present))
        )
    })
}

fn toast_texts(state: &AppState) -> Vec<String> {
    state
        .snapshot(0, &base())
        .toasts
        .into_iter()
        .map(|toast| toast.text)
        .collect()
}

fn write_something(session: &mut Session) -> u32 {
    session.apply(Intent::ComposeNew { to: None });
    let id = composer(&session.state).expect("a composer").id;
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::Subject {
            value: "Lunch".into(),
        },
    });
    id
}

/// The accounts named, nothing else heard yet: the engine's first events.
fn accounts_only() -> AppState {
    let fixture = MockFixture::standard(base());
    let mut state = AppState::new(config(), SettingsDto::default());
    for account in &fixture.accounts {
        state.apply_event(SyncEvent::AccountAdded(account.clone()), &base());
    }
    state
}

fn contacts_heard() -> SyncEvent {
    SyncEvent::ContactsChanged {
        contacts: Vec::new(),
        groups: Vec::new(),
    }
}

#[test]
fn a_second_launch_with_a_link_starts_a_message_from_it() {
    let mut session = ready();
    let out = second_launch(
        &mut session.state,
        &[
            "mailto:ada@example.com?cc=bo@example.com&bcc=cy@example.com&subject=Hi&body=Hello%20there",
        ],
    );
    assert!(presents(&out));
    let composer = composer(&session.state).expect("a message");
    assert!(composer.is_shown);
    assert_eq!(chips(&composer, RecipientField::To), ["ada@example.com"]);
    assert_eq!(chips(&composer, RecipientField::Cc), ["bo@example.com"]);
    assert_eq!(chips(&composer, RecipientField::Bcc), ["cy@example.com"]);
    assert_eq!(composer.subject, "Hi");
    assert!(
        composer.body.starts_with("Hello there"),
        "{}",
        composer.body
    );
    assert_eq!(composer.focus, ComposerFocus::Body, "it has its recipient");
}

#[test]
fn a_link_with_no_recipient_puts_the_cursor_in_to() {
    let mut session = ready();
    second_launch(&mut session.state, &["mailto:?subject=Hi"]);
    let composer = composer(&session.state).expect("a message");
    assert!(chips(&composer, RecipientField::To).is_empty());
    assert_eq!(composer.focus, ComposerFocus::To);
}

#[test]
fn a_second_launch_with_no_link_only_brings_the_window_forward() {
    let mut session = ready();
    let out = second_launch(&mut session.state, &[]);
    assert!(matches!(
        &out.effects[..],
        [Effect::Platform(PlatformCall::Window(WindowCall::Present))]
    ));
    assert!(out.patches.is_empty() && out.commands.is_empty());
    assert!(composer(&session.state).is_none());
}

#[test]
fn the_first_start_opens_its_link_and_brings_nothing_forward() {
    let mut session = ready();
    let out = started(&mut session.state, &[]);
    assert!(out.effects.is_empty() && out.patches.is_empty());
    let out = started(&mut session.state, &["mailto:ada@example.com"]);
    assert!(!presents(&out), "its window is opening anyway");
    let composer = composer(&session.state).expect("a message");
    assert_eq!(chips(&composer, RecipientField::To), ["ada@example.com"]);
}

#[test]
fn urls_macos_opens_start_a_message_too() {
    let mut session = ready();
    let out = launch(
        &mut session.state,
        LaunchEvent::OpenedUrls {
            urls: vec!["mailto:ada@example.com".into()],
        },
    );
    assert!(presents(&out));
    let composer = composer(&session.state).expect("a message");
    assert_eq!(chips(&composer, RecipientField::To), ["ada@example.com"]);
}

#[test]
fn a_hostile_launch_starts_nothing_but_still_brings_the_window_forward() {
    let huge = format!("mailto:ada@example.com?body={}", "a".repeat(40 * 1024));
    for items in [
        vec!["mailto:ada@example.com?subject=Hi%0D%0ABcc:%20eve@evil.example"],
        vec!["mailto:ada@example.com%0ABcc:eve@evil.example"],
        vec!["mailto:ada@example.com?subject=Hi\r\nBcc: eve@evil.example"],
        vec!["mailto:ada@example.com?subject=%00"],
        vec![huge.as_str()],
        vec!["https://evil.example/"],
        vec!["file:///etc/passwd"],
        vec!["/home/ada/.ssh/id_ed25519"],
        vec!["mailto:"],
    ] {
        let mut session = ready();
        let out = second_launch(&mut session.state, &items);
        assert!(presents(&out));
        assert!(
            composer(&session.state).is_none(),
            "{:?}",
            &items[0][..20.min(items[0].len())]
        );
        assert!(session.question().is_none());
        assert!(toast_texts(&session.state).is_empty());
    }
}

#[test]
fn a_link_before_the_page_is_ready_waits_for_it() {
    let mut session = Session::inbox();
    started(&mut session.state, &["mailto:ada@example.com"]);
    assert!(composer(&session.state).is_none());

    let out = session.state.page_ready();
    assert!(!out.patches.is_empty());
    let composer = composer(&session.state).expect("a message, in the first snapshot");
    assert_eq!(chips(&composer, RecipientField::To), ["ada@example.com"]);
}

#[test]
fn a_link_before_the_accounts_are_known_waits_for_them() {
    let mut state = accounts_only();
    state.page_ready();
    started(&mut state, &["mailto:ada@example.com"]);
    assert!(composer(&state).is_none());
    assert!(toast_texts(&state).is_empty(), "not taken for no account");

    state.apply_event(contacts_heard(), &base());
    let composer = composer(&state).expect("a message");
    assert_eq!(chips(&composer, RecipientField::To), ["ada@example.com"]);
    assert_eq!(composer.account, state.accounts[0].id);
}

#[test]
fn a_newer_link_takes_the_waiting_ones_place() {
    let mut session = Session::inbox();
    started(&mut session.state, &["mailto:ada@example.com"]);
    second_launch(&mut session.state, &["mailto:bo@example.com"]);
    session.state.page_ready();
    let composer = composer(&session.state).expect("one message");
    assert_eq!(chips(&composer, RecipientField::To), ["bo@example.com"]);
}

#[test]
fn a_link_with_no_account_says_why_nothing_opened() {
    let mut state = AppState::new(config(), SettingsDto::default());
    state.page_ready();
    second_launch(&mut state, &["mailto:ada@example.com"]);
    assert!(
        toast_texts(&state).is_empty(),
        "the accounts are not known yet"
    );

    state.apply_event(contacts_heard(), &base());
    assert!(composer(&state).is_none());
    assert_eq!(toast_texts(&state), ["Add an account to write a message."]);
}

#[test]
fn a_link_over_a_message_being_written_asks_first() {
    let mut session = ready();
    let written = write_something(&mut session);
    second_launch(&mut session.state, &["mailto:ada@example.com"]);

    let question = session.question().expect("a question");
    assert_eq!(question.title, "Discard draft?");
    assert_eq!(question.cancel_label, "Keep editing");
    let still = composer(&session.state).expect("still there");
    assert_eq!((still.id, still.subject.as_str()), (written, "Lunch"));
}

#[test]
fn keep_editing_keeps_the_message_and_discard_opens_the_link() {
    let mut session = ready();
    let written = write_something(&mut session);
    second_launch(&mut session.state, &["mailto:ada@example.com"]);
    session.reply(false);
    let kept = composer(&session.state).expect("kept");
    assert_eq!((kept.id, kept.subject.as_str()), (written, "Lunch"));

    second_launch(&mut session.state, &["mailto:bo@example.com"]);
    session.reply(true);
    let new = composer(&session.state).expect("the link's message");
    assert_ne!(new.id, written);
    assert_eq!(chips(&new, RecipientField::To), ["bo@example.com"]);
    assert_eq!(new.subject, "");
}

#[test]
fn a_link_after_keep_editing_is_not_opened_by_a_later_answer() {
    let mut session = ready();
    write_something(&mut session);
    second_launch(&mut session.state, &["mailto:ada@example.com"]);
    session.reply(false);
    // A Reply's question over the same message, accepted, opens the reply,
    // not the link that was declined.
    let id = session.row(0);
    session.apply(click(id));
    session.apply(Intent::Forward { id });
    session.reply(true);
    let forward = composer(&session.state).expect("the forward");
    assert!(forward.subject.starts_with("Fwd: "), "{}", forward.subject);
}

#[test]
fn a_second_link_while_asked_is_asked_once_and_the_newest_opens() {
    let mut session = ready();
    write_something(&mut session);
    second_launch(&mut session.state, &["mailto:ada@example.com"]);
    second_launch(&mut session.state, &["mailto:bo@example.com"]);
    session.reply(true);
    assert!(session.question().is_none(), "asked once");
    let new = composer(&session.state).expect("the link's message");
    assert_eq!(chips(&new, RecipientField::To), ["bo@example.com"]);
}

#[test]
fn a_link_over_an_empty_message_replaces_it_without_asking() {
    let mut session = ready();
    session.apply(Intent::ComposeNew { to: None });
    let empty = composer(&session.state).expect("a composer").id;
    second_launch(&mut session.state, &["mailto:ada@example.com"]);
    assert!(session.question().is_none());
    let new = composer(&session.state).expect("the link's message");
    assert_ne!(new.id, empty);
    assert_eq!(chips(&new, RecipientField::To), ["ada@example.com"]);
}

#[test]
fn a_links_text_is_text_in_an_html_message() {
    let mut session = ready();
    session.state.settings.compose_format = ComposeFormat::Html.into();
    second_launch(
        &mut session.state,
        &["mailto:ada@example.com?body=%3Cimg%20src=x%20onerror=alert(1)%3E%0Atwo"],
    );
    let composer = composer(&session.state).expect("a message");
    assert_eq!(composer.format, BodyFormat::Html);
    assert!(!composer.body.contains("<img"), "{}", composer.body);
    assert!(composer.body.contains("&lt;img"), "{}", composer.body);
    assert!(composer.body.contains("two"), "{}", composer.body);
}
