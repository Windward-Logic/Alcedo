//! Settings rules shared by both apps: the ranges a value may take and how
//! GNOME reads a stored value. Pure: no settings store, no clock. The GNOME
//! app (`alcedo-ui/src/settings.rs`, `preferences.rs`) calls these for its
//! GSettings keys; the desktop app for its JSON file and its Preferences.

use std::collections::HashSet;
use std::ops::RangeInclusive;

use alcedo_core::AccountId;
use alcedo_i18n::{ntr, tr};
use uuid::Uuid;

/// `window-width`: the desktop app's own limits (GNOME never reads the key).
pub const WINDOW_WIDTH: RangeInclusive<u32> = 640..=16_384;
/// `window-height`: as [`WINDOW_WIDTH`].
pub const WINDOW_HEIGHT: RangeInclusive<u32> = 480..=16_384;
/// `window_x`, `window_y` (the desktop's own): logical pixels from the top
/// left of the screen space, wide enough for any row of monitors.
pub const WINDOW_POSITION: RangeInclusive<i32> = -100_000..=100_000;
/// `folder-pane-width`: GNOME's `clamp_folder_pane_width` (the schema's
/// description says "Clamped to 180–560").
pub const FOLDER_PANE_WIDTH: RangeInclusive<u32> = 180..=560;
/// A folder pane width as GNOME keeps it: clamped into [`FOLDER_PANE_WIDTH`]
/// (`clamp_folder_pane_width`). A drag past the edge stops there.
pub fn clamp_folder_pane_width(width: i64) -> u32 {
    let (min, max) = (*FOLDER_PANE_WIDTH.start(), *FOLDER_PANE_WIDTH.end());
    // In range, so the cast cannot lose anything.
    width.clamp(i64::from(min), i64::from(max)) as u32
}
/// `application-font-size`, `reader-font-size`, `editor-font-size`.
pub const FONT_SIZE: RangeInclusive<u8> = 10..=24;
/// `send-delay-seconds`; 0 sends at once.
pub const SEND_DELAY_SECONDS: RangeInclusive<u8> = 0..=60;
/// `activity-log-limit` (the same as [`crate::activity_log::LIMIT_MIN`] to
/// [`crate::activity_log::LIMIT_MAX`]).
pub const ACTIVITY_LOG_LIMIT: RangeInclusive<u16> = 50..=2000;

/// What the Undo send row offers, in seconds (0 is Off). GNOME's
/// `SEND_DELAY_CHOICES` (`preferences.rs`).
pub const SEND_DELAY_CHOICES: [u32; 4] = [0, 5, 10, 20];

/// `recent-move-folders` keeps this many, newest first.
pub const MAX_RECENT_MOVE_FOLDERS: usize = 5;

/// The longest `spell-check-language` kept. Language tags are short
/// (`de_DE`, `sr-Latn-RS`); 35 is the longest tag BCP 47 asks software to
/// handle.
pub const MAX_SPELL_CHECK_LANGUAGE: usize = 35;

/// The longest `tracking-pixel-url` kept: what common browsers accept as a
/// link without trouble.
pub const MAX_TRACKING_PIXEL_URL: usize = 2048;

/// The longest text a typed type list (risky extensions, MIME types, inline
/// picture types) may be. GNOME's defaults are under 400 characters.
pub const MAX_TYPE_LIST_TEXT: usize = 4096;

/// A stored account id; anything else (empty, junk) is none.
pub fn decode_last_account(value: &str) -> Option<AccountId> {
    Uuid::parse_str(value).ok().map(AccountId)
}

