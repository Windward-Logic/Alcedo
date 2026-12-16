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
use alcedo_core::{AccountId, Envelope, Folder, FolderId, MessageId, ThreadId};
use alcedo_store::StoreHandle;

/// The refused-at-once address every seeded account points at.
const CLOSED_HOST: &str = "127.0.0.1";
const CLOSED_PORT: u16 = 9;

#[derive(Debug, PartialEq, Eq)]
struct SeedCounts {
    accounts: usize,
    folders: usize,
    messages: usize,
    /// Messages with a parent (`In-Reply-To`).
    replies: usize,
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

/// One row for `set_threading_hdrs`: uid, Message-ID, In-Reply-To, References.
type ThreadingRow = (u32, String, Option<String>, Option<String>);

fn message_id_hdr(envelope: &Envelope) -> String {
    format!("<demo-{}@alcedo.invalid>", envelope.id.0)
}

/// Threading headers for every message, by the demo data's folder id. In a
/// conversation, every later mail answers the earliest one.
fn threading_rows(envelopes: &[Envelope]) -> HashMap<FolderId, Vec<ThreadingRow>> {
    let mut originals: HashMap<(AccountId, ThreadId), &Envelope> = HashMap::new();
    for envelope in envelopes {
        let original = originals
            .entry((envelope.account_id, envelope.thread_id))
            .or_insert(envelope);
        if envelope.date < original.date {
            *original = envelope;
        }
    }
    let mut rows: HashMap<FolderId, Vec<ThreadingRow>> = HashMap::new();
    for envelope in envelopes {
        let original = originals[&(envelope.account_id, envelope.thread_id)];
        let parent = (original.id != envelope.id).then(|| message_id_hdr(original));
        rows.entry(envelope.folder_id).or_default().push((
            envelope.uid,
            message_id_hdr(envelope),
            parent.clone(),
            parent,
        ));
    }
    rows
}

/// Write the threading headers, one call per stored folder. Returns how many
/// messages have a parent.
async fn seed_threading_headers(
    store: &StoreHandle,
    envelopes: &[Envelope],
    folder_ids: &HashMap<FolderId, FolderId>,
) -> Result<usize, SeedError> {
    let mut replies = 0;
    for (demo_folder, rows) in threading_rows(envelopes) {
        let folder = *folder_ids
            .get(&demo_folder)
            .ok_or_else(|| store_err(format!("unknown folder {}", demo_folder.0)))?;
        replies += rows
            .iter()
            .filter(|(_, _, parent, _)| parent.is_some())
            .count();
        store
            .set_threading_hdrs(folder, &rows)
            .await
            .map_err(store_err)?;
    }
    Ok(replies)
}

/// Write the HTML bodies. The store gives each message its own row id, so the
/// rows are looked up by folder and uid, one call per folder.
async fn seed_rich_bodies(
    store: &StoreHandle,
    data: &MockData,
    folder_ids: &HashMap<FolderId, FolderId>,
) -> Result<(), SeedError> {
    let mut by_folder: HashMap<FolderId, HashMap<u32, &MessageId>> = HashMap::new();
    for envelope in &data.envelopes {
        if data.rich.contains_key(&envelope.id) {
            by_folder
                .entry(envelope.folder_id)
                .or_default()
                .insert(envelope.uid, &envelope.id);
        }
    }
    for (demo_folder, demo_ids) in by_folder {
        let folder = *folder_ids
            .get(&demo_folder)
            .ok_or_else(|| store_err(format!("unknown folder {}", demo_folder.0)))?;
        let uids: Vec<u32> = demo_ids.keys().copied().collect();
        let rows = store
            .messages_by_uids(folder, &uids)
            .await
            .map_err(store_err)?;
        for (row_id, uid, _) in rows {
            let rich = &data.rich[demo_ids[&uid]];
            store
                .save_message_body(row_id, Some(&rich.text), Some(&rich.html), None)
                .await
                .map_err(store_err)?;
        }
    }
    Ok(())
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
        replies: 0,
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
        counts.messages += 1;
    }
    seed_rich_bodies(&store, data, &folder_ids).await?;
    counts.replies = seed_threading_headers(&store, &data.envelopes, &folder_ids).await?;
    Ok(counts)
}

