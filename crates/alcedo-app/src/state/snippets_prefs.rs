//! The Snippets group on the Preferences Composing tab and its editor
//! (GNOME's `compose_snippets.rs`): Add Snippet, one row per snippet, the
//! editor dialog. The engine keeps the snippets (`UpsertSnippet`,
//! `DeleteSnippet`) and tells the whole list after each change; this module
//! checks what is typed first, so a refusal shows under the fields instead
//! of as an error toast.
//!
//! - The editor holds nothing typed: the page keeps the name, format and text
//!   until Save, as the From address dialog does.
//! - Save checks the snippet ([`crate::snippet_rules::refusal`]) and, when it
//!   is fine, sends it and closes the editor at once, as GNOME does. A new
//!   snippet goes last (position -1, which the engine reads as "after the
//!   others").
//! - The trash button on a row deletes with no question, as GNOME's does.
//! - The editor goes with its window, and with its snippet when the engine's
//!   list no longer has it.
//! - Logs carry nothing the person typed: no names, no texts.

use std::collections::HashSet;

use alcedo_core::{ComposeFormat, Snippet, SnippetId, UiCommand};
use alcedo_i18n::tr;
use uuid::Uuid;

use super::preferences;
use super::{AppState, IntentError, Outcome};
use crate::contract::{
    BodyFormat, HelpTopic, PreferencesTab, SnippetDialogDto, SnippetDialogLabels, SnippetFormatDto,
    SnippetRowDto, SnippetsGroupDto,
};
use crate::snippet_rules::{in_menu_order, refusal};

/// The editor, while it is open.
#[derive(Debug)]
pub(super) struct SnippetDialog {
    id: u32,
    /// The snippet being changed, or the name a new one will have.
    snippet: SnippetId,
    /// What a new snippet is called to the engine; `false` for a change.
    is_new: bool,
    /// Why the last Save was refused.
    error: Option<String>,
}

/// "Add Snippet" (`None`) or a snippet's row: the editor opens. One editor at
/// a time; another press while it is open changes nothing.
pub(super) fn open(
    state: &mut AppState,
    window: u32,
    snippet: Option<SnippetId>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if let Some(id) = snippet
        && !state
            .composing
            .signing
            .all()
            .iter()
            .any(|known| known.id == id)
    {
        return Err(IntentError::UnknownSnippet);
    }
    if preferences::window_mut(state, window)?
        .snippet_dialog
        .is_some()
    {
        return Ok(());
    }
    let prefs = &mut state.preferences;
    prefs.last_snippet_dialog = prefs.last_snippet_dialog.wrapping_add(1);
    let number = prefs.last_snippet_dialog;
    preferences::window_mut(state, window)?.snippet_dialog = Some(SnippetDialog {
        id: number,
        snippet: snippet.unwrap_or_else(|| SnippetId(Uuid::new_v4())),
        is_new: snippet.is_none(),
        error: None,
    });
    tracing::debug!(
        dialog = number,
        is_new = snippet.is_none(),
        "preferences: snippet editor opened"
    );
    preferences::refresh(state, out);
    Ok(())
}

/// Save in the editor `dialog`.
pub(super) fn save(
    state: &mut AppState,
    window: u32,
    dialog: u32,
    name: String,
    format: BodyFormat,
    body: String,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let (snippet_id, is_new) = open_dialog(state, window, dialog)?;
    let all = state.composing.signing.all();
    let position = all
        .iter()
        .find(|known| known.id == snippet_id)
        .map_or(-1, |known| known.position);
    let snippet = Snippet {
        id: snippet_id,
        name: name.trim().to_string(),
        format: ComposeFormat::from(format),
        body,
        position,
    };
    if let Some(why) = refusal(&snippet, all) {
        tracing::info!(dialog, "preferences: a snippet was refused");
        if let Some(open) = preferences::window_mut(state, window)?
            .snippet_dialog
            .as_mut()
        {
            open.error = Some(why);
        }
        preferences::refresh(state, out);
        return Ok(());
    }
    tracing::info!(is_new, "preferences: a snippet is saved");
    out.commands.push(UiCommand::UpsertSnippet(snippet));
    preferences::window_mut(state, window)?.snippet_dialog = None;
    preferences::refresh(state, out);
    Ok(())
}

