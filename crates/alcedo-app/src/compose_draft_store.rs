//! Local compose draft persistence (crash recovery).
//!
//! Each open composer autosaves to its own file,
//! `<folder>/<session>-<slot>.json`, so several composers never overwrite
//! each other. The folder is the caller's choice ([`DraftStore::in_folder`]);
//! the GNOME app uses `<data>/alcedo/compose-drafts` through the free
//! functions at the bottom. Files are written `0600` on a background
//! thread. [`DraftStore::save`] leaves attachment and inline bytes out of the
//! JSON (only their file names are kept so the user can be told what to
//! re-attach); [`DraftStore::save_local`] keeps them, each once, in a folder
//! beside the JSON named by the SHA-256 of its bytes, so a recovered draft has
//! its files. On the next launch every file from an earlier session is
//! offered for restore.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::mpsc::{self, Sender};

use alcedo_core::private_fs::{create_private_dir_all, write_private_file_atomic};
use alcedo_core::{ComposeAttachment, ComposeDraft, ComposeInline};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::warn;

/// Which composer a saved draft belongs to within this session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DraftSlot(u64);

impl DraftSlot {
    /// The composer embedded in the main window.
    pub const INLINE: DraftSlot = DraftSlot(0);

    /// A detached composer window (window ids start at 1).
    pub fn window(id: u64) -> Self {
        DraftSlot(id)
    }
}

/// A draft recovered from an earlier session.
#[derive(Clone, Debug)]
pub struct RecoveredDraft {
    pub draft: ComposeDraft,
    /// Names of attachments / inline images that were not saved and must be re-added.
    pub missing_files: Vec<String>,
    path: PathBuf,
}

/// A file kept beside a draft's JSON: an attachment, or a picture shown in the
/// body when `content_id` is set. Its bytes are in the draft's `.files` folder
/// under `sha256`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedFile {
    pub sha256: String,
    pub filename: String,
    pub mime: String,
    pub content_id: Option<String>,
}

/// The bytes of a file the folder does not hold yet.
#[derive(Clone)]
pub struct FreshFile {
    pub sha256: String,
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for FreshFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FreshFile")
            .field("sha256", &self.sha256)
            .field("bytes", &format_args!("len={}", self.bytes.len()))
            .finish()
    }
}

/// One composer's draft for [`DraftStore::save_local`]: the message without
/// its file bytes, the whole list of its files, and the bytes of those the
/// store was not given before.
#[derive(Clone, Debug)]
pub struct LocalDraft {
    pub draft: ComposeDraft,
    pub files: Vec<SavedFile>,
    pub fresh: Vec<FreshFile>,
}

impl RecoveredDraft {
    /// A draft that came from no file, as a test or a caller that holds one
    /// in memory needs; forgetting it removes nothing.
    pub fn without_file(draft: ComposeDraft, missing_files: Vec<String>) -> Self {
        Self {
            draft,
            missing_files,
            path: PathBuf::new(),
        }
    }

    /// The folder beside the draft's file that holds its files' bytes.
    fn files_dir(&self) -> PathBuf {
        files_dir_beside(&self.path)
    }
}

/// `x-3.json` keeps its files in `x-3.files`.
fn files_dir_beside(json: &Path) -> PathBuf {
    json.with_extension("files")
}

#[derive(Serialize, Deserialize)]
struct StoredDraft {
    draft: ComposeDraft,
    #[serde(default)]
    missing_files: Vec<String>,
    #[serde(default)]
    files: Vec<SavedFile>,
}

