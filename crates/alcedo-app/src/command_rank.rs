//! How well a command palette entry matches what was typed. Ported from the
//! GNOME palette; both apps rank with it.

/// Higher is better: the whole text, then its start, then a piece of it, then
/// the typed letters in order with other letters between them. `None` when the
/// letters are not all there. ASCII case does not matter.
pub fn fuzzy_score(haystack: &str, needle: &str) -> Option<u32> {
    if needle.is_empty() {
        return Some(0);
    }
    let hay = haystack.to_ascii_lowercase();
    let needle = needle.to_ascii_lowercase();
    if hay == needle {
        return Some(1000);
    }
    if hay.starts_with(&needle) {
        return Some(900);
    }
    if let Some(index) = hay.find(&needle) {
        return Some(800 - index.min(100) as u32);
    }
    let mut hay_chars = hay.chars().enumerate();
    let mut gap_penalty = 0u32;
    let mut last_match = None;
    for ch in needle.chars() {
        let (position, _) = hay_chars.find(|(_, hay_ch)| *hay_ch == ch)?;
        if let Some(last) = last_match {
            gap_penalty += (position - last - 1) as u32;
        }
        last_match = Some(position);
    }
    Some(400 - gap_penalty.min(200))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_empty_needle_scores_zero() {
        assert_eq!(fuzzy_score("Star", ""), Some(0));
    }

    #[test]
    fn fuzzy_prefix_beats_contains_beats_subsequence() {
        assert!(
            fuzzy_score("Star", "star").unwrap()
                > fuzzy_score("Mark as Unread", "star").unwrap_or(0)
        );
        assert!(
            fuzzy_score("Mark as Unread", "unread").unwrap()
                > fuzzy_score("Move to Folder…", "unread").unwrap_or(0)
        );
        assert!(
            fuzzy_score("Move to Folder…", "mtf").unwrap()
                > fuzzy_score("Mark as Unread", "mtf").unwrap_or(0)
        );
    }

    #[test]
    fn fuzzy_letters_close_together_beat_letters_far_apart() {
        assert!(fuzzy_score("a-b", "ab").unwrap() > fuzzy_score("a------b", "ab").unwrap());
    }
}
