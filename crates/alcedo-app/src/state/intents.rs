//! How user actions from the front end change the screen and what they ask
//! of the engine. Each intent is checked against what the screen shows.

use alcedo_core::{AccountId, MessageId, UiCommand, normalize_sender_email};
use chrono::{DateTime, TimeZone};

use super::{AppState, Effect, IntentError, Outcome};
use crate::contract::{FolderPath, Intent, PatchKind, ThemePaintDto, ViewKey};
use crate::reader_body::CanvasPaint;

pub(super) fn apply<Tz: TimeZone>(
    state: &mut AppState,
    intent: Intent,
    now: &DateTime<Tz>,
) -> Result<Outcome, IntentError> {
    let mut out = Outcome::default();
    match intent {
        Intent::SelectView { view } => {
            if let ViewKey::Folder { id } = view {
                state.folder(id).ok_or(IntentError::UnknownFolder)?;
            }
            switch_view(state, view, &mut out);
            state.settings.last_folder = Some(view);
            save_settings(state, &mut out);
        }
        Intent::OpenMessage { id } => {
            state.list.find(id).ok_or(IntentError::UnknownMessage)?;
            state.open_message(id, now, &mut out);
        }
        Intent::OpenAdjacent { step } => {
            if let Some(id) = adjacent_id(state, step) {
                state.open_message(id, now, &mut out);
            }
        }
        Intent::SetSeen { id, seen } => {
            state.list.find(id).ok_or(IntentError::UnknownMessage)?;
            state.list.edit(id, |envelope| envelope.seen = seen);
            out.commands.push(UiCommand::SetFlag {
                id,
                seen: Some(seen),
                flagged: None,
            });
            out.patch(PatchKind::ListChanged {
                list: state.list_meta(),
            });
            out.patch(PatchKind::Status {
                status: state.status_dto(),
            });
            if is_open(state, id) {
                out.patch(PatchKind::Reader {
                    reader: state.reader_dto(now),
                });
            }
        }
        Intent::LoadRemoteImages { id } => {
            state.list.find(id).ok_or(IntentError::UnknownMessage)?;
            state.remote_allowed.insert(id);
            out.commands.push(UiCommand::LoadRemoteImages(id));
            // The engine only remembers the choice and sends nothing back, so
            // the document is made again here from the body already held.
            state.refresh_document(now, &mut out);
        }
        Intent::AlwaysLoadFrom { emails } => {
            // Only the open message's own senders: the choice is saved in the
            // mail store for good, so no other address may slip in.
            let senders = open_message_senders(state);
            let emails: Vec<String> = emails
                .iter()
                .filter_map(|email| normalize_sender_email(email))
                .filter(|email| senders.contains(email))
                .collect();
            if emails.is_empty() {
                return Err(IntentError::NoSenderAddress);
            }
            // Shown at once; the engine's `RemoteImageSendersChanged` confirms.
            state.remote_senders.extend(emails.iter().cloned());
            out.commands.push(UiCommand::SetSenderRemoteImages {
                emails,
                allow: true,
            });
            state.refresh_document(now, &mut out);
        }
        Intent::OpenLink { url } => out.effects.push(link_effect(&url)?),
        Intent::SetTheme { paint } => {
            state.paint = canvas_paint(paint)?;
            state.refresh_document(now, &mut out);
        }
        Intent::ToggleFolder { account, path } => {
            let known = state
                .folders
                .get(&account)
                .is_some_and(|folders| folders.iter().any(|f| f.imap_name == path));
            if !known {
                return Err(IntentError::UnknownFolder);
            }
            toggle(
                &mut state.settings.collapsed_folders,
                FolderPath { account, path },
            );
            out.patch(PatchKind::FolderTree {
                tree: state.folder_tree_dto(account),
            });
            save_settings(state, &mut out);
        }
        Intent::ToggleAccount { account } => {
            known_account(state, account)?;
            toggle(&mut state.settings.collapsed_accounts, account);
            out.patch(PatchKind::FolderTree {
                tree: state.folder_tree_dto(account),
            });
            save_settings(state, &mut out);
        }
    }
    Ok(out)
}

/// Show another view: empty list until the engine answers, nothing open.
pub(super) fn switch_view(state: &mut AppState, view: ViewKey, out: &mut Outcome) {
    state.view = view;
    state.restoring_folder = None;
    state.list.clear();
    state.selected = None;
    state.reader = None;
    out.commands.push(state.select_command(view));
    out.patch(PatchKind::ListChanged {
        list: state.list_meta(),
    });
    out.patch(PatchKind::Reader { reader: None });
    out.patch(PatchKind::Status {
        status: state.status_dto(),
    });
}

/// Normalised From addresses of the message in the reader.
fn open_message_senders(state: &AppState) -> Vec<String> {
    state
        .reader
        .as_ref()
        .and_then(|reader| state.list.find(reader.id))
        .map(|envelope| {
            envelope
                .from
                .iter()
                .filter_map(|address| normalize_sender_email(&address.email))
                .collect()
        })
        .unwrap_or_default()
}

fn is_open(state: &AppState, id: MessageId) -> bool {
    state.reader.as_ref().is_some_and(|reader| reader.id == id)
}

/// The row `step` away from the open one, kept inside the list; the first row
/// when nothing is open.
fn adjacent_id(state: &AppState, step: i32) -> Option<MessageId> {
    let last = state.list.len().checked_sub(1)?;
    let target = match state.selected_index() {
        Some(index) => index.saturating_add_signed(step as isize).min(last),
        None => 0,
    };
    let id = state.list.get(target)?.id;
    (Some(id) != state.selected).then_some(id)
}

/// Only web and mail links leave the app; everything else is refused.
fn link_effect(url: &str) -> Result<Effect, IntentError> {
    let parsed = url::Url::parse(url).map_err(|_| IntentError::InvalidLink)?;
    match parsed.scheme() {
        "http" | "https" => Ok(Effect::OpenExternal {
            url: parsed.to_string(),
        }),
        "mailto" => Ok(Effect::ComposeMailto {
            url: parsed.to_string(),
        }),
        other => Err(IntentError::LinkSchemeRefused {
            scheme: other.to_string(),
        }),
    }
}

fn is_hex_colour(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// Theme colours go into the mail document's CSS, so only `#rrggbb` passes.
fn canvas_paint(paint: ThemePaintDto) -> Result<CanvasPaint, IntentError> {
    for (field, value) in [
        ("canvas", &paint.canvas),
        ("text", &paint.text),
        ("link", &paint.link),
    ] {
        if !is_hex_colour(value) {
            return Err(IntentError::InvalidColour { field });
        }
    }
    Ok(CanvasPaint {
        scheme: if paint.dark { "dark" } else { "light" },
        canvas: paint.canvas.to_ascii_lowercase(),
        text: paint.text.to_ascii_lowercase(),
        link: paint.link.to_ascii_lowercase(),
    })
}

fn known_account(state: &AppState, account: AccountId) -> Result<(), IntentError> {
    state
        .accounts
        .iter()
        .any(|a| a.id == account)
        .then_some(())
        .ok_or(IntentError::UnknownAccount)
}

fn toggle<T: PartialEq>(items: &mut Vec<T>, item: T) {
    match items.iter().position(|existing| *existing == item) {
        Some(index) => {
            items.remove(index);
        }
        None => items.push(item),
    }
}

fn save_settings(state: &AppState, out: &mut Outcome) {
    out.effects.push(Effect::SaveSettings {
        settings: state.settings.clone(),
    });
}
