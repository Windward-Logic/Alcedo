//! Screen-shaped data the web front end draws. Built from engine types by
//! [`crate::state::AppState`]; never carries secrets or raw bytes.

use alcedo_core::{
    AccountId, ComposeFormat, ExtensionListId, FolderId, GroupId, MessageId, SnippetId, SpecialUse,
};
use serde::{Deserialize, Serialize};

use super::attachments::{AttachmentDto, SaveAllDto};
use super::message_extras::ReaderExtrasDto;
use super::pgp::ComposerPgpDto;
use super::preferences::AccountChipDto;
use super::settings::SortColumn;
use crate::date_label::DateLabelKind;

/// Which message collection is on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ViewKey {
    /// The unified inbox: every account's inbox.
    Everything,
    Folder {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        id: FolderId,
    },
    /// The results of the search in [`ListMeta::search`]. Entered only by
    /// searching; what is searched for is not part of the key, so typing does
    /// not make a new view of every letter.
    Search,
    /// A list an extension fills ([`ExtensionRowDto`]).
    Extension {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        id: ExtensionListId,
    },
}

/// A sidebar row of an extension's list, in the order the sidebar shows
/// them: rows without a section after the unified inbox, then each section.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ExtensionRowDto {
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub id: ExtensionListId,
    /// The extension the list belongs to.
    pub extension: String,
    pub title: String,
    pub icon: String,
    pub tooltip: String,
    pub unread: u32,
    /// The sidebar group it sits in at the bottom; `None` after the unified
    /// inbox.
    pub section: Option<ExtensionSectionDto>,
    /// It can be dragged onto another row of the same extension, which sends
    /// `ExtensionViewsReordered`.
    pub reorderable: bool,
}

/// A sidebar group of extension rows. An empty `title` is a plain group
/// after a separator, with no header.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ExtensionSectionDto {
    pub title: String,
    pub collapsed: bool,
}

/// Why the app refused a request from an extension's page, as that page is
/// told ([`super::PatchKind::ExtensionRefused`]). A fixed set: the reply
/// never quotes the request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ExtensionRefusalReason {
    /// Larger than the app takes from a page
    /// ([`crate::extension_rules::EXTENSION_PAYLOAD_MAX`]).
    TooLarge,
    /// The extension's own rules turned it down: they could not read it as a
    /// request they take (`ExtensionRefusal`).
    Unreadable,
}

/// What the list shows of the extension view on screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ExtensionListDto {
    pub title: String,
    /// Still filling: an empty list shows a spinner instead of `empty_title`.
    pub loading: bool,
    pub empty_title: String,
    pub empty_description: Option<String>,
    /// The toggle in the list header; it sends `ExtensionHeaderToggle`.
    pub header_toggle: Option<HeaderToggleDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct HeaderToggleDto {
    pub active: bool,
    pub busy: bool,
    pub tooltip: String,
}

/// Where a search looks. A `folder:` or `in:` operator in the query overrides
/// either.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SearchScope {
    /// The view the search was started from.
    #[default]
    Current,
    /// All mail but Trash and Junk.
    All,
}

/// A button of the filter bar. Each one writes an operator into the query.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SearchFilter {
    Unread,
    Starred,
    Attachment,
}

/// A filter button pressed or released.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FilterChange {
    pub filter: SearchFilter,
    pub on: bool,
}

/// The search on screen: the field and the filter bar under it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SearchDto {
    /// What is searched for.
    pub query: String,
    /// Grows when Rust rewrote the query (a filter button), so the field takes
    /// it; otherwise the field keeps what is being typed.
    pub text_revision: u32,
    pub scope: SearchScope,
    /// The name of the view the search was started from.
    pub here_label: String,
    /// The query names a folder, so neither scope applies.
    pub folder_in_query: bool,
    /// Which filter buttons are down, read from the query.
    pub unread: bool,
    pub starred: bool,
    pub attachment: bool,
    /// The extensions' save menu, each run by `RunAction`; empty when none
    /// offers to save this search.
    pub save_items: Vec<MenuItemDto>,
}

/// One thing the search field offers to put in place of the word at the cursor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SearchSuggestionDto {
    /// The label, cut where it matches what was typed.
    pub label: Vec<LabelPartDto>,
    pub subtitle: Option<String>,
    pub kind: SuggestionKind,
    /// The whole field once this is picked.
    pub query: String,
    /// Where the cursor goes then, in UTF-16 units as the DOM counts them.
    pub cursor: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct LabelPartDto {
    pub text: String,
    pub matched: bool,
}

