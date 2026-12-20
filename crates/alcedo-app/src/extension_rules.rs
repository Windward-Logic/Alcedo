//! The screen state's side of a desktop extension: pure, synchronous rules
//! (no I/O), owned by [`crate::state::AppState`]. A feature outside the
//! public crates implements [`ExtensionRules`]; its I/O lives in the desktop
//! app's `HostExtension` and its engine work in a `SyncExtension`.
//!
//! What a hook decides comes back as an [`ExtOutcome`]: payloads for the
//! extension's engine side, its page or its host side, a view to show, a
//! toast. Nothing reaches the page unless a hook puts it in
//! [`ExtOutcome::web`].

use alcedo_core::{
    AccountId, CalendarEventDraft, ComposeDraft, ComposeFormat, Contact, Envelope, ExtensionListId,
    ListUnsubscribe, MessageId, SpecialUse, ThreadId, UiCommand,
};
use chrono::{DateTime, NaiveDateTime, NaiveTime, Utc};

use crate::activity_log::ActivityOutcome;
use crate::contract::PreferencesTab;
pub use crate::contract::{ActionIcon, ComposerToolIcon};
use crate::extension_views::MailViewSpec;

/// The most an extension request from the page may weigh, serialised.
pub const EXTENSION_PAYLOAD_MAX: usize = 64 * 1024;

/// The longest sidebar section title taken from the page, in characters.
pub const SECTION_TITLE_MAX_CHARS: usize = 200;

/// The most one [`ExtDocument`] may weigh, in bytes of HTML.
pub const DOCUMENT_MAX_BYTES: usize = 256 * 1024;

/// How many documents the app keeps for one extension; the oldest is dropped
/// for a new one.
pub const DOCUMENTS_PER_EXTENSION_MAX: usize = 16;

/// Where a document is served on the mail origin: `/ext/<extension>/<id>?k=<key>`.
pub const DOCUMENT_PATH_PREFIX: &str = "/ext/";

/// The longest [`ExtDocument::id`], in bytes.
pub const DOCUMENT_ID_MAX_LEN: usize = 64;

/// The largest invitation file an extension is offered, in bytes of
/// iCalendar text. A larger one opens in the system's calendar app.
pub const INVITE_ICS_MAX_BYTES: usize = 1024 * 1024;

/// The longest [`ExtensionPageTarget::focus`], in bytes.
pub const PAGE_FOCUS_MAX_LEN: usize = 256;

/// The longest [`ExtActivity::title`], [`ExtActivity::account`] and
/// [`ExtActivity::repeat_key`], in bytes. A longer text is cut.
pub const ACTIVITY_TITLE_MAX_BYTES: usize = 256;

/// The longest [`ExtActivity::detail`] and [`ExtActivity::debug`], in bytes. A
/// longer text is cut.
pub const ACTIVITY_DETAIL_MAX_BYTES: usize = 2048;

/// How many [`ExtActivity`] rows one [`ExtOutcome`] may write; the rest are
/// dropped.
pub const ACTIVITY_ROWS_PER_OUTCOME_MAX: usize = 32;

/// The longest [`ExtToastButton::label`], in bytes. A longer one is cut.
pub const TOAST_BUTTON_LABEL_MAX_BYTES: usize = 32;

/// The longest [`ExtToastButton::text`], in bytes. A longer one is cut.
pub const TOAST_BUTTON_TEXT_MAX_BYTES: usize = 256;

/// `text` as it is when it fits in `max` bytes; else cut at a character
/// boundary and ended with "…", so the whole stays within `max`.
pub(crate) fn cut_to_bytes(text: &str, max: usize) -> String {
    const ELLIPSIS: &str = "…";
    if text.len() <= max {
        return text.to_string();
    }
    let room = max.saturating_sub(ELLIPSIS.len());
    let end = (0..=room)
        .rev()
        .find(|&at| text.is_char_boundary(at))
        .unwrap_or(0);
    format!("{}{ELLIPSIS}", &text[..end])
}

