//! The settings file against the GNOME schema: every schema key is a field
//! or listed with a reason, every field is a key, and the defaults, ranges
//! and choices are the schema's. Reads the XML with a small scanner (the
//! schema is plain: one `<key>` per setting, no nesting beyond its children).

use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;

use serde::Serialize;
use serde_json::Value;

use super::*;
use crate::settings_file::ranged_fields;

const SCHEMA: &str = include_str!("../../../../../data/email.alcedo.Mail.gschema.xml");

/// Schema key → settings field.
const MAPPED: [(&str, &str); 46] = [
    ("window-width", "window_width"),
    ("window-height", "window_height"),
    ("last-folder", "last_folder"),
    ("last-account", "last_account"),
    ("load-remote-images", "load_remote_images"),
    ("show-verification-codes", "show_verification_codes"),
    ("cleanup-verification-codes", "cleanup_verification_codes"),
    ("show-message-preview", "show_message_preview"),
    ("list-density", "list_density"),
    ("message-list-mode", "message_list_mode"),
    ("color-scheme", "color_scheme"),
    ("accent-color", "accent_color"),
    ("application-font-size", "application_font_size"),
    ("reader-font-size", "reader_font_size"),
    ("editor-font-size", "editor_font_size"),
    ("close-to-tray", "close_to_tray"),
    ("reading-pane", "reading_pane"),
    ("compose-format", "compose_format"),
    ("spell-check-inline", "spell_check_inline"),
    ("spell-check-language", "spell_check_language"),
    ("send-delay-seconds", "send_delay_seconds"),
    ("request-mdn", "request_mdn"),
    ("collect-outgoing-contacts", "collect_outgoing_contacts"),
    ("insert-tracking-pixel", "insert_tracking_pixel"),
    ("tracking-pixel-url", "tracking_pixel_url"),
    ("collapsed-folders", "collapsed_folders"),
    ("compose-format-by-account", "compose_format_by_account"),
    ("folder-pane-accounts", "folder_pane_accounts"),
    ("collapsed-accounts", "collapsed_accounts"),
    ("collapsed-personal-folders", "collapsed_personal_folders"),
    ("hidden-accounts", "hidden_accounts"),
    ("account-order", "account_order"),
    ("keyboard-shortcut-overrides", "keyboard_shortcut_overrides"),
    ("recent-move-folders", "recent_move_folders"),
    ("message-list-column-widths", "column_widths"),
    ("folder-pane-width", "folder_pane_width"),
    ("rail-visible", "rail_visible"),
    ("message-list-column-order", "column_order"),
    ("message-list-column-visible", "column_visible"),
    ("message-list-sort-column", "sort_column"),
    ("message-list-sort-order", "sort_order"),
    ("activity-log-limit", "activity_log_limit"),
    ("activity-log-filter", "activity_log_filter"),
    ("risky-attachment-extensions", "risky_attachment_extensions"),
    ("risky-attachment-mime-types", "risky_attachment_mime_types"),
    (
        "typical-inline-image-extensions",
        "typical_inline_image_extensions",
    ),
];

/// Schema keys the desktop app does not keep, and why.
const NOT_MAPPED: [(&str, &str); 6] = [
    ("spell-check-autocomplete", "no code in either app reads it"),
    ("spell-check-autocorrect", "no code in either app reads it"),
    ("spell-check-before-send", "no code in either app reads it"),
    (
        "folders-docked",
        "the desktop has no folder slide-out (a layout feature not built)",
    ),
    ("rail-expanded", "the desktop rail has no labels"),
    ("rail-width", "the desktop rail cannot be resized"),
];

/// Fields that are no schema key.
const FILE_ONLY: [&str; 4] = ["version", "window_maximized", "window_x", "window_y"];

/// Ranged fields with no `<range>` in the schema: the window size and
/// position are the desktop's own rule, the pane width is in the key's
/// description.
const RANGED_WITHOUT_SCHEMA_RANGE: [&str; 5] = [
    "window_width",
    "window_height",
    "window_x",
    "window_y",
    "folder_pane_width",
];

#[derive(Debug, Default)]
struct SchemaKey {
    kind: String,
    default: String,
    range: Option<RangeInclusive<i64>>,
    choices: Vec<String>,
    description: String,
}