/// What a suggestion is about, for its icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SuggestionKind {
    Operator,
    Person,
    Folder { folder: FolderKind },
    Size,
    Date,
}

/// A date and the shape its label takes. The front end writes the text in the
/// user's language; Rust only picks the shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DateDto {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub utc_ms: i64,
    pub kind: DateKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum DateKind {
    TimeToday,
    Weekday,
    Date,
    FullDate,
}

impl From<DateLabelKind> for DateKind {
    fn from(kind: DateLabelKind) -> Self {
        match kind {
            DateLabelKind::TimeToday => Self::TimeToday,
            DateLabelKind::WeekdayThisWeek => Self::Weekday,
            DateLabelKind::DateThisYear => Self::Date,
            DateLabelKind::FullDate => Self::FullDate,
        }
    }
}

/// An account as the folder pane shows it. Login details stay in Rust.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AccountDto {
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub id: AccountId,
    pub label: String,
    pub email: String,
    /// CSS colour of the account chip.
    pub accent: String,
    pub avatar_text: String,
    /// Where the account's photo is served, when it has one; the chip shows
    /// it in place of the letters. A new photo gets a new address.
    pub photo_url: Option<String>,
}

/// One account's folders in tree order, ready to draw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FolderTreeDto {
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub account: AccountId,
    /// The whole account is folded away in the folder pane.
    pub collapsed: bool,
    /// The system folders (and any tree holding one), in tree order.
    pub nodes: Vec<FolderNodeDto>,
    /// The "Folders" group; `None` when the account has no folder of its own.
    pub personal: Option<super::PersonalFoldersDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FolderNodeDto {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub id: FolderId,
    /// Server path; identifies the folder for collapse state.
    pub path: String,
    pub name: String,
    pub kind: FolderKind,
    pub depth: u32,
    pub unread: u32,
    /// Unread inside collapsed subfolders.
    pub hidden_unread: u32,
    pub has_children: bool,
    pub expanded: bool,
    pub selectable: bool,
}

/// Folder role, for its icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum FolderKind {
    Inbox,
    Drafts,
    Sent,
    Archive,
    Junk,
    Trash,
    All,
    Other,
}

impl From<&SpecialUse> for FolderKind {
    fn from(special: &SpecialUse) -> Self {
        match special {
            SpecialUse::Inbox => Self::Inbox,
            SpecialUse::Drafts => Self::Drafts,
            SpecialUse::Sent => Self::Sent,
            SpecialUse::Archive => Self::Archive,
            SpecialUse::Junk => Self::Junk,
            SpecialUse::Trash => Self::Trash,
            SpecialUse::All => Self::All,
            SpecialUse::Snoozed | SpecialUse::Outbox | SpecialUse::Other => Self::Other,
        }
    }
}

/// Unread counts the engine reports for one account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct UnreadDto {
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub account: AccountId,
    pub inbox: u32,
    pub total: u32,
}

/// The list on screen, without its rows (those come from `list_window`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ListMeta {
    pub view: ViewKey,
    /// Grows by one on every change to the rows.
    pub version: u32,
    pub total: u32,
    /// Replies are grouped into conversations.
    pub conversations: bool,
    pub selection: SelectionDto,
    pub sort: SortDto,
    /// The columns of this view, left to right.
    pub columns: Vec<ColumnDto>,
    /// What is searched for, while `view` is the search.
    pub search: Option<SearchDto>,
    /// What the buttons at the top can do now.
    pub header: HeaderDto,
    /// The extension view's title, empty text and header toggle, while
    /// `view` is one. Boxed: most lists are not.
    pub extension: Option<Box<ExtensionListDto>>,
}

/// The column the rows are sorted by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SortDto {
    /// A column id; `deleted` is how Trash opens.
    pub column: String,
    pub ascending: bool,
}

/// One column on screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ColumnDto {
    pub id: String,
    /// Header text, and the name of an icon column.
    pub label: String,
    /// Pixels: the saved width, else the column's own.
    pub width: i32,
    pub min_width: i32,
    pub resizable: bool,
    /// What a click on the header sorts by; `None` for a column that does
    /// not sort.
    pub sort: Option<SortColumn>,
    /// Takes the width the others leave.
    pub expand: bool,
}