/// Whether `id` may name a document: 1 to [`DOCUMENT_ID_MAX_LEN`] characters
/// of `A-Z`, `a-z`, `0-9`, `_` and `-`. It becomes a path segment of the
/// document's address, so nothing else is let through.
pub fn is_document_id(id: &str) -> bool {
    (1..=DOCUMENT_ID_MAX_LEN).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// An HTML document an extension wants shown in a frame of its page (the
/// SDK's `ExtensionFrame`). The app serves it as it is, under a policy that
/// runs no script and loads nothing, to a sandboxed frame: it does not
/// sanitise the markup, so the extension must make untrusted text safe. The
/// app puts `<base target="_blank">` first, so a click on a link asks for a
/// new window, which the app's link rules (`Intent::OpenLink`) decide: only
/// web and mail links leave. It also puts each link's address in its `title`,
/// in place of any title there. The app does not check a link's wording against
/// its address for a document (that check reads the open mail's links, which a
/// document must never borrow): the extension must vet its links itself.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ExtDocument {
    /// Unique within the extension; see [`is_document_id`]. A new document
    /// with the same id takes the old one's place.
    pub id: String,
    /// The whole page, at most [`DOCUMENT_MAX_BYTES`].
    pub html: String,
}

impl std::fmt::Debug for ExtDocument {
    /// The id and the size only: a document may hold private text, such as
    /// the notes of an event.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExtDocument")
            .field("id", &self.id)
            .field("bytes", &self.html.len())
            .finish()
    }
}

/// An invitation the person asked to add to a calendar: the banner's "Add
/// to Calendar", or Accept or Tentative (as GNOME, which adds the meeting
/// before the reply goes).
#[derive(Clone, PartialEq)]
pub struct InviteFacts {
    /// The message that brought it.
    pub message: MessageId,
    /// Its events. For Accept and Tentative, with the person's answer in
    /// them.
    pub drafts: Vec<CalendarEventDraft>,
    /// The iCalendar text of those events, at most [`INVITE_ICS_MAX_BYTES`].
    pub ics: String,
    /// The invitation file the message carries, which
    /// [`ExtOutcome::open_invite_file`] may open later. `None` for Accept and
    /// Tentative, as GNOME offers no file then.
    pub file: Option<InviteFile>,
}

impl std::fmt::Debug for InviteFacts {
    /// Sizes only: an invitation holds private text.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InviteFacts")
            .field("message", &self.message)
            .field("events", &self.drafts.len())
            .field("ics_bytes", &self.ics.len())
            .field("has_file", &self.file.is_some())
            .finish()
    }
}

/// An invitation file a message carries.
#[derive(Clone, PartialEq, Eq)]
pub struct InviteFile {
    /// Its name, as the message gives it.
    pub name: String,
    /// The attachment's key.
    pub sha256: String,
}

impl std::fmt::Debug for InviteFile {
    /// The key only: a file name may say what the meeting is.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InviteFile")
            .field("sha256", &self.sha256)
            .finish_non_exhaustive()
    }
}

/// Open the invitation file `sha256` of `message` in the system's calendar
/// app, through the attachment Open path (its checks, a private copy). Only
/// the calendar file of a message a reader still shows opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InviteFileRef {
    pub message: MessageId,
    pub sha256: String,
}

/// Open Preferences at the extension's own page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionPageTarget {
    /// The id of one of its [`ExtensionPageSpec`]s.
    pub page: String,
    /// Handed to the page's component as it is (an account to show, say), at
    /// most [`PAGE_FOCUS_MAX_LEN`] bytes; a longer one is dropped.
    pub focus: Option<String>,
}

/// Why the person left an extension's view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewLeave {
    /// A search replaced the list.
    Search,
    /// Another list was opened.
    OtherList,
}

/// What is on screen when the search bar's save menu is drawn or used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchSaveContext {
    /// The extension view filled by a saved search that the query belongs
    /// to; `None` for a search of its own.
    pub view: Option<ExtensionListId>,
    /// The query on screen.
    pub query: String,
    /// `query` with the chosen scope written in, so a saved copy finds the
    /// same mail later.
    pub saved_query: String,
}

/// An item an extension adds to a menu: the row menu (a message action), the
/// reader's address popover (an address action), one of its sidebar rows'
/// menu (a view action) or the search bar's save menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtActionSpec {
    /// Unique within the extension; the menu item's action is
    /// `ext:<extension>:<id>`.
    pub id: String,
    pub label: String,
    /// Offered only while exactly one message is selected. Ignored outside
    /// the message row menu.
    pub needs_one_message: bool,
}

