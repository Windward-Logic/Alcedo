//! The table itself, in the order of GNOME's command catalog, which is also
//! the order the palette keeps for rows it ranks alike.

use alcedo_core::AccountId;
use alcedo_i18n::trs;

use super::{ActionContext, ActionSpec, Binding, Category, PaletteEntry};
use crate::contract::{
    ActionIcon, ActionScope, ColorScheme, ColumnChange, ContactsAction, Intent, MessageAction,
    PickerMode, ReadingPane, ReplyMode, RulesAction, SelectMode, SettingChange, Target, ViewKey,
};
use crate::folder_menu::{
    FOLDER_ACCOUNT_SETTINGS, FOLDER_DELETE, FOLDER_DELETE_BEFORE, FOLDER_EMPTY, FOLDER_MARK_READ,
    FOLDER_NEW, FOLDER_RENAME, FOLDER_SEARCH, FOLDER_SYNC, FOLDER_TOGGLE_ACCOUNT_HIDDEN,
    FOLDER_TOGGLE_EXPAND, FolderMenuKind,
};
use crate::message_list::columns::{column, would_hide_last_text_column};

use ActionScope::{App, List, Palette, Window};

/// The id of the action that opens the palette.
pub const COMMAND_PALETTE: &str = "app.command-palette";

/// What an entry has unless it says otherwise.
const PLAIN: ActionSpec = ActionSpec {
    id: "",
    label: || "",
    menu_label: None,
    bindings: &[],
    palette: None,
    enabled_when: |_| true,
    hidden_when: |_| false,
    checked: None,
    intent: |_| None,
};

/// Keys the user can change, saved under `id`.
const fn bound(id: &'static str, scope: ActionScope, keys: &'static [&'static str]) -> Binding {
    Binding {
        override_id: Some(id),
        scope,
        keys,
    }
}

/// Keys that stay as they are.
const fn fixed(scope: ActionScope, keys: &'static [&'static str]) -> Binding {
    Binding {
        override_id: None,
        scope,
        keys,
    }
}

const fn palette(
    category: Category,
    icon: ActionIcon,
    aliases: &'static [&'static str],
) -> Option<PaletteEntry> {
    Some(PaletteEntry {
        category,
        icon,
        aliases,
    })
}

/// The header menu's switch for one column; the ids are GNOME's.
macro_rules! column_action {
    ($id:literal) => {
        ActionSpec {
            id: concat!("cols.", $id),
            label: || column($id).map_or($id, |column| (column.label)()),
            enabled_when: |context| !would_hide_last_text_column(&context.visible_columns, $id),
            checked: Some(|context| context.visible_columns.contains($id)),
            intent: |context| {
                Some(Intent::SetColumns {
                    change: ColumnChange::Show {
                        column: $id.to_string(),
                        visible: !context.visible_columns.contains($id),
                    },
                })
            },
            ..PLAIN
        }
    };
}

fn select(id: Option<alcedo_core::MessageId>, mode: SelectMode) -> Option<Intent> {
    id.map(|id| Intent::Select {
        ids: vec![id],
        mode,
    })
}

fn mark_seen(seen: bool) -> Option<Intent> {
    Some(Intent::SetSeen {
        target: Target::Selection,
        seen,
    })
}

fn has_rows(context: &ActionContext) -> bool {
    context.total > 0
}

fn has_selection(context: &ActionContext) -> bool {
    context.selected > 0
}

/// Permanent delete needs a selection, and a view that leaves Delete to the
/// app.
fn can_delete_permanently(context: &ActionContext) -> bool {
    has_selection(context) && !context.view_handles_delete
}

/// Reply and Forward take exactly one message. Like every rule of a toolbar
/// button it reads only the selection (see `MAIL_BUTTONS`).
fn has_one_selected(context: &ActionContext) -> bool {
    context.selected == 1
}

fn reply_to_selected(context: &ActionContext, mode: ReplyMode) -> Option<Intent> {
    context.only_selected.map(|id| Intent::Reply { id, mode })
}