/// The selection, in brief. Which rows are selected comes with the rows
/// ([`RowDto::selected`]), so no list of ids crosses to the front end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SelectionDto {
    pub count: u32,
    /// The row the keyboard is on.
    pub focus: Option<FocusDto>,
    /// What the reader says instead of a message when several are selected.
    pub placeholder: Option<String>,
    /// The bar over the list while several rows are selected.
    pub bar: Option<Box<SelectionBarDto>>,
}

/// The bar over the list while several messages are selected: how many, and
/// the buttons that act on all of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SelectionBarDto {
    /// "5,000 selected".
    pub label: String,
    pub read: SelectionToggleDto,
    pub star: SelectionToggleDto,
    pub archive: HeaderButtonDto,
    pub delete: HeaderButtonDto,
    pub select_all: HeaderButtonDto,
}

/// A button that is pressed when every selected message has what it sets
/// (read, starred), and half pressed when only some have.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SelectionToggleDto {
    /// The action a press runs.
    pub button: HeaderButtonDto,
    pub state: ToggleState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ToggleState {
    Off,
    On,
    Mixed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FocusDto {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub id: MessageId,
    /// Zero-based row position.
    pub index: u32,
}

/// A slice of the list, for the rows on screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ListWindow {
    pub view: ViewKey,
    pub version: u32,
    pub total: u32,
    pub start: u32,
    pub rows: Vec<RowDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RowDto {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub id: MessageId,
    pub sender: String,
    pub subject: String,
    pub preview: String,
    pub date: DateDto,
    pub size_label: String,
    pub seen: bool,
    pub flagged: bool,
    pub has_attachments: bool,
    pub selected: bool,
    /// For the Folder column.
    pub folder_label: String,
    pub folder_kind: FolderKind,
    /// For the Account column, and the chip's tooltip.
    pub account_label: String,
    /// For the Account chip column.
    pub account_chip: AccountChipDto,
    /// When it went to Trash, where that is known.
    pub deleted: Option<DateDto>,
    /// Messages in the conversation this row stands for; 1 for a single
    /// message or a reply.
    pub thread_count: u32,
    /// 1 for a reply shown under its conversation's first row.
    pub indent: u8,
    /// Set on a conversation's first row, which can be opened and closed.
    pub expanded: Option<bool>,
    /// Unread messages the row stands for.
    pub unread_count: u32,
    /// "3 unread", on a conversation with more than one.
    pub unread_label: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AddressDto {
    /// Name if the address has one, else the email.
    pub display: String,
    pub email: String,
}

/// The open message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ReaderDto {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub id: MessageId,
    pub subject: String,
    pub from: Vec<AddressDto>,
    pub to: Vec<AddressDto>,
    pub cc: Vec<AddressDto>,
    pub date: DateDto,
    pub seen: bool,
    pub flagged: bool,
    /// Address of the prepared body on the `alcedo-mail` origin; `None` while
    /// the body is still loading.
    pub doc_url: Option<String>,
    pub has_blocked_remote_images: bool,
    pub attachments: Vec<AttachmentDto>,
    pub attachments_pending: bool,
    /// The "Save all" button.
    pub save_all: SaveAllDto,
    /// The OpenPGP banner, invite, code box, reactions, Unsubscribe button and
    /// options menu of this message. Boxed: it is large and mostly empty.
    pub extras: Box<ReaderExtrasDto>,
}

/// Status bar. Text is already written in the user's language, except the
/// last-sync time, which the front end words relative to now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct StatusDto {
    pub folder_text: String,
    pub stats_text: String,
    pub selection_text: Option<String>,
    pub sync_text: String,
    pub sync_busy: bool,
    /// "Last sync 3m ago", as of the last change to the screen; the front end
    /// asks for it again every half minute (`Intent::RefreshClock`).
    pub last_sync_text: String,
    /// The sync button's tooltip: the account and its state, then the name of
    /// the log it opens.
    pub sync_tip: String,
    /// The network icon; `None` until the system's state is known.
    pub network: Option<NetworkDto>,
}

/// The status bar's network icon and its tooltip (GNOME `format_network`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct NetworkDto {
    pub state: NetworkStateDto,
    /// The tooltip, in the user's language.
    pub caption: String,
}

/// GNOME's five network icons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum NetworkStateDto {
    Online,
    /// Connected, but the internet is not fully reachable.
    Limited,
    /// A sign-in page (captive portal) stands in the way.
    Portal,
    /// Only the local network.
    Local,
    Offline,
}

