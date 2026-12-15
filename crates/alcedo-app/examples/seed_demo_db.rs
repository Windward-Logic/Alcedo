//! Writes the demo mail (`MockData`) into a new database, so the real engine
//! can run against it in end-to-end checks.
//!
//! `cargo run -p alcedo-app --example seed_demo_db -- /path/to/mail.db`
//!
//! Every account's servers are `127.0.0.1` port 9, so a connection fails at
//! once and the app shows its offline banners. An existing file is refused:
//! the seeder never writes into a database somebody already uses.

use std::collections::HashMap;
use std::path::Path;

use alcedo_app::mock::MockData;
use alcedo_core::{Folder, FolderId};
use alcedo_store::StoreHandle;

/// The refused-at-once address every seeded account points at.
const CLOSED_HOST: &str = "127.0.0.1";
const CLOSED_PORT: u16 = 9;

#[derive(Debug, PartialEq, Eq)]
struct SeedCounts {
    accounts: usize,
    folders: usize,
    messages: usize,
}

#[derive(Debug)]
enum SeedError {
    Exists(std::path::PathBuf),
    Store(String),
}

impl std::fmt::Display for SeedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Exists(p) => write!(f, "{} already exists; refusing to seed it", p.display()),
            Self::Store(e) => write!(f, "store error: {e}"),
        }
    }
}

fn store_err(e: impl std::fmt::Display) -> SeedError {
    SeedError::Store(e.to_string())
}

/// Write `data` into a new database at `path`.
async fn seed(path: &Path, data: &MockData) -> Result<SeedCounts, SeedError> {
    if path.exists() {
        return Err(SeedError::Exists(path.to_path_buf()));
    }
    let store = StoreHandle::try_open_path(path).map_err(store_err)?;
    let mut counts = SeedCounts {
        accounts: 0,
        folders: 0,
        messages: 0,
    };
    let mut folder_ids: HashMap<FolderId, FolderId> = HashMap::new();
    for account in &data.accounts {
        let mut account = account.clone();
        account.imap_host = CLOSED_HOST.to_string();
        account.imap_port = CLOSED_PORT;
        account.smtp_host = CLOSED_HOST.to_string();
        account.smtp_port = CLOSED_PORT;
        store.upsert_account(&account).await.map_err(store_err)?;
        counts.accounts += 1;
        // Id 0 makes the store insert the folder and give it its own id.
        let folders: Vec<Folder> = data
            .folders
            .get(&account.id)
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .map(|f| Folder {
                id: FolderId(0),
                ..f.clone()
            })
            .collect();
        let stored = store
            .replace_folders(account.id, &folders)
            .await
            .map_err(store_err)?;
        counts.folders += stored.len();
        // Envelopes name their folder by the demo data's id; the store has chosen its own.
        let demo_folders = data.folders.get(&account.id).map_or(&[][..], Vec::as_slice);
        for demo in demo_folders {
            if let Some(real) = stored.iter().find(|f| f.imap_name == demo.imap_name) {
                folder_ids.insert(demo.id, real.id);
            }
        }
    }
    for envelope in &data.envelopes {
        let mut envelope = envelope.clone();
        envelope.folder_id = *folder_ids.get(&envelope.folder_id).ok_or_else(|| {
            store_err(format!("message {} names an unknown folder", envelope.id.0))
        })?;
        // One call per message: the body argument applies to every envelope in it.
        let body = data.bodies.get(&envelope.id).map(String::as_str);
        store
            .upsert_envelopes(std::slice::from_ref(&envelope), body)
            .await
            .map_err(store_err)?;
        if let Some(rich) = data.rich.get(&envelope.id) {
            store
                .save_message_body(envelope.id, Some(&rich.text), Some(&rich.html), None)
                .await
                .map_err(store_err)?;
        }
        counts.messages += 1;
    }
    Ok(counts)
}

#[tokio::main]
async fn main() {
    let Some(path) = std::env::args_os().nth(1) else {
        eprintln!("usage: seed_demo_db PATH_TO_NEW_MAIL_DB");
        std::process::exit(2);
    };
    match seed(Path::new(&path), &MockData::new()).await {
        Ok(c) => println!(
            "seeded {} accounts, {} folders, {} messages",
            c.accounts, c.folders, c.messages
        ),
        Err(e) => {
            eprintln!("seed_demo_db: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn seeded_database_holds_the_demo_accounts_and_messages() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.db");
        let data = MockData::new();
        let counts = seed(&path, &data).await.unwrap();
        assert_eq!(counts.accounts, data.accounts.len());
        assert_eq!(counts.messages, data.envelopes.len());
        assert_eq!(
            counts.folders,
            data.folders.values().map(Vec::len).sum::<usize>()
        );
        drop(dir);
    }

    #[tokio::test]
    async fn seeded_database_reads_back_through_the_store() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.db");
        let data = MockData::new();
        seed(&path, &data).await.unwrap();
        let store = StoreHandle::try_open_path(&path).unwrap();
        let accounts = store.list_accounts().await.unwrap();
        assert_eq!(accounts.len(), data.accounts.len());
        assert!(
            accounts
                .iter()
                .all(|a| a.imap_host == CLOSED_HOST && a.imap_port == CLOSED_PORT)
        );
        let ids: Vec<_> = data.envelopes.iter().map(|e| e.id).collect();
        assert_eq!(store.envelopes_by_ids(&ids).await.unwrap().len(), ids.len());
        let first = &data.envelopes[0];
        let stored = store.get_message(first.id).await.unwrap().unwrap();
        assert!(stored.body_text.is_some() || stored.body_html.is_some());
    }

    #[tokio::test]
    async fn seeder_refuses_an_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.db");
        std::fs::write(&path, b"not yours").unwrap();
        let err = seed(&path, &MockData::new()).await.unwrap_err();
        assert!(matches!(err, SeedError::Exists(_)));
        assert_eq!(std::fs::read(&path).unwrap(), b"not yours");
    }
}
