//! "Remove Account" through the bridge, on the mock engine: a sign-in again
//! of the removed account stops (its flow is dropped, so a real listener
//! closes), and the message being written moves to another account with no
//! save loop and no error, over many autosave pauses.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use alcedo_app::contract::{Intent, PatchKind, RemoveAnswer};
use alcedo_app::mock_engine::MockFixture;
use alcedo_core::AccountId;

use super::sign_in::{WatchedWait, bob, wait_until_dropped};
use super::{Running, base, settle, start, start_with_sign_in};
use crate::sign_in::SignInSetup;

impl Running {
    /// The account's page, Remove Account, then Remove.
    async fn remove_account(&self, account: AccountId) {
        self.bridge
            .intent(Intent::OpenAccountSettings { account })
            .await
            .unwrap();
        let page = self
            .bridge
            .app_ready()
            .await
            .unwrap()
            .preferences
            .and_then(|prefs| prefs.page)
            .expect("the account's page")
            .id;
        self.bridge
            .intent(Intent::AskRemoveAccount { page })
            .await
            .unwrap();
        self.bridge
            .intent(Intent::AnswerRemoveAccount {
                page,
                answer: RemoveAnswer::Remove,
            })
            .await
            .unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_an_account_drops_its_sign_in_again() {
    let dropped = Arc::new(AtomicBool::new(false));
    let setup = SignInSetup {
        backend: Arc::new(WatchedWait {
            dropped: dropped.clone(),
        }),
        opens_browser: false,
    };
    // Bob must sign in again: the banner offers it.
    let mut app = start_with_sign_in(MockFixture::auth_required(base()), setup);
    let bob = bob(&app.fixture);
    app.wait_for(|kind| match kind {
        PatchKind::AuthRequired { notices } if notices.iter().any(|n| n.account == bob) => Some(()),
        _ => None,
    })
    .await;
    // From the sign-in banner: the account page opened after it does not own
    // the flow, so closing the page alone would not stop it.
    app.bridge
        .intent(Intent::SignInAgain { account: bob })
        .await
        .unwrap();
    app.wait_for_sign_in(Option::is_some).await;

    app.remove_account(bob).await;

    assert_eq!(app.wait_for_sign_in(Option::is_none).await, None);
    wait_until_dropped(&dropped).await;
    let snapshot = app.settle().await;
    assert!(snapshot.accounts.iter().all(|account| account.id != bob));
    assert!(snapshot.sign_ins.is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_message_of_a_removed_account_moves_on_without_a_save_loop_or_an_error() {
    let mut app = start(MockFixture::standard(base()));
    let id = app.compose().await;
    app.subject(id, "Plan").await;
    let account = app
        .bridge
        .app_ready()
        .await
        .unwrap()
        .composer
        .expect("the message")
        .account;

    app.remove_account(account).await;
    settle().await;
    let saves_at_removal = app.recorded.lock().unwrap().local_saves.len();

    // Many long autosave pauses go by with nothing typed.
    let mut main_toasts = HashSet::new();
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        settle().await;
        while let Ok(patch) = app.patches.try_recv() {
            if let PatchKind::Toasts { toasts } = patch.kind {
                main_toasts.extend(toasts.into_iter().map(|toast| toast.text));
            }
        }
    }

    let snapshot = app.bridge.app_ready().await.unwrap();
    let moved = snapshot.composer.expect("still being written");
    assert_eq!(moved.id, id);
    assert_ne!(moved.account, account, "on an account that exists");
    assert_eq!(moved.subject, "Plan");
    assert!(snapshot.accounts.iter().all(|known| known.id != account));
    // "Account removed" is said in the Preferences window, still open.
    assert!(main_toasts.is_empty(), "{main_toasts:?}");
    let saves_after = app.recorded.lock().unwrap().local_saves.len() - saves_at_removal;
    assert!(
        saves_after <= 1,
        "written for the move at most once more, not again and again: {saves_after}"
    );
}
