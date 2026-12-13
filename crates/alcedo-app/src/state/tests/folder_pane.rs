//! The folder pane's account intents: the account switcher (5.11a); the
//! account order, hidden accounts, the "Folders" group, the divider, and
//! what a removed account or a stale `last-account` leaves (5.11b).

use super::*;
use crate::contract::{
    AccountPickerDto, FolderPaneAccounts, FolderPaneDto, FolderTreeDto, HiddenAccountsDto,
    SearchScope,
};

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

// --- 5.11b: what an account's removal and a stale `last-account` leave ---

#[test]
fn removing_an_account_drops_it_from_the_order_hidden_and_collapsed_lists() {
    let fixture = MockFixture::standard(base());
    let (alice, bob, carol) = (
        fixture.accounts[0].id,
        fixture.accounts[1].id,
        fixture.accounts[2].id,
    );
    let folder = |account, path: &str| crate::contract::FolderPath {
        account,
        path: path.to_string(),
    };
    let mut state = state_from(
        &fixture,
        SettingsDto {
            account_order: vec![carol, bob, alice],
            hidden_accounts: vec![bob],
            collapsed_accounts: vec![alice, bob],
            collapsed_personal_folders: vec![bob, carol],
            collapsed_folders: vec![folder(bob, "Projects"), folder(alice, "Projects")],
            message_list_mode: crate::contract::MessageListMode::Flat,
            ..SettingsDto::default()
        },
    );

    let out = state.apply_event(SyncEvent::AccountRemoved(bob), &base());

    let settings = state.settings();
    assert_eq!(settings.account_order, [carol, alice]);
    assert!(settings.hidden_accounts.is_empty());
    assert_eq!(settings.collapsed_accounts, [alice]);
    assert_eq!(settings.collapsed_personal_folders, [carol]);
    assert_eq!(settings.collapsed_folders, [folder(alice, "Projects")]);
    let saved = saves(&out);
    let last = saved.last().expect("the pruned lists are saved");
    assert_eq!(last.account_order, [carol, alice]);
    assert!(last.hidden_accounts.is_empty());
}

#[test]
fn a_saved_account_that_is_gone_is_replaced_once_every_account_is_known() {
    let fixture = MockFixture::standard(base());
    let gone = AccountId(uuid::Uuid::from_u128(0xdead));
    let mut state = AppState::new(
        config(),
        SettingsDto {
            last_account: Some(gone),
            ..SettingsDto::default()
        },
    );
    for account in &fixture.accounts {
        state.apply_event(SyncEvent::AccountAdded(account.clone()), &base());
    }
    // While accounts arrive the saved one may still be on its way.
    assert_eq!(state.settings().last_account, Some(gone));

    let (account, folders) = &fixture.folders[0];
    let out = state.apply_event(
        SyncEvent::FoldersUpdated {
            account: *account,
            folders: folders.clone(),
        },
        &base(),
    );

    let first = fixture.accounts[0].id;
    assert_eq!(state.settings().last_account, Some(first));
    assert!(
        saves(&out)
            .iter()
            .any(|saved| saved.last_account == Some(first))
    );
}

#[test]
fn a_saved_account_that_arrives_last_is_kept() {
    let fixture = MockFixture::standard(base());
    let carol = fixture.accounts[2].id;
    let state = with_layout(&fixture, FolderPaneAccounts::Stacked, Some(carol));

    assert_eq!(state.settings().last_account, Some(carol));
}

// --- 5.11b: account order ---

fn pane_of(state: &AppState) -> FolderPaneDto {
    state.snapshot(0, &base()).folder_pane
}

fn tree_of(state: &AppState, account: AccountId) -> FolderTreeDto {
    state
        .snapshot(0, &base())
        .folder_trees
        .into_iter()
        .find(|tree| tree.account == account)
        .expect("the account's tree")
}

fn names(nodes: &[crate::contract::FolderNodeDto]) -> Vec<&str> {
    nodes.iter().map(|node| node.name.as_str()).collect()
}

fn ids_of(accounts: &[crate::contract::AccountDto]) -> Vec<AccountId> {
    accounts.iter().map(|account| account.id).collect()
}

fn stacked(fixture: &MockFixture) -> AppState {
    with_layout(fixture, FolderPaneAccounts::Stacked, None)
}

