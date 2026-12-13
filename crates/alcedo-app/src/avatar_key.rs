//! The key on chip photo addresses (review finding 6). A mail document can
//! name `/avatar/<account>` on the mail origin; the photo is served only to
//! an address that also carries this key, which only Rust and the app's own
//! page (through the DTOs) ever see. The host makes a new one each run.

use std::fmt;

/// Hex characters of the key: 128 random bits.
pub const AVATAR_KEY_HEX_LEN: usize = 32;

/// The run's avatar key: 32 lowercase hex characters. Its `Debug` shows no
/// part of it, so a logged config never carries it.
#[derive(Clone, PartialEq, Eq)]
pub struct AvatarKey(String);

impl AvatarKey {
    /// The key written as `hex`, if it has the key's form.
    pub fn from_hex(hex: &str) -> Option<Self> {
        let is_key = hex.len() == AVATAR_KEY_HEX_LEN
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        is_key.then(|| Self(hex.to_string()))
    }

    /// The key made of `bytes` (the host's random bits).
    pub fn from_bytes(bytes: [u8; AVATAR_KEY_HEX_LEN / 2]) -> Self {
        Self(bytes.iter().map(|b| format!("{b:02x}")).collect())
    }

    /// As it stands in an address (`k=`).
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for AvatarKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AvatarKey(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_written_as_32_lowercase_hex_characters() {
        let key = AvatarKey::from_bytes([0xab; 16]);
        assert_eq!(key.as_str(), "ab".repeat(16));
        assert_eq!(AvatarKey::from_hex(key.as_str()), Some(key));
    }

    #[test]
    fn text_of_another_form_is_no_key() {
        for text in [
            "",
            "abc",
            &"AB".repeat(16),
            &"g0".repeat(16),
            &"ab".repeat(17),
        ] {
            assert_eq!(AvatarKey::from_hex(text), None, "{text}");
        }
    }

    #[test]
    fn the_key_never_shows_in_debug_output() {
        let key = AvatarKey::from_bytes([0x5a; 16]);
        assert!(!format!("{key:?}").contains("5a"));
    }
}
