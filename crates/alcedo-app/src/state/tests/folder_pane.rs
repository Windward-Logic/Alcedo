//! The folder pane's account intents (5.4a seam): the account picker, the
//! account order, hidden accounts, the "Folders" group and the divider are
//! refused as not built yet, and change nothing. 5.11a/b grow this file.

use super::*;

#[test]
fn folder_pane_actions_not_built_yet_are_refused_and_change_nothing() {
    let (fixture, mut state, _) = inbox_state();
    let (alice, bob) = (fixture.accounts[0].id, fixture.accounts[1].id);
    let settings = state.settings().clone();
    for intent in [
        Intent::ChooseAccount { account: bob },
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
