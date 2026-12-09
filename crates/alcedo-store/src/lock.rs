//! Exclusive lock file next to the mail database.
//!
//! Two Alcedo apps (the GNOME one and the desktop one) share the same database
//! on Linux, and nothing else stops them from running at once. The operating
//! system drops the lock when the process ends, even after a crash, so a stale
//! lock file is harmless.

use std::fs::{File, OpenOptions, TryLockError};

use alcedo_core::private_fs::{create_new_private_file, create_private_dir_all};
use std::path::{Path, PathBuf};

use crate::{StoreError, StoreResult};

/// Held for as long as the store is open. Dropping it frees the lock.
#[derive(Debug)]
pub struct StoreLock {
    _file: File,
}

/// `mail.db` is locked through `mail.db.lock`.
fn lock_path_for(db_path: &Path) -> PathBuf {
    let mut name = db_path.as_os_str().to_owned();
    name.push(".lock");
    PathBuf::from(name)
}

impl StoreLock {
    /// Take the lock, or fail with [`StoreError::AlreadyOpen`] when another
    /// handle or process already holds it.
    pub fn acquire(db_path: &Path) -> StoreResult<Self> {
        if let Some(parent) = db_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            // Same private folder the database will live in (0700 on Unix).
            create_private_dir_all(parent)?;
        }
        let lock_path = lock_path_for(db_path);
        let file = match create_new_private_file(&lock_path) {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                OpenOptions::new().write(true).open(&lock_path)?
            }
            Err(err) => return Err(err.into()),
        };
        match file.try_lock() {
            Ok(()) => Ok(Self { _file: file }),
            Err(TryLockError::WouldBlock) => Err(StoreError::AlreadyOpen {
                path: db_path.to_path_buf(),
            }),
            Err(TryLockError::Error(err)) => Err(err.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_lock_of_same_db_is_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = dir.path().join("mail.db");
        let _first = StoreLock::acquire(&db).expect("first lock");
        let second = StoreLock::acquire(&db);
        assert!(matches!(second, Err(StoreError::AlreadyOpen { .. })));
    }

    #[test]
    fn lock_is_released_when_dropped() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = dir.path().join("mail.db");
        drop(StoreLock::acquire(&db).expect("first lock"));
        StoreLock::acquire(&db).expect("lock again after drop");
    }

    const HOLD_ENV: &str = "ALCEDO_LOCK_TEST_HOLD_DB";

    /// Runs only as the child of the crash test below: takes the lock, says so,
    /// and waits to be killed. A plain run of the suite skips it.
    #[test]
    fn hold_lock_until_killed_helper() {
        let Some(db) = std::env::var_os(HOLD_ENV) else {
            return;
        };
        let _lock = StoreLock::acquire(std::path::Path::new(&db)).expect("child lock");
        println!("LOCKED");
        std::thread::sleep(std::time::Duration::from_secs(60));
    }

    #[test]
    fn lock_is_released_when_the_holding_process_is_killed() {
        use std::io::{BufRead, BufReader};
        use std::process::{Command, Stdio};

        let dir = tempfile::tempdir().expect("tempdir");
        let db = dir.path().join("mail.db");
        let mut child = Command::new(std::env::current_exe().expect("test binary"))
            .args([
                "--exact",
                "lock::tests::hold_lock_until_killed_helper",
                "--nocapture",
            ])
            .env(HOLD_ENV, &db)
            .stdout(Stdio::piped())
            .spawn()
            .expect("start child");
        let mut lines = BufReader::new(child.stdout.take().expect("child stdout")).lines();
        let locked = lines.any(|line| line.is_ok_and(|l| l.contains("LOCKED")));
        assert!(locked, "child never took the lock");

        assert!(matches!(
            StoreLock::acquire(&db),
            Err(StoreError::AlreadyOpen { .. })
        ));
        child.kill().expect("kill child");
        child.wait().expect("reap child");
        StoreLock::acquire(&db).expect("the operating system dropped the dead process's lock");
    }
}