#[test]
fn a_heading_dropped_on_another_goes_in_front_and_the_order_is_saved() {
    let fixture = MockFixture::standard(base());
    let (alice, bob, carol) = (
        fixture.accounts[0].id,
        fixture.accounts[1].id,
        fixture.accounts[2].id,
    );
    let mut state = stacked(&fixture);

    let out = state
        .apply_intent(
            Intent::ReorderAccount {
                account: carol,
                before: alice,
            },
            &base(),
        )
        .unwrap();

    assert_eq!(state.settings().account_order, [carol, alice, bob]);
    assert_eq!(pane_of(&state).shown, [carol, alice, bob]);
    let saved = saves(&out);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].account_order, [carol, alice, bob]);

    // Downwards too: Carol onto Bob lands in front of Bob.
    state
        .apply_intent(
            Intent::ReorderAccount {
                account: carol,
                before: bob,
            },
            &base(),
        )
        .unwrap();
    assert_eq!(state.settings().account_order, [alice, carol, bob]);
}

#[test]
fn a_reorder_sends_again_everything_listed_in_account_order() {
    let fixture = MockFixture::standard(base());
    let (alice, carol) = (fixture.accounts[0].id, fixture.accounts[2].id);
    let mut state = stacked(&fixture);

    let out = state
        .apply_intent(
            Intent::ReorderAccount {
                account: carol,
                before: alice,
            },
            &base(),
        )
        .unwrap();

    let fresh = state.snapshot(0, &base());
    let mut accounts = None;
    let mut unread = None;
    let mut notices = None;
    let mut pane = None;
    for patch in &out.patches {
        match patch {
            PatchKind::Accounts { accounts: sent } => accounts = Some(sent.clone()),
            PatchKind::Unread { unread: sent } => unread = Some(sent.clone()),
            PatchKind::AuthRequired { notices: sent } => notices = Some(sent.clone()),
            PatchKind::FolderPane { pane: sent } => pane = Some(sent.clone()),
            _ => {}
        }
    }
    assert_eq!(
        ids_of(&accounts.expect("accounts sent")),
        ids_of(&fresh.accounts)
    );
    assert_eq!(ids_of(&fresh.accounts)[0], carol);
    assert_eq!(unread.expect("unread sent"), fresh.unread);
    assert_eq!(notices.expect("notices sent"), fresh.auth_required);
    assert_eq!(pane.expect("pane sent"), fresh.folder_pane);
}

#[test]
fn the_saved_order_is_the_pickers_order_too() {
    let fixture = MockFixture::standard(base());
    let (alice, carol) = (fixture.accounts[0].id, fixture.accounts[2].id);
    let mut state = with_layout(&fixture, FolderPaneAccounts::Picker, None);

    state
        .apply_intent(
            Intent::ReorderAccount {
                account: carol,
                before: alice,
            },
            &base(),
        )
        .unwrap();

    // The switcher's rows are the snapshot's accounts, and with no saved
    // account its current one is the first of them.
    let snapshot = state.snapshot(0, &base());
    assert_eq!(ids_of(&snapshot.accounts)[0], carol);
    assert_eq!(current_of(&state), Some(carol));
}

#[test]
fn a_heading_dropped_on_itself_changes_nothing_and_an_unknown_one_is_refused() {
    let fixture = MockFixture::standard(base());
    let alice = fixture.accounts[0].id;
    let gone = AccountId(uuid::Uuid::from_u128(0xdead));
    let mut state = stacked(&fixture);

    let out = state
        .apply_intent(
            Intent::ReorderAccount {
                account: alice,
                before: alice,
            },
            &base(),
        )
        .unwrap();
    assert!(saves(&out).is_empty());
    assert!(out.patches.is_empty());

    for intent in [
        Intent::ReorderAccount {
            account: gone,
            before: alice,
        },
        Intent::ReorderAccount {
            account: alice,
            before: gone,
        },
    ] {
        assert!(matches!(
            state.apply_intent(intent, &base()),
            Err(IntentError::UnknownAccount)
        ));
    }
    assert!(state.settings().account_order.is_empty());
}

// --- 5.11b: hidden accounts ---

