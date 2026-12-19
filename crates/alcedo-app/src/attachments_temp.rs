//! Where "Open" puts attachment copies for the external app, and the wipe of
//! old copies at startup. One folder per system, all private to the user:
//!
//! | System  | Folder                                              |
//! |---------|-----------------------------------------------------|
//! | Linux   | `$XDG_RUNTIME_DIR/alcedo/opened-attachments`        |
//! | Windows | `%LOCALAPPDATA%\alcedo\opened-attachments`          |
//! | macOS   | `~/Library/Caches/email.alcedo.Mail/opened-attachments` |
//!
//! On Linux with no runtime directory the cache folder (`~/.cache`) stands in,
//! exactly as GLib's `user_runtime_dir` does for the GNOME app.
//!
//! The desktop app keeps its own folder (`email.alcedo.Desktop/opened-attachments`
//! under the same bases, or under its config folder in a demo; chosen by the
//! desktop crate) and wipes it with [`wipe_opened_attachments_in`], so it never
//! deletes a running GNOME app's copies. Both name and write copies the same
//! way ([`opened_copy_name`], [`write_opened_copy`]).

use std::io;
use std::path::{Path, PathBuf};

use alcedo_core::private_fs::{create_private_dir_all, write_private_file_atomic};

use crate::attachment_save::sanitize_filename;

/// The last part of every opened-attachments folder's path; a wipe refuses
/// any other folder.
pub const OPENED_ATTACHMENTS_FOLDER_NAME: &str = "opened-attachments";

/// The systems that have their own folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Linux,
    Windows,
    MacOs,
}

impl Platform {
    /// The system this build runs on. Anything that is not Windows or macOS
    /// follows the Linux (XDG) rules.
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Linux
        }
    }
}

/// The per-user base folders the choice starts from.
#[derive(Clone, Debug)]
pub struct BaseFolders {
    /// `$XDG_RUNTIME_DIR` on Linux, when set.
    pub runtime: Option<PathBuf>,
    /// The user's cache folder (`~/.cache`, `~/Library/Caches`).
    pub cache: PathBuf,
    /// The per-machine data folder (`%LOCALAPPDATA%` on Windows).
    pub local_data: PathBuf,
}

impl BaseFolders {
    /// Read the folders from the operating system. Without a home folder the
    /// system temp folder stands in, so nothing is written outside the user's reach.
    pub fn from_system() -> Self {
        match directories::BaseDirs::new() {
            Some(dirs) => Self {
                runtime: dirs.runtime_dir().map(Path::to_path_buf),
                cache: dirs.cache_dir().to_path_buf(),
                local_data: dirs.data_local_dir().to_path_buf(),
            },
            None => {
                let temp = std::env::temp_dir();
                Self {
                    runtime: None,
                    cache: temp.clone(),
                    local_data: temp,
                }
            }
        }
    }
}

/// The opened-attachments folder for `platform`.
pub fn opened_attachments_dir_for(platform: Platform, base: &BaseFolders) -> PathBuf {
    match platform {
        Platform::Linux => base
            .runtime
            .as_ref()
            .unwrap_or(&base.cache)
            .join("alcedo")
            .join("opened-attachments"),
        Platform::Windows => base.local_data.join("alcedo").join("opened-attachments"),
        Platform::MacOs => base
            .cache
            .join("email.alcedo.Mail")
            .join("opened-attachments"),
    }
}

/// Where "Open" writes attachment copies on this system.
pub fn opened_attachments_dir() -> PathBuf {
    opened_attachments_dir_for(Platform::current(), &BaseFolders::from_system())
}

/// The file name of an opened copy: the first 8 characters of its hash, so
/// two files of the same name never meet, then its cleaned name.
pub fn opened_copy_name(sha256: &str, filename: &str) -> String {
    let safe = sanitize_filename(filename, "attachment");
    let prefix = sha256.get(..8).unwrap_or("attach");
    format!("{prefix}_{safe}")
}

/// Write `bytes` as the opened copy of `filename` in `folder`: the folder
/// made `0700`, the file `0600`, written whole or not at all. Returns its
/// path, always inside `folder`.
pub fn write_opened_copy(
    folder: &Path,
    sha256: &str,
    filename: &str,
    bytes: &[u8],
) -> io::Result<PathBuf> {
    create_private_dir_all(folder)?;
    let path = folder.join(opened_copy_name(sha256, filename));
    write_private_file_atomic(&path, bytes)?;
    Ok(path)
}

/// Delete the opened-attachments folder `folder` and every copy in it, as a
/// run's first instance does at start. Only a folder named
/// [`OPENED_ATTACHMENTS_FOLDER_NAME`] is touched, so a wrong path can never
/// empty someone's own folder; a link there is removed, never followed.
/// `Ok(false)` when there was nothing to wipe.
pub fn wipe_opened_attachments_in(folder: &Path) -> io::Result<bool> {
    if folder.file_name() != Some(OPENED_ATTACHMENTS_FOLDER_NAME.as_ref()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not an opened-attachments folder",
        ));
    }
    match std::fs::remove_dir_all(folder) {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err),
    }
}

