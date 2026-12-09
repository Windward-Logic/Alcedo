//! The back end for systems without glibc (Windows, macOS): every lookup gives
//! the English text. Real catalogues for these systems come in Phase 8.
//!
//! Compiled on Linux too, only so its tests run there.

use crate::InitError;

pub(crate) fn init(_domain: &str) -> Result<(), InitError> {
    Ok(())
}

pub(crate) fn translate(_domain: &str, msgid: &str) -> String {
    msgid.to_string()
}

/// English picks the singular only for exactly one.
pub(crate) fn translate_plural(_domain: &str, singular: &str, plural: &str, count: u64) -> String {
    if count == 1 { singular } else { plural }.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_returns_msgid() {
        assert!(init("alcedo").is_ok());
        assert_eq!(translate("alcedo", "Open"), "Open");
    }

    #[test]
    fn fallback_plural_picks_by_count() {
        assert_eq!(translate_plural("alcedo", "one", "many", 1), "one");
        assert_eq!(translate_plural("alcedo", "one", "many", 0), "many");
        assert_eq!(translate_plural("alcedo", "one", "many", 2), "many");
    }
}