/// What the rules are told of one selected message, to say which actions
/// apply to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectedMessage {
    pub id: MessageId,
    /// Special use of the folder it is in; `None` for an ordinary folder.
    pub folder_role: Option<SpecialUse>,
    pub thread_id: ThreadId,
    /// Always false for now, as in GNOME: a listed message does not carry
    /// its Message-ID.
    pub has_message_id: bool,
}

/// A message the person sent, once the server has taken it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentFacts {
    pub account: AccountId,
    /// The Message-ID header as sent; empty when unknown.
    pub message_id_hdr: String,
    /// The thread of the message this one replies to or forwards; `None`
    /// for a new message, and for a reply opened again from a draft that was
    /// saved without a thread. Answers to a reply are filed under that
    /// thread, not under the new message's own Message-ID, so an extension
    /// that needs the thread of a `None` falls back to looking it up by
    /// `message_id_hdr`.
    pub thread_id: Option<ThreadId>,
}

/// A desktop notification an extension asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtNotification {
    pub title: String,
    pub body: String,
    /// The message a click opens; `None` only brings the window forward.
    pub open_message: Option<MessageId>,
    /// A newer notification of the same extension with the same tag takes
    /// this one's place.
    pub tag: String,
    /// Show it even while the person is at the main window: for news from
    /// outside the mail list, such as a meeting about to start.
    pub shown_while_attended: bool,
}

/// A toast with an Undo button.
#[derive(Clone, Debug, PartialEq)]
pub struct UndoToast {
    pub text: String,
    /// Handed to [`ExtensionRules::undo`] when Undo is pressed. It stays in
    /// Rust: the page never sees it.
    pub payload: serde_json::Value,
}

/// A toast with one button of the extension's own words.
#[derive(Clone, Debug, PartialEq)]
pub struct ExtToastButton {
    /// What the toast says, at most [`TOAST_BUTTON_TEXT_MAX_BYTES`].
    pub text: String,
    /// The words on the button, shown as plain text, at most
    /// [`TOAST_BUTTON_LABEL_MAX_BYTES`]. With none, the toast has no button.
    pub label: String,
    /// Handed to [`ExtensionRules::toast_button_pressed`] of the extension
    /// that showed the toast, and of no other, when the button is pressed. It
    /// stays in Rust: the page never sees it.
    pub payload: serde_json::Value,
}

/// Which filter of the Activity Log a row of an extension sits under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtActivityKind {
    /// "Sync".
    Sync,
    /// "Accounts".
    Account,
}

/// One row an extension writes to the Activity Log. The app cuts every text
/// to its limit and removes the user name and password of any address in it
/// before the row is written, so a row cannot leak what an address holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtActivity {
    pub kind: ExtActivityKind,
    pub outcome: ActivityOutcome,
    /// The account's name, shown before the title; empty for none. At most
    /// [`ACTIVITY_TITLE_MAX_BYTES`].
    pub account: String,
    /// At most [`ACTIVITY_TITLE_MAX_BYTES`].
    pub title: String,
    /// A line under the title, at most [`ACTIVITY_DETAIL_MAX_BYTES`].
    pub detail: String,
    /// Technical text a row opens to show; empty for none. At most
    /// [`ACTIVITY_DETAIL_MAX_BYTES`].
    pub debug: String,
    /// The log's "Up to date" rule as data: a row whose key equals that of
    /// the last row this extension wrote for the same account is not written
    /// again. "The same account" means the same `account` text, so two
    /// accounts with one name share a key. `None` always writes. At most
    /// [`ACTIVITY_TITLE_MAX_BYTES`].
    pub repeat_key: Option<String>,
}

/// A time offered as one button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DateTimePreset {
    pub label: String,
    pub at: DateTime<Utc>,
}

/// A time of day offered under the question's time field: a press fills the
/// field and answers nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DateTimeChip {
    pub label: String,
    pub time: NaiveTime,
}

/// What the rules say about the date and time in the question's fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DateTimeSummary {
    /// The time in words, or why it will not do.
    pub text: String,
    /// The confirm button is disabled while the fields hold this time.
    pub is_refused: bool,
}

