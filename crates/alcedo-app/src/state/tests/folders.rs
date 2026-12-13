//! The folder menu, the folder dialog and questions, and the saved folder.

use chrono::NaiveDate;

use super::session::{Session, special_folder};
use super::*;
use crate::contract::{ConfirmDto, FolderEditorDto, MenuDto, MenuTarget};

fn target(id: FolderId) -> MenuTarget {
    MenuTarget::View {
        view: ViewKey::Folder { id },
    }
}

fn menu(session: &Session) -> Option<MenuDto> {
    session.state.snapshot(0, &base()).menu
}

/// Each item's label, with a `-` before one that cannot be chosen.
fn items(session: &Session) -> Vec<String> {
    menu(session)
        .expect("a menu")
        .items()
        .map(|item| {
            let off = if item.enabled { "" } else { "-" };
            format!("{off}{}", item.label)
        })
        .collect()
}

fn editor(session: &Session) -> Option<FolderEditorDto> {
    session.state.snapshot(0, &base()).folder_editor
}

fn question(session: &Session) -> ConfirmDto {
    session.question().expect("a question")
}

/// Choose the menu item `action` on `on`.
fn choose(session: &mut Session, on: MenuTarget, action: &str) -> Outcome {
    session.apply(Intent::OpenFolderMenu { target: on });
    session.apply(Intent::RunAction {
        id: format!("win.folder-ctx-{action}"),
    })
}

fn account(session: &Session) -> AccountId {
    session.state.accounts[0].id
}

fn named(session: &Session, path: &str) -> Option<Folder> {
    session
        .state
        .account_folders(account(session))
        .iter()
        .find(|folder| folder.imap_name == path)
        .cloned()
}

/// The inbox on screen, with mail.
fn inbox() -> (Session, FolderId) {
    let fixture = MockFixture::standard(base());
    let inbox = inbox_of(&fixture, 0).id;
    (Session::inbox(), inbox)
}

/// Create `name` at the account root through the dialog.
fn create(session: &mut Session, name: &str) -> FolderId {
    let account = account(session);
    session.apply(Intent::NewFolder {
        account,
        parent: None,
    });
    let id = editor(session).expect("the dialog").id;
    session.apply(Intent::AnswerFolderEditor {
        id,
        name: Some(name.into()),
        parent: None,
    });
    session.answer();
    named(session, name).expect("created").id
}

fn rename(session: &mut Session, folder: FolderId, name: &str) {
    session.apply(Intent::RenameFolder { folder });
    let id = editor(session).expect("the dialog").id;
    session.apply(Intent::AnswerFolderEditor {
        id,
        name: Some(name.into()),
        parent: None,
    });
}

fn saved_path(session: &Session) -> Option<String> {
    match &session.state.settings.last_folder {
        Some(LastFolder::Mailbox { path, .. }) => Some(path.clone()),
        _ => None,
    }
}

#[test]
fn the_inbox_menu_has_no_rename_or_delete() {
    let (mut session, inbox) = inbox();

    session.apply(Intent::OpenFolderMenu {
        target: target(inbox),
    });

    assert_eq!(
        items(&session),
        [
            "New Folder…",
            "Sync This Folder",
            "Mark All as Read",
            "Search This Folder",
            "Empty Inbox",
            "Delete All From Date…",
        ]
    );
}

#[test]
fn an_account_heading_offers_a_new_folder_and_its_settings() {
    let (mut session, _) = inbox();
    let account = account(&session);

    session.apply(Intent::OpenFolderMenu {
        target: MenuTarget::Account { account },
    });

    assert_eq!(
        items(&session),
        ["New Folder…", "Account Settings…", "Hide Account"]
    );
}

#[test]
fn hide_account_moves_the_heading_and_its_menu_then_offers_unhide() {
    let (mut session, _) = inbox();
    let account = account(&session);

    choose(
        &mut session,
        MenuTarget::Account { account },
        "toggle-account-hidden",
    );
    assert_eq!(session.state.settings.hidden_accounts, [account]);
    assert!(menu(&session).is_none());

    session.apply(Intent::OpenFolderMenu {
        target: MenuTarget::Account { account },
    });
    assert_eq!(
        items(&session),
        ["New Folder…", "Account Settings…", "Unhide Account"]
    );
    session.apply(Intent::RunAction {
        id: "win.folder-ctx-toggle-account-hidden".into(),
    });
    assert!(session.state.settings.hidden_accounts.is_empty());
}

