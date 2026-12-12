//! Reading the files a person picked or dropped, for the composer. This does
//! blocking disk I/O: callers run it off the UI thread and the bridge task
//! (the desktop app uses `spawn_blocking`).

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use alcedo_core::filename_is_safe;

use crate::compose_attachments::attachment_name;
use crate::compose_parts::MAX_FILE_BYTES;

/// A file's name and contents. The bytes stay out of `Debug` output.
pub struct ReadFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for ReadFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReadFile")
            .field("name", &self.name)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

/// Why a file was not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadFailure {
    /// Missing, not allowed, not a plain file, or a name that cannot be sent.
    Unreadable,
    /// Over [`MAX_FILE_BYTES`] (or the bound [`read_picked_file`] was given).
    TooLarge,
}

/// A file that was not taken, by the name it would have had (empty when the
/// path has none).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailedRead {
    pub name: String,
    pub why: ReadFailure,
}

pub type FileRead = Result<ReadFile, FailedRead>;

/// Read each file, in order. Blocks until all are read.
pub fn read_files(paths: &[PathBuf]) -> Vec<FileRead> {
    paths.iter().map(|path| read_file(path)).collect()
}

fn read_file(path: &Path) -> FileRead {
    let name = attachment_name(path).filter(|name| filename_is_safe(name));
    match read_bounded(path, name.is_some(), MAX_FILE_BYTES) {
        Ok(bytes) => Ok(ReadFile {
            name: name.unwrap_or_default(),
            bytes,
        }),
        Err(why) => Err(FailedRead {
            name: name.unwrap_or_default(),
            why,
        }),
    }
}

/// Read one file the person picked under the same rules as an attachment
/// (an absolute path to a plain file with a name that can be sent), but at
/// most `max_bytes` long. Blocks until it is read.
pub fn read_picked_file(path: &Path, max_bytes: u64) -> Result<Vec<u8>, ReadFailure> {
    let has_safe_name = attachment_name(path).is_some_and(|name| filename_is_safe(&name));
    read_bounded(path, has_safe_name, max_bytes)
}

fn read_bounded(path: &Path, has_safe_name: bool, max_bytes: u64) -> Result<Vec<u8>, ReadFailure> {
    // A path from the page is never taken as relative to wherever the app runs.
    if !has_safe_name || !path.is_absolute() {
        return Err(ReadFailure::Unreadable);
    }
    let file = File::open(path).map_err(|_| ReadFailure::Unreadable)?;
    let metadata = file.metadata().map_err(|_| ReadFailure::Unreadable)?;
    // A device or pipe has no end: only plain files are read.
    if !metadata.is_file() {
        return Err(ReadFailure::Unreadable);
    }
    if metadata.len() > max_bytes {
        return Err(ReadFailure::TooLarge);
    }
    let mut bytes = Vec::with_capacity(usize::try_from(metadata.len()).unwrap_or(0));
    // One byte past the limit shows a file that grew while it was read.
    file.take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ReadFailure::Unreadable)?;
    if bytes.len() as u64 > max_bytes {
        return Err(ReadFailure::TooLarge);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_one(path: &Path) -> FileRead {
        read_files(&[path.to_path_buf()]).pop().unwrap()
    }

    #[test]
    fn a_file_is_read_whole_with_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.txt");
        std::fs::write(&path, b"hello").unwrap();
        let read = read_one(&path).unwrap();
        assert_eq!(
            (read.name.as_str(), read.bytes.as_slice()),
            ("notes.txt", b"hello".as_slice())
        );
    }

    #[test]
    fn results_keep_the_order_of_the_paths_and_a_bad_one_does_not_stop_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.txt"), dir.path().join("b.txt"));
        std::fs::write(&a, b"a").unwrap();
        std::fs::write(&b, b"b").unwrap();
        let results = read_files(&[a, dir.path().join("missing.txt"), b]);
        assert_eq!(results.len(), 3);
        assert_eq!(results[0].as_ref().unwrap().name, "a.txt");
        assert_eq!(
            results[1].as_ref().unwrap_err(),
            &FailedRead {
                name: "missing.txt".into(),
                why: ReadFailure::Unreadable
            }
        );
        assert_eq!(results[2].as_ref().unwrap().name, "b.txt");
    }

    #[test]
    fn a_folder_is_not_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let failed = read_one(dir.path()).unwrap_err();
        assert_eq!(failed.why, ReadFailure::Unreadable);
    }

    #[test]
    fn a_relative_path_is_refused() {
        let failed = read_one(Path::new("notes.txt")).unwrap_err();
        assert_eq!(failed.why, ReadFailure::Unreadable);
    }

    #[test]
    fn a_path_that_climbs_out_of_a_folder_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let sneaky = dir.path().join("sub").join("..").join("notes.txt");
        let failed = read_one(&sneaky).unwrap_err();
        assert_eq!(failed.why, ReadFailure::Unreadable);
    }

    #[cfg(unix)]
    #[test]
    fn a_device_that_never_ends_is_refused() {
        let failed = read_one(Path::new("/dev/zero")).unwrap_err();
        assert_eq!(failed.why, ReadFailure::Unreadable);
    }

    #[test]
    fn a_file_over_the_limit_is_refused_without_reading_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("huge.bin");
        // Sparse: the size is over the limit but no disk is used.
        let file = File::create(&path).unwrap();
        file.set_len(MAX_FILE_BYTES + 1).unwrap();
        let failed = read_one(&path).unwrap_err();
        assert_eq!(
            failed,
            FailedRead {
                name: "huge.bin".into(),
                why: ReadFailure::TooLarge
            }
        );
    }

    #[test]
    fn a_picked_file_is_read_up_to_its_own_bound() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.png");
        std::fs::write(&path, b"12345").unwrap();
        assert_eq!(read_picked_file(&path, 5).unwrap(), b"12345");
        assert_eq!(read_picked_file(&path, 4), Err(ReadFailure::TooLarge));
    }

    #[test]
    fn a_picked_file_follows_the_attachments_path_rules() {
        let dir = tempfile::tempdir().unwrap();
        let sneaky = dir.path().join("sub").join("..").join("photo.png");
        for path in [Path::new("photo.png"), dir.path(), sneaky.as_path()] {
            assert_eq!(
                read_picked_file(path, 10),
                Err(ReadFailure::Unreadable),
                "{}",
                path.display()
            );
        }
    }
}