/// The trash button on the row of `snippet`.
pub(super) fn delete(
    state: &mut AppState,
    window: u32,
    snippet: SnippetId,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    preferences::window_mut(state, window)?;
    if !state
        .composing
        .signing
        .all()
        .iter()
        .any(|known| known.id == snippet)
    {
        return Err(IntentError::UnknownSnippet);
    }
    tracing::info!("preferences: a snippet is deleted");
    out.commands.push(UiCommand::DeleteSnippet(snippet));
    // The engine's list will not have it; the editor on it goes now.
    let window = preferences::window_mut(state, window)?;
    if window
        .snippet_dialog
        .as_ref()
        .is_some_and(|open| open.snippet == snippet)
    {
        window.snippet_dialog = None;
    }
    preferences::refresh(state, out);
    Ok(())
}

/// Cancel, Escape or the close button. An editor already gone is not an
/// error: the page may close it just after Save did.
pub(super) fn close(
    state: &mut AppState,
    window: u32,
    dialog: u32,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let window = preferences::window_mut(state, window)?;
    if window
        .snippet_dialog
        .as_ref()
        .is_some_and(|open| open.id == dialog)
    {
        window.snippet_dialog = None;
        preferences::refresh(state, out);
    }
    Ok(())
}

/// The engine's list changed: an editor on a snippet that is gone closes.
pub(super) fn snippets_changed(state: &mut AppState, out: &mut Outcome) {
    let known: HashSet<SnippetId> = state
        .composing
        .signing
        .all()
        .iter()
        .map(|snippet| snippet.id)
        .collect();
    if let Some(window) = state.preferences.window.as_mut()
        && window
            .snippet_dialog
            .as_ref()
            .is_some_and(|open| !open.is_new && !known.contains(&open.snippet))
    {
        window.snippet_dialog = None;
    }
    preferences::refresh(state, out);
}

/// The open editor `dialog` of window `window`: its snippet and whether it
/// is new.
fn open_dialog(
    state: &mut AppState,
    window: u32,
    dialog: u32,
) -> Result<(SnippetId, bool), IntentError> {
    preferences::window_mut(state, window)?
        .snippet_dialog
        .as_ref()
        .filter(|open| open.id == dialog)
        .map(|open| (open.snippet, open.is_new))
        .ok_or(IntentError::NoSnippetDialog)
}

impl AppState {
    /// The Snippets group, on the Composing tab only.
    pub(super) fn snippets_group_dto(&self, tab: PreferencesTab) -> Option<SnippetsGroupDto> {
        if tab != PreferencesTab::Composing {
            return None;
        }
        let snippets = self.composing.signing.all();
        Some(SnippetsGroupDto {
            title: tr!("Snippets"),
            description: tr!(
                "Insert from the compose toolbar. Placeholders: {{first_name}}, {{full_name}}, {{email}}."
            ),
            help: HelpTopic::Snippets,
            add_label: tr!("Add Snippet"),
            delete_label: tr!("Delete"),
            rows: in_menu_order(snippets)
                .into_iter()
                .map(|snippet| SnippetRowDto {
                    snippet: snippet.id,
                    name: snippet.name.clone(),
                    format_label: snippet.format.dropdown_label().to_string(),
                })
                .collect(),
        })
    }

    /// The editor, with the snippet's own words in its fields.
    pub(super) fn snippet_dialog_dto(&self, open: &SnippetDialog) -> SnippetDialogDto {
        let known = self
            .composing
            .signing
            .all()
            .iter()
            .find(|snippet| snippet.id == open.snippet);
        SnippetDialogDto {
            id: open.id,
            name: known
                .map(|snippet| snippet.name.clone())
                .unwrap_or_default(),
            format: known.map_or(BodyFormat::Plain, |snippet| snippet.format.into()),
            body: known
                .map(|snippet| snippet.body.clone())
                .unwrap_or_default(),
            error: open.error.clone(),
            labels: SnippetDialogLabels {
                title: if open.is_new {
                    tr!("New snippet")
                } else {
                    tr!("Edit snippet")
                },
                name: tr!("Name"),
                format: tr!("Format"),
                formats: [
                    ComposeFormat::Plain,
                    ComposeFormat::Html,
                    ComposeFormat::Markdown,
                ]
                .into_iter()
                .map(|format| SnippetFormatDto {
                    format: format.into(),
                    label: format.dropdown_label().to_string(),
                })
                .collect(),
                body: tr!("Snippet text"),
                cancel: tr!("Cancel"),
                save: tr!("Save"),
                close: tr!("Close"),
            },
        }
    }
}