/// Every `<key>` of the schema by name.
fn schema_keys() -> BTreeMap<String, SchemaKey> {
    let mut keys = BTreeMap::new();
    let mut rest = SCHEMA;
    while let Some(start) = rest.find("<key ") {
        let block = &rest[start..];
        let end = block.find("</key>").expect("every <key> is closed");
        let block = &block[..end];
        let head = &block[..block.find('>').expect("a key's tag ends")];
        let name = attribute(head, "name").expect("a key has a name");
        let key = SchemaKey {
            kind: attribute(head, "type").expect("a key has a type"),
            default: element(block, "default").expect("a key has a default"),
            range: block.find("<range ").map(|at| {
                let tag = &block[at..at + block[at..].find("/>").expect("range closes")];
                let bound = |name| {
                    attribute(tag, name)
                        .and_then(|value| value.parse().ok())
                        .expect("range bounds are numbers")
                };
                bound("min")..=bound("max")
            }),
            choices: block
                .match_indices("<choice ")
                .map(|(at, _)| {
                    let tag = &block[at..at + block[at..].find("/>").expect("choice closes")];
                    attribute(tag, "value").expect("a choice has a value")
                })
                .collect(),
            description: element(block, "description").unwrap_or_default(),
        };
        keys.insert(name, key);
        rest = &rest[start + end..];
    }
    keys
}

/// The value of `name="…"` or `name='…'` in a tag.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let at = tag.find(&format!(" {name}="))? + name.len() + 2;
    let quote = tag[at..].chars().next()?;
    let value = &tag[at + 1..];
    Some(value[..value.find(quote)?].to_string())
}

/// The text inside `<name>…</name>`, trimmed.
fn element(block: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let start = block.find(&open)? + open.len();
    let end = block[start..].find(&format!("</{name}>"))?;
    Some(block[start..start + end].trim().to_string())
}

/// A GVariant default (`true`, `14`, `'plain'`, `['a','b']`) as JSON.
fn default_as_json(kind: &str, text: &str) -> Value {
    let unquote = |item: &str| item.trim().trim_matches('\'').to_string();
    match kind {
        "b" => Value::Bool(text == "true"),
        "i" => Value::from(text.parse::<i64>().expect("an integer default")),
        "s" => Value::String(unquote(text)),
        "as" => {
            let inner = text.trim_start_matches('[').trim_end_matches(']').trim();
            if inner.is_empty() {
                return Value::Array(Vec::new());
            }
            Value::from_iter(inner.split(',').map(unquote))
        }
        other => panic!("schema type {other} has no rule here"),
    }
}

fn fields() -> serde_json::Map<String, Value> {
    match serde_json::to_value(SettingsDto::default()) {
        Ok(Value::Object(fields)) => fields,
        other => panic!("settings serialise to an object, not {other:?}"),
    }
}

fn wire(value: impl Serialize) -> String {
    serde_json::to_value(value)
        .unwrap()
        .as_str()
        .unwrap()
        .to_string()
}

/// Every variant's wire string; the `match` stops compiling when a variant
/// is added and not listed.
macro_rules! wires {
    ($ty:ty: $($variant:ident),+) => {{
        fn _every_variant_is_listed(value: $ty) {
            match value {
                $(<$ty>::$variant)|+ => {}
            }
        }
        BTreeSet::from_iter([$(wire(<$ty>::$variant)),+])
    }};
}

/// The wire strings of the enum behind each field with `<choices>`.
fn enum_wires(field: &str) -> Option<BTreeSet<String>> {
    Some(match field {
        "list_density" => wires!(ListDensity: Compact, Comfortable, Relaxed),
        "message_list_mode" => wires!(MessageListMode: Conversation, Flat),
        "color_scheme" => wires!(ColorScheme: System, Light, Dark),
        "accent_color" => {
            wires!(AccentColor: Default, Blue, Teal, Green, Yellow, Orange, Red, Pink, Purple, Slate)
        }
        "reading_pane" => wires!(ReadingPane: Right, Bottom),
        "compose_format" => wires!(BodyFormat: Plain, Html, Markdown),
        "folder_pane_accounts" => wires!(FolderPaneAccounts: Picker, Stacked),
        _ => return None,
    })
}