/// An account that needs signing in again: the folder pane marks it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AuthNoticeDto {
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub account: AccountId,
    pub account_label: String,
    pub message: String,
}

/// The sign-in banner above the mail (GNOME's offline banner): one for every
/// account that must sign in again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AuthBannerDto {
    pub title: String,
    /// `None` when nothing the person can press would help (the keyring
    /// must be unlocked).
    pub button: Option<AuthBannerButtonDto>,
}

/// The banner's one button; it sends `Intent::ReconnectAccount`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AuthBannerButtonDto {
    pub label: String,
    /// A browser sign-in runs: the label says so and a press does nothing.
    pub is_waiting: bool,
}

/// One set of keys of an action, for the key handler. An action with different
/// keys in different places has one entry for each.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ActionDto {
    /// Sent back in `Intent::RunAction`.
    pub id: String,
    pub scope: ActionScope,
    pub keys: Vec<KeyDto>,
}

/// Where an action's keys work (GNOME's `ShortcutScope`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ActionScope {
    /// Only while the message list has the keyboard.
    List,
    /// Anywhere in the window, but not while typing in a field.
    Window,
    /// As [`ActionScope::Window`], and also in the search field.
    Palette,
    /// Anywhere, also while typing or with a menu open.
    App,
}

/// A key press that runs an action.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct KeyDto {
    /// `KeyboardEvent.key`; a letter's case does not matter.
    pub key: String,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// A short message over the bottom of the window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ToastDto {
    pub id: u32,
    pub text: String,
    /// Whether it carries an Undo button, labelled `undo_label`.
    pub undo: bool,
    pub undo_label: String,
    /// The words on a second button, besides Undo ("Open inbox"); `None` for
    /// no button. A press sends `ToastAction`: Rust knows what it does.
    pub action_label: Option<String>,
    /// Send `DismissToast` after this long; `None` stays until replaced.
    pub timeout_ms: Option<u32>,
    /// The composer window it shows in, being about that message; `None`
    /// for the main window.
    pub window: Option<u32>,
    /// The message window it shows in, being about that message; `None`
    /// unless it is. A toast has at most one of `window` and `message_window`.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub message_window: Option<MessageId>,
}

/// A question to answer before something that cannot be undone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ConfirmDto {
    pub id: u32,
    pub title: String,
    pub body: String,
    pub accept_label: String,
    pub cancel_label: String,
    /// A third answer, between the two, when there is one (the saved drafts
    /// of the last session: Restore, Discard, or decide later). Empty
    /// `cancel_label` then means there is no Cancel button; Escape still
    /// answers "no".
    pub other_label: Option<String>,
    /// A date to choose before accepting.
    pub date: Option<DateFieldDto>,
    /// Text to show whole below the body: the address a link opens.
    pub detail: Option<String>,
    /// Whether accepting removes something.
    pub is_destructive: bool,
}

/// Where the keyboard goes when a composer asks for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum ComposerFocus {
    /// The To field: a new message, a forward.
    To,
    /// The start of the body: a reply, which already has its recipient.
    Body,
}

/// Whom a reply goes to (`alcedo_core::ReplyMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum ReplyMode {
    /// The sender only.
    Sender,
    /// The sender and everyone else on the mail.
    All,
    /// The mailing list it came through.
    List,
}

impl From<ReplyMode> for alcedo_core::ReplyMode {
    fn from(mode: ReplyMode) -> Self {
        match mode {
            ReplyMode::Sender => Self::Sender,
            ReplyMode::All => Self::All,
            ReplyMode::List => Self::List,
        }
    }
}

/// The body's format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum BodyFormat {
    Plain,
    Html,
    Markdown,
}

impl From<BodyFormat> for ComposeFormat {
    fn from(format: BodyFormat) -> Self {
        match format {
            BodyFormat::Plain => Self::Plain,
            BodyFormat::Html => Self::Html,
            BodyFormat::Markdown => Self::Markdown,
        }
    }
}

impl From<ComposeFormat> for BodyFormat {
    fn from(format: ComposeFormat) -> Self {
        match format {
            ComposeFormat::Plain => Self::Plain,
            ComposeFormat::Html => Self::Html,
            ComposeFormat::Markdown => Self::Markdown,
        }
    }
}

/// An account in the composer's Account list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ComposerAccountDto {
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub id: AccountId,
    pub label: String,
}

/// Which recipient field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RecipientField {
    To,
    Cc,
    Bcc,
}

