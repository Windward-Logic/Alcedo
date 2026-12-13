//! "Remove Account" on the account page: GNOME's question and its answers,
//! the removal through the mock engine, and what the window shows after.
//! What else follows the removed account is in `remove_account.rs`.

use alcedo_core::UiCommand;

use super::preferences::{carol, edit, open_page, prefs, session};
use super::session::Session;
use super::*;
use crate::contract::{AccountPasswords, AccountSettingsChange, LeaveAnswer, RemoveAnswer};

fn ask(session: &mut Session, page: u32) -> Outcome {
    session.apply(Intent::AskRemoveAccount { page })
}

fn answer(session: &mut Session, page: u32, answer: RemoveAnswer) -> Outcome {
    session.apply(Intent::AnswerRemoveAccount { page, answer })
}

fn removals(out: &Outcome) -> Vec<AccountId> {
    out.commands
        .iter()
        .filter_map(|command| match command {
            UiCommand::RemoveAccount(id) => Some(*id),
            _ => None,
        })
        .collect()
}

#[test]
fn the_page_ends_with_remove_account_and_it_asks_in_gnomes_words() {
    let mut session = session();
    let carol = carol(&session);
    let page = open_page(&mut session, carol);
    assert_eq!(page.labels.remove_account, "Remove Account");

    let out = ask(&mut session, page.id);

    assert!(removals(&out).is_empty(), "nothing goes before the answer");
    let prefs = prefs(&session).unwrap();
    assert!(prefs.question.is_none());
    let question = prefs.remove_question.expect("the question");
    assert_eq!(question.title, "Remove account?");
    assert_eq!(
        question.body,
        "Mail for carol@yahoo.com will be deleted from this computer. The mailbox on the server is not deleted."
    );
    assert_eq!(question.accept_label, "Remove");
    assert_eq!(question.cancel_label, "Cancel");
    assert_eq!(question.other_label, None);
    assert!(question.is_destructive, "Remove is red");
}

#[test]
fn cancel_removes_nothing_and_the_page_stays() {
    let mut session = session();
    let carol = carol(&session);
    let page = open_page(&mut session, carol);
    ask(&mut session, page.id);

    let out = answer(&mut session, page.id, RemoveAnswer::Cancel);
    session.answer();

    assert!(removals(&out).is_empty());
    let prefs = prefs(&session).unwrap();
    assert!(prefs.remove_question.is_none());
    assert_eq!(prefs.page.map(|page| page.account), Some(carol));
    assert!(session.state.accounts.iter().any(|a| a.id == carol));
}

#[test]
fn remove_takes_the_account_away_and_the_page_goes_once_the_engine_removed_it() {
    let mut session = session();
    let carol = carol(&session);
    let page = open_page(&mut session, carol);
    ask(&mut session, page.id);

    let out = answer(&mut session, page.id, RemoveAnswer::Remove);

    assert_eq!(removals(&out), [carol]);
    let waiting = prefs(&session).unwrap();
    assert!(waiting.remove_question.is_none());
    assert!(waiting.page.is_some(), "the page waits for the engine");

    session.answer();

    let after = prefs(&session).unwrap();
    assert!(
        after.page.is_none(),
        "back on the list, as GNOME pops the page"
    );
    assert!(after.accounts.iter().all(|row| row.account != carol));
    assert_eq!(
        after.toast.map(|toast| toast.text).as_deref(),
        Some("Account removed")
    );
    assert!(
        session.toast_texts().is_empty(),
        "said in the Preferences window, not under it"
    );
}

#[test]
fn an_answer_with_no_question_asked_removes_nothing() {
    let mut session = session();
    let carol = carol(&session);
    let page = open_page(&mut session, carol);

    let out = answer(&mut session, page.id, RemoveAnswer::Remove);

    assert!(removals(&out).is_empty());
}

#[test]
fn a_second_remove_while_the_first_is_asked_keeps_the_one_question() {
    let mut session = session();
    let carol = carol(&session);
    let page = open_page(&mut session, carol);
    ask(&mut session, page.id);
    let first = prefs(&session).unwrap().remove_question.unwrap().id;

    ask(&mut session, page.id);

    assert_eq!(prefs(&session).unwrap().remove_question.unwrap().id, first);
}

#[test]
fn one_question_at_a_time_over_a_changed_page() {
    let mut session = session();
    let carol = carol(&session);
    let page = open_page(&mut session, carol);
    edit(
        &mut session,
        AccountSettingsChange::DisplayName {
            value: "Carol B".into(),
        },
    );

    // "Remove account?" is up: Back does not ask "Save changes?" over it,
    // and an answer to that question does not put this one away.
    ask(&mut session, page.id);
    session.apply(Intent::LeaveAccountPage { page: page.id });
    session.apply(Intent::AnswerLeaveAccountPage {
        page: page.id,
        answer: LeaveAnswer::Discard,
        passwords: AccountPasswords::default(),
    });
    let shown = prefs(&session).unwrap();
    assert!(shown.question.is_none());
    assert!(shown.remove_question.is_some());
    assert!(shown.page.is_some(), "Discard of no question did not leave");

    // And the other way round.
    answer(&mut session, page.id, RemoveAnswer::Cancel);
    session.apply(Intent::LeaveAccountPage { page: page.id });
    ask(&mut session, page.id);
    let out = answer(&mut session, page.id, RemoveAnswer::Remove);
    assert!(removals(&out).is_empty());
    let shown = prefs(&session).unwrap();
    assert!(shown.question.is_some());
    assert!(shown.remove_question.is_none());
}

#[test]
fn a_stale_page_number_is_refused() {
    let mut session = session();
    let carol = carol(&session);
    let page = open_page(&mut session, carol);
    let refused = session
        .state
        .apply_intent(Intent::AskRemoveAccount { page: page.id + 1 }, &base());
    assert_eq!(refused.unwrap_err(), IntentError::NoAccountPage);
}

#[test]
fn closing_the_window_while_asked_keeps_the_question_and_the_account() {
    let mut session = session();
    let carol = carol(&session);
    let page = open_page(&mut session, carol);
    ask(&mut session, page.id);
    let window = prefs(&session).unwrap().id;

    let out = session.apply(Intent::ClosePreferences { id: window });

    assert!(removals(&out).is_empty());
    assert!(prefs(&session).unwrap().remove_question.is_some());
}
