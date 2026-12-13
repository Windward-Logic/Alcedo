//! The folder pane's account intents. The account switcher (5.11a) is built;
//! the account order, hidden accounts, the "Folders" group and the divider
//! (5.11b) are still refused as not built yet and change nothing.

use super::*;
use crate::contract::{AccountPickerDto, FolderPaneAccounts, SearchScope};

fn picker_of(state: &AppState) -> Option<AccountPickerDto> {
    state.snapshot(0, &base()).account_picker
}

fn current_of(state: &AppState) -> Option<AccountId> {
    picker_of(state).and_then(|picker| picker.current)
}

fn saves(out: &Outcome) -> Vec<&SettingsDto> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::SaveSettings { settings } => Some(settings.as_ref()),
            _ => None,
        })
        .collect()
}

fn picker_patches(out: &Outcome) -> Vec<Option<AccountPickerDto>> {
    out.patches
        .iter()
        .filter_map(|patch| match patch {
            PatchKind::AccountPicker { picker } => Some(picker.clone()),
            _ => None,
        })
        .collect()
}

fn with_layout(
    fixture: &MockFixture,
    layout: FolderPaneAccounts,
    last_account: Option<AccountId>,
) -> AppState {
    state_from(
        fixture,
        SettingsDto {
            folder_pane_accounts: layout,
            last_account,
            message_list_mode: crate::contract::MessageListMode::Flat,
            ..SettingsDto::default()
        },
    )
}

#[test]
fn folder_pane_actions_not_built_yet_are_refused_and_change_nothing() {
    let (fixture, mut state, _) = inbox_state();
    let (alice, bob) = (fixture.accounts[0].id, fixture.accounts[1].id);
    let settings = state.settings().clone();
    for intent in [
        Intent::ReorderAccount {
            account: bob,
            before: alice,
        },
        Intent::SetAccountHidden {
            account: bob,
            hidden: true,
        },
        Intent::ToggleHiddenAccounts,
        Intent::TogglePersonalFolders { account: alice },
        Intent::SetFolderPaneWidth { width: 300 },
    ] {
        let refused = state.apply_intent(intent.clone(), &base());
        assert!(
            matches!(refused, Err(IntentError::NotYet { .. })),
            "{intent:?}: {refused:?}"
        );
    }
    assert_eq!(state.settings(), &settings);
}

#[test]
fn choosing_an_account_opens_its_default_folder_and_saves_it_once() {
    let (fixture, mut state, _) = inbox_state();
    let bob = fixture.accounts[1].id;
    let bob_inbox = inbox_of(&fixture, 1).id;

    let out = state
        .apply_intent(Intent::ChooseAccount { account: bob }, &base())
        .unwrap();

    assert_eq!(state.view, ViewKey::Folder { id: bob_inbox });
    assert!(sent(
        &out,
        UiCommand::SelectFolder {
            folder: bob_inbox,
            mode: alcedo_core::MessageListMode::Flat,
            sync: true,
        }
    ));
    let saves = saves(&out);
    assert_eq!(saves.len(), 1);
    assert_eq!(saves[0].last_account, Some(bob));
    assert_eq!(
        saves[0].last_folder,
        Some(LastFolder::Mailbox {
            account: bob,
            path: inbox_of(&fixture, 1).imap_name.clone(),
        })
    );
    assert_eq!(current_of(&state), Some(bob));
}

#[test]
fn choosing_an_account_from_everything_leaves_everything_for_its_default_folder() {
    let fixture = MockFixture::standard(base());
    let mut state = with_layout(&fixture, FolderPaneAccounts::Picker, None);
    assert_eq!(state.view, ViewKey::Everything);
    let carol = fixture.accounts[2].id;

    state
        .apply_intent(Intent::ChooseAccount { account: carol }, &base())
        .unwrap();

    assert_eq!(
        state.view,
        ViewKey::Folder {
            id: inbox_of(&fixture, 2).id
        }
    );
}