#[test]
fn a_hidden_account_moves_under_hidden_accounts_and_is_saved() {
    let fixture = MockFixture::standard(base());
    let (alice, bob, carol) = (
        fixture.accounts[0].id,
        fixture.accounts[1].id,
        fixture.accounts[2].id,
    );
    let mut state = stacked(&fixture);

    let out = state
        .apply_intent(
            Intent::SetAccountHidden {
                account: bob,
                hidden: true,
            },
            &base(),
        )
        .unwrap();

    let pane = pane_of(&state);
    assert_eq!(pane.shown, [alice, carol]);
    let area = pane.hidden.expect("the hidden area");
    assert_eq!(area.label, "Hidden Accounts (1)");
    assert_eq!(area.accounts, [bob]);
    assert!(!area.expanded);
    assert_eq!(area.tooltip, "Show hidden accounts");
    assert_eq!(saves(&out).len(), 1);
    assert_eq!(saves(&out)[0].hidden_accounts, [bob]);
    assert!(out.patches.iter().any(
        |patch| matches!(patch, PatchKind::FolderPane { pane } if pane.shown == [alice, carol])
    ));

    // Hiding it again changes nothing.
    let again = state
        .apply_intent(
            Intent::SetAccountHidden {
                account: bob,
                hidden: true,
            },
            &base(),
        )
        .unwrap();
    assert!(saves(&again).is_empty());
}

#[test]
fn the_hidden_area_opens_and_closes_when_its_last_account_is_unhidden() {
    let fixture = MockFixture::standard(base());
    let bob = fixture.accounts[1].id;
    let mut state = stacked(&fixture);
    let hide = |hidden| Intent::SetAccountHidden {
        account: bob,
        hidden,
    };

    state.apply_intent(hide(true), &base()).unwrap();
    let out = state
        .apply_intent(Intent::ToggleHiddenAccounts, &base())
        .unwrap();
    let area = pane_of(&state).hidden.expect("the hidden area");
    assert!(area.expanded);
    assert_eq!(area.tooltip, "Collapse hidden accounts");
    // Open or closed lasts for the run only, as in GNOME.
    assert!(saves(&out).is_empty());

    state.apply_intent(hide(false), &base()).unwrap();
    assert_eq!(pane_of(&state).hidden, None);
    assert!(state.settings().hidden_accounts.is_empty());

    // Hidden again later, the area starts closed.
    state.apply_intent(hide(true), &base()).unwrap();
    assert!(!pane_of(&state).hidden.expect("the area").expanded);
}

#[test]
fn with_no_hidden_account_the_area_toggle_does_nothing() {
    let fixture = MockFixture::standard(base());
    let bob = fixture.accounts[1].id;
    let mut state = stacked(&fixture);

    let out = state
        .apply_intent(Intent::ToggleHiddenAccounts, &base())
        .unwrap();
    assert!(out.patches.is_empty());

    state
        .apply_intent(
            Intent::SetAccountHidden {
                account: bob,
                hidden: true,
            },
            &base(),
        )
        .unwrap();
    assert!(!pane_of(&state).hidden.expect("the area").expanded);
}

#[test]
fn the_closed_hidden_area_counts_its_accounts_inbox_unread() {
    let fixture = MockFixture::standard(base());
    let (bob, carol) = (fixture.accounts[1].id, fixture.accounts[2].id);
    let mut state = stacked(&fixture);
    state.unread.insert(bob, (4, 9));
    state.unread.insert(carol, (3, 3));
    for account in [bob, carol] {
        state
            .apply_intent(
                Intent::SetAccountHidden {
                    account,
                    hidden: true,
                },
                &base(),
            )
            .unwrap();
    }

    let area = pane_of(&state).hidden.expect("the area");
    assert_eq!(area.label, "Hidden Accounts (2)");
    assert_eq!(area.accounts, [bob, carol]);
    assert_eq!(area.unread, 7);
}

#[test]
fn hiding_an_unknown_account_is_refused() {
    let fixture = MockFixture::standard(base());
    let mut state = stacked(&fixture);
    let refused = state.apply_intent(
        Intent::SetAccountHidden {
            account: AccountId(uuid::Uuid::from_u128(0xdead)),
            hidden: true,
        },
        &base(),
    );
    assert!(matches!(refused, Err(IntentError::UnknownAccount)));
    assert!(state.settings().hidden_accounts.is_empty());
}

#[test]
fn removing_the_last_hidden_account_closes_its_area() {
    let fixture = MockFixture::standard(base());
    let (bob, carol) = (fixture.accounts[1].id, fixture.accounts[2].id);
    let mut state = stacked(&fixture);
    state
        .apply_intent(
            Intent::SetAccountHidden {
                account: bob,
                hidden: true,
            },
            &base(),
        )
        .unwrap();
    state
        .apply_intent(Intent::ToggleHiddenAccounts, &base())
        .unwrap();

    state.apply_event(SyncEvent::AccountRemoved(bob), &base());
    assert_eq!(pane_of(&state).hidden, None);

    state
        .apply_intent(
            Intent::SetAccountHidden {
                account: carol,
                hidden: true,
            },
            &base(),
        )
        .unwrap();
    assert!(!pane_of(&state).hidden.expect("the area").expanded);
}

