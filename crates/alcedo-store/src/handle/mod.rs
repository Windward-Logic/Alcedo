//! Store handle, writer thread, and read-only reader thread (P2).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread;

use tokio::sync::oneshot;

use alcedo_core::{
    Account, AccountId, AccountIdentity, AccountSignature, Address, Contact, ContactDraft,
    ContactGroup, ContactId, Conversation, Envelope, Folder, FolderId, GroupDraft, GroupId,
    IdentityId, MessageId, MessageRule, PgpPeerInfo, PgpStatus, QueuedSend, QueuedSendId, Result,
    RoutingHeaders, RuleExecution, RuleId, SmtpEnvelopePolicy, Snippet, SnippetId, ThreadId,
};

use crate::lock::StoreLock;
use crate::schema;
use crate::{AttachmentMeta, MessageLocator, StoreError, StoreResult, StoredMessage, map_core_err};

mod accounts;
mod attachments;
mod contacts;
mod dispatch;
mod extension;
mod folders;
mod identities;
mod messages;
mod pgp;
mod queued_sends;
mod remote_images;
mod requests;
mod rules;
mod search;
mod signatures;
mod snippets;

use self::dispatch::{dispatch_read, dispatch_write};
use self::requests::{ReadRequest, WriteRequest};

type MessageUidRow = (MessageId, u32, Option<String>);

struct Queued<T> {
    enqueued_at: std::time::Instant,
    kind: &'static str,
    req: T,
}

struct WriterState {
    conn: rusqlite::Connection,
    attachments_dir: PathBuf,
}

struct ReaderState {
    conn: rusqlite::Connection,
    attachments_dir: PathBuf,
}

fn spawn_writer(
    conn: rusqlite::Connection,
    attachments_dir: PathBuf,
) -> mpsc::Sender<Queued<WriteRequest>> {
    let (tx, rx) = mpsc::channel::<Queued<WriteRequest>>();
    thread::Builder::new()
        .name("alcedo-store-writer".to_string())
        .spawn(move || {
            let mut state = WriterState {
                conn,
                attachments_dir,
            };
            while let Ok(queued) = rx.recv() {
                let queue_ms = queued.enqueued_at.elapsed().as_secs_f64() * 1000.0;
                let started = std::time::Instant::now();
                dispatch_write(&mut state, queued.req);
                tracing::debug!(
                    lane = "writer",
                    kind = queued.kind,
                    queue_ms,
                    exec_ms = started.elapsed().as_secs_f64() * 1000.0,
                    "store request"
                );
            }
        })
        .expect("spawn alcedo-store-writer");
    tx
}

fn spawn_reader(
    conn: rusqlite::Connection,
    attachments_dir: PathBuf,
) -> mpsc::Sender<Queued<ReadRequest>> {
    let (tx, rx) = mpsc::channel::<Queued<ReadRequest>>();
    thread::Builder::new()
        .name("alcedo-store-reader".to_string())
        .spawn(move || {
            let mut reader = ReaderState {
                conn,
                attachments_dir,
            };
            while let Ok(queued) = rx.recv() {
                let queue_ms = queued.enqueued_at.elapsed().as_secs_f64() * 1000.0;
                let started = std::time::Instant::now();
                dispatch_read(&mut reader, queued.req);
                tracing::debug!(
                    lane = "reader",
                    kind = queued.kind,
                    queue_ms,
                    exec_ms = started.elapsed().as_secs_f64() * 1000.0,
                    "store request"
                );
            }
        })
        .expect("spawn alcedo-store-reader");
    tx
}

fn xdg_alcedo_dir() -> StoreResult<PathBuf> {
    let base = directories::BaseDirs::new()
        .ok_or_else(|| StoreError::Other("could not resolve XDG base directories".to_string()))?;
    // `data_local_dir`, not `data_dir`: on Windows the second is the roaming
    // profile, which some offices sync between machines, and a mail database
    // does not belong there. On Linux both are `~/.local/share`.
    Ok(base.data_local_dir().join("alcedo"))
}

/// The attachment blobs of a database live beside it, whatever opened it.
/// For the default database (`xdg_alcedo_dir()/mail.db`) that is the user's
/// own `attachments` folder; for any other path (`ALCEDO_DB`, a test's
/// temporary folder) it is that path's folder, so such a store never writes
/// to, secures or deletes from the user's real attachments.
fn attachments_dir_for_db(db_path: &Path) -> PathBuf {
    db_path
        .parent()
        .map(|p| p.join("attachments"))
        .unwrap_or_else(|| PathBuf::from("attachments"))
}

