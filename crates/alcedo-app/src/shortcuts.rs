//! Keyboard shortcuts as GNOME writes them: the saved overrides, an
//! accelerator (`<Primary>a`) as a browser reports the key, and a key as the
//! menus and palette show it.

use std::collections::HashMap;

use alcedo_i18n::trc;

use crate::contract::KeyDto;

/// Between the command id and the accelerator in one saved override.
const SEPARATOR: char = '\u{1f}';

/// The `keyboard-shortcut-overrides` setting as it is saved.
pub fn encode_overrides(map: &HashMap<String, String>) -> Vec<String> {
    let mut entries: Vec<String> = map
        .iter()
        .filter(|(id, trigger)| !id.is_empty() && !trigger.is_empty())
        .map(|(id, trigger)| format!("{id}{SEPARATOR}{trigger}"))
        .collect();
    entries.sort();
    entries
}

/// Command id → accelerator. Entries that do not have both are skipped.
pub fn decode_overrides(
    entries: impl IntoIterator<Item = impl AsRef<str>>,
) -> HashMap<String, String> {
    entries
        .into_iter()
        .filter_map(|entry| {
            let (id, trigger) = entry.as_ref().split_once(SEPARATOR)?;
            (!id.is_empty() && !trigger.is_empty()).then(|| (id.to_string(), trigger.to_string()))
        })
        .collect()
}

/// GNOME's `accel_in_use`: of `commands` (each id with its default key),
/// the first other than `except_id` whose key in effect (the user's own,
/// else the default) is `trigger`.
pub fn accel_in_use<'a>(
    trigger: &str,
    except_id: &str,
    commands: impl IntoIterator<Item = (&'a str, &'a str)>,
    overrides: &HashMap<String, String>,
) -> Option<&'a str> {
    let trigger = trigger.trim();
    if trigger.is_empty() {
        return None;
    }
    // Compared as keys, not as text: GTK names a pressed key `<Control>r`
    // where the defaults say `<Primary>r`. Text no browser key matches is
    // compared as written.
    let wanted = parse_accelerator(trigger);
    let is_trigger = |effective: &str| match (&wanted, parse_accelerator(effective)) {
        (Some(wanted), Some(effective)) => same_key(wanted, &effective),
        _ => effective.trim() == trigger,
    };
    commands
        .into_iter()
        .filter(|(id, _)| *id != except_id)
        .find(|(id, default)| is_trigger(overrides.get(*id).map_or(*default, String::as_str)))
        .map(|(id, _)| id)
}

/// Whether `a` and `b` are pressed the same way: a letter's case does not
/// matter, and Shift does not for a symbol some keyboards need it for (`#`,
/// `?`). The front end's key handling matches a press to a key by the same
/// rule (`state/shortcuts.ts` `matches`).
pub fn same_key(a: &KeyDto, b: &KeyDto) -> bool {
    let is_symbol = a.key.chars().count() == 1 && a.key.to_lowercase() == a.key.to_uppercase();
    a.key.to_lowercase() == b.key.to_lowercase()
        && a.ctrl == b.ctrl
        && a.alt == b.alt
        && (is_symbol || a.shift == b.shift)
}

/// A GNOME accelerator in the web's terms: modifiers plus the value a browser
/// reports as `KeyboardEvent.key`. `None` for a modifier or key not known here.
pub fn parse_accelerator(accelerator: &str) -> Option<KeyDto> {
    let (mut ctrl, mut shift, mut alt) = (false, false, false);
    let mut rest = accelerator.trim();
    while let Some(after) = rest.strip_prefix('<') {
        let (modifier, tail) = after.split_once('>')?;
        match modifier.to_ascii_lowercase().as_str() {
            "primary" | "control" | "ctrl" => ctrl = true,
            "shift" => shift = true,
            "alt" => alt = true,
            _ => return None,
        }
        rest = tail;
    }
    Some(KeyDto {
        key: web_key(rest)?,
        ctrl,
        shift,
        alt,
    })
}

