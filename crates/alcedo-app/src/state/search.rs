//! The search on screen: what is searched for, where, and which view to go
//! back to. Ported from the GNOME window (`mail/search.rs`). The query is
//! parsed only by `alcedo-core`.

use alcedo_core::{
    Folder, FolderId, FolderToken, ScopeBake, SearchQuery, SpecialUse, UiCommand, apply_is_token,
    ensure_scope_in_query, folder_display_name, parse_search_query,
};
use alcedo_i18n::tr;
use chrono::{DateTime, TimeZone};

use super::{AppState, IntentError, Outcome, columns, extensions, intents, overlays};
use crate::contract::{
    FilterChange, LabelPartDto, PatchKind, SearchDto, SearchFilter, SearchScope,
    SearchSuggestionDto, SuggestionKind, ViewKey,
};
use crate::extension_rules::SearchSaveContext;
use crate::search_suggestions::{
    SEARCH_OPERATORS, SuggestionContext, SuggestionIcon, apply_insert, highlight_needle,
    split_matches, suggestions_for_token, token_span, token_text, with_operator,
};
use crate::status_text::everything_title;

/// Longest query taken from the front end, in characters.
const MAX_QUERY_CHARS: usize = 1000;

/// The search whose results the list holds.
#[derive(Clone, Debug)]
pub(super) struct ActiveSearch {
    /// Trimmed and never empty.
    query: String,
    scope: SearchScope,
    /// The view the search was started from; never the search itself. An
    /// extension view filled by a saved search stays on screen as its own
    /// origin.
    origin: ViewKey,
}

impl AppState {
    /// The command that asks the engine for the results again.
    pub(super) fn search_command(&self) -> UiCommand {
        let query = self
            .search
            .as_ref()
            .map(|search| search.query.clone())
            .unwrap_or_default();
        UiCommand::Search {
            folder_ids: self.search_folder_ids(&parse_search_query(&query)),
            query,
            mode: self.list_mode(),
        }
    }

    /// The folders to look in; `None` for all of them.
    fn search_folder_ids(&self, parsed: &SearchQuery) -> Option<Vec<FolderId>> {
        let search = self.search.as_ref()?;
        if parsed.folder.is_some() || search.scope == SearchScope::All {
            return None;
        }
        match self.as_inboxes(search.origin) {
            ViewKey::Everything => Some(
                self.folders
                    .values()
                    .flatten()
                    .filter(|folder| folder.special == SpecialUse::Inbox)
                    .map(|folder| folder.id)
                    .collect(),
            ),
            ViewKey::Folder { id } => Some(vec![id]),
            // Any other extension list is no folder: "this folder" means all
            // mail.
            ViewKey::Search | ViewKey::Extension { .. } => None,
        }
    }

    /// `view`, or "Everything" when `view` is an inbox-like extension view,
    /// for what treats the two the same way.
    fn as_inboxes(&self, view: ViewKey) -> ViewKey {
        match view {
            ViewKey::Extension { id } if extensions::is_inbox_like(self, id) => ViewKey::Everything,
            view => view,
        }
    }

    /// What the extensions' save menu is about; `None` outside a search.
    pub(super) fn search_save_context(&self) -> Option<SearchSaveContext> {
        let search = self.search.as_ref()?;
        let view = match self.view {
            ViewKey::Extension { id } => Some(id),
            ViewKey::Everything | ViewKey::Folder { .. } | ViewKey::Search => None,
        };
        Some(SearchSaveContext {
            view,
            query: search.query.clone(),
            saved_query: self.query_with_scope(search),
        })
    }

    /// The query with the search's scope written into it, as GNOME saves it.
    fn query_with_scope(&self, search: &ActiveSearch) -> String {
        let origin = match search.scope {
            SearchScope::All => ViewKey::Search,
            SearchScope::Current => self.as_inboxes(search.origin),
        };
        let (bake, folder) = match origin {
            ViewKey::Everything => (ScopeBake::CurrentUnified, None),
            ViewKey::Folder { id } => (ScopeBake::CurrentFolder, self.folder(id)),
            ViewKey::Search | ViewKey::Extension { .. } => (ScopeBake::All, None),
        };
        ensure_scope_in_query(
            &search.query,
            bake,
            folder.map(|folder| folder.imap_name.as_str()),
        )
    }

