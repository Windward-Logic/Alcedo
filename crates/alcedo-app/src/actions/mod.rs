//! Everything the user can run: the table of actions, and the menus, header
//! buttons and palette rows made from it. All of them run through
//! `Intent::RunAction`, so an id means the same thing everywhere.
//!
//! A new action is a new entry in [`table::ACTIONS`], not a new branch; the
//! layouts in `menus` say where it shows. Ids, labels, keys and scopes are
//! those of the GNOME command catalog (`alcedo-ui/src/commands.rs`), so the
//! `keyboard-shortcut-overrides` setting applies to both apps. Keys are
//! written as GNOME accelerators (`<Primary>a`) and reach the front end
//! already parsed.

mod keyboard;
mod menus;
mod palette;
mod table;

use std::collections::{HashMap, HashSet};

use alcedo_core::{AccountId, FolderId, MessageId};
use alcedo_i18n::trs;

use crate::contract::{
    ActionDto, ActionIcon, ActionScope, ColorScheme, Intent, KeyDto, ReadingPane, SearchScope,
    ViewKey,
};
use crate::folder_menu::FolderMenuKind;
use crate::search_suggestions::SEARCH_OPERATORS;
use crate::shortcuts::{decode_overrides, parse_accelerator};

pub use keyboard::{
    default_key, is_default_key, is_remappable, key_owner, keyboard_groups, remappable_label,
    scope_subtitle, shortcut_sections,
};
pub use menus::{
    column_menu_dto, folder_menu_dto, forward_menu_dto, header_dto, main_menu_dto, reply_menu_dto,
    row_menu_dto, selection_bar_dto, view_options_menu_dto,
};
pub use palette::{PaletteSources, SpaceCommand, palette_rows};
pub use table::{ACTIONS, COMMAND_PALETTE};

/// Where the Get Pro menu item goes.
pub const GET_PRO_URL: &str = "https://alcedo.email/#pro";

/// A palette row that opens a folder is named with this and the folder's id.
const GO_FOLDER_PREFIX: &str = "go-folder:";
const COMPOSE: &str = "app.compose";
/// Followed by an address: a new message to it.
const COMPOSE_TO_PREFIX: &str = "compose-to:";

/// The folder-pane row a menu is open on, as the folder actions see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderFacts {
    pub kind: FolderMenuKind,
    /// The view the row opens; `None` for a heading or empty space.
    pub view: Option<ViewKey>,
    /// A folder row's folder and server path.
    pub folder: Option<(FolderId, String)>,
    /// The account a new folder goes to.
    pub account: Option<AccountId>,
    pub is_mutable: bool,
    pub has_unread: bool,
    pub can_expand: bool,
    /// A date delete of this folder has not finished.
    pub is_busy: bool,
    /// A date delete runs in some folder.
    pub is_date_delete_running: bool,
}

/// The folder whose mail is on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewFolder {
    pub id: FolderId,
    /// It can be renamed and deleted.
    pub is_mutable: bool,
}

/// What the actions need to know about the screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActionContext {
    pub total: u32,
    pub selected: u32,
    pub any_unseen: bool,
    pub any_seen: bool,
    pub any_unstarred: bool,
    pub any_starred: bool,
    pub any_junk: bool,
    pub any_not_junk: bool,
    pub any_not_archive: bool,
    /// The message, when exactly one is selected: what Reply and Forward are
    /// about.
    pub only_selected: Option<MessageId>,
    /// That message came through a mailing list (it has a List-Post address).
    pub can_reply_list: bool,
    /// A delete or move can still be taken back.
    pub can_undo: bool,
    /// The row the keyboard is on, when it is selected.
    pub focus: Option<MessageId>,
    /// The rows below and above the keyboard cursor, kept inside the list; the
    /// first row when there is no cursor.
    pub next: Option<MessageId>,
    pub previous: Option<MessageId>,
    /// Set while a folder menu is open.
    pub folder: Option<FolderFacts>,
    /// The list's columns that are switched on in this view.
    pub visible_columns: HashSet<String>,
    /// The scope of the search on screen, while there is one.
    pub search_scope: Option<SearchScope>,
    /// The view whose mail Sync Folder asks for; `None` when it cannot.
    pub sync_view: Option<ViewKey>,
    /// The account a new folder goes to.
    pub account: Option<AccountId>,
    /// The folder on screen, when the view is one folder.
    pub view_folder: Option<ViewFolder>,
    /// The view on screen is an extension's, and its Delete is the
    /// extension's own: there is no permanent delete (as in GNOME).
    pub view_handles_delete: bool,
    pub show_preview: bool,
    /// The list groups replies into conversations.
    pub grouped: bool,
    pub rail_visible: bool,
    /// The `color-scheme` and `reading-pane` settings; `None` reads as their
    /// defaults (System, Right), for contexts built without settings.
    pub color_scheme: Option<ColorScheme>,
    pub reading_pane: Option<ReadingPane>,
    pub is_main_menu_open: bool,
    pub is_palette_open: bool,
    /// The paid edition is installed: its own menus replace "Get Pro".
    pub pro_installed: bool,
    /// The user's own keys.
    pub overrides: Overrides,
}

