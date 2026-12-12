//! The secrets inside the vault and their encoding (the plaintext that gets
//! sealed). Pure code: no files, no crypto.
//!
//! Encoding, all lengths little-endian `u32`:
//!
//! ```text
//! account count; per account secret: owner id (16 bytes), kind, value
//! app count;     per app secret:      kind, value
//! ```
//!
//! where each kind and value is its length then its UTF-8 bytes. Kinds are
//! kept by name (`SecretKind::as_str`), so a kind this version does not know
//! is kept as it is.

use std::collections::HashMap;

use zeroize::Zeroizing;

use super::Unreadable;

/// A secret value. Wiped when dropped.
pub(super) type Secret = Zeroizing<String>;

/// Every secret in one vault: account secrets by `(owner id, kind name)` and
/// app secrets by kind name. No `Debug`, so values cannot be printed.
#[derive(Default)]
pub(super) struct Contents {
    pub(super) by_account: HashMap<(uuid::Uuid, String), Secret>,
    pub(super) by_app: HashMap<String, Secret>,
}

const LEN_BYTES: usize = 4;

impl Contents {
    /// The encoded bytes, in a buffer sized exactly up front (so it never
    /// reallocates and leaves no unwiped copy) and wiped when dropped.
    pub(super) fn encode(&self) -> Zeroizing<Vec<u8>> {
        let mut out = Zeroizing::new(Vec::with_capacity(self.encoded_len()));
        put_len(&mut out, self.by_account.len());
        for ((owner_id, kind), value) in &self.by_account {
            out.extend_from_slice(owner_id.as_bytes());
            put_text(&mut out, kind);
            put_text(&mut out, value);
        }
        put_len(&mut out, self.by_app.len());
        for (kind, value) in &self.by_app {
            put_text(&mut out, kind);
            put_text(&mut out, value);
        }
        out
    }

    fn encoded_len(&self) -> usize {
        let text = |s: &str| LEN_BYTES + s.len();
        let accounts: usize = self
            .by_account
            .iter()
            .map(|((_, kind), value)| 16 + text(kind) + text(value))
            .sum();
        let apps: usize = self
            .by_app
            .iter()
            .map(|(kind, value)| text(kind) + text(value))
            .sum();
        2 * LEN_BYTES + accounts + apps
    }

    /// Read back what [`encode`](Self::encode) wrote. The bytes already
    /// passed the GCM check, so a failure here means a bug, not an attack;
    /// it is still refused rather than half-read.
    pub(super) fn decode(bytes: &[u8]) -> Result<Self, Unreadable> {
        let mut reader = Reader { bytes, at: 0 };
        let mut contents = Self::default();
        for _ in 0..reader.len()? {
            let owner_id = uuid::Uuid::from_bytes(reader.array()?);
            let kind = reader.text()?.to_owned();
            let value = Zeroizing::new(reader.text()?.to_owned());
            contents.by_account.insert((owner_id, kind), value);
        }
        for _ in 0..reader.len()? {
            let kind = reader.text()?.to_owned();
            let value = Zeroizing::new(reader.text()?.to_owned());
            contents.by_app.insert(kind, value);
        }
        if reader.at != bytes.len() {
            return Err(Unreadable::BadContents);
        }
        Ok(contents)
    }
}

fn put_len(out: &mut Vec<u8>, len: usize) {
    let len = u32::try_from(len).expect("a vault entry is far below 4 GiB");
    out.extend_from_slice(&len.to_le_bytes());
}

fn put_text(out: &mut Vec<u8>, text: &str) {
    put_len(out, text.len());
    out.extend_from_slice(text.as_bytes());
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Unreadable> {
        let end = self.at.checked_add(n).ok_or(Unreadable::BadContents)?;
        let slice = self
            .bytes
            .get(self.at..end)
            .ok_or(Unreadable::BadContents)?;
        self.at = end;
        Ok(slice)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], Unreadable> {
        self.take(N)?
            .try_into()
            .map_err(|_| Unreadable::BadContents)
    }

    fn len(&mut self) -> Result<usize, Unreadable> {
        Ok(u32::from_le_bytes(self.array()?) as usize)
    }

    /// The next length-prefixed text, borrowed from the (wiped-on-drop)
    /// plaintext buffer; values are copied once, into a [`Secret`].
    fn text(&mut self) -> Result<&'a str, Unreadable> {
        let len = self.len()?;
        std::str::from_utf8(self.take(len)?).map_err(|_| Unreadable::BadContents)
    }
}