/// GDK key names whose browser value differs.
const GDK_TO_WEB: &[(&str, &str)] = &[
    ("Down", "ArrowDown"),
    ("Up", "ArrowUp"),
    ("Left", "ArrowLeft"),
    ("Right", "ArrowRight"),
    ("Return", "Enter"),
    ("BackSpace", "Backspace"),
    ("Page_Up", "PageUp"),
    ("Page_Down", "PageDown"),
    ("space", " "),
    ("numbersign", "#"),
    ("comma", ","),
    ("period", "."),
    ("slash", "/"),
    ("backslash", "\\"),
    ("question", "?"),
    ("exclam", "!"),
    ("at", "@"),
    ("dollar", "$"),
    ("percent", "%"),
    ("asciicircum", "^"),
    ("ampersand", "&"),
    ("asterisk", "*"),
    ("parenleft", "("),
    ("parenright", ")"),
    ("underscore", "_"),
    ("minus", "-"),
    ("plus", "+"),
    ("equal", "="),
    ("bracketleft", "["),
    ("bracketright", "]"),
    ("braceleft", "{"),
    ("braceright", "}"),
    ("bar", "|"),
    ("semicolon", ";"),
    ("colon", ":"),
    ("apostrophe", "'"),
    ("quotedbl", "\""),
    ("less", "<"),
    ("greater", ">"),
    ("grave", "`"),
    ("asciitilde", "~"),
];

/// Names GDK and the browser spell the same.
const SHARED_NAMES: &[&str] = &["Delete", "Escape", "Home", "End", "Insert", "Tab"];

fn web_key(name: &str) -> Option<String> {
    if let Some((_, web)) = GDK_TO_WEB.iter().find(|(gdk, _)| *gdk == name) {
        return Some((*web).to_string());
    }
    let is_function_key = name
        .strip_prefix('F')
        .is_some_and(|n| n.parse::<u8>().is_ok_and(|n| (1..=12).contains(&n)));
    (is_function_key || SHARED_NAMES.contains(&name) || name.chars().count() == 1)
        .then(|| name.to_string())
}