/// One chip of a recipient field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RecipientDto {
    /// Names the chip in `RecipientRemove` and `RecipientEdit`; also what goes
    /// back into the text box when the chip is edited.
    pub text: String,
    /// What the chip shows: the name, else the address.
    pub label: String,
    /// The whole `Name <address>`, when the label is only the name.
    pub tooltip: Option<String>,
    /// False for text that is not an address; the chip is marked.
    pub is_valid: bool,
}

/// A recipient field: its chips, then what is typed after them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RecipientFieldDto {
    pub chips: Vec<RecipientDto>,
    /// Typed and not yet a chip. The page starts its text box with it, and
    /// takes it again when `pending_revision` grows.
    pub pending: String,
}

/// What picking a suggestion adds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RecipientSuggestionKind {
    /// `RecipientAdd` with this `text`.
    Person { text: String },
    /// `RecipientAddGroup` with this group.
    Group {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        group: GroupId,
    },
}

/// One line of the list a recipient field offers while it is typed in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RecipientSuggestionDto {
    /// The label, cut where it matches what was typed.
    pub label: Vec<LabelPartDto>,
    /// The size of a group.
    pub subtitle: Option<String>,
    pub kind: RecipientSuggestionKind,
}

/// A tab of the recipient picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RecipientPickerTab {
    All,
    Contacts,
    Sent,
}

/// One row of the recipient picker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RecipientPickerItemDto {
    pub title: String,
    /// The address, or the size of a group.
    pub subtitle: String,
    /// What ticking the row adds: the same intents a suggestion uses.
    pub kind: RecipientSuggestionKind,
}

/// A window onto the picker's list, so the whole address book never reaches
/// the page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RecipientPickerPageDto {
    pub items: Vec<RecipientPickerItemDto>,
    /// How many rows the list has in all.
    pub total: u32,
}

/// The message being written. The subject and From are what the page starts
/// them with; what is typed afterwards goes from the page to Rust only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ComposerDto {
    pub id: u32,
    /// Whether it stands in the reader's place.
    pub is_shown: bool,
    /// Grows each time the composer asks for the keyboard; `focus` says where.
    pub focus_request: u32,
    pub focus: ComposerFocus,
    /// Grows each time Rust itself rewrites `from`: the page takes the new
    /// value then.
    pub revision: u32,
    /// Grows each time Rust itself rewrites what is typed in a recipient field
    /// (a chip taken back for editing): the page takes the new text then.
    pub pending_revision: u32,
    pub accounts: Vec<ComposerAccountDto>,
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub account: AccountId,
    pub from: String,
    /// The account's own address, then its identities.
    pub from_choices: Vec<String>,
    pub to: RecipientFieldDto,
    pub cc: RecipientFieldDto,
    pub bcc: RecipientFieldDto,
    pub subject: String,
    pub body: String,
    pub format: BodyFormat,
    /// Grows each time Rust itself rewrites `body` (another format, the HTML
    /// source made safe): the page loads the new body into its editor then.
    pub body_revision: u32,
    /// The HTML editor's page on the mail origin.
    pub editor_url: String,
    /// The Markdown preview's document, while it is shown.
    pub preview_url: Option<String>,
    /// Whether the body can be previewed as Markdown: it is Markdown, or plain
    /// text that looks like it (GNOME's "preview only").
    pub can_preview: bool,
    /// The files attached, by name and size; their bytes stay in Rust.
    pub attachments: Vec<AttachmentChipDto>,
    /// Files are being read: a send must wait for them.
    pub is_reading_files: bool,
    /// Where the message is saved, as the title's subtitle: on this computer,
    /// in the Drafts folder, or the Drafts folder refused it. Empty hides it.
    pub status: String,
    /// Grows each time Rust has pictures for the body to show at its caret.
    pub inline_request: u32,
    /// The pictures of the latest request. Their bytes are served at
    /// `/cid/<sha256>`; the page writes the `<img>` (or the Markdown link).
    pub inline_images: Vec<InlineImageDto>,
    /// The most bytes of a picture pasted from the clipboard; a bigger one is
    /// reported, not sent.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub max_pasted_image_bytes: u64,
    /// The "Include signature" switch.
    pub include_signature: bool,
    /// The snippets, in the order the menu lists them.
    pub snippets: Vec<SnippetDto>,
    /// The menu has enough snippets to be worth a search box.
    pub offers_snippet_search: bool,
    /// Grows each time Rust has a snippet's text for the body to put in at
    /// its caret.
    pub snippet_request: u32,
    /// The text of the latest request, in the message's format (HTML is made
    /// safe).
    pub snippet_text: String,
    /// The notice under the header while read receipts or the tracking pixel
    /// are on (GNOME's banner), already in the user's language.
    pub disclosure: Option<String>,
    /// Grows each time the person closes the composer's own window: the page
    /// then does what its Discard button does.
    pub close_request: u32,
    /// The question over the composer's own window; the main window's
    /// questions are in [`Snapshot::confirm`](super::Snapshot). Boxed, so the
    /// snapshot stays within its size guard.
    pub confirm: Option<Box<ConfirmDto>>,
    /// The Sign and Encrypt switches; `None` unless the From account has its
    /// own OpenPGP key.
    pub pgp: Option<Box<ComposerPgpDto>>,
    /// Other ways to send, from extensions, for a menu beside Send; empty
    /// leaves the button as it is. An item is chosen with `RunSendAction`.
    pub send_menu: Vec<MenuItemDto>,
    /// Buttons from extensions for the toolbar; empty adds none. A button is
    /// pressed with `RunComposerTool`.
    pub tools: Vec<ComposerToolDto>,
}

