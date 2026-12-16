//! Plain data an extension hands the sidebar: which extra mail lists to show.
//! The GTK hooks that fill and react to them stay in `alcedo-ui`.

use alcedo_core::ExtensionListId;

/// A message list an extension shows in the mail window, such as a virtual
/// mailbox. The extension fills it with `SyncEvent::EnvelopesReplaced` using
/// `EnvelopeListKind::Extension(id)`.
#[derive(Clone, Debug, PartialEq)]
pub struct MailViewSpec {
    pub id: ExtensionListId,
    /// Sidebar label, and the status bar's folder name.
    pub title: String,
    pub icon_name: &'static str,
    pub tooltip: String,
    pub unread: u32,
    /// Shown after the title in the status bar ("Title · detail").
    pub status_detail: String,
    /// Settings key for this list's column layout.
    pub column_scope: String,
    /// Fill the list by running this search over all mail, keeping it in the
    /// search bar (and conversation mode available). `None`: the extension
    /// fills it.
    pub search_query: Option<String>,
    /// Group the row under a collapsible sidebar section at the bottom,
    /// instead of after the inboxes.
    pub section: Option<ViewSection>,
    /// The row can be dragged onto another row of the same extension.
    pub reorderable: bool,
    /// Remember this view as the last folder and reopen it at startup.
    pub restore_on_start: bool,
    /// Behaves like the unified inbox: threaded lists, syncing refreshes every
    /// account, "this folder" searches mean the inboxes, new inbox mail
    /// reloads it, and the row menu offers sync and mark-all-read.
    pub inbox_like: bool,
    /// Sort newest first while this list is shown.
    pub sort_newest_first: bool,
    /// Still loading: an empty list shows a spinner instead of `empty_title`.
    pub loading: bool,
    pub empty_title: &'static str,
    pub empty_description: Option<&'static str>,
    /// A toggle in the list header while this view is shown.
    pub header_toggle: Option<HeaderToggleSpec>,
    /// Delete calls [`UiExtension::delete_in_view`] instead of deleting the
    /// mail, and permanent delete is off.
    pub handles_delete: bool,
}

/// A sidebar group at the bottom. An empty `title` gives a plain group of
/// rows after a separator, with no header.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewSection {
    pub title: String,
    pub collapsed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeaderToggleSpec {
    pub active: bool,
    pub busy: bool,
    pub tooltip: String,
}