#[test]
fn choosing_an_item_closes_the_menu_and_asks_with_gnomes_words() {
    let (mut session, _) = inbox();
    let folder = create(&mut session, "Receipts");

    let out = choose(&mut session, target(folder), "delete");

    assert!(out.commands.is_empty());
    assert!(menu(&session).is_none());
    let asked = question(&session);
    assert_eq!(asked.title, "Delete “Receipts”?");
    assert_eq!(
        asked.body,
        "All messages in this folder will be permanently deleted from the server."
    );
    assert_eq!(asked.accept_label, "Delete");
}

#[test]
fn a_folder_is_deleted_only_once_the_question_is_accepted() {
    let (mut session, _) = inbox();
    let folder = create(&mut session, "Receipts");

    choose(&mut session, target(folder), "delete");
    assert!(session.reply(false).commands.is_empty());

    choose(&mut session, target(folder), "delete");
    let out = session.reply(true);
    assert!(sent_exactly(&out, vec![UiCommand::DeleteFolder(folder)]));
}

#[test]
fn deleting_the_folder_on_screen_shows_the_accounts_inbox_and_saves_it() {
    let (mut session, inbox) = inbox();
    let folder = create(&mut session, "Receipts");
    assert_eq!(session.state.view, ViewKey::Folder { id: folder });

    choose(&mut session, target(folder), "delete");
    session.reply(true);
    session.answer();

    assert_eq!(session.state.view, ViewKey::Folder { id: inbox });
    assert_eq!(saved_path(&session).as_deref(), Some("INBOX"));
}

#[test]
fn a_folder_the_server_will_not_delete_stays_on_screen() {
    let mut fixture = MockFixture::standard(base());
    let folder = fixture.folders[0]
        .1
        .iter()
        .find(|folder| folder.imap_name == "Projects/Work")
        .expect("fixture folder")
        .id;
    fixture.failing_folder_deletes.insert(folder);
    let mut session = Session::new(fixture, ViewKey::Folder { id: folder });

    choose(&mut session, target(folder), "delete");
    session.reply(true);
    session.answer();

    assert_eq!(session.state.view, ViewKey::Folder { id: folder });
    assert!(session.state.folder(folder).is_some());
}

#[test]
fn a_new_folder_opens_and_is_saved_by_path() {
    let (mut session, _) = inbox();

    let folder = create(&mut session, "Receipts");

    assert_eq!(session.state.view, ViewKey::Folder { id: folder });
    assert_eq!(saved_path(&session).as_deref(), Some("Receipts"));
    assert!(editor(&session).is_none());
}

#[test]
fn a_taken_name_keeps_the_dialog_open_and_says_why() {
    let (mut session, _) = inbox();
    create(&mut session, "Receipts");
    let account = account(&session);
    session.apply(Intent::NewFolder {
        account,
        parent: None,
    });
    let id = editor(&session).expect("the dialog").id;

    let out = session.apply(Intent::AnswerFolderEditor {
        id,
        name: Some("Receipts".into()),
        parent: None,
    });

    assert!(out.commands.is_empty());
    assert_eq!(
        editor(&session).expect("still open").error.as_deref(),
        Some("A folder with this name already exists")
    );
}

#[test]
fn saving_an_untouched_folder_sends_nothing() {
    let (mut session, _) = inbox();
    let folder = create(&mut session, "Receipts");

    rename(&mut session, folder, "Receipts");

    assert!(session.unsent.is_empty());
    assert!(editor(&session).is_none());
}

#[test]
fn the_edit_dialog_shows_the_name_path_and_counts() {
    let (mut session, _) = inbox();
    let folder = create(&mut session, "Receipts");

    session.apply(Intent::RenameFolder { folder });

    let dialog = editor(&session).expect("the dialog");
    assert_eq!(dialog.title, "Edit Folder");
    assert_eq!(dialog.accept_label, "Save");
    assert_eq!(dialog.name, "Receipts");
    assert_eq!(dialog.rows[0].label, "Account root");
    assert!(dialog.rows.iter().all(|row| row.id != Some(folder)));
    let details: Vec<(&str, &str)> = dialog
        .details
        .iter()
        .map(|detail| (detail.label.as_str(), detail.value.as_str()))
        .collect();
    assert_eq!(
        details,
        [("IMAP path", "Receipts"), ("Messages", "0 unread, 0 total")]
    );
}

