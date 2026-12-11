//! The mock engine's answer to a search.

use alcedo_core::{Envelope, Folder, FolderId, parse_search_query};

use super::EngineState;
use crate::search_match::matches_search;

impl EngineState {
    /// What `raw` finds, newest first, as the store lists it.
    pub(super) fn search(&self, raw: &str, folder_ids: Option<&[FolderId]>) -> Vec<Envelope> {
        let query = parse_search_query(raw);
        let folders: Vec<&Folder> = self
            .fixture
            .folders
            .iter()
            .flat_map(|(_, folders)| folders)
            .collect();
        let mut found = self.sorted(|envelope| {
            let folder = folders.iter().find(|f| f.id == envelope.folder_id);
            matches_search(envelope, folder.copied(), &query, folder_ids)
        });
        found.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| b.id.0.cmp(&a.id.0)));
        found
    }
}