fn reply_in_window(context: &ActionContext, mode: ReplyMode) -> Option<Intent> {
    context
        .only_selected
        .map(|id| Intent::ReplyInWindow { id, mode })
}

/// For actions whose feature has not arrived yet: listed, never enabled.
fn set_color_scheme(scheme: ColorScheme) -> Option<Intent> {
    Some(Intent::SetSetting {
        change: SettingChange::ColorScheme(scheme),
    })
}

fn set_reading_pane(pane: ReadingPane) -> Option<Intent> {
    Some(Intent::SetSetting {
        change: SettingChange::ReadingPane(pane),
    })
}

/// The account whose heading (shown or hidden) the menu is open on.
fn account_heading(context: &ActionContext) -> Option<(AccountId, FolderMenuKind)> {
    let facts = context.folder.as_ref()?;
    matches!(
        facts.kind,
        FolderMenuKind::AccountHeader | FolderMenuKind::HiddenAccountHeader
    )
    .then_some((facts.account?, facts.kind))
}

/// A new folder inside the folder on screen, as GNOME makes it.
fn new_folder_in_view(context: &ActionContext) -> Option<Intent> {
    Some(Intent::NewFolder {
        account: context.account?,
        parent: context.view_folder.map(|folder| folder.id),
    })
}

fn new_folder_here(context: &ActionContext) -> Option<Intent> {
    let facts = context.folder.as_ref()?;
    Some(Intent::NewFolder {
        account: facts.account?,
        parent: facts.folder.as_ref().map(|(id, _)| *id),
    })
}

/// An intent about the folder of the row the menu is open on.
fn on_folder(
    context: &ActionContext,
    intent: fn(alcedo_core::FolderId) -> Intent,
) -> Option<Intent> {
    let (id, _) = context.folder.as_ref()?.folder.as_ref()?;
    Some(intent(*id))
}

/// An intent about the view that row opens.
fn on_view(context: &ActionContext, intent: fn(ViewKey) -> Intent) -> Option<Intent> {
    context.folder.as_ref()?.view.map(intent)
}

fn is_mutable_folder(context: &ActionContext) -> bool {
    context
        .folder
        .as_ref()
        .is_some_and(|facts| facts.is_mutable)
}

/// A folder that holds mail and has no date delete running.
fn can_remove_mail(context: &ActionContext) -> bool {
    context
        .folder
        .as_ref()
        .is_some_and(|facts| facts.kind == FolderMenuKind::Selectable && !facts.is_busy)
}

fn can_start_date_delete(context: &ActionContext) -> bool {
    can_remove_mail(context)
        && context
            .folder
            .as_ref()
            .is_some_and(|facts| !facts.is_date_delete_running)
}

/// The row opens a list that can be synced and searched.
fn is_list_row(context: &ActionContext) -> bool {
    context.folder.as_ref().is_some_and(|facts| {
        matches!(
            facts.kind,
            FolderMenuKind::Unified | FolderMenuKind::Selectable
        )
    })
}

fn open_picker(mode: PickerMode) -> Option<Intent> {
    Some(Intent::OpenFolderPicker { mode })
}