#[test]
fn a_renamed_folder_stays_the_reopened_one() {
    let (mut session, _) = inbox();
    let folder = create(&mut session, "Receipts");

    rename(&mut session, folder, "Bills");
    session.answer();

    assert_eq!(saved_path(&session).as_deref(), Some("Bills"));
    // The next start, with folder ids that mean nothing any more.
    let fixture = MockFixture::standard(base());
    let mut folders = fixture.folders.clone();
    let mut bills = folders[0].1[0].clone();
    bills.id = FolderId(9_001);
    bills.imap_name = "Bills".into();
    bills.special = SpecialUse::Other;
    folders[0].1.push(bills);
    let renamed = MockFixture { folders, ..fixture };
    let mut next = AppState::new(config(), session.state.settings.clone());
    announce_accounts(&mut next, &renamed);
    for index in 0..renamed.folders.len() {
        announce_folders(&mut next, &renamed, index);
    }
    assert_eq!(
        next.view,
        ViewKey::Folder {
            id: FolderId(9_001)
        }
    );
}

#[test]
fn emptying_a_folder_asks_first() {
    let (mut session, inbox) = inbox();

    let out = choose(&mut session, target(inbox), "empty");
    assert!(out.commands.is_empty());
    assert_eq!(question(&session).title, "Empty Inbox?");

    let out = session.reply(true);
    assert!(sent_exactly(&out, vec![UiCommand::EmptyFolder(inbox)]));
}

/// Ask for a date delete of `folder` and accept it with `date`.
fn delete_before(
    session: &mut Session,
    folder: FolderId,
    date: &str,
) -> Result<Outcome, IntentError> {
    choose(session, target(folder), "delete-on-or-before");
    let id = question(session).id;
    let out = session.state.apply_intent(
        Intent::AnswerConfirm {
            id,
            accept: true,
            date: Some(date.into()),
            other: false,
        },
        &base(),
    )?;
    session.unsent.extend(out.commands.iter().cloned());
    Ok(out)
}

#[test]
fn a_date_delete_starts_at_today_and_toasts_until_it_finishes() {
    let (mut session, inbox) = inbox();
    choose(&mut session, target(inbox), "delete-on-or-before");
    let field = question(&session).date.expect("a date field");
    assert_eq!(field.value, "2026-09-09");

    let out = delete_before(&mut session, inbox, "2000-01-03").unwrap();

    assert!(sent_exactly(
        &out,
        vec![UiCommand::DeleteFolderOnOrBefore {
            folder: inbox,
            through: NaiveDate::from_ymd_opt(2000, 1, 3).unwrap(),
        }]
    ));
    assert_eq!(
        session.toast_texts(),
        ["Deleting messages on or before Monday 3 January 2000…"]
    );
    session.answer();
    assert_eq!(
        session.toast_texts(),
        ["No messages on or before Monday 3 January 2000."]
    );
    assert_eq!(session.toasts()[0].timeout_ms, Some(4_000));
}

#[test]
fn a_date_that_cannot_be_read_keeps_the_question() {
    let (mut session, inbox) = inbox();

    let refused = delete_before(&mut session, inbox, "");

    assert_eq!(refused.unwrap_err(), IntentError::InvalidDate);
    assert!(session.question().is_some());
}

#[test]
fn one_date_delete_at_a_time() {
    let (mut session, inbox) = inbox();
    delete_before(&mut session, inbox, "2000-01-03").unwrap();

    session.apply(Intent::OpenFolderMenu {
        target: target(inbox),
    });

    let shown = items(&session);
    assert!(shown.contains(&"-Empty Inbox".to_string()));
    assert!(shown.contains(&"-Delete All From Date…".to_string()));
}

#[test]
fn an_engine_error_ends_the_running_toast() {
    let (mut session, inbox) = inbox();
    delete_before(&mut session, inbox, "2000-01-03").unwrap();

    session.state.apply_event(
        SyncEvent::Error {
            account: None,
            message: "offline".into(),
        },
        &base(),
    );

    // Only the error is left; the "deleting…" toast that would stay forever is gone.
    assert_eq!(session.toast_texts(), ["offline"]);
}