/// A question for a date and time: the presets, or a date and time of the
/// person's own. It is shown in the window the hook was called from. The
/// rules decide whether an answer will do; to refuse one, they ask the same
/// question again with a `message`. Cancel, or the window closing, ends it
/// without telling them.
#[derive(Clone, Debug, PartialEq)]
pub struct DateTimeQuestion {
    pub heading: String,
    pub confirm_label: String,
    /// Why the last answer was refused.
    pub message: Option<String>,
    pub presets: Vec<DateTimePreset>,
    /// What the date and time fields start with, on the person's own clock.
    pub default: NaiveDateTime,
    /// Common times of day, offered as buttons under the time field.
    pub time_chips: Vec<DateTimeChip>,
    /// The summary of `default`; [`ExtensionRules::describe_date_time`] gives
    /// the ones for what the person changes it to.
    pub summary: Option<DateTimeSummary>,
    /// The composer the question is about: it is asked in that composer's
    /// window, when it has one, and dropped when the composer closes.
    pub composer: Option<u32>,
    /// Handed back with the answer. It stays in Rust: the page never sees it.
    pub token: serde_json::Value,
}

/// Send the message being written in the composer `composer` the
/// extension's way: the app runs the checks and questions of a Send, then
/// closes the composer and hands the finished message to
/// [`ExtensionRules::send_with_draft`] with `payload`. A message that cannot go
/// is handed back to [`ExtensionRules::send_cancelled`] instead.
#[derive(Clone, Debug, PartialEq)]
pub struct ComposerSend {
    pub composer: u32,
    /// Handed back with the message, or with the cancel. It stays in Rust:
    /// the page never sees it.
    pub payload: serde_json::Value,
}

/// A button an extension adds to every composer's toolbar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComposerToolSpec {
    /// Unique within the extension; the button runs `ext:<extension>:<id>`.
    pub id: String,
    /// The tooltip and accessible name, keys included if it has some.
    pub label: String,
    pub icon: ComposerToolIcon,
    /// A letter for Ctrl+Shift+letter, which runs the tool while that
    /// composer has the keyboard; there it comes before a window shortcut on
    /// the same keys. Ignored (and logged) when it is not an ASCII letter, or
    /// when an earlier tool, the composer itself or an app-wide shortcut has
    /// those keys.
    pub shortcut: Option<char>,
}

/// The message being written, as a composer tool is told of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComposerFacts {
    pub composer: u32,
    pub account: AccountId,
    pub format: ComposeFormat,
    /// The body as the app holds it now: HTML for an HTML message (pictures
    /// named `cid:`), else text. The page sent it just before.
    pub body: String,
}

/// Put `body` in place of the body of the composer `composer`, in the
/// message's own format. An HTML body is made safe first, as a body from the
/// HTML source view is; text is taken as it is. The composer's editor loads
/// it. A composer that is gone lets it go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComposerBodyChange {
    pub composer: u32,
    pub body: String,
}

/// What was chosen for a [`DateTimeQuestion`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateTimeAnswer {
    /// The time of the preset pressed, as it was offered.
    Preset(DateTime<Utc>),
    /// The date and time typed, on the person's own clock: the rules give it
    /// its time zone.
    Custom(NaiveDateTime),
}

/// A Preferences page an extension adds after the built-in tabs. The page
/// itself is the extension's web component registered under `id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionPageSpec {
    pub id: String,
    pub title: String,
    pub icon: String,
}

/// A whole-window area an extension adds beside Mail and Contacts: a rail
/// button, an entry in the command palette, and its web component in place
/// of the mail while it is shown. The area itself is the extension's web
/// component registered under `id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpaceSpec {
    /// Unique within the extension.
    pub id: String,
    /// The rail button's tooltip and accessible name, and the area's label.
    pub title: String,
    /// The rail button's and the palette entry's picture.
    pub icon: ActionIcon,
    /// The palette entry, in the extension's words ("Show …").
    pub palette_label: String,
}

/// A group an extension adds under the groups of a built-in Preferences tab.
/// The group itself is the extension's web component registered under `id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionGroupSpec {
    pub id: String,
    pub tab: PreferencesTab,
}