/// The SHA-256 of `bytes`, as the lower-case hex a file is named by.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Whether `name` can name a file in a `.files` folder: what [`sha256_hex`]
/// makes, nothing a path could be built from.
fn is_file_hash(name: &str) -> bool {
    name.len() == 64
        && name
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

impl StoredDraft {
    fn from_draft(draft: &ComposeDraft) -> Self {
        let missing_files = draft
            .attachments
            .iter()
            .map(|a| a.filename.clone())
            .chain(draft.inlines.iter().map(|i| i.filename.clone()))
            .collect();
        let draft = ComposeDraft {
            attachments: Vec::new(),
            inlines: Vec::new(),
            ..draft.clone()
        };
        Self {
            draft,
            missing_files,
            files: Vec::new(),
        }
    }
}

/// One folder of draft files and the session that writes into it.
#[derive(Clone, Debug)]
struct DraftDir {
    root: PathBuf,
    session: String,
    /// The single file older builds wrote, offered once for recovery. Only the
    /// user's own folder has one.
    legacy: Option<PathBuf>,
}

impl DraftDir {
    /// `started_nanos` and `pid` name this session.
    fn new(root: PathBuf, started_nanos: u128, pid: u32) -> Self {
        Self {
            root,
            session: format!("{started_nanos:x}{pid:x}"),
            legacy: None,
        }
    }

    /// The GNOME app's folder: under the machine-local data folder (not the
    /// roaming profile on Windows).
    ///
    /// `alcedo_db` is `ALCEDO_DB` when set: then the drafts live beside that
    /// database, as its attachments do, never in the user's own folder.
    fn in_user_data(
        data_local_dir: &Path,
        alcedo_db: Option<&Path>,
        started_nanos: u128,
        pid: u32,
    ) -> Self {
        let root = match alcedo_db.and_then(Path::parent) {
            Some(beside_db) => beside_db.join("compose-drafts"),
            None => data_local_dir.join("alcedo").join("compose-drafts"),
        };
        Self {
            legacy: root
                .parent()
                .map(|parent| parent.join("compose-draft.json")),
            ..Self::new(root, started_nanos, pid)
        }
    }

    fn path_for(&self, slot: DraftSlot) -> PathBuf {
        self.root.join(format!("{}-{}.json", self.session, slot.0))
    }

    fn files_dir_for(&self, slot: DraftSlot) -> PathBuf {
        files_dir_beside(&self.path_for(slot))
    }

    fn encode(draft: &ComposeDraft) -> Option<Vec<u8>> {
        serde_json::to_vec(&StoredDraft::from_draft(draft)).ok()
    }

    fn write(path: &Path, data: &[u8]) {
        if let Some(parent) = path.parent()
            && let Err(err) = create_private_dir_all(parent)
        {
            warn!(error = %err, "failed to create compose draft directory");
            return;
        }
        if let Err(err) = write_private_file_atomic(path, data) {
            warn!(error = %err, "failed to write compose draft");
        }
    }

    /// Files written by earlier sessions (plus the pre-slot legacy file).
    fn previous_session_paths(&self) -> Vec<PathBuf> {
        let prefix = format!("{}-", self.session);
        let mut paths: Vec<PathBuf> = fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    return false;
                };
                name.ends_with(".json") && !name.starts_with(&prefix)
            })
            .collect();
        paths.sort();
        if let Some(legacy) = self.legacy.clone().filter(|p| p.is_file()) {
            paths.insert(0, legacy);
        }
        paths
    }

    fn load_previous(&self) -> Vec<RecoveredDraft> {
        self.previous_session_paths()
            .into_iter()
            .filter_map(|path| {
                let data = fs::read(&path).ok()?;
                let stored = serde_json::from_slice::<StoredDraft>(&data)
                    .or_else(|_| {
                        // Legacy single-file format stored the bare draft.
                        serde_json::from_slice::<ComposeDraft>(&data)
                            .map(|draft| StoredDraft::from_draft(&draft))
                    })
                    .ok();
                match stored {
                    Some(stored) => Some(with_saved_files(stored, path)),
                    None => {
                        set_aside_unreadable(&path);
                        None
                    }
                }
            })
            .collect()
    }
}

/// The draft with the files its `.files` folder still holds put back. A file
/// that is gone, or whose bytes are not what its name says, is listed in
/// `missing_files` so the person can be told to attach it again.
fn with_saved_files(stored: StoredDraft, path: PathBuf) -> RecoveredDraft {
    let StoredDraft {
        mut draft,
        mut missing_files,
        files,
    } = stored;
    let dir = files_dir_beside(&path);
    for file in files {
        let bytes = is_file_hash(&file.sha256)
            .then(|| fs::read(dir.join(&file.sha256)).ok())
            .flatten()
            .filter(|bytes| sha256_hex(bytes) == file.sha256);
        let Some(bytes) = bytes else {
            missing_files.push(file.filename);
            continue;
        };
        match file.content_id {
            None => draft.attachments.push(ComposeAttachment {
                filename: file.filename,
                mime: file.mime,
                bytes,
            }),
            Some(content_id) => draft.inlines.push(ComposeInline {
                content_id,
                filename: file.filename,
                mime: file.mime,
                bytes,
            }),
        }
    }
    RecoveredDraft {
        draft,
        missing_files,
        path,
    }
}

