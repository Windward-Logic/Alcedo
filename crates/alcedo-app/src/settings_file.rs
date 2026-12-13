//! How a settings file's JSON becomes [`SettingsDto`] and back, key by key.
//! Pure: the desktop's store reads and writes the file and calls these.
//!
//! - A value of the wrong kind falls back to the run's default for that key
//!   only (GNOME reads an unknown value as the default); the rest of the file
//!   is kept.
//! - A number outside its range is clamped, as GNOME clamps on read.
//! - A list of account ids loses only its junk entries and repeats.
//! - Keys this build does not know are kept when the file is written again,
//!   so a newer build's settings are not lost.

use std::ops::RangeInclusive;

use serde_json::{Map, Value};

use crate::contract::SettingsDto;
use crate::settings_rules::{
    ACTIVITY_LOG_LIMIT, FOLDER_PANE_WIDTH, FONT_SIZE, SEND_DELAY_SECONDS, WINDOW_HEIGHT,
    WINDOW_POSITION, WINDOW_WIDTH, decode_account_ids,
};

/// Fields holding a list of account ids.
const ACCOUNT_ID_LISTS: [&str; 4] = [
    "collapsed_accounts",
    "account_order",
    "collapsed_personal_folders",
    "hidden_accounts",
];

/// The field of folder ids mail was last moved to.
const RECENT_MOVE_FOLDERS: &str = "recent_move_folders";

/// What a file held, read against the run's defaults.
#[derive(Debug, PartialEq, Eq)]
pub struct StoredSettings {
    pub settings: SettingsDto,
    /// Known keys whose value could not be read and took the default.
    pub reset_keys: Vec<String>,
}

