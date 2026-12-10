//! The one table of actions: id, label, default keys, when an action applies
//! and what it does. Shortcuts use it now; menus and the command palette will.
//! A new action is a new entry in [`ACTIONS`], not a new branch.
//!
//! Ids, labels, keys and scopes are those of the GNOME command catalog
//! (`alcedo-ui/src/commands.rs`), so the `keyboard-shortcut-overrides` setting
//! applies to both apps. Keys are written as GNOME accelerators (`<Primary>a`)
//! and reach the front end already parsed.

use alcedo_core::MessageId;
use alcedo_i18n::trs;

use crate::contract::{ActionDto, ActionScope, Intent, KeyDto, SelectMode, Target};

/// What the actions need to know about the list and its selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ActionContext {
    pub total: u32,
    pub selected: u32,
    pub any_unseen: bool,
    pub any_seen: bool,
    pub any_unstarred: bool,
    pub any_starred: bool,
    /// A delete can still be taken back.
    pub can_undo: bool,
    /// The row the keyboard is on, when it is selected.
    pub focus: Option<MessageId>,
    /// The rows below and above the keyboard cursor, kept inside the list; the
    /// first row when there is no cursor.
    pub next: Option<MessageId>,
    pub previous: Option<MessageId>,
}

pub struct ActionSpec {
    pub id: &'static str,
    /// A function, so the label is translated when asked for.
    pub label: fn() -> &'static str,
    pub scope: ActionScope,
    pub default_keys: &'static [&'static str],
    pub enabled_when: fn(&ActionContext) -> bool,
    /// What running the action asks of the screen.
    pub intent: fn(&ActionContext) -> Option<Intent>,
}

fn select(id: Option<MessageId>, mode: SelectMode) -> Option<Intent> {
    id.map(|id| Intent::Select {
        ids: vec![id],
        mode,
    })
}

fn mark_seen(seen: bool) -> Option<Intent> {
    Some(Intent::SetSeen {
        target: Target::Selection,
        seen,
    })
}

fn has_rows(context: &ActionContext) -> bool {
    context.total > 0
}

fn has_selection(context: &ActionContext) -> bool {
    context.selected > 0
}

pub const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        id: "win.mail-next-message",
        label: || trs!("Next Message"),
        scope: ActionScope::List,
        default_keys: &["Down"],
        enabled_when: has_rows,
        intent: |context| select(context.next, SelectMode::Replace),
    },
    ActionSpec {
        id: "win.mail-previous-message",
        label: || trs!("Previous Message"),
        scope: ActionScope::List,
        default_keys: &["Up"],
        enabled_when: has_rows,
        intent: |context| select(context.previous, SelectMode::Replace),
    },
    ActionSpec {
        id: "win.mail-extend-next",
        label: || trs!("Extend Selection Down"),
        scope: ActionScope::List,
        default_keys: &["<Shift>Down"],
        enabled_when: has_rows,
        intent: |context| select(context.next, SelectMode::Range),
    },
    ActionSpec {
        id: "win.mail-extend-previous",
        label: || trs!("Extend Selection Up"),
        scope: ActionScope::List,
        default_keys: &["<Shift>Up"],
        enabled_when: has_rows,
        intent: |context| select(context.previous, SelectMode::Range),
    },
    ActionSpec {
        id: "win.mail-select-all",
        label: || trs!("Select All"),
        scope: ActionScope::Window,
        default_keys: &["<Primary>a"],
        enabled_when: |context| context.selected < context.total,
        intent: |_| Some(Intent::SelectAll),
    },
    // Escape leaves a multi-selection: back to the row the keyboard is on, or
    // to nothing when that row is not part of it.
    ActionSpec {
        id: "win.mail-collapse-selection",
        label: || trs!("Clear Selection"),
        scope: ActionScope::Window,
        default_keys: &["Escape"],
        enabled_when: |context| context.selected > 1,
        intent: |context| {
            Some(Intent::Select {
                ids: context.focus.into_iter().collect(),
                mode: SelectMode::Replace,
            })
        },
    },
    // As in GNOME, the star key unstars when every selected message already
    // has a star.
    ActionSpec {
        id: "win.mail-star",
        label: || trs!("Star"),
        scope: ActionScope::List,
        default_keys: &["s"],
        enabled_when: |context| context.any_unstarred || context.any_starred,
        intent: |context| {
            Some(Intent::SetFlagged {
                target: Target::Selection,
                flagged: context.any_unstarred,
            })
        },
    },
    ActionSpec {
        id: "win.mail-mark-read",
        label: || trs!("Mark as Read"),
        scope: ActionScope::List,
        default_keys: &["<Shift>i"],
        enabled_when: |context| context.any_unseen,
        intent: |_| mark_seen(true),
    },
    ActionSpec {
        id: "win.mail-mark-unread",
        label: || trs!("Mark as Unread"),
        scope: ActionScope::List,
        default_keys: &["u"],
        enabled_when: |context| context.any_seen,
        intent: |_| mark_seen(false),
    },
    // GNOME binds `#` in its table and the Delete key beside it.
    ActionSpec {
        id: "win.mail-delete",
        label: || trs!("Delete"),
        scope: ActionScope::List,
        default_keys: &["numbersign", "Delete"],
        enabled_when: has_selection,
        intent: |_| Some(Intent::Delete),
    },
    ActionSpec {
        id: "win.mail-delete-permanently",
        label: || trs!("Delete Permanently…"),
        scope: ActionScope::List,
        default_keys: &["<Shift>Delete"],
        enabled_when: has_selection,
        intent: |_| Some(Intent::DeletePermanently),
    },
    // GNOME has no command or key for this: its Undo is the toast's button.
    ActionSpec {
        id: "win.mail-undo",
        label: || trs!("Undo"),
        scope: ActionScope::List,
        default_keys: &[],
        enabled_when: |context| context.can_undo,
        intent: |_| Some(Intent::Undo),
    },
];