/// A button an extension adds to the composer's toolbar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ComposerToolDto {
    /// `ext:<extension>:<tool>`, as `RunComposerTool` names it.
    pub tool: String,
    /// The button's tooltip and accessible name.
    pub label: String,
    pub icon: ComposerToolIcon,
    /// The keys that run it while this composer has the keyboard; there they
    /// come before a window shortcut on the same keys. `None` when it has none,
    /// or when its keys were taken (see `ExtensionRules::composer_tools`).
    pub shortcut: Option<KeyDto>,
}

/// The glyphs an extension's composer button may show, from the app's own
/// set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ComposerToolIcon {
    /// A page with a pen: change the text.
    Replace,
    /// An eye: look at the text.
    Preview,
}

/// A snippet in the compose toolbar's menu.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SnippetDto {
    /// Names the snippet in `InsertSnippet`.
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub id: SnippetId,
    pub name: String,
}

/// A file attached to the message being written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AttachmentChipDto {
    /// Names the file in `RemoveAttachment`.
    pub id: u32,
    pub name: String,
    pub size_label: String,
    /// Some mail programs block or warn about this kind of file.
    pub is_risky: bool,
}

/// A picture for the body to show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct InlineImageDto {
    /// The `data-cid` the body names it by (without `cid:`).
    pub content_id: String,
    pub name: String,
    /// Where `/cid/<sha256>` serves it from.
    pub sha256: String,
}

/// One change to the composer's header.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "field", rename_all = "snake_case")]
pub enum ComposerChange {
    /// What is typed in To after its chips.
    To {
        value: String,
    },
    /// What is typed in Cc after its chips.
    Cc {
        value: String,
    },
    /// What is typed in Bcc after its chips.
    Bcc {
        value: String,
    },
    Subject {
        value: String,
    },
    From {
        value: String,
    },
    /// Send from another account: From and the format follow it.
    Account {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        account: AccountId,
    },
    /// The Sign switch. Rust checks it again at send.
    Sign {
        on: bool,
    },
    /// The Encrypt switch; refused while a recipient has no key.
    Encrypt {
        on: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DateFieldDto {
    pub label: String,
    /// `YYYY-MM-DD`, as a date input holds it.
    pub value: String,
    /// A time to choose too: the question is then for a date and time, and is
    /// answered with `AnswerDateTime`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub time: Option<Box<TimeFieldDto>>,
}

/// The time field of a question for a date and time, and the buttons that
/// answer it with one press.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct TimeFieldDto {
    pub label: String,
    /// `HH:MM`, as a time input holds it.
    pub value: String,
    /// The buttons' words; a press sends the button's place in this list.
    pub presets: Vec<String>,
    /// Buttons that only fill the time field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<Vec<TimeChipDto>>"))]
    pub chips: Vec<TimeChipDto>,
    /// The line about what the two fields hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub summary: Option<DateTimeSummaryDto>,
}

/// A time of day as one button.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct TimeChipDto {
    pub label: String,
    /// `HH:MM`, as a time input holds it.
    pub value: String,
}

/// The line under a question's date and time fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DateTimeSummaryDto {
    pub text: String,
    /// The confirm button is disabled.
    pub is_refused: bool,
}