/// Move a draft this build cannot parse out of the way instead of deleting
/// it: it may be unsent text written by a newer version, and the user can
/// still recover it by hand. The new name no longer ends in `.json`, so it
/// is not offered again.
fn set_aside_unreadable(path: &Path) {
    let mut kept = path.as_os_str().to_owned();
    kept.push(".unreadable");
    if let Err(err) = fs::rename(path, &kept) {
        warn!(error = %err, "failed to set aside an unreadable compose draft");
    }
}

enum Job {
    Write(PathBuf, Vec<u8>),
    Remove(PathBuf),
    RemoveDir(PathBuf),
    WriteLocal(Box<LocalWrite>),
}

/// A draft with files, ready to be written.
struct LocalWrite {
    json: PathBuf,
    data: Vec<u8>,
    files_dir: PathBuf,
    fresh: Vec<FreshFile>,
    keep: HashSet<String>,
}

impl LocalWrite {
    /// Files first, so the JSON never names a file that is not there yet; then
    /// the files no longer named go.
    fn run(self) {
        if !self.fresh.is_empty()
            && let Err(err) = create_private_dir_all(&self.files_dir)
        {
            warn!(error = %err, "failed to create compose draft files folder");
            return;
        }
        for file in &self.fresh {
            let path = self.files_dir.join(&file.sha256);
            if is_file_hash(&file.sha256)
                && !path.exists()
                && let Err(err) = write_private_file_atomic(&path, &file.bytes)
            {
                warn!(error = %err, "failed to write a compose draft file");
            }
        }
        DraftDir::write(&self.json, &self.data);
        for entry in fs::read_dir(&self.files_dir)
            .into_iter()
            .flatten()
            .flatten()
        {
            let named = entry.file_name().to_string_lossy().into_owned();
            if !self.keep.contains(&named) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

/// Single background writer so file I/O never blocks the GTK main loop and
/// saves / removals for a slot apply in order. One thread serves every store:
/// each job carries its own path.
fn writer() -> &'static Sender<Job> {
    static WRITER: OnceLock<Sender<Job>> = OnceLock::new();
    WRITER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("alcedo-draft-autosave".into())
            .spawn(move || {
                for job in rx {
                    match job {
                        Job::Write(path, data) => DraftDir::write(&path, &data),
                        Job::Remove(path) => {
                            let _ = fs::remove_file(path);
                        }
                        Job::RemoveDir(path) => {
                            let _ = fs::remove_dir_all(path);
                        }
                        Job::WriteLocal(write) => write.run(),
                    }
                }
            })
            .expect("spawn draft autosave thread");
        tx
    })
}

fn clock_nanos() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default()
}

/// Where one app keeps its local drafts. The folder is chosen by the caller,
/// so a test or demo run never reads (and, on recovery, deletes) the drafts of
/// a real profile.
#[derive(Clone, Debug)]
pub struct DraftStore {
    dir: DraftDir,
}

impl DraftStore {
    /// Drafts in exactly `root`; `started_nanos` and `pid` name this session.
    pub fn in_folder(root: PathBuf, started_nanos: u128, pid: u32) -> Self {
        Self {
            dir: DraftDir::new(root, started_nanos, pid),
        }
    }

    /// [`Self::in_folder`] for this process, started now.
    pub fn in_folder_now(root: PathBuf) -> Self {
        Self::in_folder(root, clock_nanos(), std::process::id())
    }

    /// The folder the GNOME app has always used, `data_local_dir()/alcedo/compose-drafts`,
    /// with the single-file format of older builds still offered for recovery.
    pub fn in_user_data() -> Option<Self> {
        let base = directories::BaseDirs::new()?;
        Some(Self {
            dir: DraftDir::in_user_data(
                base.data_local_dir(),
                std::env::var_os("ALCEDO_DB").map(PathBuf::from).as_deref(),
                clock_nanos(),
                std::process::id(),
            ),
        })
    }

    /// The folder drafts are written to.
    pub fn folder(&self) -> &Path {
        &self.dir.root
    }

