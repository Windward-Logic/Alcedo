//! The vault file's bytes: a header, a nonce, and the secrets sealed with
//! AES-256-GCM.
//!
//! ```text
//! offset  size  what
//! 0       8     magic "ALCVAULT"
//! 8       2     format version, little-endian (1)
//! 10      12    nonce, fresh for every write
//! 22      n+16  the encoded secrets, encrypted, then the 16-byte GCM tag
//! ```
//!
//! The header (magic and version) is the AEAD's associated data: the tag
//! covers it, so an edited header fails the check like edited ciphertext.
//! Pure code: no files, no clock; the nonce is handed in.

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use zeroize::Zeroizing;

use super::{Unreadable, VaultError, VaultKey};

const MAGIC: [u8; 8] = *b"ALCVAULT";
/// The format this code writes and the only one it reads.
pub(super) const VERSION: u16 = 1;
const HEADER_LEN: usize = MAGIC.len() + 2;
pub(super) const NONCE_LEN: usize = aws_lc_rs::aead::NONCE_LEN;
const TAG_LEN: usize = 16;
/// Where the nonce starts (tests read it) and where the sealed body starts.
#[cfg(test)]
pub(super) const NONCE_AT: usize = HEADER_LEN;
const BODY_AT: usize = HEADER_LEN + NONCE_LEN;

fn header() -> [u8; HEADER_LEN] {
    let mut header = [0; HEADER_LEN];
    header[..MAGIC.len()].copy_from_slice(&MAGIC);
    header[MAGIC.len()..].copy_from_slice(&VERSION.to_le_bytes());
    header
}

/// The AES-256-GCM key, built once from the vault key. aws-lc keeps it in
/// memory it allocated and clears that memory when it frees it
/// (`OPENSSL_free` calls `OPENSSL_cleanse`).
pub(super) struct Cipher {
    key: LessSafeKey,
}

impl Cipher {
    pub(super) fn new(key: VaultKey) -> Result<Self, VaultError> {
        // `key` is dropped (and its bytes wiped) when this returns.
        let unbound = UnboundKey::new(&AES_256_GCM, key.bytes()).map_err(|_| VaultError::Key)?;
        Ok(Self {
            key: LessSafeKey::new(unbound),
        })
    }

    /// The whole file for `plaintext`, sealed under `nonce`. The plaintext is
    /// copied into the output and encrypted there, so no clear copy is left
    /// in it; the caller's buffer is wiped when the caller drops it.
    pub(super) fn seal(
        &self,
        nonce: [u8; NONCE_LEN],
        plaintext: &Zeroizing<Vec<u8>>,
    ) -> Result<Vec<u8>, VaultError> {
        let mut file = Vec::with_capacity(BODY_AT + plaintext.len() + TAG_LEN);
        file.extend_from_slice(&header());
        file.extend_from_slice(&nonce);
        file.extend_from_slice(plaintext);
        let (head, body) = file.split_at_mut(BODY_AT);
        let tag = self
            .key
            .seal_in_place_separate_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(&head[..HEADER_LEN]),
                body,
            )
            .map_err(|_| VaultError::Seal)?;
        file.extend_from_slice(tag.as_ref());
        Ok(file)
    }

    /// The plaintext of a vault file, or why it cannot be trusted. Never
    /// returns bytes the tag did not prove.
    pub(super) fn open(&self, file: &[u8]) -> Result<Zeroizing<Vec<u8>>, Unreadable> {
        if file.len() < BODY_AT + TAG_LEN {
            return Err(Unreadable::TooShort);
        }
        let (head, rest) = file.split_at(HEADER_LEN);
        if head[..MAGIC.len()] != MAGIC {
            return Err(Unreadable::NotAVault);
        }
        let version = u16::from_le_bytes([head[MAGIC.len()], head[MAGIC.len() + 1]]);
        if version != VERSION {
            return Err(Unreadable::UnknownVersion(version));
        }
        let (nonce, sealed) = rest.split_at(NONCE_LEN);
        let nonce: [u8; NONCE_LEN] = nonce.try_into().map_err(|_| Unreadable::TooShort)?;
        let mut body = Zeroizing::new(sealed.to_vec());
        let plain_len = self
            .key
            .open_in_place(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(head),
                body.as_mut_slice(),
            )
            .map_err(|_| Unreadable::FailedCheck)?
            .len();
        body.truncate(plain_len);
        Ok(body)
    }
}