#[test]
fn marking_a_folder_read_clears_its_badge_at_once() {
    let (mut session, inbox) = inbox();
    let unread = |session: &Session| session.state.folder(inbox).unwrap().unread;
    assert!(unread(&session) > 0);

    let out = choose(&mut session, target(inbox), "mark-read");

    assert_eq!(unread(&session), 0);
    assert!(session.state.list.window(0, 100).iter().all(|e| e.seen));
    assert!(sent_exactly(&out, vec![UiCommand::MarkFolderRead(inbox)]));
}

#[test]
fn syncing_everything_asks_every_account() {
    let (mut session, _) = inbox();

    let out = choose(
        &mut session,
        MenuTarget::View {
            view: ViewKey::Everything,
        },
        "sync",
    );

    let expected = session
        .state
        .accounts
        .iter()
        .map(|account| UiCommand::RefreshAccount(account.id))
        .collect();
    assert!(sent_exactly(&out, expected));
}

/// A start that reopens `path` of the first account: the unified list arrives
/// before any folder.
fn reopening(path: &str) -> (MockFixture, AppState, Outcome) {
    let fixture = MockFixture::standard(base());
    let settings = SettingsDto {
        last_folder: Some(LastFolder::Mailbox {
            account: fixture.accounts[0].id,
            path: path.into(),
        }),
        message_list_mode: crate::contract::MessageListMode::Flat,
        ..SettingsDto::default()
    };
    let mut state = AppState::new(config(), settings);
    announce_accounts(&mut state, &fixture);
    let listed = state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: fixture.envelopes.clone(),
            kind: EnvelopeListKind::UnifiedInbox,
        },
        &base(),
    );
    (fixture, state, listed)
}

fn announce_all(state: &mut AppState, fixture: &MockFixture) -> Vec<Outcome> {
    (0..fixture.folders.len())
        .map(|index| announce_folders(state, fixture, index))
        .collect()
}

#[test]
fn no_mail_is_opened_while_the_saved_folder_is_awaited() {
    let (_, state, listed) = reopening("Sent");

    assert!(listed.commands.is_empty(), "nothing is read or marked read");
    assert!(state.reader.is_none());
}

#[test]
fn the_saved_folder_opens_when_its_list_arrives() {
    let (fixture, mut state, _) = reopening("Trash");
    let trash = special_folder(&fixture, 0, SpecialUse::Trash);

    announce_all(&mut state, &fixture);

    assert_eq!(state.view, ViewKey::Folder { id: trash });
}

#[test]
fn a_saved_folder_that_is_missing_shows_everything_and_stays_saved() {
    let (fixture, mut state, _) = reopening("No Such Folder");
    let saved = state.settings.last_folder.clone();

    let outcomes = announce_all(&mut state, &fixture);

    assert_eq!(state.view, ViewKey::Everything);
    assert!(state.reader.is_some());
    // GNOME does not save the stand-in view: the folder may be back next time.
    assert_eq!(state.settings.last_folder, saved);
    assert!(
        !outcomes
            .iter()
            .flat_map(|out| &out.effects)
            .any(|effect| matches!(effect, Effect::SaveSettings { .. }))
    );
}

#[test]
fn choosing_a_view_stops_the_wait_for_the_saved_folder() {
    let (fixture, mut state, _) = reopening("Trash");
    state
        .apply_intent(
            Intent::SelectView {
                view: ViewKey::Everything,
            },
            &base(),
        )
        .unwrap();

    announce_all(&mut state, &fixture);

    assert_eq!(state.view, ViewKey::Everything);
}

#[test]
fn a_folder_saved_by_id_is_saved_by_path_once_listed() {
    let session = Session::inbox();

    assert_eq!(saved_path(&session).as_deref(), Some("INBOX"));
}

#[test]
fn a_saved_folder_of_a_removed_account_is_given_up() {
    let (fixture, mut state, _) = reopening("Trash");

    state.apply_event(SyncEvent::AccountRemoved(fixture.accounts[0].id), &base());

    assert_eq!(state.view, ViewKey::Everything);
    assert_eq!(state.settings.last_folder, Some(LastFolder::Everything));
    assert!(!state.folder_work.is_restore_pending());
}