#[test]
fn an_unknown_account_is_refused_and_changes_nothing() {
    let (_, mut state, _) = inbox_state();
    let settings = state.settings().clone();
    let view = state.view;

    let refused = state.apply_intent(
        Intent::ChooseAccount {
            account: AccountId(uuid::Uuid::from_u128(0xdead)),
        },
        &base(),
    );

    assert!(matches!(refused, Err(IntentError::UnknownAccount)));
    assert_eq!(state.settings(), &settings);
    assert_eq!(state.view, view);
}

#[test]
fn choosing_an_account_during_a_search_keeps_the_search_and_the_choice() {
    let (fixture, mut state, _) = inbox_state();
    state
        .apply_intent(
            Intent::Search {
                query: "kickoff".into(),
                scope: SearchScope::Current,
                filter: None,
            },
            &base(),
        )
        .unwrap();
    assert_eq!(state.view, ViewKey::Search);
    let bob = fixture.accounts[1].id;

    let out = state
        .apply_intent(Intent::ChooseAccount { account: bob }, &base())
        .unwrap();

    assert_eq!(state.view, ViewKey::Search);
    assert!(!out.commands.iter().any(|command| matches!(
        command,
        UiCommand::SelectFolder { .. } | UiCommand::SelectUnifiedInbox { .. }
    )));
    assert_eq!(saves(&out).len(), 1);
    assert_eq!(current_of(&state), Some(bob));
}

/// The folders of the account chosen are not in yet: the choice shows at once
/// (it must not snap back to the account of the folder on screen), and the
/// folder opens when its list arrives.
#[test]
fn an_account_without_folders_yet_is_opened_when_they_arrive() {
    let fixture = MockFixture::standard(base());
    let bob = fixture.accounts[1].id;
    let alice_inbox = inbox_of(&fixture, 0).id;
    let mut state = AppState::new(
        config(),
        SettingsDto {
            last_folder: Some(saved(ViewKey::Folder { id: alice_inbox })),
            ..SettingsDto::default()
        },
    );
    announce_accounts(&mut state, &fixture);
    announce_folders(&mut state, &fixture, 0);
    assert_eq!(state.view, ViewKey::Folder { id: alice_inbox });

    let out = state
        .apply_intent(Intent::ChooseAccount { account: bob }, &base())
        .unwrap();

    assert_eq!(state.view, ViewKey::Folder { id: alice_inbox });
    assert_eq!(current_of(&state), Some(bob));
    assert_eq!(saves(&out).len(), 1);
    assert_eq!(saves(&out)[0].last_account, Some(bob));

    let out = announce_folders(&mut state, &fixture, 1);

    assert_eq!(
        state.view,
        ViewKey::Folder {
            id: inbox_of(&fixture, 1).id
        }
    );
    assert!(
        saves(&out)
            .last()
            .is_some_and(|settings| settings.last_account == Some(bob))
    );
}

#[test]
fn a_view_chosen_before_the_folders_arrive_ends_the_wait() {
    let fixture = MockFixture::standard(base());
    let alice_inbox = inbox_of(&fixture, 0).id;
    let bob = fixture.accounts[1].id;
    let mut state = AppState::new(
        config(),
        SettingsDto {
            last_folder: Some(saved(ViewKey::Folder { id: alice_inbox })),
            ..SettingsDto::default()
        },
    );
    announce_accounts(&mut state, &fixture);
    announce_folders(&mut state, &fixture, 0);
    state
        .apply_intent(Intent::ChooseAccount { account: bob }, &base())
        .unwrap();
    state
        .apply_intent(
            Intent::SelectView {
                view: ViewKey::Everything,
            },
            &base(),
        )
        .unwrap();

    announce_folders(&mut state, &fixture, 1);

    assert_eq!(state.view, ViewKey::Everything);
}

#[test]
fn the_current_account_is_the_saved_one_after_a_restart_on_everything() {
    let fixture = MockFixture::standard(base());
    let bob = fixture.accounts[1].id;
    let state = with_layout(&fixture, FolderPaneAccounts::Picker, Some(bob));

    assert_eq!(state.view, ViewKey::Everything);
    assert_eq!(current_of(&state), Some(bob));
}