pub fn find(id: &str) -> Option<&'static ActionSpec> {
    ACTIONS.iter().find(|action| action.id == id)
}

/// The table as the front end gets it.
pub fn action_dtos() -> Vec<ActionDto> {
    ACTIONS
        .iter()
        .map(|action| ActionDto {
            id: action.id.to_string(),
            label: (action.label)().to_string(),
            scope: action.scope,
            keys: action
                .default_keys
                .iter()
                .filter_map(|accelerator| parse_accelerator(accelerator))
                .collect(),
        })
        .collect()
}

/// A GNOME accelerator in the web's terms: modifiers plus the value a browser
/// reports as `KeyboardEvent.key`. `None` for a key name not known here.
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

/// GDK key names that differ from the browser's, then the ones that match.
fn web_key(name: &str) -> Option<String> {
    let web = match name {
        "Down" => "ArrowDown",
        "Up" => "ArrowUp",
        "Left" => "ArrowLeft",
        "Right" => "ArrowRight",
        "Return" => "Enter",
        "numbersign" => "#",
        "comma" => ",",
        "question" => "?",
        "Delete" | "Escape" | "Home" | "End" => name,
        _ => {
            let function_key = name
                .strip_prefix('F')
                .is_some_and(|n| n.parse::<u8>().is_ok_and(|n| (1..=12).contains(&n)));
            if function_key || name.chars().count() == 1 {
                name
            } else {
                return None;
            }
        }
    };
    Some(web.to_string())
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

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
    fn gnome_accelerators_become_browser_keys() {
        assert_eq!(parse_accelerator("<Primary>a"), Some(key("a", true, false)));
        assert_eq!(parse_accelerator("<Shift>i"), Some(key("i", false, true)));
        assert_eq!(
            parse_accelerator("<Shift>Down"),
            Some(key("ArrowDown", false, true))
        );
        assert_eq!(
            parse_accelerator("numbersign"),
            Some(key("#", false, false))
        );
        assert_eq!(parse_accelerator("F5"), Some(key("F5", false, false)));
        assert_eq!(parse_accelerator("<Super>a"), None);
        assert_eq!(parse_accelerator("KP_Delete"), None);
    }

    #[test]
    fn every_default_key_is_understood_and_belongs_to_one_action() {
        let mut ids = HashSet::new();
        let mut keys = HashSet::new();
        for action in ACTIONS {
            assert!(ids.insert(action.id), "{} listed twice", action.id);
            for accelerator in action.default_keys {
                let parsed = parse_accelerator(accelerator);
                assert!(parsed.is_some(), "{accelerator} does not parse");
                assert!(keys.insert(format!("{parsed:?}")), "{accelerator} is taken");
            }
        }
    }

    #[test]
    fn star_key_unstars_only_when_every_selected_message_has_a_star() {
        let star = find("win.mail-star").unwrap();
        let wanted = |any_unstarred| {
            (star.intent)(&ActionContext {
                any_unstarred,
                any_starred: true,
                ..ActionContext::default()
            })
        };
        let flagged = |flagged| {
            Some(Intent::SetFlagged {
                target: Target::Selection,
                flagged,
            })
        };
        assert_eq!(wanted(true), flagged(true));
        assert_eq!(wanted(false), flagged(false));
    }
}