// --- 5.11b: the "Folders" group ---

#[test]
fn an_accounts_own_folders_are_grouped_under_folders_after_the_system_ones() {
    let fixture = MockFixture::standard(base());
    let (alice, bob) = (fixture.accounts[0].id, fixture.accounts[1].id);
    let state = stacked(&fixture);

    let tree = tree_of(&state, alice);
    assert_eq!(
        names(&tree.nodes),
        ["Inbox", "Trash", "[Gmail]", "Drafts", "Sent", "Junk"]
    );
    let group = tree.personal.expect("Alice's Folders group");
    assert_eq!(group.label, "Folders");
    assert!(group.expanded);
    assert_eq!(group.tooltip, "Collapse folders");
    assert_eq!(names(&group.nodes), ["Projects", "Home", "Work"]);
    assert_eq!(group.nodes[0].depth, 0);
    assert_eq!(group.nodes[1].depth, 1);
    assert!(tree_of(&state, bob).personal.is_none());
}

#[test]
fn the_folders_group_closes_with_its_unread_and_is_saved() {
    let fixture = MockFixture::standard(base());
    let alice = fixture.accounts[0].id;
    let mut state = stacked(&fixture);
    let unread_inside: u32 = tree_of(&state, alice)
        .personal
        .expect("the group")
        .nodes
        .iter()
        .map(|node| node.unread)
        .sum();

    let out = state
        .apply_intent(Intent::TogglePersonalFolders { account: alice }, &base())
        .unwrap();

    let sent = out.patches.iter().find_map(|patch| match patch {
        PatchKind::FolderTree { tree } if tree.account == alice => tree.personal.clone(),
        _ => None,
    });
    let group = sent.expect("the tree is sent with its group");
    assert!(!group.expanded);
    assert_eq!(group.tooltip, "Expand folders");
    assert_eq!(group.unread, unread_inside);
    assert_eq!(saves(&out).len(), 1);
    assert_eq!(saves(&out)[0].collapsed_personal_folders, [alice]);

    state
        .apply_intent(Intent::TogglePersonalFolders { account: alice }, &base())
        .unwrap();
    assert!(tree_of(&state, alice).personal.expect("the group").expanded);
    assert!(state.settings().collapsed_personal_folders.is_empty());
}

#[test]
fn the_folders_group_of_an_unknown_account_is_refused() {
    let fixture = MockFixture::standard(base());
    let mut state = stacked(&fixture);
    let refused = state.apply_intent(
        Intent::TogglePersonalFolders {
            account: AccountId(uuid::Uuid::from_u128(0xdead)),
        },
        &base(),
    );
    assert!(matches!(refused, Err(IntentError::UnknownAccount)));
    assert!(state.settings().collapsed_personal_folders.is_empty());
}

// --- 5.11b: the divider ---

fn width_after(state: &mut AppState, width: u32) -> Outcome {
    state
        .apply_intent(Intent::SetFolderPaneWidth { width }, &base())
        .unwrap()
}

#[test]
fn a_divider_drag_past_the_edge_stops_at_560_and_is_saved_once() {
    let fixture = MockFixture::standard(base());
    let mut state = stacked(&fixture);
    assert_eq!(
        (pane_of(&state).min_width, pane_of(&state).max_width),
        (180, 560)
    );

    let out = width_after(&mut state, 900);

    assert_eq!(state.settings().folder_pane_width, 560);
    assert_eq!(saves(&out).len(), 1);
    assert_eq!(saves(&out)[0].folder_pane_width, 560);
    assert!(out.patches.iter().any(|patch| matches!(
        patch,
        PatchKind::Settings { settings } if settings.folder_pane_width == 560
    )));
}

#[test]
fn a_divider_drag_below_the_edge_stops_at_180_and_the_same_width_saves_nothing() {
    let fixture = MockFixture::standard(base());
    let mut state = stacked(&fixture);

    width_after(&mut state, 20);
    assert_eq!(state.settings().folder_pane_width, 180);

    let out = width_after(&mut state, 0);
    assert!(saves(&out).is_empty());
    assert!(out.patches.is_empty());

    width_after(&mut state, 312);
    assert_eq!(state.settings().folder_pane_width, 312);
}

#[test]
fn hidden_accounts_dto_is_none_when_nothing_is_hidden() {
    let fixture = MockFixture::standard(base());
    let state = stacked(&fixture);
    let pane = pane_of(&state);
    assert_eq!(pane.hidden, None::<HiddenAccountsDto>);
    assert_eq!(pane.shown.len(), 3);
}