#[test]
fn a_saved_account_that_is_gone_gives_the_first() {
    let fixture = MockFixture::standard(base());
    let gone = AccountId(uuid::Uuid::from_u128(0xdead));
    let state = with_layout(&fixture, FolderPaneAccounts::Picker, Some(gone));

    assert_eq!(current_of(&state), Some(fixture.accounts[0].id));
}

#[test]
fn removing_the_current_account_moves_the_switcher_to_the_first_left() {
    let fixture = MockFixture::standard(base());
    let (alice, bob) = (fixture.accounts[0].id, fixture.accounts[1].id);
    let mut state = with_layout(&fixture, FolderPaneAccounts::Picker, Some(bob));

    let out = state.apply_event(SyncEvent::AccountRemoved(bob), &base());

    assert_eq!(current_of(&state), Some(alice));
    let sent = picker_patches(&out);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(
        sent[0].as_ref().and_then(|picker| picker.current),
        Some(alice)
    );
}

#[test]
fn no_account_means_no_current_account() {
    let state = AppState::new(
        config(),
        SettingsDto {
            last_account: Some(AccountId(uuid::Uuid::from_u128(7))),
            ..SettingsDto::default()
        },
    );

    assert_eq!(
        picker_of(&state),
        Some(AccountPickerDto {
            current: None,
            caption: None
        })
    );
}

#[test]
fn stacked_needs_two_accounts_so_one_account_uses_the_picker() {
    let fixture = MockFixture::standard(base());
    let mut state = with_layout(&fixture, FolderPaneAccounts::Stacked, None);
    assert_eq!(picker_of(&state), None, "three accounts stack");

    state.apply_event(SyncEvent::AccountRemoved(fixture.accounts[2].id), &base());
    assert_eq!(picker_of(&state), None, "two accounts stack");

    let out = state.apply_event(SyncEvent::AccountRemoved(fixture.accounts[1].id), &base());
    assert_eq!(
        current_of(&state),
        Some(fixture.accounts[0].id),
        "one account: the picker"
    );
    assert_eq!(picker_patches(&out).len(), 1);

    let mut second = fixture.accounts[1].clone();
    second.id = AccountId(uuid::Uuid::from_u128(0xada));
    let out = state.apply_event(SyncEvent::AccountAdded(second), &base());
    assert_eq!(picker_patches(&out), vec![None], "two again: stacked");
}

#[test]
fn the_picker_layout_chosen_in_preferences_reaches_the_screen_at_once() {
    let fixture = MockFixture::standard(base());
    let mut state = with_layout(&fixture, FolderPaneAccounts::Stacked, None);

    let out = state
        .apply_intent(
            Intent::SetSetting {
                change: crate::contract::SettingChange::FolderPaneAccounts(
                    FolderPaneAccounts::Picker,
                ),
            },
            &base(),
        )
        .unwrap();

    assert_eq!(picker_patches(&out).len(), 1);
    assert!(picker_of(&state).is_some());
}

#[test]
fn the_caption_counts_the_accounts_and_names_a_sign_in_problem() {
    let fixture = MockFixture::standard(base());
    let alice = fixture.accounts[0].id;
    let bob = fixture.accounts[1].id;
    let mut state = with_layout(&fixture, FolderPaneAccounts::Picker, Some(alice));
    let caption = |state: &AppState| picker_of(state).unwrap().caption.unwrap();
    assert_eq!(caption(&state).text, "3 accounts");
    assert!(!caption(&state).needs_attention);

    let out = state.apply_event(
        SyncEvent::AuthRequired {
            account: bob,
            message: "Sign in again".into(),
        },
        &base(),
    );

    assert_eq!(caption(&state).text, "Bob Outlook needs sign-in");
    assert!(caption(&state).needs_attention);
    assert_eq!(picker_patches(&out).len(), 1);
}