#[test]
fn the_panes_own_menu_creates_in_the_account_on_screen() {
    let (mut session, _) = inbox();
    let account = account(&session);

    let out = choose(&mut session, MenuTarget::Pane, "new");

    assert!(out.commands.is_empty());
    let dialog = editor(&session).expect("the dialog");
    assert_eq!(dialog.title, "New Folder");
    assert_eq!(dialog.location, None);
    assert!(dialog.rows.iter().any(|row| row.label == "Inbox"));
    assert_eq!(session.state.account_on_screen(), Some(account));
}

#[test]
fn no_second_date_delete_is_offered_while_one_runs() {
    let (mut session, inbox) = inbox();
    let other = special_folder(&MockFixture::standard(base()), 0, SpecialUse::Trash);
    delete_before(&mut session, inbox, "2000-01-03").unwrap();

    session.apply(Intent::OpenFolderMenu {
        target: target(other),
    });

    let shown = items(&session);
    assert!(shown.contains(&"-Delete All From Date…".to_string()));
    // Emptying another folder does not wait for it.
    assert!(shown.contains(&"Empty Trash".to_string()), "{shown:?}");
}

#[test]
fn removing_the_account_ends_its_date_delete() {
    let (mut session, inbox) = inbox();
    delete_before(&mut session, inbox, "2000-01-03").unwrap();
    let removed = account(&session);

    session
        .state
        .apply_event(SyncEvent::AccountRemoved(removed), &base());

    // The date delete's toast is gone; only the removal is said.
    assert_eq!(session.toast_texts(), ["Account removed"]);
    let next = special_folder(&MockFixture::standard(base()), 1, SpecialUse::Inbox);
    session.apply(Intent::OpenFolderMenu {
        target: target(next),
    });
    assert!(items(&session).contains(&"Delete All From Date…".to_string()));
}

#[test]
fn a_system_folder_cannot_be_renamed_or_deleted_even_when_asked_directly() {
    let (mut session, inbox) = inbox();

    for intent in [
        Intent::DeleteFolder { folder: inbox },
        Intent::RenameFolder { folder: inbox },
    ] {
        let refused = session.state.apply_intent(intent, &base());
        assert_eq!(refused.unwrap_err(), IntentError::FolderNotAllowed);
    }

    assert!(session.question().is_none());
    assert!(editor(&session).is_none());
}

#[test]
fn a_failed_create_does_not_open_a_folder_of_that_name_later() {
    let (mut session, inbox) = inbox();
    let account = account(&session);
    session.apply(Intent::NewFolder {
        account,
        parent: None,
    });
    let id = editor(&session).expect("the dialog").id;
    session.apply(Intent::AnswerFolderEditor {
        id,
        name: Some("Receipts".into()),
        parent: None,
    });
    session.unsent.clear();
    session.state.apply_event(
        SyncEvent::Error {
            account: Some(account),
            message: "no".into(),
        },
        &base(),
    );

    // Made elsewhere, some time later.
    let mut folders = session.state.account_folders(account).to_vec();
    let mut receipts = folders[0].clone();
    receipts.id = FolderId(9_002);
    receipts.imap_name = "Receipts".into();
    receipts.special = SpecialUse::Other;
    folders.push(receipts);
    session
        .state
        .apply_event(SyncEvent::FoldersUpdated { account, folders }, &base());

    assert_eq!(session.state.view, ViewKey::Folder { id: inbox });
}

#[test]
fn the_pane_menu_over_everything_creates_in_the_first_account() {
    let mut session = Session::new(MockFixture::standard(base()), ViewKey::Everything);

    choose(&mut session, MenuTarget::Pane, "new");

    assert_eq!(editor(&session).expect("the dialog").title, "New Folder");
}

#[test]
fn a_place_the_dialog_does_not_offer_is_refused() {
    let (mut session, _) = inbox();
    let folder = create(&mut session, "Receipts");
    let elsewhere = special_folder(&MockFixture::standard(base()), 1, SpecialUse::Inbox);
    session.apply(Intent::RenameFolder { folder });
    let id = editor(&session).expect("the dialog").id;

    // Another account's folder, and the folder being moved itself.
    for parent in [elsewhere, folder] {
        let refused = session.state.apply_intent(
            Intent::AnswerFolderEditor {
                id,
                name: Some("Bills".into()),
                parent: Some(parent),
            },
            &base(),
        );
        assert_eq!(refused.unwrap_err(), IntentError::FolderNotAllowed);
    }

    assert!(editor(&session).is_some());
}
