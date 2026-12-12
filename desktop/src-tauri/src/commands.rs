//! Tauri commands the webview calls. Thin: each passes its arguments to the
//! bridge and returns the answer. Only the app's own pages get here (see the
//! origin guard in `lib.rs`).

use alcedo_app::compose_edits::{ComposeEdit, apply_checked_edit};
use alcedo_app::contract::{
    Intent, ListWindow, RecipientPickerPageDto, RecipientPickerTab, RecipientSuggestionDto,
    SearchSuggestionDto, Snapshot, ViewKey,
};
use tauri::State;

use crate::bridge::BridgeHandle;
use crate::window_frame::{FrameState, WindowFrame};

/// The whole screen. Called at start, after a page reload and whenever the
/// webview sees a gap in the patch numbers.
#[tauri::command]
pub async fn app_ready(bridge: State<'_, BridgeHandle>) -> Result<Snapshot, String> {
    bridge.app_ready().await.map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn intent(bridge: State<'_, BridgeHandle>, intent: Intent) -> Result<(), String> {
    bridge.intent(intent).await.map_err(|err| err.to_string())
}

/// Rows `start..start + len` of the list on screen.
#[tauri::command]
pub async fn list_window(
    bridge: State<'_, BridgeHandle>,
    view: ViewKey,
    start: u32,
    len: u32,
) -> Result<ListWindow, String> {
    bridge
        .list_window(view, start, len)
        .await
        .map_err(|err| err.to_string())
}

/// What the search field offers for the word at `cursor` (UTF-16 units).
#[tauri::command]
pub async fn search_suggestions(
    bridge: State<'_, BridgeHandle>,
    text: String,
    cursor: u32,
) -> Result<Vec<SearchSuggestionDto>, String> {
    bridge
        .search_suggestions(text, cursor)
        .await
        .map_err(|err| err.to_string())
}

/// A window of the recipient picker's list: rows `offset..offset + limit`.
#[tauri::command]
pub async fn recipient_picker(
    bridge: State<'_, BridgeHandle>,
    tab: RecipientPickerTab,
    query: String,
    offset: u32,
    limit: u32,
) -> Result<RecipientPickerPageDto, String> {
    bridge
        .recipient_picker(tab, query, offset, limit)
        .await
        .map_err(|err| err.to_string())
}

/// What a recipient field offers for the `text` typed in it.
#[tauri::command]
pub async fn recipient_suggestions(
    bridge: State<'_, BridgeHandle>,
    text: String,
) -> Result<Vec<RecipientSuggestionDto>, String> {
    bridge
        .recipient_suggestions(text)
        .await
        .map_err(|err| err.to_string())
}

/// The text a formatting-toolbar edit puts in place of `selection` (GNOME's
/// rules, from `alcedo-app`). Needs no state, so it does not go through the
/// bridge.
#[tauri::command]
pub fn compose_edit(edit: ComposeEdit, selection: String) -> Result<String, String> {
    apply_checked_edit(&edit, &selection).ok_or_else(|| "edit out of range".to_string())
}

/// Whether the page rounds its bottom corners now; later changes arrive as
/// `alcedo://window-frame` events.
#[tauri::command]
pub fn window_frame(frame: State<'_, FrameState>) -> WindowFrame {
    frame.current()
}