pub const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        id: "win.mail-select-all",
        label: || trs!("Select All"),
        bindings: &[bound("win.mail-select-all", Window, &["<Primary>a"])],
        palette: palette(Category::Mail, ActionIcon::SelectAll, &[]),
        enabled_when: |context| context.selected < context.total,
        intent: |_| Some(Intent::SelectAll),
        ..PLAIN
    },
    // Reply and Forward are about one message, as in GNOME.
    ActionSpec {
        id: "win.mail-reply",
        label: || trs!("Reply"),
        bindings: &[
            bound("win.mail-reply", Window, &["<Primary>r"]),
            bound("list.win.mail-reply", List, &["r"]),
        ],
        palette: palette(Category::Mail, ActionIcon::Reply, &["respond"]),
        enabled_when: has_one_selected,
        intent: |context| reply_to_selected(context, ReplyMode::Sender),
        ..PLAIN
    },
    ActionSpec {
        id: "win.mail-reply-all",
        label: || trs!("Reply All"),
        bindings: &[
            bound("win.mail-reply-all", Window, &["<Primary><Shift>r"]),
            bound("list.win.mail-reply-all", List, &["a"]),
        ],
        palette: palette(Category::Mail, ActionIcon::ReplyAll, &[]),
        enabled_when: has_one_selected,
        intent: |context| reply_to_selected(context, ReplyMode::All),
        ..PLAIN
    },
    // GNOME has this only in the reader's Reply menu, and only for a message
    // that came through a list; it has no keys and no palette row.
    ActionSpec {
        id: "win.mail-reply-list",
        label: || trs!("Reply to List"),
        enabled_when: |context| has_one_selected(context) && context.can_reply_list,
        hidden_when: |context| !context.can_reply_list,
        intent: |context| reply_to_selected(context, ReplyMode::List),
        ..PLAIN
    },
    ActionSpec {
        id: "win.mail-forward",
        label: || trs!("Forward"),
        bindings: &[
            bound("win.mail-forward", Window, &["<Primary>l"]),
            bound("list.win.mail-forward", List, &["f"]),
        ],
        palette: palette(Category::Mail, ActionIcon::Forward, &[]),
        enabled_when: has_one_selected,
        intent: |context| context.only_selected.map(|id| Intent::Forward { id }),
        ..PLAIN
    },
    // GNOME opens the message in a window of its own on Enter or a double
    // click (`connect_activate`); it has no menu entry or palette row.
    ActionSpec {
        id: "win.mail-open-window",
        label: || trs!("Open in New Window"),
        bindings: &[fixed(List, &["Return"])],
        enabled_when: has_one_selected,
        intent: |context| {
            context.only_selected.map(|id| Intent::Message {
                id,
                action: MessageAction::OpenWindow,
            })
        },
        ..PLAIN
    },
    // GNOME's "in New Window" replies: in the reader's Reply and Forward
    // menus, and (named Reply, Reply All, Forward) in a row's menu. No keys
    // and no palette row, as in GNOME.
    ActionSpec {
        id: "win.mail-reply-window",
        label: || trs!("Reply in New Window"),
        enabled_when: has_one_selected,
        intent: |context| reply_in_window(context, ReplyMode::Sender),
        ..PLAIN
    },
    ActionSpec {
        id: "win.mail-reply-all-window",
        label: || trs!("Reply All in New Window"),
        enabled_when: has_one_selected,
        intent: |context| reply_in_window(context, ReplyMode::All),
        ..PLAIN
    },
    ActionSpec {
        id: "win.mail-forward-window",
        label: || trs!("Forward in New Window"),
        enabled_when: has_one_selected,
        intent: |context| {
            context
                .only_selected
                .map(|id| Intent::ForwardInWindow { id })
        },
        ..PLAIN
    },
    ActionSpec {
        id: "win.mail-mark-read",
        label: || trs!("Mark as Read"),
        bindings: &[bound("win.mail-mark-read", List, &["<Shift>i"])],
        palette: palette(Category::Mail, ActionIcon::MailRead, &["read"]),
        enabled_when: |context| context.any_unseen,
        intent: |_| mark_seen(true),
        ..PLAIN
    },
    ActionSpec {
        id: "win.mail-mark-unread",
        label: || trs!("Mark as Unread"),
        bindings: &[bound("win.mail-mark-unread", List, &["u"])],
        palette: palette(Category::Mail, ActionIcon::Mail, &["unread"]),
        enabled_when: |context| context.any_seen,
        intent: |_| mark_seen(false),
        ..PLAIN
    },
    // As in GNOME, the star key unstars when every selected message already
    // has a star.
    ActionSpec {
        id: "win.mail-star",
        label: || trs!("Star"),
        bindings: &[bound("win.mail-star", List, &["s"])],
        palette: palette(Category::Mail, ActionIcon::Star, &["favorite"]),
        enabled_when: |context| context.any_unstarred || context.any_starred,
        intent: |context| {
            Some(Intent::SetFlagged {
                target: Target::Selection,
                flagged: context.any_unstarred,
            })
        },
        ..PLAIN
    },
    // The star key above toggles; the menus also have a plain Unstar.
    ActionSpec {
        id: "win.mail-unstar",
        label: || trs!("Unstar"),
        palette: palette(Category::Mail, ActionIcon::Unstar, &[]),
        enabled_when: |context| context.any_starred,
        intent: |_| {
            Some(Intent::SetFlagged {
                target: Target::Selection,
                flagged: false,
            })
        },
        ..PLAIN
    },
    ActionSpec {
        id: "win.mail-mark-spam",
        label: || trs!("Mark as Spam"),
        palette: palette(Category::Mail, ActionIcon::Spam, &["junk"]),
        enabled_when: |context| context.any_not_junk,
        intent: |_| Some(Intent::MarkJunk { junk: true }),
        ..PLAIN
    },
    ActionSpec {
        id: "win.mail-mark-not-spam",
        label: || trs!("Mark as Not Spam"),
        palette: palette(Category::Mail, ActionIcon::NotSpam, &[]),
        enabled_when: |context| context.any_junk,
        intent: |_| Some(Intent::MarkJunk { junk: false }),
        ..PLAIN
    },
    ActionSpec {
        id: "win.mail-choose-move-folder",
        label: || trs!("Move to Folder…"),
        bindings: &[bound("win.mail-choose-move-folder", List, &["v"])],
        palette: palette(Category::Mail, ActionIcon::Folder, &["move"]),
        enabled_when: has_selection,
        intent: |_| open_picker(PickerMode::Move),
        ..PLAIN
    },
    ActionSpec {
        id: "win.mail-choose-copy-folder",
        label: || trs!("Copy to Folder…"),
        palette: palette(Category::Mail, ActionIcon::Copy, &["copy"]),
        enabled_when: has_selection,
        intent: |_| open_picker(PickerMode::Copy),
        ..PLAIN
    },
    // Rules arrive in Phase 5.
    ActionSpec {
        id: "win.mail-create-rule",
        label: || trs!("Create Rule…"),
        palette: palette(Category::Mail, ActionIcon::Rules, &["rule"]),
        // GNOME: one message selected.
        enabled_when: |context| context.only_selected.is_some(),
        intent: |_| {
            Some(Intent::Rules {
                action: RulesAction::CreateFromMessage,
            })
        },
        ..PLAIN
    },
    ActionSpec {
        id: "win.mail-archive",
        label: || trs!("Archive"),
        bindings: &[bound("win.mail-archive", List, &["e"])],
        palette: palette(Category::Mail, ActionIcon::Archive, &["file"]),
        enabled_when: |context| context.any_not_archive,
        intent: |_| Some(Intent::Archive),
        ..PLAIN
    },
    // GNOME binds `#` in its table and the Delete key beside it.
    ActionSpec {
        id: "win.mail-delete",
        label: || trs!("Delete"),
        bindings: &[
            bound("win.mail-delete", List, &["numbersign"]),
            fixed(List, &["Delete"]),
        ],
        palette: palette(Category::Mail, ActionIcon::Trash, &["trash"]),
        enabled_when: has_selection,
        intent: |_| Some(Intent::Delete),
        ..PLAIN
    },
    ActionSpec {
        id: "win.mail-delete-permanently",
        label: || trs!("Delete Permanently…"),
        bindings: &[bound(
            "win.mail-delete-permanently",
            List,
            &["<Shift>Delete"],
        )],
        palette: palette(
            Category::Mail,
            ActionIcon::Delete,
            &["permanent", "expunge"],
        ),
        enabled_when: can_delete_permanently,
        intent: |_| Some(Intent::DeletePermanently),
        ..PLAIN
    },
    ActionSpec {
        id: "win.mail-sync-folder",
        label: || trs!("Sync Folder"),
        bindings: &[bound("win.mail-sync-folder", App, &["F5"])],
        palette: palette(Category::Mail, ActionIcon::Refresh, &["refresh"]),
        enabled_when: |context| context.sync_view.is_some(),
        intent: |context| context.sync_view.map(|view| Intent::SyncView { view }),
        ..PLAIN
    },
    ActionSpec {
        id: "win.activity-log",
        label: || trs!("Activity Log"),
        palette: palette(Category::View, ActionIcon::History, &["log", "activity"]),
        intent: |_| Some(Intent::OpenActivityLog),
        ..PLAIN
    },
    ActionSpec {
        id: "win.mail-go-unified",
        label: || trs!("Unified Inbox"),
        palette: palette(Category::GoTo, ActionIcon::Inbox, &["inbox", "unified"]),
        intent: |_| {
            Some(Intent::SelectView {
                view: ViewKey::Everything,
            })
        },
        ..PLAIN
    },
    // The two spaces: Mail shows the mail again (Back), Contacts its pane.
    ActionSpec {
        id: "app.show-mail",
        label: || trs!("Mail"),
        palette: palette(Category::GoTo, ActionIcon::Mail, &[]),
        intent: |_| {
            Some(Intent::Contacts {
                action: ContactsAction::Close,
            })
        },
        ..PLAIN
    },
    ActionSpec {
        id: "app.contacts",
        label: || trs!("Contacts"),
        palette: palette(Category::GoTo, ActionIcon::Contacts, &[]),
        intent: |_| {
            Some(Intent::Contacts {
                action: ContactsAction::Open,
            })
        },
        ..PLAIN
    },
    ActionSpec {
        id: "app.preferences",
        label: || trs!("Preferences"),
        bindings: &[bound("app.preferences", App, &["<Primary>comma"])],
        palette: palette(Category::GoTo, ActionIcon::Settings, &["settings"]),
        intent: |_| Some(Intent::OpenPreferences),
        ..PLAIN
    },
    ActionSpec {
        id: "app.compose",
        label: || trs!("New Message"),
        menu_label: Some(|| trs!("Compose")),
        bindings: &[bound("app.compose", App, &["<Primary>n"])],
        palette: palette(
            Category::Compose,
            ActionIcon::NewMessage,
            &["compose", "new"],
        ),
        enabled_when: |c| c.account.is_some(),
        intent: |_| Some(Intent::ComposeNew { to: None }),
        ..PLAIN
    },
    ActionSpec {
        id: COMMAND_PALETTE,
        label: || trs!("Command Palette"),
        menu_label: Some(|| trs!("_Command Palette…")),
        bindings: &[
            bound(COMMAND_PALETTE, Palette, &["<Primary>k"]),
            bound("list.app.command-palette", List, &["k"]),
        ],
        palette: palette(Category::View, ActionIcon::Search, &["commands", "palette"]),
        // RunAction closes an open palette first, so its keys toggle it.
        intent: |context| (!context.is_palette_open).then_some(Intent::OpenPalette),
        ..PLAIN
    },
    ActionSpec {
        id: "app.toggle-rail",
        label: || trs!("Show app rail"),
        menu_label: Some(|| trs!("Show App _Rail")),
        bindings: &[bound("app.toggle-rail", App, &["F9"])],
        palette: palette(Category::View, ActionIcon::Rail, &["rail"]),
        checked: Some(|context| context.rail_visible),
        intent: |context| {
            Some(Intent::SetSetting {
                change: SettingChange::RailVisible(!context.rail_visible),
            })
        },
        ..PLAIN
    },
    ActionSpec {
        id: "app.toggle-preview",
        label: || trs!("Show message previews"),
        menu_label: Some(|| trs!("Show Message _Previews")),
        palette: palette(Category::View, ActionIcon::View, &["preview"]),
        checked: Some(|context| context.show_preview),
        intent: |context| {
            Some(Intent::SetSetting {
                change: SettingChange::ShowMessagePreview(!context.show_preview),
            })
        },
        ..PLAIN
    },
    ActionSpec {
        id: "app.message-list-mode",
        label: || trs!("Group by _Conversation"),
        checked: Some(|context| context.grouped),
        intent: |context| {
            Some(Intent::SetConversationMode {
                enabled: !context.grouped,
            })
        },
        ..PLAIN
    },
    ActionSpec {
        id: "win.mail-message-rules",
        label: || trs!("Message Rules"),
        menu_label: Some(|| trs!("Rules")),
        palette: palette(Category::View, ActionIcon::Rules, &["rules"]),
        intent: |_| {
            Some(Intent::Rules {
                action: RulesAction::Open { account: None },
            })
        },
        ..PLAIN
    },
    ActionSpec {
        id: "win.mail-new-folder",
        label: || trs!("New Folder…"),
        palette: palette(Category::View, ActionIcon::NewFolder, &[]),
        enabled_when: |context| context.account.is_some(),
        intent: new_folder_in_view,
        ..PLAIN
    },
    ActionSpec {
        id: "win.mail-edit-folder",
        label: || trs!("Edit Folder…"),
        palette: palette(Category::View, ActionIcon::Edit, &[]),
        enabled_when: |context| context.view_folder.is_some_and(|folder| folder.is_mutable),
        intent: |context| {
            context
                .view_folder
                .map(|folder| Intent::RenameFolder { folder: folder.id })
        },
        ..PLAIN
    },
    // Phase 4.
    ActionSpec {
        id: "app.add-account",
        label: || trs!("Add Account"),
        menu_label: Some(|| trs!("Add Account…")),
        palette: palette(Category::View, ActionIcon::Account, &[]),
        intent: |_| Some(Intent::OpenAddAccount),
        ..PLAIN
    },
    // Phase 5.
    ActionSpec {
        id: "app.keyboard-shortcuts",
        label: || trs!("Keyboard Shortcuts"),
        bindings: &[bound("app.keyboard-shortcuts", App, &["<Primary>question"])],
        palette: palette(Category::View, ActionIcon::Keyboard, &["shortcuts", "keys"]),
        intent: |_| Some(Intent::OpenShortcuts),
        ..PLAIN
    },
    ActionSpec {
        id: "app.help",
        label: || trs!("Help"),
        bindings: &[bound("app.help", App, &["F1"])],
        palette: palette(
            Category::View,
            ActionIcon::Help,
            &["contents", "documentation"],
        ),
        intent: |_| Some(Intent::OpenHelp { topic: None }),
        ..PLAIN
    },
    // GNOME has this in its menu only.
    ActionSpec {
        id: "app.get-pro",
        label: || trs!("Get Pro"),
        hidden_when: |context| context.pro_installed,
        intent: |_| Some(Intent::GetPro),
        ..PLAIN
    },
    ActionSpec {
        id: "app.about",
        label: || trs!("About"),
        palette: palette(Category::View, ActionIcon::About, &[]),
        intent: |_| Some(Intent::OpenAbout),
        ..PLAIN
    },
    ActionSpec {
        id: "app.quit",
        label: || trs!("Quit"),
        bindings: &[bound("app.quit", App, &["<Primary>q"])],
        palette: palette(Category::View, ActionIcon::Quit, &["exit"]),
        intent: |_| Some(Intent::Quit),
        ..PLAIN
    },
    // F10, as GTK's primary menu button has it.
    ActionSpec {
        id: "app.main-menu",
        label: || trs!("Main Menu"),
        bindings: &[fixed(App, &["F10"])],
        intent: |context| (!context.is_main_menu_open).then_some(Intent::OpenMainMenu),
        ..PLAIN
    },
    // The theme row of the main menu (GNOME's `theme_switcher.rs`): the
    // `color-scheme` setting, as the Appearance tab's row.
    ActionSpec {
        id: "app.theme-system",
        label: || trs!("System"),
        checked: Some(|context| context.scheme() == ColorScheme::System),
        intent: |_| set_color_scheme(ColorScheme::System),
        ..PLAIN
    },
    ActionSpec {
        id: "app.theme-light",
        label: || trs!("Light"),
        checked: Some(|context| context.scheme() == ColorScheme::Light),
        intent: |_| set_color_scheme(ColorScheme::Light),
        ..PLAIN
    },
    ActionSpec {
        id: "app.theme-dark",
        label: || trs!("Dark"),
        checked: Some(|context| context.scheme() == ColorScheme::Dark),
        intent: |_| set_color_scheme(ColorScheme::Dark),
        ..PLAIN
    },
    // GNOME's View Options menu (`message_list/pane.rs:651-675`): where the
    // reader sits.
    ActionSpec {
        id: "app.reading-pane-right",
        label: || trs!("Reading Pane on the Right"),
        checked: Some(|context| context.pane() == ReadingPane::Right),
        intent: |_| set_reading_pane(ReadingPane::Right),
        ..PLAIN
    },
    ActionSpec {
        id: "app.reading-pane-bottom",
        label: || trs!("Reading Pane Below"),
        checked: Some(|context| context.pane() == ReadingPane::Bottom),
        intent: |_| set_reading_pane(ReadingPane::Bottom),
        ..PLAIN
    },
    // The list's own keys.
    ActionSpec {
        id: "win.mail-next-message",
        label: || trs!("Next Message"),
        bindings: &[fixed(List, &["Down"])],
        enabled_when: has_rows,
        intent: |context| select(context.next, SelectMode::Replace),
        ..PLAIN
    },
    ActionSpec {
        id: "win.mail-previous-message",
        label: || trs!("Previous Message"),
        bindings: &[fixed(List, &["Up"])],
        enabled_when: has_rows,
        intent: |context| select(context.previous, SelectMode::Replace),
        ..PLAIN
    },
    ActionSpec {
        id: "win.mail-extend-next",
        label: || trs!("Extend Selection Down"),
        bindings: &[fixed(List, &["<Shift>Down"])],
        enabled_when: has_rows,
        intent: |context| select(context.next, SelectMode::Range),
        ..PLAIN
    },
    ActionSpec {
        id: "win.mail-extend-previous",
        label: || trs!("Extend Selection Up"),
        bindings: &[fixed(List, &["<Shift>Up"])],
        enabled_when: has_rows,
        intent: |context| select(context.previous, SelectMode::Range),
        ..PLAIN
    },
    // GNOME binds this in `app.rs`, outside its command catalog.
    ActionSpec {
        id: "focus-search",
        label: || trs!("Search"),
        bindings: &[fixed(Window, &["<Primary>f"])],
        intent: |_| Some(Intent::FocusSearch { view: None }),
        ..PLAIN
    },
    // Escape leaves a multi-selection: back to the row the keyboard is on, or
    // to nothing when that row is not part of it.
    ActionSpec {
        id: "win.mail-collapse-selection",
        label: || trs!("Clear Selection"),
        bindings: &[fixed(Window, &["Escape"])],
        // As in GNOME, Escape leaves a search before it touches the selection.
        enabled_when: |context| context.search_scope.is_some() || context.selected > 1,
        intent: |context| {
            if let Some(scope) = context.search_scope {
                return Some(Intent::Search {
                    query: String::new(),
                    scope,
                    filter: None,
                });
            }
            Some(Intent::Select {
                ids: context.focus.into_iter().collect(),
                mode: SelectMode::Replace,
            })
        },
        ..PLAIN
    },
    // GNOME has no command or key for this: its Undo is the toast's button.
    ActionSpec {
        id: "win.mail-undo",
        label: || trs!("Undo"),
        enabled_when: |context| context.can_undo,
        intent: |_| Some(Intent::Undo),
        ..PLAIN
    },
    // The folder pane's menu. Labels are GNOME's menu labels; the menu itself
    // names the folder (`folder_menu`).
    ActionSpec {
        id: FOLDER_NEW,
        label: || trs!("_New Folder…"),
        enabled_when: |context| context.folder.as_ref().is_some_and(|f| f.account.is_some()),
        intent: new_folder_here,
        ..PLAIN
    },
    ActionSpec {
        id: FOLDER_RENAME,
        label: || trs!("_Rename…"),
        enabled_when: is_mutable_folder,
        intent: |context| on_folder(context, |folder| Intent::RenameFolder { folder }),
        ..PLAIN
    },
    ActionSpec {
        id: FOLDER_DELETE,
        label: || trs!("_Delete…"),
        enabled_when: is_mutable_folder,
        intent: |context| on_folder(context, |folder| Intent::DeleteFolder { folder }),
        ..PLAIN
    },
    ActionSpec {
        id: FOLDER_SYNC,
        label: || trs!("_Sync This Folder"),
        enabled_when: is_list_row,
        intent: |context| on_view(context, |view| Intent::SyncView { view }),
        ..PLAIN
    },
    ActionSpec {
        id: FOLDER_MARK_READ,
        label: || trs!("Mark All as _Read"),
        enabled_when: |context| context.folder.as_ref().is_some_and(|f| f.has_unread),
        intent: |context| on_view(context, |view| Intent::MarkViewRead { view }),
        ..PLAIN
    },
    ActionSpec {
        id: FOLDER_SEARCH,
        label: || trs!("_Search This Folder"),
        enabled_when: is_list_row,
        intent: |context| on_view(context, |view| Intent::FocusSearch { view: Some(view) }),
        ..PLAIN
    },
    ActionSpec {
        id: FOLDER_TOGGLE_EXPAND,
        label: || trs!("_Expand"),
        enabled_when: |context| context.folder.as_ref().is_some_and(|f| f.can_expand),
        intent: |context| {
            let facts = context.folder.as_ref()?;
            Some(Intent::ToggleFolder {
                account: facts.account?,
                path: facts.folder.as_ref()?.1.clone(),
            })
        },
        ..PLAIN
    },
    ActionSpec {
        id: FOLDER_EMPTY,
        label: || trs!("Empty Folder"),
        enabled_when: can_remove_mail,
        intent: |context| on_folder(context, |folder| Intent::EmptyFolder { folder }),
        ..PLAIN
    },
    ActionSpec {
        id: FOLDER_DELETE_BEFORE,
        label: || trs!("_Delete All From Date…"),
        enabled_when: can_start_date_delete,
        intent: |context| on_folder(context, |folder| Intent::DeleteFolderBefore { folder }),
        ..PLAIN
    },
    ActionSpec {
        id: FOLDER_ACCOUNT_SETTINGS,
        label: || trs!("Account _Settings…"),
        enabled_when: |context| context.folder.as_ref().is_some_and(|f| f.account.is_some()),
        intent: |context| {
            let account = context.folder.as_ref()?.account?;
            Some(Intent::OpenAccountSettings { account })
        },
        ..PLAIN
    },
    ActionSpec {
        id: FOLDER_TOGGLE_ACCOUNT_HIDDEN,
        label: || trs!("_Hide Account"),
        enabled_when: |context| account_heading(context).is_some(),
        // The heading's menu says "Unhide Account" for a hidden account.
        intent: |context| {
            let (account, kind) = account_heading(context)?;
            Some(Intent::SetAccountHidden {
                account,
                hidden: kind == FolderMenuKind::AccountHeader,
            })
        },
        ..PLAIN
    },
    column_action!("unread"),
    column_action!("from"),
    column_action!("folder"),
    column_action!("account"),
    column_action!("account-chip"),
    column_action!("subject"),
    column_action!("attachments"),
    column_action!("star"),
    column_action!("size"),
    column_action!("date"),
];