/// What a hook asks for. Each payload goes only to the same extension's
/// other side.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExtOutcome {
    /// The app's own engine commands, sent as the app sends its own and
    /// before `engine`. Only rules fill this: nothing from a page becomes a
    /// command unless a rule decides it.
    pub commands: Vec<UiCommand>,
    /// To its `SyncExtension`, as `UiCommand::Extension`.
    pub engine: Vec<serde_json::Value>,
    /// To its web module, as `PatchKind::Extension`.
    pub web: Vec<serde_json::Value>,
    /// To its `HostExtension`, as `Effect::Extension`.
    pub host: Vec<serde_json::Value>,
    /// Show this view of the extension's.
    pub show_view: Option<ExtensionListId>,
    pub toast: Option<String>,
    /// [`ExtensionRules::mail_views`] or [`ExtensionRules::preferences_pages`]
    /// changed: the sidebar rows and the open view are drawn again.
    pub views_changed: bool,
    /// Put the keyboard in the search field.
    pub focus_search: bool,
    /// Written to the activity log and, unless the main window is attended,
    /// shown as a desktop notification.
    pub notify: Option<ExtNotification>,
    /// A message to open in the composer. The app keeps a local copy at once,
    /// so the rules may give up theirs.
    pub open_draft: Option<ComposeDraft>,
    pub undo_toast: Option<UndoToast>,
    /// A toast with a button of the extension's own; its press comes back
    /// through [`ExtensionRules::toast_button_pressed`].
    pub toast_button: Option<ExtToastButton>,
    /// Rows for the Activity Log, as the app's own rows show. At most
    /// [`ACTIVITY_ROWS_PER_OUTCOME_MAX`] are written.
    pub activity: Vec<ExtActivity>,
    pub ask_date_time: Option<DateTimeQuestion>,
    /// Let go when it comes from [`ExtensionRules::send_with_draft`] or
    /// [`ExtensionRules::send_cancelled`], so the two cannot call each other
    /// without end.
    pub send_composer: Option<ComposerSend>,
    pub set_composer_body: Option<ComposerBodyChange>,
    /// Open Preferences, on this built-in tab, in the main window. The tab
    /// wins over an extension's own tab the window last showed.
    pub open_preferences: Option<PreferencesTab>,
    /// Show this space of the extension's (the id of a [`SpaceSpec`]) in
    /// place of the mail. Let go when it comes from
    /// [`ExtensionRules::space_shown`] or [`ExtensionRules::space_left`].
    pub show_space: Option<String>,
    /// Documents for its page's frames. Each is checked (id, size) and kept
    /// (at most [`DOCUMENTS_PER_EXTENSION_MAX`]); the page is told the
    /// address, in order, before any of `web`. One that fails the check is
    /// dropped, with a log line that carries no text of it.
    pub documents: Vec<ExtDocument>,
    /// Open an invitation file after all, as "Add to Calendar" does when no
    /// extension takes it (a chooser's "Open in another app").
    pub open_invite_file: Option<InviteFileRef>,
    /// Open Preferences, at its own page, in the main window. A page it does
    /// not list is let go.
    pub open_extension_page: Option<ExtensionPageTarget>,
}

/// An extension turned down a request from its page. The reason is fixed
/// text: it never carries the payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct ExtensionRefusal {
    pub reason: &'static str,
}

/// The synchronous decisions of one extension. Every hook does nothing by
/// default.
pub trait ExtensionRules {
    /// Must match the extension's other sides and its web module.
    fn name(&self) -> &'static str;

    /// The lists it shows in the sidebar, in order.
    fn mail_views(&self) -> Vec<MailViewSpec> {
        Vec::new()
    }

    fn view_opened(&mut self, _id: ExtensionListId) -> ExtOutcome {
        ExtOutcome::default()
    }

    fn view_left(&mut self, _id: ExtensionListId, _leave: ViewLeave) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// The toggle in the list header of its view `id`.
    fn header_toggled(&mut self, _id: ExtensionListId, _active: bool) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// The header of the sidebar section titled `title` was clicked. Every
    /// extension is told; one ignores a title that is not its own.
    fn section_toggled(&mut self, _title: &str) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// Its reorderable row `dragged` was dropped on its row `target`.
    fn views_reordered(
        &mut self,
        _dragged: ExtensionListId,
        _target: ExtensionListId,
    ) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// The row menu of its view `id`.
    fn view_menu(&self, _id: ExtensionListId) -> Vec<ExtActionSpec> {
        Vec::new()
    }

    /// The row menu item `action` of its view `view`.
    fn run_view_action(&mut self, _action: &str, _view: ExtensionListId) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// The search bar's save menu while a search is on screen.
    fn search_save_actions(&self, _search: &SearchSaveContext) -> Vec<ExtActionSpec> {
        Vec::new()
    }