    /// The view the search on screen was started from.
    pub(super) fn search_origin(&self) -> Option<ViewKey> {
        self.search.as_ref().map(|search| search.origin)
    }

    /// The scope of the search on screen.
    pub(super) fn search_scope(&self) -> Option<SearchScope> {
        self.search.as_ref().map(|search| search.scope)
    }

    /// The name of the view the search was started from.
    fn origin_label(&self, origin: ViewKey) -> String {
        match origin {
            ViewKey::Everything => everything_title(),
            ViewKey::Folder { id } => self
                .folder(id)
                .map_or_else(|| tr!("Folder"), folder_display_name),
            ViewKey::Search => tr!("All mail"),
            ViewKey::Extension { id } => extensions::status_title(self, id)
                .map_or_else(|| tr!("All mail"), |(title, _)| title),
        }
    }

    /// Where the results come from, as the status bar says it.
    pub(super) fn search_scope_label(&self) -> String {
        let Some(search) = self.search.as_ref() else {
            return tr!("All mail");
        };
        match parse_search_query(&search.query).folder {
            Some(FolderToken::All) => tr!("All mail"),
            Some(FolderToken::Name(name)) => name,
            None if search.scope == SearchScope::All => tr!("All mail"),
            None => self.origin_label(search.origin),
        }
    }

    pub(super) fn search_dto(&self) -> Option<SearchDto> {
        let search = self.search.as_ref()?;
        let parsed = parse_search_query(&search.query);
        Some(SearchDto {
            query: search.query.clone(),
            text_revision: self.search_text_revision,
            scope: search.scope,
            here_label: self.origin_label(search.origin),
            folder_in_query: parsed.folder.is_some(),
            unread: parsed.unread == Some(true),
            starred: parsed.starred == Some(true),
            attachment: parsed.has_attachment,
            save_items: extensions::save_items(self),
        })
    }
}

impl AppState {
    /// What to offer in the search field for the word at `cursor`, counted in
    /// UTF-16 units as the DOM counts it.
    pub fn search_suggestions<Tz: TimeZone>(
        &self,
        text: &str,
        cursor: u32,
        now: &DateTime<Tz>,
    ) -> Vec<SearchSuggestionDto> {
        if text.chars().count() > MAX_QUERY_CHARS {
            return Vec::new();
        }
        let span = token_span(text, chars_within(text, cursor));
        let token = token_text(text, span);
        let folders: Vec<(&str, &[Folder])> = self
            .accounts
            .iter()
            .map(|account| (account.email.as_str(), self.account_folders(account.id)))
            .collect();
        let today = now.date_naive().to_string();
        let context = SuggestionContext {
            contacts: &self.contacts,
            sent: &self.sent_recipients,
            folders: &folders,
            today: &today,
        };
        let needle = highlight_needle(&token);
        suggestions_for_token(&token, &context)
            .into_iter()
            .map(|suggestion| {
                let (query, cursor) = apply_insert(text, span, &suggestion.insert);
                SearchSuggestionDto {
                    label: split_matches(&suggestion.label, &needle)
                        .into_iter()
                        .map(|(text, matched)| LabelPartDto {
                            text: text.to_string(),
                            matched,
                        })
                        .collect(),
                    subtitle: suggestion.subtitle,
                    kind: kind_of(&suggestion.icon),
                    cursor: utf16_of(&query, cursor),
                    query,
                }
            })
            .collect()
    }
}

/// How many characters of `text` fit in its first `units` UTF-16 units.
fn chars_within(text: &str, units: u32) -> usize {
    let mut seen = 0;
    text.chars()
        .take_while(|ch| {
            seen += ch.len_utf16() as u32;
            seen <= units
        })
        .count()
}

/// The UTF-16 length of the first `chars` characters of `text`.
fn utf16_of(text: &str, chars: usize) -> u32 {
    text.chars()
        .take(chars)
        .map(|ch| ch.len_utf16() as u32)
        .sum()
}

fn kind_of(icon: &SuggestionIcon) -> SuggestionKind {
    match icon {
        SuggestionIcon::Operator => SuggestionKind::Operator,
        SuggestionIcon::Person => SuggestionKind::Person,
        SuggestionIcon::Folder(special) => SuggestionKind::Folder {
            folder: special.into(),
        },
        SuggestionIcon::Size => SuggestionKind::Size,
        SuggestionIcon::Date => SuggestionKind::Date,
    }
}

