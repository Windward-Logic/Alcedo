//! Generating and importing an OpenPGP key through the engine's own command
//! path (`runtime.rs` → `pgp.rs`): the secret key and its passphrase land in
//! the secret store and nowhere else. Not in the database file (nor its
//! journal), not in an event, not in an error text, not in a log line of any
//! level.
//!
//! This file is its own test process, so the recording store installed first
//! here is the only store any secret call in it can reach: the system keyring
//! is never asked. The key is made by the engine in this run (a throwaway
//! test key); the database is in a temporary folder; no account gets a worker,
//! so nothing connects anywhere.

use std::collections::HashMap;
use std::future::Future;
use std::io::Write;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use alcedo_core::{
    Account, AccountId, AuthMethod, PgpAccountState, Result, SecretText, SyncEvent, UiCommand,
};
use alcedo_oauth::secrets::{self, SecretKind, SecretStore};
use alcedo_store::StoreHandle;
use alcedo_sync::{SyncExtensions, SyncRuntime};
use uuid::Uuid;

const PASSPHRASE: &str = "test-only passphrase for task 7.3";
const WRONG_PASSPHRASE: &str = "test-only wrong passphrase";
const NOT_A_KEY: &str = "test-only text that is not an OpenPGP key";
const WAIT: Duration = Duration::from_secs(60);

type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A secret store that keeps what it is given, for the test to read back.
#[derive(Clone, Default)]
struct RecordingStore {
    values: Arc<Mutex<HashMap<(Uuid, SecretKind), String>>>,
}

impl RecordingStore {
    fn value(&self, owner: AccountId, kind: SecretKind) -> Option<String> {
        self.values.lock().unwrap().get(&(owner.0, kind)).cloned()
    }
}

impl SecretStore for RecordingStore {
    fn name(&self) -> &'static str {
        "recording"
    }

    fn store<'a>(
        &'a self,
        owner_id: Uuid,
        _email: &'a str,
        kind: SecretKind,
        value: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        self.values
            .lock()
            .unwrap()
            .insert((owner_id, kind), value.to_string());
        Box::pin(async { Ok(()) })
    }

    fn get<'a>(
        &'a self,
        owner_id: Uuid,
        kind: SecretKind,
    ) -> BoxFuture<'a, Result<Option<String>>> {
        let value = self.values.lock().unwrap().get(&(owner_id, kind)).cloned();
        Box::pin(async move { Ok(value) })
    }

    fn delete<'a>(&'a self, owner_id: Uuid, kind: SecretKind) -> BoxFuture<'a, Result<()>> {
        self.values.lock().unwrap().remove(&(owner_id, kind));
        Box::pin(async { Ok(()) })
    }

    fn relabel<'a>(&'a self, _owner_id: Uuid, _email: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn store_app<'a>(
        &'a self,
        _kind: &'a str,
        _label: &'a str,
        _value: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn get_app<'a>(&'a self, _kind: &'a str) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(async { Ok(None) })
    }

    fn delete_app<'a>(&'a self, _kind: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

/// Log lines of every level, from every thread.
#[derive(Clone, Default)]
struct CapturedLog(Arc<Mutex<Vec<u8>>>);

impl Write for CapturedLog {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl CapturedLog {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

/// Installed once for the process: a thread's own subscriber would miss the
/// runtime's worker threads.
fn captured_log() -> &'static CapturedLog {
    static LOG: OnceLock<CapturedLog> = OnceLock::new();
    LOG.get_or_init(|| {
        let log = CapturedLog::default();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .with_writer({
                let log = log.clone();
                move || log.clone()
            })
            .finish();
        tracing::subscriber::set_global_default(subscriber).expect("the only global subscriber");
        log
    })
}

fn account(email: &str) -> Account {
    Account {
        id: AccountId(Uuid::new_v4()),
        email: email.to_string(),
        username: email.to_string(),
        split_credentials: false,
        smtp_username: String::new(),
        display_name: "Test Only".to_string(),
        sender_name: String::new(),
        imap_host: "imap.example.com".to_string(),
        imap_port: 993,
        smtp_host: "smtp.example.com".to_string(),
        smtp_port: 465,
        smtp_starttls: false,
        auth: AuthMethod::Password,
        accent_color: "#3584e4".to_string(),
        avatar_text: "TO".to_string(),
        avatar_image: Vec::new(),
    }
}

struct Engine {
    commands: flume::Sender<UiCommand>,
    events: flume::Receiver<SyncEvent>,
    /// `{:?}` of every event seen.
    seen: Vec<String>,
}

impl Engine {
    async fn next(&mut self) -> SyncEvent {
        let event = tokio::time::timeout(WAIT, self.events.recv_async())
            .await
            .expect("the engine answered in time")
            .expect("the engine is running");
        self.seen.push(format!("{event:?}"));
        event
    }

    /// The account's next key state; an error first fails the test.
    async fn key_state(&mut self, account: AccountId) -> PgpAccountState {
        loop {
            match self.next().await {
                SyncEvent::PgpState(state) if state.account_id == account => return state,
                SyncEvent::Error { message, .. } => panic!("the engine refused: {message}"),
                _ => {}
            }
        }
    }

