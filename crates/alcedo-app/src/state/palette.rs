//! The command palette on screen: which query it holds. Its rows come from
//! `actions::palette`, and choosing one is `RunAction` like everything else.

use alcedo_core::Folder;
use alcedo_i18n::tr;

use super::selecting::action_context;
use super::{AppState, IntentError, Outcome, extensions, spaces};
use crate::actions::{COMMAND_PALETTE, PaletteSources, SpaceCommand, palette_rows};
use crate::contract::{PaletteDto, PatchKind};

/// Longest query taken from the front end, in characters.
const MAX_QUERY_CHARS: usize = 200;

#[derive(Debug)]
pub(super) struct Palette {
    id: u32,
    query: String,
}

pub(super) fn open(state: &mut AppState, out: &mut Outcome) {
    let id = state.overlays.next_id();
    state.overlays.palette = Some(Palette {
        id,
        query: String::new(),
    });
    out.patch(patch(state));
}

/// The text typed in palette `id`; one already closed is ignored.
pub(super) fn filter(
    state: &mut AppState,
    id: u32,
    query: String,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if query.chars().count() > MAX_QUERY_CHARS {
        return Err(IntentError::QueryTooLong);
    }
    if let Some(palette) = state.overlays.palette.as_mut().filter(|p| p.id == id) {
        palette.query = query;
        out.patch(patch(state));
    }
    Ok(())
}

pub(super) fn close(state: &mut AppState, id: u32, out: &mut Outcome) {
    if state.overlays.palette.as_ref().is_some_and(|p| p.id == id) {
        close_any(state, out);
    }
}

pub(super) fn close_any(state: &mut AppState, out: &mut Outcome) {
    if state.overlays.palette.take().is_some() {
        out.patch(patch(state));
    }
}

fn patch(state: &AppState) -> PatchKind {
    PatchKind::Palette {
        palette: state.palette_dto(),
    }
}

impl AppState {
    pub(super) fn palette_dto(&self) -> Option<PaletteDto> {
        let palette = self.overlays.palette.as_ref()?;
        let accounts: Vec<(&str, &[Folder])> = self
            .ordered_accounts()
            .into_iter()
            .map(|account| (account.email.as_str(), self.account_folders(account.id)))
            .collect();
        let spaces: Vec<SpaceCommand> = extensions::space_specs(self)
            .into_iter()
            .map(|(extension, spec)| SpaceCommand {
                action: spaces::action_of(extension, &spec.id),
                label: spec.palette_label,
                icon: spec.icon,
            })
            .collect();
        let sources = PaletteSources {
            accounts: &accounts,
            contacts: &self.contacts,
            spaces: &spaces,
        };
        Some(PaletteDto {
            id: palette.id,
            query: palette.query.clone(),
            title: tr!("Command palette"),
            placeholder: tr!("Type a command"),
            filter_label: tr!("Filter commands"),
            empty_title: tr!("No matching commands"),
            rows: palette_rows(&palette.query, &action_context(self), &sources),
            toggle_action: COMMAND_PALETTE.to_string(),
        })
    }
}
