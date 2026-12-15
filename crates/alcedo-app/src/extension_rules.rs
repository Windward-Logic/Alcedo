//! The screen state's side of a desktop extension: pure, synchronous rules
//! (no I/O), owned by [`crate::state::AppState`]. A feature outside the
//! public crates implements [`ExtensionRules`]; its I/O lives in the desktop
//! app's `HostExtension` and its engine work in a `SyncExtension`.
//!
//! What a hook decides comes back as an [`ExtOutcome`]: payloads for the
//! extension's engine side, its page or its host side, a view to show, a
//! toast. Nothing reaches the page unless a hook puts it in
//! [`ExtOutcome::web`].

use alcedo_core::{AccountId, ExtensionListId, MessageId};

use crate::extension_views::MailViewSpec;

/// The most an extension request from the page may weigh, serialised.
pub const EXTENSION_PAYLOAD_MAX: usize = 64 * 1024;

/// Why the person left an extension's view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewLeave {
    /// A search replaced the list.
    Search,
    /// Another list was opened.
    OtherList,
}

/// An item an extension adds to a menu: the row menu (a message action) or
/// the reader's address popover (an address action).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtActionSpec {
    /// Unique within the extension; the menu item's action is
    /// `ext:<extension>:<id>`.
    pub id: String,
    pub label: String,
    /// Offered only while exactly one message is selected.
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

/// What a hook asks for. Each payload goes only to the same extension's
/// other side.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExtOutcome {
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
