//! The extensions' spaces: whole-window areas beside Mail and Contacts.
//!
//! - One area is on screen at a time: the mail, Contacts or one space. A
//!   space is shown from its rail button or the palette
//!   (`RunAction { id: "space:<extension>:<id>" }`), or by its own rules
//!   (`ExtOutcome::show_space`). Showing it closes Contacts.
//! - Anything that shows the mail or opens Contacts takes the space away
//!   ([`hide`]). So does its extension no longer offering it.
//! - The rules are told in one place ([`settle`]), by comparing the space on
//!   screen with the one they were last told of, so no way of showing or
//!   leaving a space can miss its `space_shown` or `space_left`, or call one
//!   twice.
//! - Logs carry extension names and space ids cut short, never a payload.

use super::{AppState, IntentError, Outcome, contacts, extensions};
use crate::contract::{PatchKind, SpaceDto, SpacesDto};
use crate::extension_rules::SpaceSpec;

/// Prefix of the action that shows a space: `space:<extension>:<id>`.
const ACTION_PREFIX: &str = "space:";

/// The most of an unknown space's action an error or a log keeps.
const ID_SHOWN_CHARS: usize = 64;

/// Rounds of hooks one settle may run: a hook cannot show a space, only make
/// the mail show, so the hooks end after a leave, a show and a leave.
const MAX_ROUNDS: usize = 3;

/// A space of an extension.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SpaceKey {
    extension: &'static str,
    id: String,
}

impl SpaceKey {
    fn action(&self) -> String {
        action_of(self.extension, &self.id)
    }
}

/// The space on screen, what its rules were last told, and what the page
/// last got. Owned by [`AppState`] alone.
#[derive(Debug, Default)]
pub(super) struct Spaces {
    /// `None`: the mail or Contacts is on screen.
    shown: Option<SpaceKey>,
    /// The space whose `space_shown` was the last hook called for it.
    told: Option<SpaceKey>,
    sent: SpacesDto,
}

/// What shows the space `id` of `extension`, from the rail or the palette.
pub(super) fn action_of(extension: &str, id: &str) -> String {
    format!("{ACTION_PREFIX}{extension}:{id}")
}

/// Whether `action` shows a space.
pub(super) fn is_space_action(action: &str) -> bool {
    action.starts_with(ACTION_PREFIX)
}

/// The space `action` names (`space:<extension>:<id>`). One no extension
/// offers now is refused, before anything on screen changes.
pub(super) fn named_by_action(state: &AppState, action: &str) -> Result<SpaceKey, IntentError> {
    let offered = action
        .strip_prefix(ACTION_PREFIX)
        .and_then(|rest| rest.split_once(':'))
        .and_then(|(extension, id)| find(state, extension, id));
    offered.ok_or_else(|| {
        let id: String = action.chars().take(ID_SHOWN_CHARS).collect();
        tracing::warn!(space = %id, "request for no space refused");
        IntentError::UnknownSpace { id }
    })
}

/// `extension` asked to show its own space `id`; one it does not offer is
/// let go.
pub(super) fn show_for_extension(
    state: &mut AppState,
    extension: &'static str,
    id: &str,
    out: &mut Outcome,
) {
    match find(state, extension, id) {
        Some(key) => show(state, key, out),
        None => tracing::warn!(extension, "extension asked to show a space it lacks"),
    }
}

/// Show `key` in place of the mail, Contacts or another space.
pub(super) fn show(state: &mut AppState, key: SpaceKey, out: &mut Outcome) {
    // Taken first, so closing Contacts (which takes the same place) does not
    // log it as left for the mail: `key` replaces it.
    state.spaces.shown = None;
    contacts::mail_shown(state);
    tracing::info!(extension = key.extension, "space shown");
    state.spaces.shown = Some(key);
    settle(state, out);
}

/// Whether an extension's space, not the mail, is on screen.
pub(super) fn is_shown(state: &AppState) -> bool {
    state.spaces.shown.is_some()
}

/// The mail or Contacts takes the space's place.
pub(super) fn hide(state: &mut AppState) {
    if let Some(left) = state.spaces.shown.take() {
        tracing::info!(
            extension = left.extension,
            "space left for the mail or Contacts"
        );
    }
}

/// The space `id` of `extension`, if it offers it now.
fn find(state: &AppState, extension: &str, id: &str) -> Option<SpaceKey> {
    extensions::space_specs(state)
        .into_iter()
        .find(|(name, spec)| *name == extension && spec.id == id)
        .map(|(name, spec)| SpaceKey {
            extension: name,
            id: spec.id,
        })
}

/// Tell the rules of a space that left or came, and send the rail when it
/// changed. Called after every change to the screen and after every hook's
/// outcome. A hook's own outcome may settle again inside; `told` is always
/// set before its hook runs, so the inner call finds nothing left to tell.
pub(super) fn settle(state: &mut AppState, out: &mut Outcome) {
    let offered = extensions::space_specs(state);
    if let Some(shown) = &state.spaces.shown
        && !is_offered(&offered, shown)
    {
        tracing::info!(
            extension = shown.extension,
            "the space on screen is gone; showing the mail"
        );
        state.spaces.shown = None;
    }
    for _ in 0..MAX_ROUNDS {
        if state.spaces.told == state.spaces.shown {
            break;
        }
        if let Some(left) = state.spaces.told.take() {
            extensions::tell_space(state, left.extension, out, |rules| {
                rules.space_left(&left.id)
            });
            continue;
        }
        let Some(entered) = state.spaces.shown.clone() else {
            break;
        };
        state.spaces.told = Some(entered.clone());
        extensions::tell_space(state, entered.extension, out, |rules| {
            rules.space_shown(&entered.id)
        });
    }
    let now = state.spaces_dto();
    if now != state.spaces.sent {
        state.spaces.sent = now.clone();
        out.patch(PatchKind::Spaces {
            spaces: Box::new(now),
        });
    }
}

fn is_offered(offered: &[(&'static str, SpaceSpec)], key: &SpaceKey) -> bool {
    offered
        .iter()
        .any(|(name, spec)| *name == key.extension && spec.id == key.id)
}

/// What the first snapshot holds is not news to send.
pub(super) fn mark_sent(state: &mut AppState) {
    state.spaces.sent = state.spaces_dto();
}

impl AppState {
    /// The rail's extension buttons and the space on screen.
    pub(super) fn spaces_dto(&self) -> SpacesDto {
        let spaces = extensions::space_specs(self)
            .into_iter()
            .map(|(extension, spec)| SpaceDto {
                action: action_of(extension, &spec.id),
                extension: extension.to_string(),
                space: spec.id,
                title: spec.title,
                icon: spec.icon,
            })
            .collect();
        SpacesDto {
            spaces,
            shown: self.spaces.shown.as_ref().map(SpaceKey::action),
        }
    }
}