    /// The account's next error text; a key state first fails the test.
    async fn error(&mut self, account: AccountId) -> String {
        loop {
            match self.next().await {
                SyncEvent::Error {
                    account: Some(of),
                    message,
                } if of == account => return message,
                SyncEvent::PgpState(state) if state.account_id == account => {
                    panic!("the engine took what it should refuse")
                }
                _ => {}
            }
        }
    }
}

/// Every byte of every file in `dir` (the database, its journal and WAL).
fn bytes_of_folder(dir: &Path) -> Vec<u8> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(dir).expect("temp folder") {
        let path = entry.expect("entry").path();
        // The store's lock file is empty, and Windows refuses to read it
        // while it is locked.
        if path.extension().is_some_and(|ext| ext == "lock") {
            let size = std::fs::metadata(&path).expect("lock file").len();
            assert_eq!(size, 0, "the lock file holds nothing");
            continue;
        }
        if path.is_file() {
            all.extend(std::fs::read(&path).expect("readable file"));
        }
    }
    all
}

fn holds(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn generate_and_import_put_the_key_and_passphrase_in_the_secret_store_only() {
    let log = captured_log();
    let recording = RecordingStore::default();
    secrets::install(Box::new(recording.clone())).expect("nothing else picked a store first");
    assert_eq!(secrets::store_in_use(), Some("recording"));

    let dir = tempfile::tempdir().expect("temp dir");
    let store = StoreHandle::open_path(&dir.path().join("mail.db")).expect("store");
    let (events_tx, events) = flume::unbounded();
    let (commands, commands_rx) = flume::unbounded();
    SyncRuntime::start(
        tokio::runtime::Handle::current(),
        store.clone(),
        events_tx,
        commands_rx,
        commands.clone(),
        SyncExtensions::default(),
        true,
    );
    let mut engine = Engine {
        commands,
        events,
        seen: Vec::new(),
    };
    // Commands are taken only after start-up, which spawns a worker for every
    // stored account. Once this answer is back, an account stored now gets
    // no worker, so nothing tries to connect.
    let stranger = AccountId(Uuid::new_v4());
    engine
        .commands
        .send(UiCommand::RemoveAccount(stranger))
        .unwrap();
    while !matches!(engine.next().await, SyncEvent::AccountRemoved(id) if id == stranger) {}

    let maker = account("maker@example.com");
    let importer = account("importer@example.com");
    for known in [&maker, &importer] {
        store.upsert_account(known).await.expect("account stored");
    }

    // Generate: the engine makes a key and keeps it with its passphrase.
    engine
        .commands
        .send(UiCommand::PgpGenerate {
            account: maker.id,
            passphrase: SecretText::new(PASSPHRASE),
        })
        .unwrap();
    let made = engine.key_state(maker.id).await;
    let fingerprint = made.own.expect("the account has its own key").fingerprint;
    let secret_key = recording
        .value(maker.id, SecretKind::PgpSecretKey)
        .expect("the secret key is in the store");
    assert!(secret_key.contains("PRIVATE KEY BLOCK"));
    assert_eq!(
        recording
            .value(maker.id, SecretKind::PgpPassphrase)
            .as_deref(),
        Some(PASSPHRASE)
    );

    // Refused imports: their error texts carry neither secret.
    let mut errors = Vec::new();
    for (armored, passphrase) in [
        (secret_key.as_str(), Some(WRONG_PASSPHRASE)),
        (NOT_A_KEY, Some(PASSPHRASE)),
        (secret_key.as_str(), None),
    ] {
        engine
            .commands
            .send(UiCommand::PgpImport {
                account: importer.id,
                armored: SecretText::new(armored),
                passphrase: passphrase.map(SecretText::new),
            })
            .unwrap();
        errors.push(engine.error(importer.id).await);
    }
    assert_eq!(recording.value(importer.id, SecretKind::PgpSecretKey), None);
    // The person is told what to do, not the crypto library's words.
    assert_eq!(errors[0], "Wrong passphrase for this key.");
    assert_eq!(
        errors[2],
        "This key is protected. Enter its passphrase to import it."
    );

    // Import with the right passphrase: the same key, kept for the other account.
    engine
        .commands
        .send(UiCommand::PgpImport {
            account: importer.id,
            armored: SecretText::new(secret_key.clone()),
            passphrase: Some(SecretText::new(PASSPHRASE)),
        })
        .unwrap();
    let imported = engine.key_state(importer.id).await;
    assert_eq!(imported.own.expect("imported key").fingerprint, fingerprint);
    assert!(
        recording
            .value(importer.id, SecretKind::PgpSecretKey)
            .is_some_and(|stored| stored.contains("PRIVATE KEY BLOCK"))
    );
    assert_eq!(
        recording
            .value(importer.id, SecretKind::PgpPassphrase)
            .as_deref(),
        Some(PASSPHRASE)
    );

    let secrets = [
        PASSPHRASE,
        WRONG_PASSPHRASE,
        NOT_A_KEY,
        secret_key.as_str(),
        "PRIVATE KEY",
    ];
    for error in &errors {
        for secret in secrets {
            assert!(
                !error.contains(secret),
                "an error text holds a secret: {error}"
            );
        }
    }
    for event in &engine.seen {
        for secret in secrets {
            assert!(!event.contains(secret), "an event holds a secret: {event}");
        }
    }

    let on_disk = bytes_of_folder(dir.path());
    assert!(
        holds(&on_disk, &fingerprint),
        "the scan reads where the key rows are written"
    );
    for secret in [PASSPHRASE, secret_key.as_str(), "PRIVATE KEY BLOCK"] {
        assert!(!holds(&on_disk, secret), "the database files hold a secret");
    }

    let log = log.text();
    assert!(
        log.contains("sync error"),
        "the capture caught the engine's log:\n{log}"
    );
    for secret in secrets {
        assert!(!log.contains(secret), "a log line holds a secret:\n{log}");
    }
}