/// The keys to press, one label each: `["Ctrl", "Shift", "R"]`.
pub fn key_labels(key: &KeyDto) -> Vec<String> {
    let mut labels = Vec::new();
    if key.shift {
        labels.push(trc!("keyboard key", "Shift"));
    }
    if key.ctrl {
        labels.push(trc!("keyboard key", "Ctrl"));
    }
    if key.alt {
        labels.push(trc!("keyboard key", "Alt"));
    }
    labels.push(match key.key.as_str() {
        "Delete" => trc!("keyboard key", "Delete"),
        "Escape" => trc!("keyboard key", "Esc"),
        "ArrowUp" => "↑".to_string(),
        "ArrowDown" => "↓".to_string(),
        "ArrowLeft" => "←".to_string(),
        "ArrowRight" => "→".to_string(),
        " " => trc!("keyboard key", "Space"),
        one if one.chars().count() == 1 => one.to_uppercase(),
        named => named.to_string(),
    });
    labels
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: &str, ctrl: bool, shift: bool) -> KeyDto {
        KeyDto {
            key: key.to_string(),
            ctrl,
            shift,
            alt: false,
        }
    }

    #[test]
    fn encode_decode_shortcut_override_round_trip() {
        let map = HashMap::from([(
            "app.command-palette".to_string(),
            "<Primary><Shift>p".to_string(),
        )]);
        assert_eq!(decode_overrides(encode_overrides(&map)), map);
    }

    #[test]
    fn decode_skips_malformed_entries() {
        let decoded = decode_overrides([
            "app.compose\u{1f}<Primary>n",
            "no-separator",
            "\u{1f}trigger-only",
            "empty-trigger\u{1f}",
        ]);
        assert_eq!(decoded.len(), 1);
        assert_eq!(
            decoded.get("app.compose").map(String::as_str),
            Some("<Primary>n")
        );
    }

    const COMMANDS: [(&str, &str); 3] = [
        ("win.mail-select-all", "<Primary>a"),
        ("win.mail-reply", "<Primary>r"),
        ("list.win.mail-reply", "r"),
    ];

    #[test]
    fn a_key_in_use_names_the_command_that_has_it() {
        let none = HashMap::new();
        let owner = |trigger, except| accel_in_use(trigger, except, COMMANDS, &none);
        assert_eq!(
            owner("<Primary>r", "win.mail-select-all"),
            Some("win.mail-reply")
        );
        assert_eq!(owner("r", "win.mail-reply"), Some("list.win.mail-reply"));
        // A command's own key is no clash, and an unused key has no owner.
        assert_eq!(owner("<Primary>r", "win.mail-reply"), None);
        assert_eq!(owner("<Primary>j", "win.mail-reply"), None);
        assert_eq!(owner("  ", "win.mail-reply"), None);
    }

    #[test]
    fn a_saved_key_takes_the_place_of_the_default() {
        let moved = HashMap::from([("win.mail-reply".to_string(), "<Primary>j".to_string())]);
        let owner = |trigger| accel_in_use(trigger, "win.mail-select-all", COMMANDS, &moved);
        assert_eq!(owner("<Primary>j"), Some("win.mail-reply"));
        assert_eq!(owner("<Primary>r"), None, "the default is free again");
    }

    /// GTK 4 names the key a person presses `<Control>r` (and Shift+Ctrl+?
    /// `<Shift><Control>question`), while the defaults say `<Primary>r` and
    /// `<Primary>question`: the same keys.
    #[test]
    fn a_key_is_in_use_however_gtk_spells_it() {
        let none = HashMap::new();
        let commands = [
            ("win.mail-select-all", "<Primary>a"),
            ("win.mail-reply", "<Primary>r"),
            ("win.mail-mark-read", "<Shift>i"),
            ("app.keyboard-shortcuts", "<Primary>question"),
        ];
        let owner = |trigger| accel_in_use(trigger, "win.mail-select-all", commands, &none);
        assert_eq!(owner("<Control>r"), Some("win.mail-reply"));
        assert_eq!(owner("<Shift>I"), Some("win.mail-mark-read"));
        assert_eq!(
            owner("<Shift><Control>question"),
            Some("app.keyboard-shortcuts")
        );
        assert_eq!(owner("<Control><Shift>r"), None, "Shift makes another key");
    }

    #[test]
    fn gnome_accelerators_become_browser_keys() {
        assert_eq!(parse_accelerator("<Primary>a"), Some(key("a", true, false)));
        assert_eq!(parse_accelerator("<Control>p"), Some(key("p", true, false)));
        assert_eq!(parse_accelerator("<Shift>i"), Some(key("i", false, true)));
        assert_eq!(
            parse_accelerator("<Shift>Down"),
            Some(key("ArrowDown", false, true))
        );
        assert_eq!(
            parse_accelerator("numbersign"),
            Some(key("#", false, false))
        );
        assert_eq!(parse_accelerator("slash"), Some(key("/", false, false)));
        assert_eq!(parse_accelerator("F5"), Some(key("F5", false, false)));
    }

    #[test]
    fn accelerators_a_browser_cannot_match_are_refused() {
        assert_eq!(parse_accelerator("<Super>a"), None);
        assert_eq!(parse_accelerator("KP_Delete"), None);
        assert_eq!(parse_accelerator("<Primary"), None);
    }

    #[test]
    fn keys_are_shown_as_the_keyboard_names_them() {
        let shown = |accelerator| key_labels(&parse_accelerator(accelerator).unwrap()).join("+");
        assert_eq!(shown("<Primary>comma"), "Ctrl+,");
        assert_eq!(shown("<Primary><Shift>r"), "Shift+Ctrl+R");
        assert_eq!(shown("<Shift>Delete"), "Shift+Delete");
        assert_eq!(shown("numbersign"), "#");
        assert_eq!(shown("F9"), "F9");
    }
}