/// A search operator picked in the palette: it is added to what is searched
/// for, and the field takes the keyboard to type its value.
pub(super) fn insert_operator(
    state: &mut AppState,
    token: &str,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if !SEARCH_OPERATORS.iter().any(|(_, known)| *known == token) {
        return Err(IntentError::UnknownAction);
    }
    let (query, scope) = state
        .search
        .as_ref()
        .map(|search| (search.query.clone(), search.scope))
        .unwrap_or_default();
    state.search_text_revision += 1;
    submit(state, &with_operator(&query, token), scope, None, out)?;
    out.patch(PatchKind::FocusSearch { select_all: false });
    Ok(())
}

/// The field, a scope button or a filter button changed.
pub(super) fn submit(
    state: &mut AppState,
    query: &str,
    scope: SearchScope,
    filter: Option<FilterChange>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if query.chars().count() > MAX_QUERY_CHARS {
        return Err(IntentError::QueryTooLong);
    }
    let query = match filter {
        Some(change) => {
            state.search_text_revision += 1;
            apply_is_token(query, token_of(change.filter), change.on)
        }
        None => query.trim().to_string(),
    };
    if query.is_empty() {
        leave(state, out);
        return Ok(());
    }
    let origin = match state.search.as_ref() {
        Some(search) => search.origin,
        None => {
            let origin = state.view;
            enter(state, out);
            origin
        }
    };
    // A saved search is over all mail, however its query is edited.
    let scope = match saved_query(state, origin) {
        Some(_) => SearchScope::All,
        None => scope,
    };
    state.search = Some(ActiveSearch {
        query,
        scope,
        origin,
    });
    // An empty answer is a real one, unlike a folder's first.
    state.awaiting_list = Some(state.view);
    // A mail Undo brought back and the engine has moved back is in the store
    // again, so this search finds it if it matches; holding it would add it
    // to results it does not match. One still being moved back stays held:
    // the store has it in Trash, where the search does not look.
    state.restoring.release_moved();
    out.commands.push(state.search_command());
    out.patch(PatchKind::ListChanged {
        list: state.list_meta(),
    });
    out.patch(PatchKind::Status {
        status: state.status_dto(),
    });
    Ok(())
}

/// The query that fills `view`, when a saved search does.
fn saved_query(state: &AppState, view: ViewKey) -> Option<String> {
    let ViewKey::Extension { id } = view else {
        return None;
    };
    let query = extensions::search_query(state, id)?;
    let query = query.trim();
    (!query.is_empty()).then(|| query.to_string())
}

/// `view` is being shown: when a saved search fills it, that search is the one
/// on screen, with the view as where it started.
pub(super) fn show_saved_query(state: &mut AppState, view: ViewKey) {
    let Some(query) = saved_query(state, view) else {
        return;
    };
    state.search = Some(ActiveSearch {
        query,
        scope: SearchScope::All,
        origin: view,
    });
    // The field takes this query in place of what it holds.
    state.search_text_revision += 1;
}

fn token_of(filter: SearchFilter) -> &'static str {
    match filter {
        SearchFilter::Unread => "is:unread",
        SearchFilter::Starred => "is:starred",
        SearchFilter::Attachment => "has:attachment",
    }
}

/// Show the search view. Unlike another folder, the rows and the open mail
/// stay until the results arrive, as in GNOME.
fn enter(state: &mut AppState, out: &mut Outcome) {
    overlays::close_menu(state, out);
    let left_trash = state.is_trash_view();
    let left = state.view;
    state.view = ViewKey::Search;
    state.restoring_folder = None;
    state.folder_work.end_restore();
    state.restoring.clear();
    columns::view_switched(state, left_trash);
    extensions::view_switched(state, left, ViewKey::Search, out);
}

/// Back to the view the search was started from, or "Everything" when that
/// folder is gone. Does nothing outside a search.
fn leave(state: &mut AppState, out: &mut Outcome) {
    let Some(origin) = state.search.as_ref().map(|search| search.origin) else {
        return;
    };
    let view = match origin {
        ViewKey::Folder { id } if state.folder(id).is_none() => ViewKey::Everything,
        ViewKey::Extension { id } if !extensions::has_view(state, id) => ViewKey::Everything,
        view => view,
    };
    intents::switch_view(state, view, out);
    state.left_search = true;
}