    /// Persist the in-progress draft of one composer (off the caller's thread).
    pub fn save(&self, slot: DraftSlot, draft: &ComposeDraft) {
        let Some(data) = DraftDir::encode(draft) else {
            warn!("failed to serialize compose draft");
            return;
        };
        let _ = writer().send(Job::Write(self.dir.path_for(slot), data));
    }

    /// Persist the in-progress draft of one composer with its files. `local`
    /// names every file the draft has; only the `fresh` ones carry bytes, the
    /// others were given by an earlier call for the same slot. The drafts of
    /// the other apps are not touched by this, and [`Self::save`] is unchanged.
    pub fn save_local(&self, slot: DraftSlot, local: LocalDraft) {
        if let Some(write) = self.prepare_local(slot, local) {
            let _ = writer().send(Job::WriteLocal(Box::new(write)));
        }
    }

    fn prepare_local(&self, slot: DraftSlot, local: LocalDraft) -> Option<LocalWrite> {
        let LocalDraft {
            draft,
            files,
            fresh,
        } = local;
        let keep = files.iter().map(|file| file.sha256.clone()).collect();
        let stored = StoredDraft {
            draft: ComposeDraft {
                attachments: Vec::new(),
                inlines: Vec::new(),
                ..draft
            },
            missing_files: Vec::new(),
            files,
        };
        let Ok(data) = serde_json::to_vec(&stored) else {
            warn!("failed to serialize compose draft");
            return None;
        };
        Some(LocalWrite {
            json: self.dir.path_for(slot),
            data,
            files_dir: self.dir.files_dir_for(slot),
            fresh,
            keep,
        })
    }

    /// Remove one composer's saved draft after send or explicit discard.
    pub fn clear(&self, slot: DraftSlot) {
        let _ = writer().send(Job::Remove(self.dir.path_for(slot)));
        let _ = writer().send(Job::RemoveDir(self.dir.files_dir_for(slot)));
    }

    /// Drafts left behind by earlier sessions (e.g. after a crash).
    pub fn load_recovered(&self) -> Vec<RecoveredDraft> {
        self.dir.load_previous()
    }

    /// Delete recovered drafts once restored (they re-save under new slots) or discarded.
    pub fn forget(&self, drafts: &[RecoveredDraft]) {
        for draft in drafts {
            let _ = writer().send(Job::Remove(draft.path.clone()));
            let _ = writer().send(Job::RemoveDir(draft.files_dir()));
        }
    }
}

/// The GNOME app's store, chosen once; `None` when the system has no data folder.
fn user_store() -> Option<&'static DraftStore> {
    static STORE: OnceLock<Option<DraftStore>> = OnceLock::new();
    STORE.get_or_init(DraftStore::in_user_data).as_ref()
}

/// Persist the in-progress draft of one composer (off the UI thread), in the
/// user's own folder.
pub fn save_compose_draft(slot: DraftSlot, draft: &ComposeDraft) {
    if let Some(store) = user_store() {
        store.save(slot, draft);
    }
}

/// Remove one composer's saved draft after send or explicit discard.
pub fn clear_compose_draft(slot: DraftSlot) {
    if let Some(store) = user_store() {
        store.clear(slot);
    }
}

/// Drafts left behind by earlier sessions (e.g. after a crash).
pub fn load_recovered_drafts() -> Vec<RecoveredDraft> {
    user_store()
        .map(DraftStore::load_recovered)
        .unwrap_or_default()
}