    /// The save menu item `action`.
    fn run_search_save_action(&mut self, _action: &str, _search: &SearchSaveContext) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// Unread counts or contacts changed: what it shows of the mail may be
    /// out of date.
    fn mail_changed(&mut self) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// The address book, new or changed.
    fn contacts_changed(&mut self, _contacts: &[Contact]) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// The person's own addresses: every account's and every From address,
    /// lower-cased, sorted, each once. Told once after start-up (it may be
    /// empty then, before the accounts arrive) and again only when the set
    /// changes.
    fn own_addresses_changed(&mut self, _addresses: &[String]) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// Whether the system has a network, as the status bar shows it (a
    /// state not known yet counts as online). Told once after start-up and
    /// again on each change.
    fn network_changed(&mut self, _online: bool) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// Add `invite` to a calendar of the extension's. Each extension is
    /// asked in order and the first `Some` takes it; with none, the
    /// invitation file opens in the system's calendar app.
    fn add_invite_to_calendar(&mut self, _invite: &InviteFacts) -> Option<ExtOutcome> {
        None
    }

    /// The main window's reader now shows `message` (`None`: none, or more
    /// than one is selected), while `view` is the extension view on screen,
    /// if one is. A `show_view` in the answer is let go.
    fn reader_message_changed(
        &mut self,
        _view: Option<ExtensionListId>,
        _message: Option<&Envelope>,
    ) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// Whether replying to `from` should make them an approved contact once
    /// the reply is sent. `list_unsubscribe` is the mail's header, empty when
    /// it has none.
    fn approve_contact_on_reply(
        &self,
        _from: &str,
        _list_unsubscribe: Option<&ListUnsubscribe>,
        _contacts: &[Contact],
    ) -> bool {
        false
    }

    /// Whether new mail may show a notification. A verification code is shown
    /// and a blocked sender's mail is not, whatever this says.
    fn allow_notification(&self, _envelope: &Envelope, _contacts: &[Contact]) -> bool {
        true
    }

    fn preferences_groups(&self) -> Vec<ExtensionGroupSpec> {
        Vec::new()
    }

    fn message_actions(&self) -> Vec<ExtActionSpec> {
        Vec::new()
    }

    /// Whether the message action `action` applies to `selection`, in the
    /// extension view `view` if one is on screen. A disabled item cannot be
    /// run.
    fn message_action_enabled(
        &self,
        _action: &str,
        _view: Option<ExtensionListId>,
        _selection: &[SelectedMessage],
    ) -> bool {
        true
    }

    /// Delete pressed on `ids` in the view `view` of its own, when that
    /// view's `handles_delete` is set. `None` lets the app delete as usual;
    /// otherwise the rows leave the list once the outcome is carried out.
    fn delete_in_view(&mut self, _view: ExtensionListId, _ids: &[MessageId]) -> Option<ExtOutcome> {
        None
    }

    /// Enter or a double click on the row `id` of its view `view`. `None`
    /// opens the message as usual.
    fn activate_in_view(&mut self, _view: ExtensionListId, _id: MessageId) -> Option<ExtOutcome> {
        None
    }

    /// A button for the toast saying a message was sent. Only the first
    /// extension offering one is used.
    fn sent_toast_action(&self, _sent: &SentFacts) -> Option<ExtActionSpec> {
        None
    }

    /// The sent toast's button `action` was pressed.
    fn run_sent_toast_action(&mut self, _action: &str, _sent: &SentFacts) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// Other ways to send, in a menu beside the composer's Send button. The
    /// button has no menu while no extension offers any.
    fn send_menu(&self) -> Vec<ExtActionSpec> {
        Vec::new()
    }

    /// The Send menu item `action` was chosen in the composer `composer`.
    /// Nothing is checked or sent yet: the rules answer, usually with a
    /// question naming the composer, and later with
    /// [`ExtOutcome::send_composer`].
    fn run_send_action(&mut self, _action: &str, _composer: u32) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// The message of a [`ComposerSend`] passed the Send checks and its
    /// composer closed: `draft` is now the extension's alone. The app keeps
    /// no copy and sends nothing.
    fn send_with_draft(&mut self, _payload: serde_json::Value, _draft: ComposeDraft) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// The message of a [`ComposerSend`] will not be handed over: its
    /// composer is gone, a check stopped it (the person was told why), a
    /// question before it was declined, or the person chose another way to
    /// send it. The composer, if open, keeps the message.
    fn send_cancelled(&mut self, _payload: serde_json::Value) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// Buttons for every composer's toolbar, in order. Asked each time a
    /// composer is drawn; a composer has none while no extension offers any.
    fn composer_tools(&self) -> Vec<ComposerToolSpec> {
        Vec::new()
    }

