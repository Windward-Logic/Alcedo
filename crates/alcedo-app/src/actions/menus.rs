//! Where actions show: the main menu, the row, folder and column menus and the
//! header buttons. The layouts are tables; what an item can do comes from its
//! action. Sections and order are those of GNOME's `menu.rs`.

use alcedo_i18n::{tr, trs};

use super::{ActionContext, ActionSpec, find};
use crate::contract::{
    ActionIcon, ActionScope, HeaderButtonDto, HeaderDto, MenuAnchor, MenuDto, MenuItemDto,
    MenuSectionDto, MenuSectionStyle, MessageActionsDto, SelectionBarDto, SelectionToggleDto,
    ToggleState,
};
use crate::folder_menu::{FolderMenuSpec, folder_menu_entries, without_mnemonic};
use crate::message_list::columns::user_column_ids;
use crate::shortcuts::key_labels;
use crate::status_text::selection_count_label;

struct Section {
    title: Option<fn() -> &'static str>,
    style: MenuSectionStyle,
    entries: &'static [Entry],
}

enum Entry {
    Action(&'static str),
    /// The action under another name, as GNOME's row menu names its
    /// "in New Window" replies.
    Named(&'static str, fn() -> &'static str),
    /// Offered only when this narrower rule holds, whatever the action allows.
    Narrowed(&'static str, fn(&ActionContext) -> bool),
    Submenu {
        id: &'static str,
        label: fn() -> &'static str,
        sections: &'static [Section],
    },
}

use Entry::{Action, Named, Narrowed, Submenu};

const fn section(entries: &'static [Entry]) -> Section {
    Section {
        title: None,
        style: MenuSectionStyle::List,
        entries,
    }
}

const REPLIES: Section = section(&[
    Action("win.mail-reply"),
    Action("win.mail-reply-all"),
    Action("win.mail-forward"),
]);
/// A row's menu answers in a window of its own, as GNOME's does.
const ROW_REPLIES: Section = section(&[
    Named("win.mail-reply-window", || trs!("_Reply")),
    Named("win.mail-reply-all-window", || trs!("Reply _All")),
    Named("win.mail-forward-window", || trs!("_Forward")),
]);
const FLAGS: Section = section(&[
    Action("win.mail-mark-read"),
    Action("win.mail-mark-unread"),
    // The action also unstars; the menu item only adds stars.
    Narrowed("win.mail-star", |context| context.any_unstarred),
    Action("win.mail-unstar"),
]);
const SPAM: Section = section(&[
    Action("win.mail-mark-spam"),
    Action("win.mail-mark-not-spam"),
]);
const FILING: Section = section(&[
    Action("win.mail-choose-move-folder"),
    Action("win.mail-choose-copy-folder"),
    Action("win.mail-create-rule"),
]);
const REMOVAL: Section = section(&[
    Action("win.mail-archive"),
    Action("win.mail-delete"),
    Action("win.mail-delete-permanently"),
]);

/// GNOME's `mail_selection_menu`.
const ROW_MENU: &[Section] = &[ROW_REPLIES, FLAGS, SPAM, FILING, REMOVAL];

/// The arrow beside Reply, as GNOME's reader has it (its "in New Window"
/// entries arrive with the pop-out composer). Reply to List is left out for a
/// message that did not come through a list.
const REPLY_MENU: &[Section] = &[
    section(&[Action("win.mail-reply-all"), Action("win.mail-reply-list")]),
    section(&[
        Action("win.mail-reply-window"),
        Action("win.mail-reply-all-window"),
    ]),
];

const FORWARD_MENU: &[Section] = &[section(&[Action("win.mail-forward-window")])];

const MESSAGE_MENU: &[Section] = &[
    section(&[Action("win.mail-select-all")]),
    REPLIES,
    FLAGS,
    SPAM,
    FILING,
    REMOVAL,
];

const VIEW_MENU: &[Section] = &[
    section(&[
        Action("app.command-palette"),
        Action("win.mail-sync-folder"),
        Action("win.activity-log"),
    ]),
    section(&[
        Action("app.toggle-rail"),
        Action("app.toggle-preview"),
        Action("app.message-list-mode"),
    ]),
    section(&[
        Action("app.reading-pane-right"),
        Action("app.reading-pane-bottom"),
    ]),
];

/// The fixed part of the View Options menu; the columns follow it.
const VIEW_OPTIONS: &[Section] = &[
    Section {
        title: Some(|| trs!("Reading Pane")),
        style: MenuSectionStyle::List,
        entries: &[
            Action("app.reading-pane-right"),
            Action("app.reading-pane-bottom"),
        ],
    },
    section(&[Action("app.toggle-preview")]),
];

const MAIN_MENU: &[Section] = &[
    Section {
        title: None,
        style: MenuSectionStyle::Segmented,
        entries: &[
            Action("app.theme-system"),
            Action("app.theme-light"),
            Action("app.theme-dark"),
        ],
    },
    Section {
        title: Some(|| trs!("Go To")),
        style: MenuSectionStyle::List,
        entries: &[
            Action("app.show-mail"),
            Action("app.contacts"),
            Submenu {
                id: "submenu.message",
                label: || trs!("Message"),
                sections: MESSAGE_MENU,
            },
            Submenu {
                id: "submenu.view",
                label: || trs!("View"),
                sections: VIEW_MENU,
            },
        ],
    },
    section(&[
        Action("win.mail-new-folder"),
        Action("win.mail-edit-folder"),
        Action("app.add-account"),
    ]),
    section(&[
        Action("app.preferences"),
        Action("win.mail-message-rules"),
        Action("app.keyboard-shortcuts"),
        Action("app.help"),
        Action("app.get-pro"),
        Action("app.about"),
        Action("app.quit"),
    ]),
];

const MAIN_MENU_BUTTON: (&str, ActionIcon) = ("app.main-menu", ActionIcon::Menu);
/// The toolbar buttons. Their enabled state is built from the same
/// [`ActionContext`] as the menus', but it reaches the screen only inside a
/// list patch. A rule of these actions may therefore read what changes together
/// with the list (the selection, the rows, the accounts), not what changes
/// alone (a menu being open, Undo running out, a setting toggled): the menus
/// are built when opened and never go stale, the toolbar would.
const MAIL_BUTTONS: &[(&str, ActionIcon)] = &[
    ("app.compose", ActionIcon::NewMessage),
    ("win.mail-reply", ActionIcon::Reply),
    ("win.mail-forward", ActionIcon::Forward),
];
/// The button beside the search field; the rule of `MAIL_BUTTONS` holds for it
/// and the two below.
const SYNC_BUTTON: (&str, ActionIcon) = ("win.mail-sync-folder", ActionIcon::Refresh);
const ARCHIVE_BUTTON: (&str, ActionIcon) = ("win.mail-archive", ActionIcon::Archive);
const DELETE_BUTTON: (&str, ActionIcon) = ("win.mail-delete", ActionIcon::Trash);
/// Text in the user's language, built when it is shown.
type Label = fn() -> String;

/// The buttons that have a menu of their own beside them (GNOME's split
/// buttons), with the name of the arrow that opens it.
const BUTTON_MENUS: &[(&str, Label)] = &[
    ("win.mail-reply", || tr!("More reply options")),
    ("win.mail-forward", || tr!("More forward options")),
];

fn button_menu_label(action: &str) -> Option<String> {
    BUTTON_MENUS
        .iter()
        .find(|(id, _)| *id == action)
        .map(|(_, label)| label())
}

fn label_of(action: &ActionSpec) -> String {
    without_mnemonic(action.menu_label.unwrap_or(action.label)())
}

/// The keys that run the action from anywhere, which is what menus show.
fn shortcut_of(action: &ActionSpec, context: &ActionContext) -> Option<String> {
    let binding = action
        .bindings
        .iter()
        .find(|binding| binding.scope == ActionScope::App)?;
    let key = context.overrides.keys(binding).into_iter().next()?;
    Some(key_labels(&key).join("+"))
}

fn item(action: &ActionSpec, enabled: bool, context: &ActionContext) -> MenuItemDto {
    MenuItemDto {
        action: action.id.to_string(),
        label: label_of(action),
        enabled,
        checked: action.checked.map(|checked| checked(context)),
        shortcut: shortcut_of(action, context),
        submenu: None,
    }
}

fn entry_item(entry: &Entry, context: &ActionContext) -> Option<MenuItemDto> {
    Some(match entry {
        Action(id) => {
            let action = find(id)?;
            if (action.hidden_when)(context) {
                return None;
            }
            item(action, (action.enabled_when)(context), context)
        }
        Narrowed(id, rule) => item(find(id)?, rule(context), context),
        Named(id, label) => {
            let action = find(id)?;
            MenuItemDto {
                label: without_mnemonic(label()),
                ..item(action, (action.enabled_when)(context), context)
            }
        }
        Submenu {
            id,
            label,
            sections,
        } => MenuItemDto {
            action: id.to_string(),
            label: label().to_string(),
            enabled: true,
            checked: None,
            shortcut: None,
            submenu: Some(build(sections, context)),
        },
    })
}

fn build(sections: &[Section], context: &ActionContext) -> Vec<MenuSectionDto> {
    sections
        .iter()
        .map(|section| MenuSectionDto {
            title: section.title.map(|title| title().to_string()),
            style: section.style,
            items: section
                .entries
                .iter()
                .filter_map(|entry| entry_item(entry, context))
                .collect(),
        })
        .collect()
}

fn menu(anchor: MenuAnchor, sections: Vec<MenuSectionDto>) -> MenuDto {
    MenuDto {
        anchor,
        sections,
        back_label: tr!("Back"),
    }
}

fn at_pointer(sections: Vec<MenuSectionDto>) -> MenuDto {
    menu(MenuAnchor::Pointer, sections)
}

fn untitled(items: Vec<MenuItemDto>) -> MenuSectionDto {
    MenuSectionDto {
        title: None,
        style: MenuSectionStyle::List,
        items,
    }
}

pub fn main_menu_dto(context: &ActionContext) -> MenuDto {
    menu(MenuAnchor::MainButton, build(MAIN_MENU, context))
}

pub fn reply_menu_dto(context: &ActionContext) -> MenuDto {
    at_pointer(build(REPLY_MENU, context))
}

pub fn forward_menu_dto(context: &ActionContext) -> MenuDto {
    at_pointer(build(FORWARD_MENU, context))
}

pub fn row_menu_dto(context: &ActionContext) -> MenuDto {
    at_pointer(build(ROW_MENU, context))
}

/// The folder pane's menu: the items of `folder_menu`, each as its action
/// allows.
pub fn folder_menu_dto(spec: &FolderMenuSpec, context: &ActionContext) -> MenuDto {
    let named = |(label, id): (String, &'static str)| {
        let action = find(id)?;
        Some(MenuItemDto {
            label,
            ..item(action, (action.enabled_when)(context), context)
        })
    };
    at_pointer(
        folder_menu_entries(spec)
            .into_iter()
            .map(|section| untitled(section.into_iter().filter_map(named).collect()))
            .collect(),
    )
}

/// Every column, switched on or off.
fn column_switches(context: &ActionContext) -> Vec<MenuItemDto> {
    user_column_ids()
        .filter_map(|id| {
            let action = find(&format!("cols.{id}"))?;
            Some(item(action, (action.enabled_when)(context), context))
        })
        .collect()
}

/// The list header's menu.
pub fn column_menu_dto(context: &ActionContext) -> MenuDto {
    at_pointer(vec![untitled(column_switches(context))])
}

/// GNOME's View Options: where the reader sits, previews, and the columns.
pub fn view_options_menu_dto(context: &ActionContext) -> MenuDto {
    let mut sections = build(VIEW_OPTIONS, context);
    sections.push(MenuSectionDto {
        title: Some(tr!("Columns")),
        ..untitled(column_switches(context))
    });
    at_pointer(sections)
}

fn header_button(
    (id, icon): (&str, ActionIcon),
    context: &ActionContext,
) -> Option<HeaderButtonDto> {
    let action = find(id)?;
    let label = label_of(action);
    let key = action
        .bindings
        .first()
        .and_then(|binding| context.overrides.keys(binding).into_iter().next());
    let tooltip = match key {
        Some(key) => format!("{label} ({})", key_labels(&key).join("+")),
        None => label.clone(),
    };
    Some(HeaderButtonDto {
        action: action.id.to_string(),
        label,
        tooltip,
        icon,
        enabled: (action.enabled_when)(context),
        menu_label: button_menu_label(action.id),
    })
}

pub fn header_dto(context: &ActionContext) -> HeaderDto {
    HeaderDto {
        main_menu: header_button(MAIN_MENU_BUTTON, context)
            .into_iter()
            .collect(),
        mail: MAIL_BUTTONS
            .iter()
            .filter_map(|button| header_button(*button, context))
            .collect(),
        mail_label: tr!("Message actions"),
        list: header_button(SYNC_BUTTON, context).into_iter().collect(),
        message: message_actions_dto(context),
    }
}

/// Archive, Star and Delete for the message in the reader. Off unless exactly
/// one is selected, as GNOME's are: several have the selection bar.
fn message_actions_dto(context: &ActionContext) -> Option<Box<MessageActionsDto>> {
    let for_one = |button: HeaderButtonDto| HeaderButtonDto {
        enabled: button.enabled && context.selected == 1,
        ..button
    };
    let star = STAR_TOGGLE.dto(context.any_starred, context.any_unstarred, context)?;
    Some(Box::new(MessageActionsDto {
        archive: for_one(header_button(ARCHIVE_BUTTON, context)?),
        star: SelectionToggleDto {
            button: for_one(star.button),
            ..star
        },
        delete: for_one(header_button(DELETE_BUTTON, context)?),
    }))
}

/// A button that sets one thing (read, starred) on every selected message. It
/// runs `set` unless every message has it already, which it takes away with
/// `clear`, as GNOME's toggles do. `tooltip_when_mixed` replaces the tooltip
/// while only some messages have it.
struct Toggle {
    set: (&'static str, ActionIcon),
    clear: (&'static str, ActionIcon),
    tooltip_when_mixed: fn() -> String,
}

impl Toggle {
    fn dto(
        &self,
        any_on: bool,
        any_off: bool,
        context: &ActionContext,
    ) -> Option<SelectionToggleDto> {
        let state = match (any_on, any_off) {
            (true, true) => ToggleState::Mixed,
            (true, false) => ToggleState::On,
            _ => ToggleState::Off,
        };
        let mut button = header_button(
            if state == ToggleState::On {
                self.clear
            } else {
                self.set
            },
            context,
        )?;
        if state == ToggleState::Mixed {
            button.tooltip = (self.tooltip_when_mixed)();
        }
        Some(SelectionToggleDto { button, state })
    }
}

const READ_TOGGLE: Toggle = Toggle {
    set: ("win.mail-mark-read", ActionIcon::Mail),
    clear: ("win.mail-mark-unread", ActionIcon::MailRead),
    tooltip_when_mixed: || tr!("Mixed read state — click to mark all read or unread"),
};
const STAR_TOGGLE: Toggle = Toggle {
    set: ("win.mail-star", ActionIcon::Star),
    clear: ("win.mail-unstar", ActionIcon::Star),
    tooltip_when_mixed: || tr!("Mixed star state — click to star or unstar all"),
};

/// The bar over the list, as GNOME's `SelectionBar`: shown while more than one
/// message is selected. `context` needs the selection's facts (`total`,
/// `selected`, the `any_` flags) and the user's keys.
pub fn selection_bar_dto(context: &ActionContext) -> Option<SelectionBarDto> {
    if context.selected < 2 {
        return None;
    }
    Some(SelectionBarDto {
        label: selection_count_label(context.selected),
        read: READ_TOGGLE.dto(context.any_seen, context.any_unseen, context)?,
        star: STAR_TOGGLE.dto(context.any_starred, context.any_unstarred, context)?,
        archive: header_button(ARCHIVE_BUTTON, context)?,
        delete: header_button(DELETE_BUTTON, context)?,
        select_all: header_button(("win.mail-select-all", ActionIcon::SelectAll), context)?,
    })
}

/// Every id a layout names, for the test that each is an action.
#[cfg(test)]
pub(super) fn laid_out_ids() -> Vec<&'static str> {
    fn ids(sections: &'static [Section], into: &mut Vec<&'static str>) {
        for entry in sections.iter().flat_map(|section| section.entries) {
            match entry {
                Action(id) | Narrowed(id, _) | Named(id, _) => into.push(id),
                Submenu { sections, .. } => ids(sections, into),
            }
        }
    }
    let mut found = Vec::new();
    ids(ROW_MENU, &mut found);
    ids(MAIN_MENU, &mut found);
    ids(REPLY_MENU, &mut found);
    ids(FORWARD_MENU, &mut found);
    ids(VIEW_OPTIONS, &mut found);
    found.push(MAIN_MENU_BUTTON.0);
    found.extend(MAIL_BUTTONS.iter().map(|(id, _)| *id));
    for toggle in [&READ_TOGGLE, &STAR_TOGGLE] {
        found.extend([toggle.set.0, toggle.clear.0]);
    }
    found.extend([SYNC_BUTTON.0, ARCHIVE_BUTTON.0, DELETE_BUTTON.0]);
    found.push("win.mail-select-all");
    found
}