/// Delete recovered drafts once restored (they re-save under new slots) or discarded.
pub fn forget_recovered_drafts(drafts: &[RecoveredDraft]) {
    if let Some(store) = user_store() {
        store.forget(drafts);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcedo_core::{ComposeAttachment, ComposeInline};

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "alcedo-drafts-{name}-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir.join("compose-drafts")
    }

    fn draft(subject: &str) -> ComposeDraft {
        serde_json::from_value(serde_json::json!({
            "account_id": "00000000-0000-0000-0000-000000000001", "to": [], "cc": [], "bcc": [], "subject": subject,
            "body_text": "hi", "request_mdn": false, "tracking_pixel_url": null
        }))
        .unwrap()
    }

    fn save_sync(dir: &DraftDir, slot: DraftSlot, d: &ComposeDraft) {
        DraftDir::write(&dir.path_for(slot), &DraftDir::encode(d).unwrap());
    }

    #[test]
    fn drafts_go_under_the_local_data_folder_with_a_session_named_by_time_and_pid() {
        let dir = DraftDir::in_user_data(Path::new("/data"), None, 255, 16);
        assert_eq!(
            dir.root,
            Path::new("/data").join("alcedo").join("compose-drafts")
        );
        assert_eq!(dir.session, "ff10");
        assert_eq!(
            dir.legacy,
            Some(Path::new("/data").join("alcedo").join("compose-draft.json"))
        );
    }

    /// Resolves a path only; it must never write (before the fix it pointed at
    /// the owner's real drafts folder).
    #[test]
    fn drafts_go_beside_the_database_named_by_alcedo_db() {
        let db = Path::new("/nowhere/alcedo-test-profile/mail.db");
        let dir = DraftDir::in_user_data(Path::new("/data"), Some(db), 255, 16);
        assert_eq!(
            dir.root,
            Path::new("/nowhere/alcedo-test-profile/compose-drafts")
        );
        assert_eq!(
            dir.legacy,
            Some(Path::new("/nowhere/alcedo-test-profile/compose-draft.json").to_path_buf())
        );
    }

    #[test]
    fn each_composer_has_its_own_file_and_previous_sessions_are_recovered() {
        let root = scratch("slots");
        let old = DraftDir {
            root: root.clone(),
            session: "old".into(),
            legacy: None,
        };
        save_sync(&old, DraftSlot::INLINE, &draft("inline"));
        save_sync(&old, DraftSlot::window(1), &draft("window one"));
        save_sync(&old, DraftSlot::window(2), &draft("window two"));
        let now = DraftDir {
            root: root.clone(),
            session: "new".into(),
            legacy: None,
        };
        save_sync(&now, DraftSlot::INLINE, &draft("current"));
        let subjects: Vec<String> = now
            .load_previous()
            .into_iter()
            .map(|r| r.draft.subject)
            .collect();
        assert_eq!(subjects, ["inline", "window one", "window two"]);
        fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }

    #[test]
    fn attachment_bytes_are_not_written_but_names_are_kept() {
        let root = scratch("bytes");
        let dir = DraftDir {
            root: root.clone(),
            session: "s".into(),
            legacy: None,
        };
        let mut d = draft("with files");
        d.attachments.push(ComposeAttachment {
            filename: "report.pdf".into(),
            mime: "application/pdf".into(),
            bytes: vec![0xAB; 4096],
        });
        d.inlines.push(ComposeInline {
            content_id: "logo@x".into(),
            filename: "logo.png".into(),
            mime: "image/png".into(),
            bytes: vec![0xCD; 4096],
        });
        save_sync(&dir, DraftSlot::INLINE, &d);
        let raw = fs::read(dir.path_for(DraftSlot::INLINE)).unwrap();
        assert!(
            raw.len() < 2048,
            "bytes leaked into autosave: {}",
            raw.len()
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&dir.path_for(DraftSlot::INLINE)), 0o600);
            assert_eq!(mode(&root), 0o700);
        }
        let later = DraftDir {
            root: root.clone(),
            session: "t".into(),
            legacy: None,
        };
        let recovered = later.load_previous();
        assert_eq!(recovered.len(), 1);
        assert!(recovered[0].draft.attachments.is_empty());
        assert_eq!(recovered[0].missing_files, ["report.pdf", "logo.png"]);
        fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }

    #[test]
    fn legacy_single_file_is_recovered_and_corrupt_files_set_aside() {
        let root = scratch("legacy");
        fs::create_dir_all(&root).unwrap();
        let legacy = root.parent().unwrap().join("compose-draft.json");
        fs::write(&legacy, serde_json::to_vec(&draft("legacy")).unwrap()).unwrap();
        fs::write(root.join("old-0.json"), b"{not json").unwrap();
        let dir = DraftDir {
            root: root.clone(),
            session: "new".into(),
            legacy: Some(legacy),
        };
        let recovered = dir.load_previous();
        assert_eq!(recovered.len(), 1);
        assert_eq!(recovered[0].draft.subject, "legacy");
        assert!(!root.join("old-0.json").exists());
        assert_eq!(
            fs::read(root.join("old-0.json.unreadable")).unwrap(),
            b"{not json",
            "an unreadable draft is kept for manual recovery, not deleted"
        );
        assert!(
            dir.load_previous()
                .iter()
                .all(|r| r.draft.subject == "legacy"),
            "the set-aside file is not offered again"
        );
        fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_store_writes_only_inside_the_folder_it_was_given() {
        let root = scratch("given");
        let store = DraftStore::in_folder(root.clone(), 1, 1);
        assert_eq!(store.folder(), root);
        assert_eq!(store.dir.path_for(DraftSlot::INLINE).parent(), Some(&*root));
        assert!(
            store.dir.legacy.is_none(),
            "a caller's folder has no legacy file beside it"
        );
    }

    #[test]
    fn a_store_in_a_folder_recovers_what_an_earlier_session_left_there() {
        let root = scratch("recover");
        let earlier = DraftDir::new(root.clone(), 1, 1);
        save_sync(&earlier, DraftSlot::window(3), &draft("left behind"));
        // A file next to the folder must not be offered: only the folder counts.
        fs::write(
            root.parent().unwrap().join("compose-draft.json"),
            serde_json::to_vec(&draft("beside the folder")).unwrap(),
        )
        .unwrap();
        let store = DraftStore::in_folder(root.clone(), 2, 1);
        let subjects: Vec<String> = store
            .load_recovered()
            .into_iter()
            .map(|r| r.draft.subject)
            .collect();
        assert_eq!(subjects, ["left behind"]);
        fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }

    fn saved(name: &str, bytes: &[u8], content_id: Option<&str>) -> (SavedFile, FreshFile) {
        let sha256 = sha256_hex(bytes);
        (
            SavedFile {
                sha256: sha256.clone(),
                filename: name.into(),
                mime: "application/octet-stream".into(),
                content_id: content_id.map(str::to_string),
            },
            FreshFile {
                sha256,
                bytes: bytes.to_vec(),
            },
        )
    }

    fn write_local(
        store: &DraftStore,
        slot: DraftSlot,
        subject: &str,
        files: Vec<(SavedFile, Option<FreshFile>)>,
    ) {
        let local = LocalDraft {
            draft: draft(subject),
            files: files.iter().map(|(file, _)| file.clone()).collect(),
            fresh: files.into_iter().filter_map(|(_, fresh)| fresh).collect(),
        };
        store.prepare_local(slot, local).expect("a write").run();
    }

    #[test]
    fn files_given_to_save_local_come_back_with_the_recovered_draft() {
        let root = scratch("local-files");
        let before = DraftStore::in_folder(root.clone(), 1, 1);
        let (pdf, pdf_bytes) = saved("report.pdf", &[0xAB; 4096], None);
        let (logo, logo_bytes) = saved("logo.png", &[0xCD; 64], Some("logo@x"));
        write_local(
            &before,
            DraftSlot::window(1),
            "with files",
            vec![(pdf, Some(pdf_bytes)), (logo, Some(logo_bytes))],
        );
        let raw = fs::read(before.dir.path_for(DraftSlot::window(1))).unwrap();
        assert!(
            raw.len() < 2048,
            "bytes leaked into the JSON: {}",
            raw.len()
        );

        let recovered = DraftStore::in_folder(root.clone(), 2, 1).load_recovered();

        assert_eq!(recovered.len(), 1);
        let draft = &recovered[0].draft;
        assert_eq!(draft.attachments.len(), 1);
        assert_eq!(draft.attachments[0].filename, "report.pdf");
        assert_eq!(draft.attachments[0].bytes, vec![0xAB; 4096]);
        assert_eq!(draft.inlines.len(), 1);
        assert_eq!(draft.inlines[0].content_id, "logo@x");
        assert_eq!(draft.inlines[0].bytes, vec![0xCD; 64]);
        assert!(recovered[0].missing_files.is_empty());
        fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_later_save_keeps_the_files_it_names_without_their_bytes_and_drops_the_rest() {
        let root = scratch("local-prune");
        let store = DraftStore::in_folder(root.clone(), 1, 1);
        let (keep, keep_bytes) = saved("keep.txt", b"keep", None);
        let (drop, drop_bytes) = saved("drop.txt", b"drop", None);
        let slot = DraftSlot::window(1);
        write_local(
            &store,
            slot,
            "one",
            vec![
                (keep.clone(), Some(keep_bytes)),
                (drop.clone(), Some(drop_bytes)),
            ],
        );
        write_local(&store, slot, "two", vec![(keep.clone(), None)]);

        let dir = store.dir.files_dir_for(slot);
        assert!(dir.join(&keep.sha256).is_file());
        assert!(
            !dir.join(&drop.sha256).exists(),
            "a file no longer named is removed"
        );
        let recovered = DraftStore::in_folder(root.clone(), 2, 1).load_recovered();
        assert_eq!(recovered[0].draft.subject, "two");
        assert_eq!(recovered[0].draft.attachments[0].bytes, b"keep");
        fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_file_that_is_gone_or_changed_on_disk_is_reported_not_attached() {
        let root = scratch("local-damaged");
        let store = DraftStore::in_folder(root.clone(), 1, 1);
        let slot = DraftSlot::window(1);
        let (gone, gone_bytes) = saved("gone.txt", b"gone", None);
        let (changed, changed_bytes) = saved("changed.txt", b"changed", None);
        let (fine, fine_bytes) = saved("fine.txt", b"fine", None);
        write_local(
            &store,
            slot,
            "damaged",
            vec![
                (gone.clone(), Some(gone_bytes)),
                (changed.clone(), Some(changed_bytes)),
                (fine, Some(fine_bytes)),
            ],
        );
        let dir = store.dir.files_dir_for(slot);
        fs::remove_file(dir.join(&gone.sha256)).unwrap();
        fs::write(dir.join(&changed.sha256), b"something else").unwrap();

        let recovered = DraftStore::in_folder(root.clone(), 2, 1).load_recovered();

        let names: Vec<_> = recovered[0]
            .draft
            .attachments
            .iter()
            .map(|a| a.filename.as_str())
            .collect();
        assert_eq!(names, ["fine.txt"]);
        assert_eq!(recovered[0].missing_files, ["gone.txt", "changed.txt"]);
        fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_file_name_that_is_not_a_hash_is_never_turned_into_a_path() {
        let root = scratch("local-traversal");
        let store = DraftStore::in_folder(root.clone(), 1, 1);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.parent().unwrap().join("secret"), b"private").unwrap();
        let hostile = SavedFile {
            sha256: "../../secret".into(),
            filename: "secret.txt".into(),
            mime: "text/plain".into(),
            content_id: None,
        };
        write_local(
            &store,
            DraftSlot::window(1),
            "hostile",
            vec![(hostile, None)],
        );

        let recovered = DraftStore::in_folder(root.clone(), 2, 1).load_recovered();

        assert!(recovered[0].draft.attachments.is_empty());
        assert_eq!(recovered[0].missing_files, ["secret.txt"]);
        fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_file_to_write_under_a_name_that_is_not_a_hash_is_not_written() {
        let root = scratch("local-escape");
        let store = DraftStore::in_folder(root.clone(), 1, 1);
        let (mut file, mut bytes) = saved("escape.txt", b"escape", None);
        file.sha256 = "../escaped".into();
        bytes.sha256 = "../escaped".into();
        write_local(&store, DraftSlot::window(1), "x", vec![(file, Some(bytes))]);
        assert!(!root.join("escaped").exists());
        assert!(
            !store
                .dir
                .files_dir_for(DraftSlot::window(1))
                .join("../escaped")
                .exists()
        );
        fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }

    #[test]
    fn forgetting_a_recovered_draft_removes_its_file_and_its_files_folder() {
        let root = scratch("local-forget");
        let store = DraftStore::in_folder(root.clone(), 1, 1);
        let (file, bytes) = saved("a.txt", b"a", None);
        write_local(&store, DraftSlot::window(1), "x", vec![(file, Some(bytes))]);
        let later = DraftStore::in_folder(root.clone(), 2, 1);
        let recovered = later.load_recovered();
        let (json, files) = (recovered[0].path.clone(), recovered[0].files_dir());
        assert!(json.is_file() && files.is_dir());

        later.forget(&recovered);

        // The removal runs on the writer thread; wait for it, but not for ever.
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while (json.exists() || files.exists()) && std::time::Instant::now() < end {
            std::thread::yield_now();
        }
        assert!(!json.exists() && !files.exists());
        fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }
}
