//! The Keyboard tab of the Preferences window (GNOME's `keyboard_prefs.rs`):
//! a row per changeable key, the "Set shortcut" question a row opens, and
//! Restore Defaults.
//!
//! - The question takes the next key pressed, as the browser reported it:
//!   Escape cancels, Backspace alone puts the command's own key back, a key
//!   another command has says "That shortcut is already used by {command}."
//!   and keeps waiting, any other key is saved (GNOME's accelerator text,
//!   in `keyboard-shortcut-overrides`). Keys that cannot be saved (a modifier
//!   alone, Super) keep it waiting.
//! - Restore Defaults asks first, then clears every saved key.
//! - A saved key works at once: the settings, the keys the page runs and the
//!   list's buttons (their tooltips) go to every window; the menus, the
//!   palette and the shortcuts dialog read the keys each time they are drawn.
//!
//! The logs name the command, never the key.

use alcedo_i18n::{tr, trf};

use super::preferences::{self, Question};
use super::{AppState, IntentError, Outcome, composing, extensions, settings};
use crate::actions::{
    ACTIONS, Overrides, action_dtos, default_key, is_default_key, key_owner, remappable_label,
};
use crate::contract::{ConfirmDto, KeyPressDto, KeyboardTabDto, PatchKind, ShortcutCaptureDto};
use crate::shortcuts::{Capture, capture_of, decode_overrides, encode_overrides};

/// The "Set shortcut" question: the key it is about, and the refusal of the
/// last key pressed, if that one was taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Capturing {
    action: &'static str,
    conflict: Option<&'static str>,
}

/// A Keyboard row: the question for its key. Only a changeable key has one.
pub(super) fn open_capture(state: &mut AppState, action: &str) -> Result<(), IntentError> {
    let Some(window) = state.preferences.window.as_mut() else {
        return Err(IntentError::NoPreferencesWindow);
    };
    if window.question.is_some() {
        return Ok(());
    }
    // The table's own id, which the question keeps.
    let action = ACTIONS
        .iter()
        .flat_map(|spec| spec.bindings)
        .find_map(|binding| binding.override_id.filter(|id| *id == action))
        .ok_or(IntentError::UnknownAction)?;
    tracing::debug!(action, "keyboard: set shortcut asked");
    window.capture = Some(Capturing {
        action,
        conflict: None,
    });
    Ok(())
}

/// A key pressed while the question is open. One that arrives after it
/// closed (a fast second key) is let go.
pub(super) fn captured(state: &mut AppState, press: &KeyPressDto, out: &mut Outcome) {
    let Some(capturing) = state
        .preferences
        .window
        .as_ref()
        .and_then(|window| window.capture.clone())
    else {
        tracing::debug!("keyboard: a key after the question closed");
        return;
    };
    let mut overrides = saved(state);
    match capture_of(press) {
        Capture::Ignore => return,
        Capture::Cancel => {}
        Capture::RestoreDefault => {
            // The default may have gone to another command since: as for a
            // new key, say which, and keep waiting.
            let taken = default_key(capturing.action)
                .and_then(|default| key_owner(default, capturing.action, &overrides));
            if let Some(owner) = taken {
                tracing::debug!(action = capturing.action, "keyboard: the default is taken");
                set_capture(
                    state,
                    Capturing {
                        conflict: Some(owner),
                        ..capturing
                    },
                );
                return;
            }
            if overrides.remove(capturing.action).is_some() {
                tracing::info!(
                    action = capturing.action,
                    "keyboard: shortcut back to its default"
                );
                write(state, &overrides, out);
            }
        }
        Capture::Key(accelerator) => {
            if let Some(owner) = key_owner(&accelerator, capturing.action, &overrides) {
                tracing::debug!(action = capturing.action, "keyboard: the key is taken");
                set_capture(
                    state,
                    Capturing {
                        conflict: Some(owner),
                        ..capturing
                    },
                );
                return;
            }
            tracing::info!(action = capturing.action, "keyboard: shortcut changed");
            if is_default_key(capturing.action, &accelerator) {
                overrides.remove(capturing.action);
            } else {
                overrides.insert(capturing.action.to_string(), accelerator);
            }
            write(state, &overrides, out);
        }
    }
    close_capture(state);
}