/// What answers a question for a date and time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DateTimeChoice {
    Preset {
        index: u32,
    },
    /// The values of the two fields.
    Custom {
        date: String,
        time: String,
    },
}

/// What a right-click in the folder pane was on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MenuTarget {
    /// "Everything" or a folder row.
    View { view: ViewKey },
    /// An account's heading.
    Account {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        account: AccountId,
    },
    /// Empty space in the pane.
    Pane,
}

/// The New Folder or Edit Folder dialog.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FolderEditorDto {
    pub id: u32,
    pub title: String,
    pub accept_label: String,
    pub cancel_label: String,
    pub name_label: String,
    /// What the name field holds when the dialog opens.
    pub name: String,
    pub location_label: String,
    /// The account root, then the account's folders.
    pub rows: Vec<EditorRowDto>,
    /// The place picked when the dialog opens; `None` is the account root.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub location: Option<FolderId>,
    /// Facts about the folder being edited; empty for a new one.
    pub details: Vec<DetailDto>,
    /// Why the last try was refused.
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct EditorRowDto {
    /// `None` for the account root.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub id: Option<FolderId>,
    pub label: String,
    pub depth: u32,
    pub kind: Option<FolderKind>,
    pub has_children: bool,
    pub expanded: bool,
    /// Server path, to open or close the row.
    pub path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DetailDto {
    pub label: String,
    pub value: String,
}

/// The "Move to Folder" or "Copy to Folder" dialog.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FolderPickerDto {
    pub id: u32,
    pub title: String,
    pub accept_label: String,
    pub cancel_label: String,
    pub filter_label: String,
    pub query: String,
    pub rows: Vec<PickerRowDto>,
    /// What to say when there are no rows.
    pub empty_title: String,
    pub empty_detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PickerRowDto {
    /// `None` for a heading.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub id: Option<FolderId>,
    pub label: String,
    pub depth: u32,
    pub kind: Option<FolderKind>,
    /// Whether it can be chosen.
    pub enabled: bool,
    pub has_children: bool,
    pub expanded: bool,
    /// Server path, for opening and closing the row.
    pub path: Option<String>,
}

/// A menu: sections of items.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MenuDto {
    pub anchor: MenuAnchor,
    pub sections: Vec<MenuSectionDto>,
    /// The name of the button that leaves a submenu.
    pub back_label: String,
}

impl MenuDto {
    /// Every item at the top level, section after section.
    pub fn items(&self) -> impl Iterator<Item = &MenuItemDto> {
        self.sections.iter().flat_map(|section| &section.items)
    }
}

/// Where a menu opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum MenuAnchor {
    /// Where the pointer was.
    Pointer,
    /// Under the main menu button.
    MainButton,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MenuSectionDto {
    pub title: Option<String>,
    pub style: MenuSectionStyle,
    pub items: Vec<MenuItemDto>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum MenuSectionStyle {
    /// One item per line.
    List,
    /// The items side by side, one of them on (the theme row).
    Segmented,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MenuItemDto {
    /// The action it runs. For an item with a submenu, a name only.
    pub action: String,
    pub label: String,
    pub enabled: bool,
    /// For an item that is switched on and off; `None` for the others.
    pub checked: Option<bool>,
    /// The keys that run it from anywhere, as text.
    pub shortcut: Option<String>,
    /// What the item opens instead of running an action.
    pub submenu: Option<Vec<MenuSectionDto>>,
}

/// The activity dialog: the log as the filter shows it, and the words around
/// it, all in the user's language.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ActivityDto {
    pub title: String,
    pub close_label: String,
    pub clear_label: String,
    pub clear_tip: String,
    pub copy_label: String,
    pub copy_tip: String,
    pub save_label: String,
    pub save_tip: String,
    pub filters_label: String,
    pub list_label: String,
    pub filters: Vec<ActivityFilterDto>,
    /// The entries the filter shows, newest first.
    pub entries: Vec<LogEntryDto>,
    /// Why there is nothing to list, when there is not; `None` with entries.
    pub placeholder: Option<ActivityPlaceholderDto>,
    /// Whether the log has any entry at all, for Clear, Copy and Save.
    pub has_entries: bool,
}

/// One check box of the activity dialog.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ActivityFilterDto {
    /// Sent back in `Intent::SetActivityFilter`.
    pub kind: u32,
    pub label: String,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ActivityPlaceholderDto {
    pub title: String,
    pub text: String,
}

/// One line of the log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct LogEntryDto {
    /// Stays with the entry while newer ones are added, for the list's keys.
    pub id: u32,
    /// With the account in front, unless the title names it.
    pub title: String,
    pub detail: String,
    /// Shown under the row when it is opened; empty for a plain row.
    pub debug: String,
    /// The time of day, in the user's time zone.
    pub time: String,
    pub outcome: LogOutcome,
    pub category: LogCategory,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum LogOutcome {
    Info,
    Success,
    Failure,
}

/// What the row's icon shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum LogCategory {
    Mail,
    Sync,
    Account,
    Contacts,
    Other,
}

