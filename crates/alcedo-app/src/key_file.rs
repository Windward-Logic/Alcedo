//! Reading the secret key file picked under "Import key" (Phase 7 decision
//! 5). Rust reads it, so the key never passes through the webview; it comes
//! back wrapped in a [`SecretText`], so no `Debug` output can print it.
//!
//! The rules: at most [`MAX_KEY_FILE_BYTES`] (an armoured secret key is a few
//! kilobytes; a bigger file is not a key and is not read whole), and text
//! only, as GNOME reads it (`read_to_string`): a binary `.gpg` key is not
//! taken, there or here.

use std::io::Read;
use std::path::Path;

use alcedo_core::SecretText;
use alcedo_i18n::{tr, trs};

/// 1 MiB.
pub const MAX_KEY_FILE_BYTES: u64 = 1024 * 1024;

/// Why a picked file was not taken as a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyFileRefusal {
    /// Larger than [`MAX_KEY_FILE_BYTES`].
    TooLarge,
    /// It could not be opened or read.
    Unreadable,
    /// Not UTF-8 text (a binary key, or not a key at all).
    NotText,
}

impl KeyFileRefusal {
    /// What the Preferences window's toast says.
    pub fn text(self) -> String {
        match self {
            Self::TooLarge => tr!("This file is too large to be an OpenPGP key."),
            Self::Unreadable | Self::NotText => trs!("Could not read file").to_string(),
        }
    }
}

/// The text of the key file at `path`. Reads at most one byte past the limit,
/// so a huge file costs no more than a small one.
pub fn read_key_file(path: &Path) -> Result<SecretText, KeyFileRefusal> {
    let file = std::fs::File::open(path).map_err(|_| KeyFileRefusal::Unreadable)?;
    let mut bytes = Vec::new();
    file.take(MAX_KEY_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| KeyFileRefusal::Unreadable)?;
    key_text(bytes)
}

/// The rules on what was read: the size, then text.
pub fn key_text(bytes: Vec<u8>) -> Result<SecretText, KeyFileRefusal> {
    if bytes.len() as u64 > MAX_KEY_FILE_BYTES {
        return Err(KeyFileRefusal::TooLarge);
    }
    String::from_utf8(bytes)
        .map(SecretText::from)
        .map_err(|_| KeyFileRefusal::NotText)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_file_up_to_the_limit_is_read_as_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test-only.asc");
        let text = format!("-----BEGIN PGP PRIVATE KEY BLOCK-----\n{}", "a".repeat(100));
        std::fs::write(&path, &text).unwrap();
        assert_eq!(read_key_file(&path).unwrap().expose(), text);

        let at_limit = vec![b'a'; MAX_KEY_FILE_BYTES as usize];
        assert!(key_text(at_limit).is_ok());
    }

    #[test]
    fn a_file_over_one_mebibyte_is_refused_without_reading_it_whole() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.asc");
        std::fs::write(&path, vec![b'a'; MAX_KEY_FILE_BYTES as usize + 1]).unwrap();
        assert_eq!(read_key_file(&path), Err(KeyFileRefusal::TooLarge));
    }

    #[test]
    fn binary_and_missing_files_are_refused() {
        assert_eq!(
            key_text(vec![0x99, 0x01, 0xff, 0xfe]),
            Err(KeyFileRefusal::NotText)
        );
        assert_eq!(
            read_key_file(Path::new("/nonexistent/alcedo-7.3/key.asc")),
            Err(KeyFileRefusal::Unreadable)
        );
    }
}