/// The demo mail with its one conversation. The replies are added here, not in
/// `MockData::new`, which the mock fixtures and screenshots depend on.
fn demo_data() -> MockData {
    let mut data = MockData::new();
    data.add_conversation_replies();
    data
}

#[tokio::main]
async fn main() {
    let Some(path) = std::env::args_os().nth(1) else {
        eprintln!("usage: seed_demo_db PATH_TO_NEW_MAIL_DB");
        std::process::exit(2);
    };
    match seed(Path::new(&path), &demo_data()).await {
        Ok(c) => println!(
            "seeded {} accounts, {} folders, {} messages, {} replies",
            c.accounts, c.folders, c.messages, c.replies
        ),
        Err(e) => {
            eprintln!("seed_demo_db: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[tokio::test]
    async fn seeded_database_holds_the_demo_accounts_and_messages() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.db");
        let data = demo_data();
        let counts = seed(&path, &data).await.unwrap();
        assert_eq!(counts.accounts, data.accounts.len());
        assert_eq!(counts.messages, MockData::new().envelopes.len() + 2);
        assert_eq!(counts.replies, 2);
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
    async fn rich_messages_keep_their_html_body() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.db");
        let data = demo_data();
        seed(&path, &data).await.unwrap();
        let store = StoreHandle::try_open_path(&path).unwrap();
        let (envelope, rich) = data
            .envelopes
            .iter()
            .find_map(|e| Some((e, data.rich.get(&e.id)?)))
            .unwrap();
        let imap_name = &data.folders[&envelope.account_id]
            .iter()
            .find(|f| f.id == envelope.folder_id)
            .unwrap()
            .imap_name;
        let folder = store
            .list_folders(envelope.account_id)
            .await
            .unwrap()
            .into_iter()
            .find(|f| &f.imap_name == imap_name)
            .unwrap();
        let rows = store
            .messages_by_uids(folder.id, &[envelope.uid])
            .await
            .unwrap();
        let stored = store.get_message(rows[0].0).await.unwrap().unwrap();
        assert_eq!(stored.subject, envelope.subject);
        assert_eq!(stored.body_html.as_deref(), Some(rich.html.as_str()));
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

    #[tokio::test]
    async fn every_seeded_message_has_a_message_id() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.db");
        let data = demo_data();
        seed(&path, &data).await.unwrap();
        let store = StoreHandle::try_open_path(&path).unwrap();
        // Rows and demo ids both run from 1 to the message count, so the demo
        // ids name every row once (though not the same message).
        let mut stored = HashSet::new();
        for envelope in &data.envelopes {
            let message = store.get_message(envelope.id).await.unwrap().unwrap();
            stored.insert(message.message_id_hdr.unwrap());
        }
        assert_eq!(stored, data.envelopes.iter().map(message_id_hdr).collect());
    }

    #[tokio::test]
    async fn replies_point_at_the_original_and_share_its_thread() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.db");
        let data = demo_data();
        seed(&path, &data).await.unwrap();
        let store = StoreHandle::try_open_path(&path).unwrap();
        let reply = data
            .envelopes
            .iter()
            .find(|e| e.subject.starts_with("Re: Team lunch"))
            .unwrap();
        let thread = store
            .thread_messages_all_folders(reply.account_id, reply.thread_id)
            .await
            .unwrap();
        assert_eq!(thread.len(), 3);
        let mut messages = Vec::new();
        for envelope in &thread {
            messages.push(store.get_message(envelope.id).await.unwrap().unwrap());
        }
        let (originals, replies): (Vec<_>, Vec<_>) =
            messages.iter().partition(|m| m.in_reply_to.is_none());
        assert_eq!(originals.len(), 1);
        assert_eq!(originals[0].subject, "Team lunch on Friday?");
        for reply in replies {
            assert_eq!(reply.in_reply_to, originals[0].message_id_hdr);
            assert_eq!(reply.references_hdr, originals[0].message_id_hdr);
        }
    }
}