    /// Its composer tool `tool` was pressed in the composer `composer.composer`,
    /// or its page asked for a later step with `payload`. It runs in that
    /// composer's window, so a toast or a question shows there.
    fn run_composer_tool(
        &mut self,
        _tool: &str,
        _composer: &ComposerFacts,
        _payload: Option<serde_json::Value>,
    ) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// What its host side told these rules with `HostContext::tell_rules`: a
    /// result of I/O the rules asked for. Built into the binary, so the
    /// payload is trusted as far as its own extension's code is. What the
    /// rules answer is carried out in the main window, unless a part of it
    /// names a composer.
    fn host_replied(&mut self, _payload: serde_json::Value) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// Items for the main menu, after "Help". Asked each time the menu
    /// opens, so an item may come and go (a key was saved, say).
    fn help_actions(&self) -> Vec<ExtActionSpec> {
        Vec::new()
    }

    /// The main menu item `id` from [`Self::help_actions`] was chosen. It
    /// runs in the main window.
    fn run_help_action(&mut self, _id: &str) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// The answer to a [`DateTimeQuestion`] it asked, with its `token`.
    fn answered(&mut self, _token: serde_json::Value, _answer: DateTimeAnswer) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// The fields of a [`DateTimeQuestion`] it asked, with its `token`, now
    /// hold `chosen`. `None` shows no line under them.
    fn describe_date_time(
        &self,
        _token: &serde_json::Value,
        _chosen: NaiveDateTime,
    ) -> Option<DateTimeSummary> {
        None
    }

    /// Undo was pressed on an [`UndoToast`] it showed.
    fn undo(&mut self, _payload: serde_json::Value) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// The button of an [`ExtToastButton`] it showed was pressed; `payload` is
    /// the one it gave.
    fn toast_button_pressed(&mut self, _payload: serde_json::Value) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// The message action `id`, on the selected messages.
    fn run_message_action(&mut self, _id: &str, _selection: &[MessageId]) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// [`Self::run_message_action`] with what the rules were told of each
    /// selected message (the same facts [`Self::message_action_enabled`]
    /// saw), so an action need not remember the selection between the two
    /// calls. The app calls this one; the default hands on the ids.
    fn run_message_action_with(&mut self, id: &str, selection: &[SelectedMessage]) -> ExtOutcome {
        let ids: Vec<MessageId> = selection.iter().map(|message| message.id).collect();
        self.run_message_action(id, &ids)
    }

    fn address_actions(&self) -> Vec<ExtActionSpec> {
        Vec::new()
    }

    /// The address action `id`, on the popover's address, with the account
    /// of the message it was seen in when known.
    fn run_address_action(
        &mut self,
        _id: &str,
        _account: Option<AccountId>,
        _email: &str,
    ) -> ExtOutcome {
        ExtOutcome::default()
    }

    fn preferences_pages(&self) -> Vec<ExtensionPageSpec> {
        Vec::new()
    }

    /// Its spaces, in rail order. Asked each time the screen settles, so a
    /// space may come and go; one that goes while shown gives way to the
    /// mail. Ids must be unique within the extension.
    fn spaces(&self) -> Vec<SpaceSpec> {
        Vec::new()
    }

    /// Its space `id` is now on screen. A `show_space` or `show_view` in
    /// the answer is let go.
    fn space_shown(&mut self, _id: &str) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// Its space `id` left the screen: the mail, Contacts or another space
    /// took its place, or it is no longer offered. A `show_space` or
    /// `show_view` in the answer is let go.
    fn space_left(&mut self, _id: &str) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// An engine event for this extension (`SyncEvent::Extension` with its
    /// name), payload as sent.
    fn on_event(&mut self, _payload: &serde_json::Value) -> ExtOutcome {
        ExtOutcome::default()
    }

    /// A request from its web module, already within
    /// [`EXTENSION_PAYLOAD_MAX`].
    fn on_web_intent(
        &mut self,
        _payload: serde_json::Value,
    ) -> Result<ExtOutcome, ExtensionRefusal> {
        Ok(ExtOutcome::default())
    }
}