/// The command palette: a filter field and the commands that match it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PaletteDto {
    pub id: u32,
    pub query: String,
    pub title: String,
    pub placeholder: String,
    pub filter_label: String,
    pub empty_title: String,
    pub rows: Vec<PaletteRowDto>,
    /// The action whose keys close the palette again.
    pub toggle_action: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PaletteRowDto {
    /// The action it runs.
    pub action: String,
    pub label: String,
    pub subtitle: String,
    pub icon: ActionIcon,
    /// The keys that run it, as the parts shown one by one.
    pub keys: Vec<String>,
    pub enabled: bool,
}

/// The picture beside a command; the front end draws each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum ActionIcon {
    About,
    Account,
    Archive,
    /// A space's glyph; no command of the app's own uses it.
    Calendar,
    Contacts,
    Copy,
    Delete,
    Drafts,
    Edit,
    Folder,
    Forward,
    Help,
    History,
    Inbox,
    Keyboard,
    Mail,
    MailRead,
    Menu,
    NewFolder,
    NewMessage,
    NotSpam,
    Person,
    Quit,
    Rail,
    Refresh,
    Reply,
    ReplyAll,
    Rules,
    Search,
    SelectAll,
    Sent,
    Settings,
    Spam,
    Star,
    Trash,
    Unstar,
    View,
}

/// The buttons at the top of the window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct HeaderDto {
    /// The main menu button: one, or none if its action were gone.
    pub main_menu: Vec<HeaderButtonDto>,
    /// Compose, Reply and Forward.
    pub mail: Vec<HeaderButtonDto>,
    /// The name of the bar those stand in.
    pub mail_label: String,
    /// Sync Folder, beside the search field.
    pub list: Vec<HeaderButtonDto>,
    /// The icons at the end of the bar; none if their actions were gone.
    /// Boxed, as the selection bar is.
    pub message: Option<Box<MessageActionsDto>>,
}

/// What can be done to the message in the reader with one press.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MessageActionsDto {
    pub archive: HeaderButtonDto,
    pub star: SelectionToggleDto,
    pub delete: HeaderButtonDto,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct HeaderButtonDto {
    /// The action it runs.
    pub action: String,
    pub label: String,
    /// The label and its keys.
    pub tooltip: String,
    pub icon: ActionIcon,
    pub enabled: bool,
    /// More ways to do it, in a menu the button's arrow opens: the arrow's
    /// name, or none when the button has no menu.
    pub menu_label: Option<String>,
}

/// A provider whose accounts sign in in the system browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SignInProvider {
    Google,
    Microsoft,
}

impl From<SignInProvider> for alcedo_core::OAuthProvider {
    fn from(provider: SignInProvider) -> Self {
        match provider {
            SignInProvider::Google => Self::Google,
            SignInProvider::Microsoft => Self::Microsoft,
        }
    }
}

/// Where a browser sign-in was started. Each place has a sign-in of its own,
/// so one waiting in the browser blocks none of the others (GNOME keeps one
/// flag per place: `mail/accounts.rs:101`, `add_account.rs:470`,
/// `account_settings.rs:1286`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SignInPlace {
    /// The sign-in banner's button.
    Banner,
    /// The add-account dialog (and `Intent::SignIn`).
    AddAccount,
    /// The account page's "Sign in again".
    AccountPage,
}

/// A browser sign-in on screen: a running one, or how the last one of its
/// place ended. Holds no token: those stay in Rust.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SignInDto {
    pub place: SignInPlace,
    /// The account being signed in again; `None` for a new account.
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub account: Option<AccountId>,
    pub state: SignInStateDto,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SignInStateDto {
    /// The provider's page is open in the browser (GNOME: "Waiting for
    /// browser…").
    WaitingForBrowser,
    /// Signed in; the engine adds or updates the account.
    SignedIn,
    /// No sign-in, and why, in the user's language where Alcedo wrote it.
    Failed { message: String },
}