/// The question's Cancel.
pub(super) fn close_capture(state: &mut AppState) {
    if let Some(window) = state.preferences.window.as_mut() {
        window.capture = None;
    }
}

/// "Restore Defaults": ask first, as GNOME does.
pub(super) fn ask_restore(state: &mut AppState) {
    close_capture(state);
    preferences::ask(state, Question::RestoreShortcuts);
}

/// The answer to "Restore default shortcuts?" (question `question`).
pub(super) fn answer_restore(state: &mut AppState, question: u32, accept: bool, out: &mut Outcome) {
    if !preferences::take_question(state, question, Question::RestoreShortcuts) {
        tracing::debug!("keyboard: an answer to a question no longer asked");
        return;
    }
    if !accept {
        return;
    }
    tracing::info!("keyboard: every shortcut back to its default");
    write(state, &Default::default(), out);
}

fn set_capture(state: &mut AppState, capturing: Capturing) {
    if let Some(window) = state.preferences.window.as_mut() {
        window.capture = Some(capturing);
    }
}

fn saved(state: &AppState) -> std::collections::HashMap<String, String> {
    decode_overrides(&state.settings.keyboard_shortcut_overrides)
}

/// Keep `overrides`, and send everything that shows a key.
fn write(
    state: &mut AppState,
    overrides: &std::collections::HashMap<String, String>,
    out: &mut Outcome,
) {
    let encoded = encode_overrides(overrides);
    if encoded == state.settings.keyboard_shortcut_overrides {
        return;
    }
    state.settings.keyboard_shortcut_overrides = encoded;
    settings::send(state, out);
    settings::save(state, out);
    out.patch(PatchKind::Actions {
        actions: action_dtos(&Overrides::saved(
            &state.settings.keyboard_shortcut_overrides,
        )),
    });
    // The list's buttons carry their key in the tooltip.
    out.patch(PatchKind::ListChanged {
        list: state.list_meta(),
    });
    // A composer tool's keys give way to an app-wide shortcut the person set.
    if extensions::offers_composer_tools(state) {
        composing::patch_every(state, out);
    }
}

impl AppState {
    /// The Keyboard tab; `restore_question` is the number of "Restore
    /// default shortcuts?" while it is asked.
    pub(super) fn keyboard_tab_dto(
        &self,
        capture: Option<&Capturing>,
        restore_question: Option<u32>,
    ) -> KeyboardTabDto {
        let overrides = Overrides::saved(&self.settings.keyboard_shortcut_overrides);
        KeyboardTabDto {
            groups: crate::actions::keyboard_groups(&overrides),
            restore: tr!("Restore Defaults"),
            capture: capture.map(|capturing| {
                let command = remappable_label(capturing.action).unwrap_or_default();
                ShortcutCaptureDto {
                    action: capturing.action.to_string(),
                    title: tr!("Set shortcut"),
                    body: trf!(
                        "Press a new shortcut for {command}. Press Escape to cancel, or Backspace to restore the default.",
                        command = command
                    ),
                    cancel: tr!("Cancel"),
                    conflict: capturing.conflict.map(|other| {
                        trf!(
                            "That shortcut is already used by {command}.",
                            command = other
                        )
                    }),
                }
            }),
            restore_question: restore_question.map(|id| ConfirmDto {
                id,
                title: tr!("Restore default shortcuts?"),
                body: tr!("This resets all custom keyboard shortcuts."),
                accept_label: tr!("Restore"),
                cancel_label: tr!("Cancel"),
                other_label: None,
                date: None,
                detail: None,
                is_destructive: true,
            }),
        }
    }
}
