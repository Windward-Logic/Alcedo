//! Removing an account deletes its secrets, through the engine's own command
//! path (`runtime.rs` `remove_account`), on the memory store.
//!
//! This file is its own test process, so the memory store installed first
//! here is the only store any secret call in it can reach: the system keyring
//! is never asked. The engine runs on a throwaway database and gets no
//! account worker, so nothing connects anywhere.

use std::time::Duration;

use alcedo_core::{Account, AccountId, AuthMethod, OAuthProvider, SyncEvent, UiCommand};
use alcedo_oauth::secrets::{self, MemoryStore, SecretKind};
use alcedo_store::StoreHandle;
use alcedo_sync::{SyncExtensions, SyncRuntime};
use uuid::Uuid;

const ALL_KINDS: [SecretKind; 6] = [
    SecretKind::Password,
    SecretKind::SmtpPassword,
    SecretKind::RefreshToken,
    SecretKind::AccessToken,
    SecretKind::PgpSecretKey,
    SecretKind::PgpPassphrase,
];

fn account(id: Uuid, email: &str) -> Account {
    Account {
        id: AccountId(id),
        email: email.to_string(),
        username: email.to_string(),
        split_credentials: false,
        smtp_username: String::new(),
        display_name: email.to_string(),
        sender_name: String::new(),
        imap_host: "imap.example.com".to_string(),
        imap_port: 993,
        smtp_host: "smtp.example.com".to_string(),
        smtp_port: 465,
        smtp_starttls: false,
        auth: AuthMethod::OAuth2 {
            provider: OAuthProvider::Google,
        },
        accent_color: "#3584e4".to_string(),
        avatar_text: "RM".to_string(),
        avatar_image: Vec::new(),
    }
}

/// The next `AccountRemoved` the engine sends.
async fn removed(events: &flume::Receiver<SyncEvent>) -> AccountId {
    loop {
        let event = tokio::time::timeout(Duration::from_secs(10), events.recv_async())
            .await
            .expect("the engine answered in time")
            .expect("the engine is running");
        if let SyncEvent::AccountRemoved(id) = event {
            return id;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn removing_an_account_deletes_every_secret_it_had_and_no_other() {
    secrets::install(Box::new(MemoryStore::new())).expect("nothing else picked a store first");
    assert_eq!(
        secrets::store_in_use(),
        Some("memory"),
        "only the memory store may be reached here"
    );

    let dir = tempfile::tempdir().expect("temp dir");
    let store = StoreHandle::open_path(&dir.path().join("mail.db")).expect("store");
    let (events_tx, events) = flume::unbounded();
    let (commands_tx, commands) = flume::unbounded();
    SyncRuntime::start(
        tokio::runtime::Handle::current(),
        store.clone(),
        events_tx,
        commands,
        commands_tx.clone(),
        SyncExtensions::default(),
        true,
    );
    // Commands are taken only after start-up, which spawns a worker for every
    // stored account. Once this answer is back, an account stored now gets
    // no worker, so nothing tries to connect.
    let stranger = AccountId(Uuid::new_v4());
    commands_tx
        .send(UiCommand::RemoveAccount(stranger))
        .unwrap();
    assert_eq!(removed(&events).await, stranger);

    let gone = account(Uuid::new_v4(), "gone@example.com");
    let kept = account(Uuid::new_v4(), "kept@example.com");
    for owner in [&gone, &kept] {
        store.upsert_account(owner).await.expect("account stored");
        for kind in ALL_KINDS {
            secrets::store_secret(owner.id.0, &owner.email, kind, "secret-value")
                .await
                .expect("secret stored");
        }
    }

    commands_tx.send(UiCommand::RemoveAccount(gone.id)).unwrap();
    assert_eq!(removed(&events).await, gone.id);

    for kind in ALL_KINDS {
        assert_eq!(
            secrets::get_secret(gone.id.0, kind).await.unwrap(),
            None,
            "{kind:?} of the removed account"
        );
        assert!(
            secrets::get_secret(kept.id.0, kind)
                .await
                .unwrap()
                .is_some(),
            "{kind:?} of the other account stays"
        );
    }
    let left: Vec<AccountId> = store
        .list_accounts()
        .await
        .unwrap()
        .into_iter()
        .map(|account| account.id)
        .collect();
    assert_eq!(left, [kept.id]);
}