/// Valid account ids in stored order; junk and repeats are dropped.
pub fn decode_account_ids(entries: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<AccountId> {
    let mut seen = HashSet::new();
    entries
        .into_iter()
        .filter_map(|entry| decode_last_account(entry.as_ref()))
        .filter(|id| seen.insert(*id))
        .collect()
}

/// An id list that is a set (collapsed accounts, hidden accounts, collapsed
/// "Folders" groups), as GNOME writes one: sorted, each id once.
pub fn sorted_account_ids(ids: &[AccountId]) -> Vec<AccountId> {
    let mut sorted = ids.to_vec();
    sorted.sort_by_key(|id| id.0);
    sorted.dedup();
    sorted
}

/// Index in [`SEND_DELAY_CHOICES`] of the closest choice at or below
/// `seconds`: a value the row does not offer snaps down.
pub fn send_delay_index(seconds: u32) -> u32 {
    SEND_DELAY_CHOICES
        .iter()
        .rposition(|&choice| choice <= seconds)
        .unwrap_or(0) as u32
}

/// The Undo send row's words for a choice: "Off", or "{n} seconds". GNOME's
/// `send_delay_label` (`preferences.rs`), which calls this one.
pub fn send_delay_label(seconds: u32) -> String {
    if seconds == 0 {
        tr!("Off")
    } else {
        ntr!("{n} second", "{n} seconds", seconds)
    }
}

/// The tracking pixel's address, only when inserting it is on and the
/// address is a well-formed HTTPS one with a host and no user or password. The engine refuses to send
/// anything else, so a malformed address is left out here, not sent into a
/// failing send.
pub fn effective_tracking_pixel_url(insert: bool, url: &str) -> Option<String> {
    if !insert {
        return None;
    }
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") {
        return None;
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    // The address goes into every message sent: a user name or password in
    // it would go to every recipient.
    let has_credentials = !parsed.username().is_empty() || parsed.password().is_some();
    (parsed.scheme() == "https" && parsed.host_str().is_some() && !has_credentials)
        .then(|| trimmed.to_string())
}

/// Empty (the system language) or a dictionary name such as `en_US`:
/// letters, digits, `-` and `_`, at most [`MAX_SPELL_CHECK_LANGUAGE`].
pub fn is_valid_spell_check_language(value: &str) -> bool {
    value.len() <= MAX_SPELL_CHECK_LANGUAGE
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

/// A tracking pixel address that may be kept: short enough and with no
/// control characters. Whether it is used is [`effective_tracking_pixel_url`].
pub fn is_valid_tracking_pixel_url(value: &str) -> bool {
    value.len() <= MAX_TRACKING_PIXEL_URL && !value.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity_log::{LIMIT_MAX, LIMIT_MIN};

    fn id(n: u128) -> AccountId {
        AccountId(Uuid::from_u128(n))
    }

    #[test]
    fn last_account_decodes_uuid_and_rejects_junk() {
        let account = Uuid::parse_str("aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa").unwrap();
        assert_eq!(
            decode_last_account(&account.to_string()),
            Some(AccountId(account))
        );
        assert_eq!(decode_last_account(""), None);
        assert_eq!(decode_last_account("nope"), None);
    }

    #[test]
    fn decode_account_ids_skips_junk_and_repeats() {
        let (a, b) = (id(0xa), id(0xb));
        let decoded = decode_account_ids([
            a.0.to_string(),
            "not-a-uuid".to_string(),
            b.0.to_string(),
            a.0.to_string(),
        ]);
        assert_eq!(decoded, vec![a, b]);
    }

    #[test]
    fn account_ids_keep_their_stored_order() {
        let ids = [id(0xc), id(0xa), id(0xb)];
        let stored: Vec<String> = ids.iter().map(|id| id.0.to_string()).collect();
        assert_eq!(decode_account_ids(&stored), ids);
    }

    #[test]
    fn a_set_of_account_ids_is_sorted_with_each_once() {
        assert_eq!(
            sorted_account_ids(&[id(3), id(1), id(3), id(2)]),
            [id(1), id(2), id(3)]
        );
    }

    #[test]
    fn send_delay_choices_snap_down() {
        assert_eq!(send_delay_index(0), 0);
        assert_eq!(send_delay_index(5), 1);
        assert_eq!(send_delay_index(10), 2);
        assert_eq!(send_delay_index(15), 2);
        assert_eq!(send_delay_index(20), 3);
        assert_eq!(send_delay_index(60), 3);
    }

    #[test]
    fn send_delay_choices_have_words() {
        assert_eq!(send_delay_label(0), "Off");
        assert_eq!(send_delay_label(5), "5 seconds");
        assert_eq!(send_delay_label(10), "10 seconds");
    }

    #[test]
    fn the_tracking_pixel_is_used_only_when_on_and_https() {
        let url = "https://track.example/p.gif";
        assert_eq!(effective_tracking_pixel_url(false, url), None);
        assert_eq!(
            effective_tracking_pixel_url(true, &format!("  {url} ")),
            Some(url.to_string())
        );
        assert_eq!(
            effective_tracking_pixel_url(true, "http://track.example/p.gif"),
            None
        );
        assert_eq!(effective_tracking_pixel_url(true, ""), None);
    }

    #[test]
    fn a_malformed_tracking_pixel_url_is_never_used() {
        for bad in [
            "https://",
            "https://exa mple.com/p.gif",
            "https://[::1/p.gif",
        ] {
            assert_eq!(effective_tracking_pixel_url(true, bad), None, "{bad}");
        }
    }

    /// Review finding: the address goes into every message sent, so a user
    /// name or password in it went to every recipient.
    #[test]
    fn a_tracking_pixel_url_with_a_user_or_password_is_never_used() {
        for bad in [
            "https://user:secret@track.example/p.gif",
            "https://user@track.example/p.gif",
            "https://:secret@track.example/p.gif",
        ] {
            assert_eq!(effective_tracking_pixel_url(true, bad), None, "{bad}");
        }
    }

    #[test]
    fn a_spell_check_language_is_a_short_tag_or_empty() {
        for good in ["", "en_US", "de", "sr-Latn-RS", "pt_BR"] {
            assert!(is_valid_spell_check_language(good), "{good}");
        }
        let long = "a".repeat(MAX_SPELL_CHECK_LANGUAGE + 1);
        for bad in ["en US", "en/US", "../../etc", "ü", long.as_str()] {
            assert!(!is_valid_spell_check_language(bad), "{bad}");
        }
    }

    #[test]
    fn a_tracking_pixel_url_has_no_control_characters_and_a_limit() {
        assert!(is_valid_tracking_pixel_url(""));
        assert!(is_valid_tracking_pixel_url("https://track.example/p.gif"));
        assert!(!is_valid_tracking_pixel_url("https://a.example/\n"));
        assert!(!is_valid_tracking_pixel_url("https://a.example/\u{7}"));
        let long = format!("https://a.example/{}", "x".repeat(MAX_TRACKING_PIXEL_URL));
        assert!(!is_valid_tracking_pixel_url(&long));
    }

    #[test]
    fn a_folder_pane_width_is_clamped_to_gnomes_range() {
        assert_eq!(clamp_folder_pane_width(-40), 180);
        assert_eq!(clamp_folder_pane_width(0), 180);
        assert_eq!(clamp_folder_pane_width(240), 240);
        assert_eq!(clamp_folder_pane_width(9999), 560);
    }

    #[test]
    fn the_activity_log_range_is_the_logs_own() {
        assert_eq!(i32::from(*ACTIVITY_LOG_LIMIT.start()), LIMIT_MIN);
        assert_eq!(i32::from(*ACTIVITY_LOG_LIMIT.end()), LIMIT_MAX);
    }
}
