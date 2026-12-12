//! Local compose draft persistence (crash recovery).
//!
//! Each open composer autosaves to its own file,
//! `<folder>/<session>-<slot>.json`, so several composers never overwrite
//! each other. The folder is the caller's choice ([`DraftStore::in_folder`]);
//! the GNOME app uses `<data>/alcedo/compose-drafts` through the free
//! functions at the bottom. Files are written `0600` on a background
//! thread, and attachment / inline bytes are left out of the JSON (only their
//! file names are kept so the user can be told what to re-attach). On the next
//! launch every file from an earlier session is offered for restore.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::mpsc::{self, Sender};

use alcedo_core::ComposeDraft;
use alcedo_core::private_fs::{create_private_dir_all, write_private_file_atomic};
use serde::{Deserialize, Serialize};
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
#[derive(Clone)]
pub struct RecoveredDraft {
    pub draft: ComposeDraft,
    /// Names of attachments / inline images that were not saved and must be re-added.
    pub missing_files: Vec<String>,
    path: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct StoredDraft {
    draft: ComposeDraft,
    #[serde(default)]
    missing_files: Vec<String>,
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
    fn in_user_data(data_local_dir: &Path, started_nanos: u128, pid: u32) -> Self {
        let root = data_local_dir.join("alcedo").join("compose-drafts");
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
                    Some(stored) => Some(RecoveredDraft {
                        draft: stored.draft,
                        missing_files: stored.missing_files,
                        path,
                    }),
                    None => {
                        set_aside_unreadable(&path);
                        None
                    }
                }
            })
            .collect()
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
            dir: DraftDir::in_user_data(base.data_local_dir(), clock_nanos(), std::process::id()),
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

    /// Remove one composer's saved draft after send or explicit discard.
    pub fn clear(&self, slot: DraftSlot) {
        let _ = writer().send(Job::Remove(self.dir.path_for(slot)));
    }

    /// Drafts left behind by earlier sessions (e.g. after a crash).
    pub fn load_recovered(&self) -> Vec<RecoveredDraft> {
        self.dir.load_previous()
    }

    /// Delete recovered drafts once restored (they re-save under new slots) or discarded.
    pub fn forget(&self, drafts: &[RecoveredDraft]) {
        for draft in drafts {
            let _ = writer().send(Job::Remove(draft.path.clone()));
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
        let dir = DraftDir::in_user_data(Path::new("/data"), 255, 16);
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
}
