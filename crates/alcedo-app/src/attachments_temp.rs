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

use std::path::{Path, PathBuf};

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
    fn macos_uses_the_caches_folder() {
        assert_eq!(
            opened_attachments_dir_for(Platform::MacOs, &base(None)),
            PathBuf::from("/home/ana/.cache")
                .join("email.alcedo.Mail")
                .join("opened-attachments")
        );
    }
}
