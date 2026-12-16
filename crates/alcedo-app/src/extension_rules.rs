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
    AccountId, Contact, Envelope, ExtensionListId, ListUnsubscribe, MessageId, UiCommand,
};

use crate::contract::PreferencesTab;
use crate::extension_views::MailViewSpec;

/// The most an extension request from the page may weigh, serialised.
pub const EXTENSION_PAYLOAD_MAX: usize = 64 * 1024;

/// The longest sidebar section title taken from the page, in characters.
pub const SECTION_TITLE_MAX_CHARS: usize = 200;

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

/// A Preferences page an extension adds after the built-in tabs. The page
/// itself is the extension's web component registered under `id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionPageSpec {
    pub id: String,
    pub title: String,
    pub icon: String,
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

    /// The message action `id`, on the selected messages.
    fn run_message_action(&mut self, _id: &str, _selection: &[MessageId]) -> ExtOutcome {
        ExtOutcome::default()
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
