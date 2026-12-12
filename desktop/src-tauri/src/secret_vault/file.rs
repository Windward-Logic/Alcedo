//! The vault file on disk: read it, replace it atomically, set a bad one aside.
//!
//! Errors carry the operation and the `io::ErrorKind` only, never the path
//! (it holds the user's name on Windows: `C:\Users\<name>\AppData\Local`).

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use alcedo_core::private_fs::{create_private_dir_all, write_private_file_atomic};

use super::VaultError;

/// A real vault is a few KB per account. Anything far larger is not one, and
/// is refused before it is read into memory.
const MAX_VAULT_BYTES: u64 = 16 * 1024 * 1024;

/// How many set-aside copies may pile up before setting aside gives up.
const MAX_SET_ASIDE: u32 = 100;

/// The file's bytes, or `None` when there is no vault yet.
pub(super) fn read(path: &Path) -> Result<Option<Vec<u8>>, VaultError> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(VaultError::io("open", &err)),
    };
    let mut bytes = Vec::new();
    file.take(MAX_VAULT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| VaultError::io("read", &err))?;
    if bytes.len() as u64 > MAX_VAULT_BYTES {
        return Err(VaultError::Unreadable(super::Unreadable::TooLarge));
    }
    Ok(Some(bytes))
}

/// Replace the vault with `bytes` so that a reader, or a crash at any point,
/// sees either the old file or the new one, never a mix: the bytes go to
/// `<path>.tmp` in the same folder, are synced to disk, then renamed over the
/// vault (`write_private_file_atomic`, the GNOME app's helper; `0600` on Unix).
///
/// On Windows `std::fs::rename` is `MoveFileExW` replacing the target, or
/// `SetFileInformationByHandle` with `FileRenameInfoEx` on Windows 10 1607 and
/// later (std's docs). Either swaps the directory entry in one step on NTFS.
/// `ReplaceFileW` is not used: it carries the old file's ACL and attributes
/// over (we want the new file to take the folder's inherited user-only ACL,
/// which a file created in `%LOCALAPPDATA%` gets), and it has failure states
/// where the target is left under a backup name. If another program holds the
/// vault open without `FILE_SHARE_DELETE` (some antivirus scanners), the
/// rename fails: the temp file is removed, the old vault stays, and the
/// caller gets an error to retry later.
pub(super) fn replace(path: &Path, bytes: &[u8]) -> Result<(), VaultError> {
    // Never write what `read` would refuse (and the next write set aside).
    if bytes.len() as u64 > MAX_VAULT_BYTES {
        return Err(VaultError::TooLarge);
    }
    if let Some(folder) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        create_private_dir_all(folder).map_err(|err| VaultError::io("create folder", &err))?;
    }
    write_private_file_atomic(path, bytes).map_err(|err| VaultError::io("write", &err))
}

/// Move an unreadable vault out of the way so a new one can be written,
/// keeping it as `<file>.unreadable-<n>` beside it (the first free `n`), so a
/// vault that only lost its key can still be recovered by hand. Returns the
/// new name.
pub fn set_aside(path: &Path) -> Result<PathBuf, VaultError> {
    let mut name = path.as_os_str().to_owned();
    name.push(".unreadable-");
    for n in 1..=MAX_SET_ASIDE {
        let mut candidate = name.clone();
        candidate.push(n.to_string());
        let candidate = PathBuf::from(candidate);
        // One owner thread writes the vault, so nothing else can take this
        // name between the check and the rename.
        if candidate.exists() {
            continue;
        }
        fs::rename(path, &candidate).map_err(|err| VaultError::io("set aside", &err))?;
        return Ok(candidate);
    }
    Err(VaultError::TooManySetAside)
}