#[test]
fn every_schema_key_is_mapped_or_listed_with_a_reason() {
    let keys = schema_keys();
    assert_eq!(keys.len(), 52, "the schema has 52 keys");
    let mapped: BTreeSet<&str> = MAPPED.iter().map(|(key, _)| *key).collect();
    let listed: BTreeSet<&str> = NOT_MAPPED.iter().map(|(key, _)| *key).collect();
    assert!(mapped.is_disjoint(&listed));
    for name in keys.keys() {
        assert!(
            mapped.contains(name.as_str()) || listed.contains(name.as_str()),
            "schema key {name} is neither a field nor listed"
        );
    }
    for name in mapped.iter().chain(&listed) {
        assert!(keys.contains_key(*name), "{name} is not in the schema");
    }
    for (name, reason) in NOT_MAPPED {
        assert!(!reason.is_empty(), "{name} needs a reason");
    }
}

#[test]
fn every_field_is_a_schema_key() {
    let mapped: BTreeSet<&str> = MAPPED.iter().map(|(_, field)| *field).collect();
    assert_eq!(mapped.len(), MAPPED.len(), "a field is mapped twice");
    let fields = fields();
    for field in fields.keys() {
        assert!(
            mapped.contains(field.as_str()) || FILE_ONLY.contains(&field.as_str()),
            "field {field} is no schema key"
        );
    }
    for field in &mapped {
        assert!(fields.contains_key(*field), "{field} is not a field");
    }
}

#[test]
fn mapped_defaults_are_the_schemas() {
    let keys = schema_keys();
    let fields = fields();
    for (name, field) in MAPPED {
        let key = &keys[name];
        let schema = default_as_json(&key.kind, &key.default);
        let ours = &fields[field];
        // An empty string in the schema is "none" for an optional field.
        let same = *ours == schema || (ours.is_null() && schema == Value::String(String::new()));
        assert!(same, "{name}: schema {schema}, settings {ours}");
    }
}

#[test]
fn ranges_are_the_schemas() {
    let keys = schema_keys();
    let ranged: BTreeMap<&str, RangeInclusive<i64>> = ranged_fields().into_iter().collect();
    let field_of: BTreeMap<&str, &str> = MAPPED.into_iter().collect();
    let with_range: Vec<(&String, &SchemaKey)> =
        keys.iter().filter(|(_, key)| key.range.is_some()).collect();
    assert_eq!(with_range.len(), 5, "the schema has 5 <range>s");
    for (name, key) in with_range {
        let field = field_of[name.as_str()];
        assert_eq!(ranged.get(field), key.range.as_ref(), "{name}");
    }
    for field in ranged.keys() {
        let has_schema_range = MAPPED
            .iter()
            .any(|(name, mapped)| mapped == field && keys[*name].range.is_some());
        assert!(
            has_schema_range || RANGED_WITHOUT_SCHEMA_RANGE.contains(field),
            "{field} has a range the schema does not give"
        );
    }
}

#[test]
fn the_pane_width_range_is_the_one_its_description_gives() {
    let keys = schema_keys();
    let description = &keys["folder-pane-width"].description;
    let at = description
        .find("Clamped to ")
        .expect("the description says the range")
        + 11;
    let text = description[at..].trim_end_matches('.');
    let (min, max) = text.split_once('–').expect("min–max");
    let ranged: BTreeMap<&str, RangeInclusive<i64>> = ranged_fields().into_iter().collect();
    assert_eq!(
        ranged["folder_pane_width"],
        min.parse::<i64>().unwrap()..=max.parse::<i64>().unwrap()
    );
}

#[test]
fn choices_are_the_enums_wire_strings() {
    let keys = schema_keys();
    let field_of: BTreeMap<&str, &str> = MAPPED.into_iter().collect();
    let with_choices: Vec<(&String, &SchemaKey)> = keys
        .iter()
        .filter(|(_, key)| !key.choices.is_empty())
        .collect();
    // The plan said 8; the schema has 7.
    assert_eq!(with_choices.len(), 7, "the schema has 7 <choices>");
    for (name, key) in with_choices {
        let field = field_of[name.as_str()];
        let schema: BTreeSet<String> = key.choices.iter().cloned().collect();
        let ours = enum_wires(field).unwrap_or_else(|| panic!("{field} is no enum"));
        assert_eq!(ours, schema, "{name}");
    }
}

#[test]
fn the_sort_keys_hold_the_values_their_descriptions_name() {
    let keys = schema_keys();
    for name in ["from", "subject", "date", "size", "folder", "account"] {
        assert!(keys["message-list-sort-column"].description.contains(name));
        assert!(SortColumn::of_column(name).is_some(), "{name}");
    }
    for order in [SortOrder::Ascending, SortOrder::Descending] {
        assert!(
            keys["message-list-sort-order"]
                .description
                .contains(&wire(order))
        );
    }
}