/// The numeric fields with a range, and that range. A stored number outside
/// it is brought in before the value is read.
pub fn ranged_fields() -> [(&'static str, RangeInclusive<i64>); 10] {
    let wide = |range: RangeInclusive<u32>| i64::from(*range.start())..=i64::from(*range.end());
    let font = i64::from(*FONT_SIZE.start())..=i64::from(*FONT_SIZE.end());
    let position = i64::from(*WINDOW_POSITION.start())..=i64::from(*WINDOW_POSITION.end());
    [
        ("window_width", wide(WINDOW_WIDTH)),
        ("window_height", wide(WINDOW_HEIGHT)),
        ("window_x", position.clone()),
        ("window_y", position),
        ("folder_pane_width", wide(FOLDER_PANE_WIDTH)),
        ("application_font_size", font.clone()),
        ("reader_font_size", font.clone()),
        ("editor_font_size", font),
        (
            "send_delay_seconds",
            i64::from(*SEND_DELAY_SECONDS.start())..=i64::from(*SEND_DELAY_SECONDS.end()),
        ),
        (
            "activity_log_limit",
            i64::from(*ACTIVITY_LOG_LIMIT.start())..=i64::from(*ACTIVITY_LOG_LIMIT.end()),
        ),
    ]
}

/// Read `stored` (a settings file's JSON) over `defaults`, key by key, and
/// tidy the result ([`SettingsDto::normalize`]). Anything but an object
/// gives `defaults`.
pub fn settings_from_stored(stored: &Value, defaults: &SettingsDto) -> StoredSettings {
    let Value::Object(stored) = stored else {
        return StoredSettings {
            settings: defaults.clone().normalized(),
            reset_keys: Vec::new(),
        };
    };
    let mut merged = as_object(defaults);
    let mut reset_keys = Vec::new();
    for (key, value) in stored {
        if !merged.contains_key(key) {
            continue;
        }
        let value = tidied(key, value);
        if is_readable(key, &value) {
            merged.insert(key.clone(), value);
        } else {
            reset_keys.push(key.clone());
        }
    }
    let settings = serde_json::from_value::<SettingsDto>(Value::Object(merged))
        .unwrap_or_else(|_| defaults.clone());
    StoredSettings {
        settings: settings.normalized(),
        reset_keys,
    }
}

/// The JSON to write for `settings`: its fields over what the file held
/// before, so keys this build does not know stay.
pub fn stored_with(previous: Option<Value>, settings: &SettingsDto) -> Value {
    let mut out = match previous {
        Some(Value::Object(previous)) => previous,
        _ => Map::new(),
    };
    out.extend(as_object(settings));
    Value::Object(out)
}

fn as_object(settings: &SettingsDto) -> Map<String, Value> {
    match serde_json::to_value(settings) {
        Ok(Value::Object(fields)) => fields,
        // A struct of plain fields always serialises to an object.
        _ => Map::new(),
    }
}

/// Whether `value` reads as the field `key`, on its own.
fn is_readable(key: &str, value: &Value) -> bool {
    let single = Map::from_iter([(key.to_string(), value.clone())]);
    serde_json::from_value::<SettingsDto>(Value::Object(single)).is_ok()
}

/// `value` with what GNOME would read past brought in: a number clamped
/// into its range, junk ids dropped from an id list.
fn tidied(key: &str, value: &Value) -> Value {
    if let Some((_, range)) = ranged_fields().into_iter().find(|(field, _)| *field == key)
        && let Some(number) = whole_number(value)
    {
        return Value::from(number.clamp(*range.start(), *range.end()));
    }
    if ACCOUNT_ID_LISTS.contains(&key)
        && let Value::Array(entries) = value
    {
        let ids = decode_account_ids(entries.iter().filter_map(Value::as_str));
        return Value::from_iter(ids.into_iter().map(|id| id.0.to_string()));
    }
    // GNOME's `parse_recent_move_folder_ids` keeps the entries that are ids.
    if key == RECENT_MOVE_FOLDERS
        && let Value::Array(entries) = value
    {
        return Value::from_iter(entries.iter().filter_map(Value::as_i64));
    }
    value.clone()
}

/// A whole number, however large; `None` for anything else.
fn whole_number(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_u64().map(|_| i64::MAX)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use alcedo_core::AccountId;
    use serde_json::json;
    use uuid::Uuid;

    use super::*;
    use crate::contract::{ReadingPane, SortColumn};

    fn read(stored: Value) -> StoredSettings {
        settings_from_stored(&stored, &SettingsDto::default())
    }

    #[test]
    fn a_window_position_is_clamped_and_an_unplaced_one_stays_unplaced() {
        let read_back =
            read(json!({"window_x": 900_000, "window_y": null, "window_maximized": true}));
        assert_eq!(read_back.settings.window_x, Some(100_000));
        assert_eq!(read_back.settings.window_y, None);
        assert!(read_back.settings.window_maximized);
        assert!(read_back.reset_keys.is_empty());
        let written = stored_with(None, &read_back.settings);
        assert_eq!(written["window_y"], Value::Null);
        assert_eq!(read(written).settings, read_back.settings);
    }

    #[test]
    fn a_bad_value_resets_only_its_key() {
        let read = read(json!({
            "window_width": 1111,
            "reading_pane": "sideways",
            "show_message_preview": "yes",
            "sort_column": "subject",
        }));
        assert_eq!(read.settings.window_width, 1111);
        assert_eq!(read.settings.sort_column, SortColumn::Subject);
        assert_eq!(read.settings.reading_pane, ReadingPane::Right);
        assert!(read.settings.show_message_preview);
        assert_eq!(read.reset_keys, ["reading_pane", "show_message_preview"]);
    }

    #[test]
    fn a_bad_value_takes_the_runs_default_not_the_schemas() {
        let defaults = SettingsDto {
            reading_pane: ReadingPane::Bottom,
            ..SettingsDto::default()
        };
        let read = settings_from_stored(&json!({"reading_pane": 3}), &defaults);
        assert_eq!(read.settings.reading_pane, ReadingPane::Bottom);
    }

    #[test]
    fn a_stored_170_pane_width_reads_as_180() {
        assert_eq!(
            read(json!({"folder_pane_width": 170}))
                .settings
                .folder_pane_width,
            180
        );
        assert_eq!(
            read(json!({"folder_pane_width": 600}))
                .settings
                .folder_pane_width,
            560
        );
    }

    #[test]
    fn numbers_too_big_or_below_zero_are_clamped_not_reset() {
        let read = read(json!({
            "editor_font_size": 300,
            "send_delay_seconds": -5,
            "activity_log_limit": 100_000,
            "window_height": 18_446_744_073_709_551_615u64,
        }));
        assert!(read.reset_keys.is_empty());
        assert_eq!(read.settings.editor_font_size, 24);
        assert_eq!(read.settings.send_delay_seconds, 0);
        assert_eq!(read.settings.activity_log_limit, 2000);
        assert_eq!(read.settings.window_height, 16_384);
    }

    #[test]
    fn a_fraction_is_the_wrong_kind_and_resets() {
        let read = read(json!({"reader_font_size": 15.5}));
        assert_eq!(read.settings.reader_font_size, 14);
        assert_eq!(read.reset_keys, ["reader_font_size"]);
    }

    #[test]
    fn an_id_list_loses_only_its_junk() {
        let (a, b) = (Uuid::from_u128(0xa), Uuid::from_u128(0xb));
        let read = read(json!({
            "account_order": [b.to_string(), "junk", 7, a.to_string(), b.to_string()],
        }));
        assert_eq!(read.settings.account_order, [AccountId(b), AccountId(a)]);
        assert!(read.reset_keys.is_empty());
    }

    #[test]
    fn the_recent_folders_lose_only_their_junk() {
        let read = read(json!({"recent_move_folders": [4, "x", 9, null]}));
        assert_eq!(
            read.settings.recent_move_folders,
            [alcedo_core::FolderId(4), alcedo_core::FolderId(9)]
        );
    }

    #[test]
    fn an_unknown_sort_or_list_mode_takes_the_default() {
        let read = read(json!({"sort_column": "flags", "message_list_mode": "threads"}));
        assert_eq!(read.settings.sort_column, SortColumn::Date);
        assert_eq!(
            read.settings.message_list_mode,
            crate::contract::MessageListMode::Conversation
        );
    }

    #[test]
    fn a_file_that_is_not_an_object_gives_the_defaults() {
        assert_eq!(read(json!([1, 2])).settings, SettingsDto::default());
    }

    #[test]
    fn unknown_keys_survive_a_write() {
        let previous = json!({"from_a_newer_build": {"x": 1}, "window_width": 900});
        let settings = SettingsDto {
            window_width: 1000,
            ..SettingsDto::default()
        };
        let written = stored_with(Some(previous), &settings);
        assert_eq!(written["from_a_newer_build"], json!({"x": 1}));
        assert_eq!(written["window_width"], 1000);
        assert_eq!(read(written).settings, settings);
    }

    #[test]
    fn every_ranged_field_exists() {
        let fields = as_object(&SettingsDto::default());
        for (field, _) in ranged_fields() {
            assert!(fields.contains_key(field), "{field}");
        }
        for field in ACCOUNT_ID_LISTS.into_iter().chain([RECENT_MOVE_FOLDERS]) {
            assert!(fields.contains_key(field), "{field}");
        }
    }
}