async fn send_read<T, F>(tx: &mpsc::Sender<Queued<ReadRequest>>, build: F) -> Result<T>
where
    F: FnOnce(oneshot::Sender<StoreResult<T>>) -> ReadRequest,
{
    let (resp_tx, resp_rx) = oneshot::channel();
    let req = build(resp_tx);
    tx.send(Queued {
        enqueued_at: std::time::Instant::now(),
        kind: req.kind(),
        req,
    })
    .map_err(|e| map_core_err(StoreError::Other(e.to_string())))?;
    let inner = resp_rx
        .await
        .map_err(|e| map_core_err(StoreError::Other(e.to_string())))?;
    inner.map_err(map_core_err)
}

async fn send_write<T, F>(tx: &mpsc::Sender<Queued<WriteRequest>>, build: F) -> Result<T>
where
    F: FnOnce(oneshot::Sender<StoreResult<T>>) -> WriteRequest,
{
    let (resp_tx, resp_rx) = oneshot::channel();
    let req = build(resp_tx);
    tx.send(Queued {
        enqueued_at: std::time::Instant::now(),
        kind: req.kind(),
        req,
    })
    .map_err(|e| map_core_err(StoreError::Other(e.to_string())))?;
    let inner = resp_rx
        .await
        .map_err(|e| map_core_err(StoreError::Other(e.to_string())))?;
    inner.map_err(map_core_err)
}

/// Async handle to the dedicated SQLite writer and read-only reader threads.
#[derive(Clone)]
pub struct StoreHandle {
    write_tx: mpsc::Sender<Queued<WriteRequest>>,
    read_tx: mpsc::Sender<Queued<ReadRequest>>,
    /// Keeps the database lock until the last clone is dropped.
    _lock: Arc<StoreLock>,
}

impl StoreHandle {
    pub fn open_xdg() -> Result<Self> {
        Self::try_open_xdg().map_err(map_core_err)
    }

    /// Like [`Self::open_xdg`], but keeps the typed error so callers can tell
    /// [`StoreError::AlreadyOpen`] from other failures.
    pub fn try_open_xdg() -> StoreResult<Self> {
        let db_path = if let Ok(path) = std::env::var("ALCEDO_DB") {
            PathBuf::from(path)
        } else {
            xdg_alcedo_dir()?.join("mail.db")
        };
        Self::try_open_path(&db_path)
    }

    pub fn open_path(p: &Path) -> Result<Self> {
        Self::try_open_path(p).map_err(map_core_err)
    }

    /// Like [`Self::open_path`], but keeps the typed error.
    pub fn try_open_path(p: &Path) -> StoreResult<Self> {
        // Lock first: opening SQLite runs migrations, which another running
        // app must not see us start halfway.
        let lock = StoreLock::acquire(p)?;
        let writer_conn = schema::open_connection(p)?;
        let reader_conn = schema::open_reader(p)?;
        let attachments_dir = attachments_dir_for_db(p);
        if let Err(err) = crate::attachments::secure_attachments_dir(&attachments_dir) {
            tracing::warn!(?err, "could not restrict attachment directory permissions");
        }
        let write_tx = spawn_writer(writer_conn, attachments_dir.clone());
        let read_tx = spawn_reader(reader_conn, attachments_dir);
        Ok(Self {
            write_tx,
            read_tx,
            _lock: Arc::new(lock),
        })
    }
}

#[cfg(test)]
mod lock_tests {
    use super::*;

    #[test]
    fn second_open_of_same_db_is_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = dir.path().join("mail.db");
        let _first = StoreHandle::try_open_path(&db).expect("first open");
        let second = StoreHandle::try_open_path(&db);
        assert!(matches!(second, Err(StoreError::AlreadyOpen { .. })));
    }

    #[test]
    fn a_store_on_another_path_keeps_its_attachments_beside_it() {
        let db = Path::new("/nowhere/alcedo-test-profile/mail.db");
        assert_eq!(
            attachments_dir_for_db(db),
            Path::new("/nowhere/alcedo-test-profile/attachments")
        );
    }

    #[test]
    fn lock_is_released_when_handle_dropped() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = dir.path().join("mail.db");
        let first = StoreHandle::try_open_path(&db).expect("first open");
        let clone = first.clone();
        drop(first);
        // A clone still holds the lock.
        assert!(StoreHandle::try_open_path(&db).is_err());
        drop(clone);
        StoreHandle::try_open_path(&db).expect("open again after every handle dropped");
    }
}