impl ActionContext {
    fn scheme(&self) -> ColorScheme {
        self.color_scheme.unwrap_or(ColorScheme::System)
    }

    fn pane(&self) -> ReadingPane {
        self.reading_pane.unwrap_or(ReadingPane::Right)
    }
}

/// The user's own keys, by the id GNOME saves them under.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overrides(HashMap<String, String>);

impl Overrides {
    /// From the `keyboard-shortcut-overrides` setting.
    pub fn saved(entries: &[String]) -> Self {
        Self(decode_overrides(entries))
    }

    /// The keys that work for `binding`: the user's key where one is saved,
    /// else its own. A saved key that is not understood leaves none.
    fn keys(&self, binding: &Binding) -> Vec<KeyDto> {
        match binding.override_id.and_then(|id| self.0.get(id)) {
            Some(accelerator) => parse_accelerator(accelerator).into_iter().collect(),
            None => binding
                .keys
                .iter()
                .filter_map(|accelerator| parse_accelerator(accelerator))
                .collect(),
        }
    }
}

/// Keys of an action, and where they work.
pub struct Binding {
    /// The name the user's own key is saved under; `None` for keys that
    /// cannot be changed.
    pub override_id: Option<&'static str>,
    pub scope: ActionScope,
    pub keys: &'static [&'static str],
}

/// The heading a palette row stands under, in the order the palette lists
/// them (GNOME's `CommandCategory`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Category {
    Mail,
    GoTo,
    Compose,
    Search,
    View,
}

impl Category {
    fn label(self) -> &'static str {
        match self {
            Category::Mail => trs!("Mail"),
            Category::GoTo => trs!("Go to"),
            Category::Compose => trs!("Compose"),
            Category::Search => trs!("Search"),
            Category::View => trs!("View"),
        }
    }
}

/// How an action shows in the command palette.
pub struct PaletteEntry {
    pub category: Category,
    pub icon: ActionIcon,
    /// More words it is found by.
    pub aliases: &'static [&'static str],
}

pub struct ActionSpec {
    pub id: &'static str,
    /// A function, so the label is translated when asked for.
    pub label: fn() -> &'static str,
    /// The menu's wording, where GNOME's differs; it may carry a mnemonic.
    pub menu_label: Option<fn() -> &'static str>,
    /// The first one's keys are those the palette shows.
    pub bindings: &'static [Binding],
    pub palette: Option<PaletteEntry>,
    pub enabled_when: fn(&ActionContext) -> bool,
    /// Whether menus leave the action out altogether (not merely greyed).
    pub hidden_when: fn(&ActionContext) -> bool,
    /// Whether a switch is on; `None` for what is not one.
    pub checked: Option<fn(&ActionContext) -> bool>,
    /// What running the action asks of the screen.
    pub intent: fn(&ActionContext) -> Option<Intent>,
}

pub fn find(id: &str) -> Option<&'static ActionSpec> {
    ACTIONS.iter().find(|action| action.id == id)
}

/// What running `id` asks of the screen: the outer `None` for an id nothing
/// knows, the inner for an action that cannot run now.
pub fn resolve(id: &str, context: &ActionContext) -> Option<Option<Intent>> {
    if let Some(action) = find(id) {
        let can_run = (action.enabled_when)(context);
        return Some(can_run.then(|| (action.intent)(context)).flatten());
    }
    if let Some((_, token)) = SEARCH_OPERATORS.iter().find(|(op, _)| *op == id) {
        return Some(Some(Intent::InsertSearchOperator {
            token: token.to_string(),
        }));
    }
    if let Some(address) = id.strip_prefix(COMPOSE_TO_PREFIX) {
        let compose = find(COMPOSE)?;
        let to = Some(address.to_string());
        return Some((compose.enabled_when)(context).then_some(Intent::ComposeNew { to }));
    }
    let folder = id.strip_prefix(GO_FOLDER_PREFIX)?.parse().ok()?;
    Some(Some(Intent::SelectView {
        view: ViewKey::Folder {
            id: FolderId(folder),
        },
    }))
}

/// The keys as the front end gets them: one entry for each action and place.
pub fn action_dtos(overrides: &Overrides) -> Vec<ActionDto> {
    ACTIONS
        .iter()
        .flat_map(|action| {
            action.bindings.iter().map(|binding| ActionDto {
                id: action.id.to_string(),
                scope: binding.scope,
                keys: overrides.keys(binding),
            })
        })
        .filter(|action| !action.keys.is_empty())
        .collect()
}

#[cfg(test)]
mod tests;