/// Delete attachment copies left from earlier runs, including the legacy
/// `~/.cache/alcedo/attachments` location (Linux) that was never cleaned.
pub fn wipe_opened_attachments() {
    let base = BaseFolders::from_system();
    let platform = Platform::current();
    let _ = std::fs::remove_dir_all(opened_attachments_dir_for(platform, &base));
    if platform == Platform::Linux {
        let _ = std::fs::remove_dir_all(base.cache.join("alcedo").join("attachments"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(runtime: Option<&str>) -> BaseFolders {
        BaseFolders {
            runtime: runtime.map(PathBuf::from),
            cache: PathBuf::from("/home/ana/.cache"),
            local_data: PathBuf::from("/home/ana/local"),
        }
    }

    #[test]
    fn linux_uses_the_runtime_dir() {
        assert_eq!(
            opened_attachments_dir_for(Platform::Linux, &base(Some("/run/user/1000"))),
            PathBuf::from("/run/user/1000")
                .join("alcedo")
                .join("opened-attachments")
        );
    }

    #[test]
    fn linux_without_a_runtime_dir_uses_the_cache_folder() {
        assert_eq!(
            opened_attachments_dir_for(Platform::Linux, &base(None)),
            PathBuf::from("/home/ana/.cache")
                .join("alcedo")
                .join("opened-attachments")
        );
    }

    #[test]
    fn windows_uses_the_local_app_data_folder() {
        assert_eq!(
            opened_attachments_dir_for(Platform::Windows, &base(None)),
            PathBuf::from("/home/ana/local")
                .join("alcedo")
                .join("opened-attachments")
        );
    }

    #[test]
    fn opened_copy_name_is_unique_per_hash() {
        assert_eq!(
            opened_copy_name("abcd1234deadbeef", "invoice.pdf"),
            "abcd1234_invoice.pdf"
        );
        assert_ne!(
            opened_copy_name("aaaa1111deadbeef", "invoice.pdf"),
            opened_copy_name("bbbb2222deadbeef", "invoice.pdf")
        );
    }

    #[test]
    fn opened_copy_name_strips_path_components() {
        let name = opened_copy_name("abcd1234deadbeef", "../../etc/passwd");
        assert_eq!(name, "abcd1234_passwd");
        assert!(!name.contains(".."));
        assert!(!name.contains('/'));
    }

    #[test]
    fn opened_copy_name_keeps_unicode_within_the_filesystem_limit() {
        assert_eq!(
            opened_copy_name("abcd1234deadbeef", "résumé.pdf"),
            "abcd1234_résumé.pdf"
        );
        let name = opened_copy_name("abcd1234deadbeef", &"日".repeat(200));
        assert!(name.len() <= 255, "{} bytes", name.len());
        assert!(name.starts_with("abcd1234_日"));
    }

    #[cfg(unix)]
    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn an_opened_copy_is_private_and_stays_in_its_folder() {
        let base = tempfile::tempdir().unwrap();
        let folder = base.path().join("run").join(OPENED_ATTACHMENTS_FOLDER_NAME);
        let path = write_opened_copy(&folder, "abcd1234ffff", "../../evil.pdf", b"%PDF").unwrap();
        assert_eq!(path, folder.join("abcd1234_evil.pdf"));
        assert_eq!(std::fs::read(&path).unwrap(), b"%PDF");
        #[cfg(unix)]
        {
            assert_eq!(mode(&folder), 0o700);
            assert_eq!(mode(&path), 0o600);
        }
        // Opened again: the same file, whole.
        let again = write_opened_copy(&folder, "abcd1234ffff", "evil.pdf", b"%PDF-2").unwrap();
        assert_eq!(again, path);
        assert_eq!(std::fs::read(&path).unwrap(), b"%PDF-2");
        assert_eq!(
            std::fs::read_dir(&folder).unwrap().count(),
            1,
            "no temp file left"
        );
    }

    #[test]
    fn the_wipe_removes_one_opened_attachments_folder_and_nothing_else() {
        let base = tempfile::tempdir().unwrap();
        let folder = base.path().join(OPENED_ATTACHMENTS_FOLDER_NAME);
        write_opened_copy(&folder, "abcd1234", "a.pdf", b"x").unwrap();
        let beside = base.path().join("keep.txt");
        std::fs::write(&beside, b"mine").unwrap();
        assert!(wipe_opened_attachments_in(&folder).unwrap());
        assert!(!folder.exists());
        assert!(beside.exists());
        assert!(
            !wipe_opened_attachments_in(&folder).unwrap(),
            "nothing left"
        );
        // Any other folder is refused, whatever it holds.
        let err = wipe_opened_attachments_in(base.path()).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(beside.exists());
    }

    #[cfg(unix)]
    #[test]
    fn the_wipe_removes_a_link_and_never_what_it_points_at() {
        let base = tempfile::tempdir().unwrap();
        let elsewhere = base.path().join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("mine.txt"), b"mine").unwrap();
        let folder = base.path().join(OPENED_ATTACHMENTS_FOLDER_NAME);
        std::os::unix::fs::symlink(&elsewhere, &folder).unwrap();
        // A link is not a folder to remove_dir_all: it fails or removes
        // the link; either way the files behind it stay.
        let _ = wipe_opened_attachments_in(&folder);
        assert!(elsewhere.join("mine.txt").exists());
    }

    #[test]
    fn macos_uses_the_caches_folder() {
        assert_eq!(
            opened_attachments_dir_for(Platform::MacOs, &base(None)),
            PathBuf::from("/home/ana/.cache")
                .join("email.alcedo.Mail")
                .join("opened-attachments")
        );
    }
}
