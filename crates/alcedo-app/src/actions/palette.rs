//! What the command palette lists for a query: the table's commands and the
//! search operators, then folders and people once something is typed. Ported
//! from GNOME's `command_palette.rs`.

use alcedo_core::{Contact, ContactStatus, Folder, SpecialUse, folder_display_name};
use alcedo_i18n::trf;

use super::{ACTIONS, ActionContext, COMPOSE, COMPOSE_TO_PREFIX, Category, GO_FOLDER_PREFIX, find};
use crate::command_rank::fuzzy_score;
use crate::contract::{ActionIcon, PaletteRowDto};
use crate::search_suggestions::SEARCH_OPERATORS;
use crate::shortcuts::key_labels;

/// Most rows listed, as in GNOME.
const MAX_ROWS: usize = 50;

/// What the rows beyond the table's commands are made from.
pub struct PaletteSources<'a> {
    /// Each account's address and folders, in the order of the folder pane.
    pub accounts: &'a [(&'a str, &'a [Folder])],
    pub contacts: &'a [Contact],
    /// The extensions' spaces, listed under "Go to" as commands.
    pub spaces: &'a [SpaceCommand],
}

/// The palette's entry for an extension's space.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpaceCommand {
    /// What choosing it runs: the action of the space's rail button.
    pub action: String,
    /// In the extension's own words ("Show …").
    pub label: String,
    pub icon: ActionIcon,
}

pub fn palette_rows(
    query: &str,
    context: &ActionContext,
    sources: &PaletteSources<'_>,
) -> Vec<PaletteRowDto> {
    let needle = query.trim();
    let mut rows = command_rows(needle, context, sources.spaces);
    if !needle.is_empty() {
        let needle = needle.to_ascii_lowercase();
        rows.extend(folder_rows(&needle, sources.accounts));
        rows.extend(contact_rows(&needle, context, sources.contacts));
    }
    rows.truncate(MAX_ROWS);
    rows
}

struct Command {
    category: Category,
    /// What a query is matched against: label, other words and id.
    haystack: String,
    row: PaletteRowDto,
}

/// GNOME's `command_haystack`, to the space: the ranking counts the letters
/// skipped.
fn haystack(label: &str, aliases: &[&str], id: &str) -> String {
    let words: Vec<&str> = [label]
        .into_iter()
        .chain(aliases.iter().copied())
        .chain([id])
        .collect();
    words.join(" ")
}

fn commands<'a>(
    context: &'a ActionContext,
    spaces: &'a [SpaceCommand],
) -> impl Iterator<Item = Command> + 'a {
    let actions = ACTIONS.iter().filter_map(|action| {
        let entry = action.palette.as_ref()?;
        let label = (action.label)();
        let keys = action
            .bindings
            .first()
            .and_then(|binding| context.overrides.keys(binding).into_iter().next());
        Some(Command {
            category: entry.category,
            haystack: haystack(label, entry.aliases, action.id),
            row: PaletteRowDto {
                action: action.id.to_string(),
                label: label.to_string(),
                subtitle: entry.category.label().to_string(),
                icon: entry.icon,
                keys: keys.map_or_else(Vec::new, |key| key_labels(&key)),
                enabled: (action.enabled_when)(context),
            },
        })
    });
    let operators = SEARCH_OPERATORS.iter().map(|(id, token)| Command {
        category: Category::Search,
        haystack: haystack(token, &[], id),
        row: PaletteRowDto {
            action: id.to_string(),
            label: token.to_string(),
            subtitle: Category::Search.label().to_string(),
            icon: ActionIcon::Search,
            keys: Vec::new(),
            enabled: true,
        },
    });
    let spaces = spaces.iter().map(|space| Command {
        category: Category::GoTo,
        haystack: haystack(&space.label, &[], &space.action),
        row: PaletteRowDto {
            action: space.action.clone(),
            label: space.label.clone(),
            subtitle: Category::GoTo.label().to_string(),
            icon: space.icon,
            keys: Vec::new(),
            enabled: true,
        },
    });
    actions.chain(operators).chain(spaces)
}

/// With no query every command, by heading and name; else the matches, best
/// first.
fn command_rows(
    needle: &str,
    context: &ActionContext,
    spaces: &[SpaceCommand],
) -> Vec<PaletteRowDto> {
    if needle.is_empty() {
        let mut all: Vec<Command> = commands(context, spaces).collect();
        all.sort_by(|a, b| (a.category, &a.row.label).cmp(&(b.category, &b.row.label)));
        return all.into_iter().map(|command| command.row).collect();
    }
    let mut matches: Vec<(u32, PaletteRowDto)> = commands(context, spaces)
        .filter_map(|command| Some((fuzzy_score(&command.haystack, needle)?, command.row)))
        .collect();
    matches.sort_by(|(a_score, a), (b_score, b)| {
        b_score.cmp(a_score).then_with(|| a.label.cmp(&b.label))
    });
    matches.into_iter().map(|(_, row)| row).collect()
}

fn folder_icon(special: &SpecialUse) -> ActionIcon {
    match special {
        SpecialUse::Inbox => ActionIcon::Inbox,
        SpecialUse::Sent => ActionIcon::Sent,
        SpecialUse::Drafts => ActionIcon::Drafts,
        SpecialUse::Trash => ActionIcon::Trash,
        SpecialUse::Junk => ActionIcon::Spam,
        SpecialUse::Archive => ActionIcon::Archive,
        _ => ActionIcon::Folder,
    }
}

fn folder_rows(needle: &str, accounts: &[(&str, &[Folder])]) -> Vec<PaletteRowDto> {
    let has_several = accounts.len() > 1;
    let mut rows: Vec<PaletteRowDto> = accounts
        .iter()
        .flat_map(|&(email, folders)| folders.iter().map(move |folder| (email, folder)))
        .filter(|(_, folder)| folder.selectable)
        .filter_map(|(email, folder)| {
            let name = folder_display_name(folder);
            fuzzy_score(&format!("{name} {} {email}", folder.imap_name), needle)?;
            Some(PaletteRowDto {
                action: format!("{GO_FOLDER_PREFIX}{}", folder.id.0),
                label: if has_several {
                    format!("{email} / {name}")
                } else {
                    name
                },
                subtitle: email.to_string(),
                icon: folder_icon(&folder.special),
                keys: Vec::new(),
                enabled: true,
            })
        })
        .collect();
    rows.sort_by(|a, b| a.label.cmp(&b.label));
    rows
}

/// A row to write to each approved contact the query names.
fn contact_rows(needle: &str, context: &ActionContext, contacts: &[Contact]) -> Vec<PaletteRowDto> {
    let enabled = find(COMPOSE).is_some_and(|compose| (compose.enabled_when)(context));
    let mut rows: Vec<PaletteRowDto> = contacts
        .iter()
        .filter(|contact| contact.status == ContactStatus::Approved)
        .filter_map(|contact| {
            let name = if contact.display_name.is_empty() {
                &contact.email
            } else {
                &contact.display_name
            };
            let is_named = contact.email.to_ascii_lowercase().contains(needle)
                || name.to_ascii_lowercase().contains(needle);
            is_named.then(|| PaletteRowDto {
                action: format!("{COMPOSE_TO_PREFIX}{}", contact.email),
                label: trf!("Compose to {recipient}", recipient = name),
                subtitle: contact.email.clone(),
                icon: ActionIcon::Person,
                keys: Vec::new(),
                enabled,
            })
        })
        .collect();
    rows.sort_by(|a, b| a.label.cmp(&b.label));
    rows
}
