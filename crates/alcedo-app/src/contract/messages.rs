//! What crosses the IPC channel: user actions in, snapshots and patches out.

use alcedo_core::{
    AccountId, ExtensionListId, FolderId, GroupId, IdentityId, MessageId, SnippetId,
};
use serde::{Deserialize, Serialize};

use super::accounts::{AccountForm, AccountFormChange, AddAccountDto};
use super::appearance::{AppearanceDto, UiLanguage};
use super::attachments::AttachmentAction;
use super::contacts::{ContactsAction, ContactsDto};
use super::dto::{
    AccountDto, ActionDto, ActivityDto, AuthBannerDto, AuthNoticeDto, BodyFormat, ComposerChange,
    ComposerDto, ConfirmDto, DateTimeChoice, ExtensionRefusalReason, ExtensionRowDto, FilterChange,
    FolderEditorDto, FolderPickerDto, FolderTreeDto, ListMeta, MenuDto, MenuTarget, PaletteDto,
    ReaderDto, RecipientField, ReplyMode, SearchScope, SignInDto, SignInPlace, SignInProvider,
    StatusDto, ToastDto, UnreadDto, ViewKey,
};
use super::folder_pane::{AccountPickerDto, FolderPaneDto};
use super::help::{AboutDialogDto, HelpTopic, ShortcutsDialogDto};
use super::message_extras::{MessageAction, MessageWindowDto, SourceViewerDto};
use super::pgp::PgpAction;
use super::preferences::{
    AccountPasswords, AccountSettingsChange, FromAddressChange, LeaveAnswer, PreferencesAction,
    PreferencesDto, RemoveAnswer,
};
use super::rules::{RulesAction, RulesDto};
use super::settings::{SettingChange, SettingsDto, SortColumn};
use super::spaces::SpacesDto;

/// A user action from the web front end. Grows per phase.
///
/// From Phase 5 on, the address book, message rules and the Preferences
/// window's own actions grow inside their area's action enum
/// ([`ContactsAction`], [`RulesAction`], [`PreferencesAction`]), so a task
/// adds no variant here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type")]
pub enum Intent {
    /// Start a new message, or go back to the one being written. `to` joins
    /// its recipients.
    ComposeNew {
        to: Option<String>,
    },
    /// Reply to the message `id`, as `mode` says. It must be listed.
    Reply {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        id: MessageId,
        mode: ReplyMode,
    },
    /// Forward the message `id`, in the message (as GNOME does), without its
    /// attachments.
    Forward {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        id: MessageId,
    },
    /// Reply to the message `id` in a composer window of its own; the message
    /// being written in the main window stays.
    ReplyInWindow {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        id: MessageId,
        mode: ReplyMode,
    },
    /// Forward the message `id` in a composer window of its own.
    ForwardInWindow {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        id: MessageId,
    },
    ComposerEdit {
        id: u32,
        change: ComposerChange,
    },
    /// The body, sent when typing pauses and before the composer is left.
    ComposerBody {
        id: u32,
        body: String,
        format: BodyFormat,
    },
    /// Switch the body to `format`. `body` is what the editor holds now, in
    /// the format the message has; a switch that would lose formatting is
    /// asked about first.
    ComposerFormat {
        id: u32,
        format: BodyFormat,
        body: String,
    },
    /// The HTML source view was left holding `html`.
    ComposerHtmlSource {
        id: u32,
        html: String,
    },
    /// Show the body's Markdown preview, or hide it.
    ComposerPreview {
        id: u32,
        shown: bool,
    },
    /// "Attach files": show the system's file dialog.
    AttachFiles {
        id: u32,
    },
    /// "Insert image": show the file dialog for pictures, which go into the
    /// body when it is HTML or Markdown.
    InsertImages {
        id: u32,
    },
    /// Files dropped on the composer, by path. `over_body` says the drop
    /// landed on the body, where pictures go inline.
    AttachPaths {
        id: u32,
        paths: Vec<String>,
        over_body: bool,
    },
    /// Take an attached file away.
    RemoveAttachment {
        id: u32,
        attachment: u32,
    },
    /// The clipboard held a picture over the limit, which the page did not send.
    PastedImageTooLarge {
        id: u32,
    },
    /// Make what is typed in a recipient field into chips (Enter, comma, Tab,
    /// leaving the field).
    RecipientCommit {
        id: u32,
        field: RecipientField,
    },
    /// Add the addresses in `text` (a suggestion, or a pasted list) as chips;
    /// what was typed in the field is replaced by them.
    RecipientAdd {
        id: u32,
        field: RecipientField,
        text: String,
    },
    /// Add the members of a contact group as chips.
    RecipientAddGroup {
        id: u32,
        field: RecipientField,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        group: GroupId,
    },
    /// Take away the chip named `text`.
    RecipientRemove {
        id: u32,
        field: RecipientField,
        text: String,
    },
    /// Take the chip named `text` back into the text box to change it.
    RecipientEdit {
        id: u32,
        field: RecipientField,
        text: String,
    },
    /// The "Include signature" switch. The page sent the body first.
    ComposerSignature {
        id: u32,
        include: bool,
    },
    /// Put a snippet into the body, at the caret.
    InsertSnippet {
        id: u32,
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        snippet: SnippetId,
    },
    /// Close the composer, after a question when it holds something.
    Discard {
        id: u32,
    },
    /// Open in New Window: the message being written in the main window moves
    /// to a window of its own. Its body is sent first, so nothing typed is
    /// left behind.
    PopOut {
        id: u32,
    },
    /// Send the message: after the checks and any question, it leaves the
    /// screen and goes once the send delay is over.
    Send {
        id: u32,
    },
    /// An item of the Send button's menu, `ComposerDto::send_menu`, chosen
    /// for the message `id`. What happens is the extension's to decide.
    RunSendAction {
        id: u32,
        action: String,
    },
    /// A toolbar button of the message `id`, `ComposerDto::tools`, pressed
    /// (or its keys), or a later step of that extension's own dialog.
    /// `payload` is for that extension's rules alone; the page sent the body
    /// just before. Refused when the composer is gone, the extension offers
    /// no such tool now, or `payload` weighs more than
    /// [`crate::extension_rules::EXTENSION_PAYLOAD_MAX`] serialised.
    RunComposerTool {
        id: u32,
        tool: String,
        #[cfg_attr(feature = "ts", ts(type = "unknown"))]
        payload: Option<serde_json::Value>,
    },
    SelectView {
        view: ViewKey,
    },
    /// A click or an arrow key in the list. With [`SelectMode::Range`] the
    /// last id is the far end; the near end is the anchor held in Rust.
    Select {
        #[cfg_attr(feature = "ts", ts(type = "Array<number>"))]
        ids: Vec<MessageId>,
        mode: SelectMode,
    },
    /// Every message of the view, whether or not its row was ever fetched.
    SelectAll,
    SetSeen {
        target: Target,
        seen: bool,
    },
    SetFlagged {
        target: Target,
        flagged: bool,
    },
    /// Delete the selection: to Trash, or after a question where that is not
    /// possible.
    Delete,
    /// Erase the selection from the server, after a question.
    DeletePermanently,
    /// Move the selection to each account's Archive folder.
    Archive,
    /// Move the selection to Junk, or from Junk back to the inbox.
    MarkJunk {
        junk: bool,
    },
    /// Move the selection to a folder.
    MoveTo {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        folder: FolderId,
    },
    CopyTo {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        folder: FolderId,
    },
    /// The row `id` was dropped on a folder; the whole selection goes with it
    /// when the row is part of it.
    DropOnFolder {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        folder: FolderId,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        id: MessageId,
        copy: bool,
    },
    /// Ask which folder the selection goes to.
    OpenFolderPicker {
        mode: PickerMode,
    },
    /// The text typed in the picker `id`.
    FilterPicker {
        id: u32,
        query: String,
    },
    /// Open or close a folder's subfolders in the picker `id`.
    TogglePickerFolder {
        id: u32,
        path: String,
    },
    /// The folder chosen in picker `id`, or `None` when it was cancelled.
    AnswerPicker {
        id: u32,
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        folder: Option<FolderId>,
    },
    /// The search field's text, its scope, or a filter button. An empty query
    /// goes back to the view the search was started from.
    Search {
        query: String,
        scope: SearchScope,
        filter: Option<FilterChange>,
    },
    /// Put the keyboard in the search field, of `view` when one is named.
    FocusSearch {
        view: Option<ViewKey>,
    },
    /// A right-click on a row.
    OpenRowMenu {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        id: MessageId,
    },
    /// A right-click in the folder pane.
    OpenFolderMenu {
        target: MenuTarget,
    },
    /// A right-click on the list's header.
    OpenColumnMenu,
    /// GNOME's View Options button, beside the search field.
    OpenViewOptions,
    /// The expander on a conversation's first row.
    ToggleThread {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        id: MessageId,
    },
    /// Group replies into conversations, or show one row per message.
    SetConversationMode {
        enabled: bool,
    },
    /// A click on a column's header.
    SortBy {
        column: SortColumn,
    },
    /// Show, hide, move or resize a column of the view on screen.
    SetColumns {
        change: ColumnChange,
    },
    /// Close whichever menu is open.
    CloseMenu,
    OpenMainMenu,
    /// The arrow beside the Reply button.
    OpenReplyMenu,
    /// The arrow beside the Forward button.
    OpenForwardMenu,
    OpenPalette,
    /// The text typed in the palette `id`.
    FilterPalette {
        id: u32,
        query: String,
    },
    ClosePalette {
        id: u32,
    },
    /// A Preferences row or a menu item changed one setting. Checked in
    /// Rust: a value out of range is refused.
    SetSetting {
        change: SettingChange,
    },
    /// Add a search operator, such as `from:`, to the search field.
    InsertSearchOperator {
        token: String,
    },
    /// Open the page that sells Alcedo Pro.
    GetPro,
    Quit,
    /// Open the New Folder dialog.
    NewFolder {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        account: AccountId,
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        parent: Option<FolderId>,
    },
    /// Open the Edit Folder dialog.
    RenameFolder {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        folder: FolderId,
    },
    /// Ask before deleting the folder and its mail.
    DeleteFolder {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        folder: FolderId,
    },
    /// Ask before emptying the folder.
    EmptyFolder {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        folder: FolderId,
    },
    /// Ask for a date, then delete the folder's mail up to it.
    DeleteFolderBefore {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        folder: FolderId,
    },
    /// Mark every message of the view read.
    MarkViewRead {
        view: ViewKey,
    },
    /// Ask the server for the view's new mail.
    SyncView {
        view: ViewKey,
    },
    /// Open or close a folder's subfolders in the folder dialog `id`.
    ToggleEditorFolder {
        id: u32,
        path: String,
    },
    /// The folder dialog `id` was saved with `name` under `parent`, or
    /// cancelled (`name` is `None`).
    AnswerFolderEditor {
        id: u32,
        name: Option<String>,
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        parent: Option<FolderId>,
    },
    /// Take back the latest delete or move (the Undo command and its keys).
    Undo,
    /// The Undo button of the toast `id`: it takes back what that toast is
    /// about (a delete, a move, a message held before sending) and nothing
    /// else. A toast that is gone does nothing.
    UndoToast {
        id: u32,
    },
    /// The second button of the toast `id` (its `action_label`, as "Open
    /// inbox"). Rust decides what it does; a toast that is gone, or has no
    /// such button, does nothing.
    ToastAction {
        id: u32,
    },
    /// The answer to the question `id`.
    AnswerConfirm {
        id: u32,
        accept: bool,
        /// The date field's value, when the question has one.
        date: Option<String>,
        /// The question's third answer was chosen (it has one when its
        /// `other_label` is set); `accept` is false then.
        #[serde(default)]
        other: bool,
    },
    /// The date and time chosen for the question `id`.
    AnswerDateTime {
        id: u32,
        choice: DateTimeChoice,
    },
    /// The values of the two fields of the question `id`, for the line under
    /// them. Ones that cannot be read take the line away.
    DescribeDateTime {
        id: u32,
        date: String,
        time: String,
    },
    /// A toast timed out or was closed.
    DismissToast {
        id: u32,
    },
    /// Show the activity log.
    OpenActivityLog,
    CloseActivityLog,
    /// Ask before emptying the log.
    ClearActivityLog,
    /// Show or hide the entries of one kind (a bit of the saved filter).
    SetActivityFilter {
        kind: u32,
        on: bool,
    },
    /// Put the log, as plain text, on the clipboard.
    CopyActivityLog,
    /// Ask where to save the log, as plain text, and write it there.
    SaveActivityLog,
    /// The half-minute tick: words that depend on the time of day (the last
    /// sync) are written again.
    RefreshClock,
    /// Run one action: a shortcut, a menu item, a header button or a palette
    /// row.
    RunAction {
        id: String,
    },
    LoadRemoteImages {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        id: MessageId,
    },
    AlwaysLoadFrom {
        emails: Vec<String>,
    },
    OpenLink {
        url: String,
    },
    /// Whether the system asks for dark colours, now and on each change. Rust
    /// answers `color-scheme: system` with it.
    SetTheme {
        system_dark: bool,
    },
    ToggleFolder {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        account: AccountId,
        path: String,
    },
    ToggleAccount {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        account: AccountId,
    },
    /// Sign a new account in with `provider` in the system browser (the
    /// add-account dialog's Google or Microsoft step). `name` is the account
    /// name typed; empty, one is made from the address. It runs in the
    /// add-account place: another there while one runs is refused, and says so.
    SignIn {
        provider: SignInProvider,
        email: String,
        name: String,
    },
    /// Sign the account `account` in again in the browser (the account
    /// page's button); it gets the new tokens and keeps everything else.
    SignInAgain {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        account: AccountId,
    },
    /// The sign-in banner's button: the account it names signs in again in
    /// the browser, or its page opens at the password.
    ReconnectAccount,
    /// Stop the sign-in running in `place` (its local listener closes), or
    /// put away how the last one there ended. The other places' run on.
    CancelSignIn {
        place: SignInPlace,
    },
    /// "Add Account…": open the add-account dialog.
    OpenAddAccount,
    /// Something changed in the add-account dialog `id`.
    EditAddAccount {
        id: u32,
        change: AccountFormChange,
    },
    /// Add in the add-account dialog `id`: a password account is added at
    /// once; Google and Microsoft sign in in the browser first.
    AddAccount {
        id: u32,
        form: AccountForm,
    },
    /// Cancel, Escape or the close button: the dialog goes, and the browser
    /// sign-in it started stops.
    CloseAddAccount {
        id: u32,
    },
    /// "Preferences" (main menu, Ctrl+,): open the Preferences window on its
    /// Accounts tab, or leave it as it is when open.
    OpenPreferences,
    /// "Manage snippets…" in the composer's snippet menu: Preferences on the
    /// Composing tab, where the Snippets group is.
    ManageSnippets,
    /// The window's close button or Escape on the list. A changed account
    /// page asks first.
    ClosePreferences {
        id: u32,
    },
    /// "Account Settings…" on an account in the folder pane: the Preferences
    /// window with that account's page open.
    OpenAccountSettings {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        account: AccountId,
    },
    /// An account clicked in the Preferences window `id`.
    ShowAccountPage {
        id: u32,
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        account: AccountId,
    },
    /// The account page's back button or Escape. A changed page asks first.
    LeaveAccountPage {
        page: u32,
    },
    /// Something changed on the account page `page`.
    EditAccountSettings {
        page: u32,
        change: AccountSettingsChange,
    },
    /// Save on the account page `page`, with the passwords typed there.
    SaveAccountSettings {
        page: u32,
        passwords: AccountPasswords,
    },
    /// The answer to "Save changes to …?" on the page `page`; Save carries
    /// the typed passwords as Save does.
    AnswerLeaveAccountPage {
        page: u32,
        answer: LeaveAnswer,
        passwords: AccountPasswords,
    },
    /// Remove Account on the page `page`: "Remove account?" first.
    AskRemoveAccount {
        page: u32,
    },
    /// The answer to "Remove account?" on the page `page`. Remove sends the
    /// engine the removal; the page goes once the engine has removed it.
    AnswerRemoveAccount {
        page: u32,
        answer: RemoveAnswer,
    },
    /// The Photo row: choose a picture in the system's file dialog.
    PickAvatar {
        page: u32,
    },
    /// The From addresses group's switch or catch-all row changed on the
    /// page `page`; Save sends them.
    EditFromAddresses {
        page: u32,
        change: FromAddressChange,
    },
    /// "Add Address" (no `identity`), or a click on one of the account's
    /// From addresses: the "From address" dialog.
    OpenIdentityDialog {
        page: u32,
        #[cfg_attr(feature = "ts", ts(type = "string | null"))]
        identity: Option<IdentityId>,
    },
    /// Add (or Save) in the "From address" dialog `dialog`.
    SaveIdentity {
        page: u32,
        dialog: u32,
        name: String,
        email: String,
    },
    /// Cancel, Escape or the close button of the "From address" dialog.
    CloseIdentityDialog {
        page: u32,
    },
    /// The delete button of a From address: it goes at once, as in GNOME.
    DeleteIdentity {
        page: u32,
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        identity: IdentityId,
    },
    /// The Signature row: the signature dialog.
    OpenSignatureDialog {
        page: u32,
    },
    /// What the signature dialog's editor holds now.
    TypeSignature {
        dialog: u32,
        html: String,
    },
    /// The signature dialog's HTML source was left with `html` in it.
    LeaveSignatureSource {
        dialog: u32,
        html: String,
    },
    /// "Insert image" in the signature dialog: the system's file dialog.
    InsertSignatureImage {
        dialog: u32,
    },
    /// Save in the signature dialog, with what its editor holds then.
    SaveSignature {
        dialog: u32,
        html: String,
    },
    /// Cancel, Escape or the close button of the signature dialog.
    CloseSignatureDialog {
        dialog: u32,
    },
    /// An action in the Preferences window `id` (its tabs, search, keys and
    /// snippets).
    Preferences {
        id: u32,
        action: PreferencesAction,
    },
    /// An action on the address book: the Contacts pane, its editors and
    /// the sender popover.
    Contacts {
        action: ContactsAction,
    },
    /// An action on message rules: the Rules dialog and the rule editor.
    Rules {
        action: RulesAction,
    },
    /// F1, "Help" or a "?" button: the help window at `topic` (the
    /// overview when `None`).
    OpenHelp {
        topic: Option<HelpTopic>,
    },
    /// An extension page's Help: the help window at `section`, the anchor
    /// of a bundled topic or of a section an extension added to the page.
    /// Any other text opens nothing.
    OpenHelpSection {
        section: String,
    },
    /// "Keyboard Shortcuts" (Ctrl+?, main menu).
    OpenShortcuts,
    CloseShortcuts,
    /// "About" (main menu).
    OpenAbout,
    CloseAbout,
    /// The account picker of the folder pane: `account` becomes the current
    /// one; its default folder opens.
    ChooseAccount {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        account: AccountId,
    },
    /// An account header dragged onto another in the stacked folder pane:
    /// `account` goes in front of `before` (`account-order`).
    ReorderAccount {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        account: AccountId,
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        before: AccountId,
    },
    /// "Hide Account" or "Unhide Account" (`hidden-accounts`).
    SetAccountHidden {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        account: AccountId,
        hidden: bool,
    },
    /// Open or close the "Hidden Accounts (n)" area.
    ToggleHiddenAccounts,
    /// Open or close the account's "Folders" group
    /// (`collapsed-personal-folders`).
    TogglePersonalFolders {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        account: AccountId,
    },
    /// The folder pane's divider, when a drag of it ends. Clamped, not
    /// refused: passing the edge is normal for a drag.
    SetFolderPaneWidth {
        width: u32,
    },
    /// An attachment of the open message: open it, save it, or save them
    /// all.
    Attachment {
        action: AttachmentAction,
    },
    /// The OpenPGP group of the account page `page`: its dialogs, key and
    /// sign switch. Passphrases cross here once, as [`FormSecret`]s.
    ///
    /// [`FormSecret`]: super::FormSecret
    Pgp {
        page: u32,
        action: PgpAction,
    },
    /// A button or menu item of the message `id`, in the main window's reader
    /// or in its own window.
    Message {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        id: MessageId,
        action: MessageAction,
    },
    /// A request from the web module of the extension `extension`, for that
    /// extension only. Refused when no extension has that name, or when
    /// `payload` weighs more than
    /// [`crate::extension_rules::EXTENSION_PAYLOAD_MAX`] serialised.
    Extension {
        extension: String,
        #[cfg_attr(feature = "ts", ts(type = "unknown"))]
        payload: serde_json::Value,
    },
    /// The list header's toggle of the extension view `id`.
    ExtensionHeaderToggle {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        id: ExtensionListId,
        active: bool,
    },
    /// The header of the sidebar section of extension rows titled `title`
    /// was clicked (at most
    /// [`crate::extension_rules::SECTION_TITLE_MAX_CHARS`] characters).
    ExtensionSectionToggled {
        title: String,
    },
    /// The extension row `dragged` was dropped on the row `target`.
    ExtensionViewsReordered {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        dragged: ExtensionListId,
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        target: ExtensionListId,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SelectMode {
    /// Only these (a plain click).
    Replace,
    /// Add or remove each (Ctrl+click).
    Toggle,
    /// Everything from the anchor to the last id (Shift+click).
    Range,
}

/// One change to the columns of the view on screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ColumnChange {
    Show {
        column: String,
        visible: bool,
    },
    /// In front of `before`, or to the end with `None`.
    Move {
        column: String,
        before: Option<String>,
    },
    Resize {
        column: String,
        width: u32,
    },
}

/// What the folder picker does with the folder chosen. On the wire the
/// plain modes are strings (`"move"`), `rule_folder` an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PickerMode {
    Move,
    Copy,
    /// "Run Rules": the Rules dialog's account's rules run on the folder.
    RunRules,
    /// The folder of a rule's Move or Copy action: that account's folders
    /// only, no recent folders, as GNOME's rule editor.
    RuleFolder {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        account: AccountId,
    },
}

/// What a read or star change applies to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    /// Every selected message.
    Selection,
    /// One row, as a click on its dot or star; the selection stays as it is.
    Message {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        id: MessageId,
    },
}

/// Everything the front end needs to draw the window from nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Snapshot {
    /// The `seq` of the last patch this snapshot includes.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seq: u64,
    pub accounts: Vec<AccountDto>,
    pub folder_trees: Vec<FolderTreeDto>,
    /// The extensions' lists in the sidebar.
    pub extension_rows: Vec<ExtensionRowDto>,
    pub unread: Vec<UnreadDto>,
    pub view: ViewKey,
    pub list: ListMeta,
    pub reader: Option<ReaderDto>,
    pub status: StatusDto,
    pub auth_required: Vec<AuthNoticeDto>,
    /// The sign-in banner, while an account must sign in again.
    pub auth_banner: Option<AuthBannerDto>,
    pub settings: Box<SettingsDto>,
    /// The look every window applies. Boxed, as the other large parts.
    pub appearance: Box<AppearanceDto>,
    /// The language of the app's text, the same in every window from its
    /// first render.
    pub ui_language: UiLanguage,
    pub toasts: Vec<ToastDto>,
    pub confirm: Option<ConfirmDto>,
    /// The message being written in the main window, if there is one.
    pub composer: Option<ComposerDto>,
    /// The messages being written in windows of their own.
    pub windows: Vec<ComposerDto>,
    pub picker: Option<FolderPickerDto>,
    pub menu: Option<MenuDto>,
    pub folder_editor: Option<FolderEditorDto>,
    pub palette: Option<PaletteDto>,
    pub activity: Option<ActivityDto>,
    /// The action table; the front end has no keys of its own.
    pub actions: Vec<ActionDto>,
    /// The browser sign-ins on screen, at most one per place, in place
    /// order.
    pub sign_ins: Vec<SignInDto>,
    /// The add-account dialog, while it is open.
    pub add_account: Option<Box<AddAccountDto>>,
    /// The Preferences window, while it is open. Boxed: the page's labels
    /// make it large, and a snapshot is often held by value.
    pub preferences: Option<Box<PreferencesDto>>,
    /// The address book's pane and dialogs.
    pub contacts: ContactsDto,
    /// The Rules dialog and the rule editor.
    pub rules: Box<RulesDto>,
    /// The keyboard shortcuts dialog, while it is open.
    pub shortcuts: Option<ShortcutsDialogDto>,
    /// The About dialog, while it is open.
    pub about: Option<AboutDialogDto>,
    /// The account switcher, in the picker layout; `None` in the stacked one.
    pub account_picker: Option<AccountPickerDto>,
    /// The stacked layout's headings, the hidden accounts and the divider.
    pub folder_pane: FolderPaneDto,
    /// The messages open in windows of their own, by message id.
    pub message_windows: Vec<MessageWindowDto>,
    /// The "Message Source" dialog over the main window, while it is open.
    pub source_viewer: Option<Box<SourceViewerDto>>,
    /// The extensions' spaces on the rail and the one on screen. Boxed, so
    /// the snapshot stays within its size guard.
    pub spaces: Box<SpacesDto>,
}

/// One change, numbered. `seq` grows by one per patch; a gap means the front
/// end missed one and must fetch a new snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Patch {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seq: u64,
    pub kind: PatchKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type")]
pub enum PatchKind {
    Accounts {
        accounts: Vec<AccountDto>,
    },
    FolderTree {
        tree: FolderTreeDto,
    },
    /// The account is gone; drop its tree.
    FolderTreeRemoved {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        account: AccountId,
    },
    Unread {
        unread: Vec<UnreadDto>,
    },
    ListChanged {
        list: ListMeta,
    },
    Reader {
        reader: Option<ReaderDto>,
    },
    Status {
        status: StatusDto,
    },
    AuthRequired {
        notices: Vec<AuthNoticeDto>,
    },
    AuthBanner {
        banner: Option<AuthBannerDto>,
    },
    /// The keyboard goes to the search field, with its text selected or with
    /// the cursor at the end.
    FocusSearch {
        select_all: bool,
    },
    /// The preferences changed.
    Settings {
        settings: Box<SettingsDto>,
    },
    /// The look changed (theme, accent, application text size).
    Appearance {
        appearance: Box<AppearanceDto>,
    },
    /// The command palette on screen now, if any.
    Palette {
        palette: Option<PaletteDto>,
    },
    /// Every toast on screen now.
    Toasts {
        toasts: Vec<ToastDto>,
    },
    /// The question on screen now, if any.
    Confirm {
        confirm: Option<ConfirmDto>,
    },
    /// The main window's composer opened, closed, was covered or changed by
    /// Rust.
    Composer {
        composer: Option<Box<ComposerDto>>,
    },
    /// The message `id` in a window of its own changed; `None` when it left
    /// and the window closes.
    ComposerWindow {
        id: u32,
        composer: Option<Box<ComposerDto>>,
    },
    /// The activity dialog on screen now, if any.
    Activity {
        activity: Option<ActivityDto>,
    },
    /// The folder picker on screen now, if any.
    Picker {
        picker: Option<FolderPickerDto>,
    },
    /// The row or folder menu on screen now, if any.
    Menu {
        menu: Option<MenuDto>,
    },
    /// The New Folder or Edit Folder dialog on screen now, if any.
    FolderEditor {
        editor: Option<FolderEditorDto>,
    },
    /// The browser sign-ins on screen changed: every place's, as in the
    /// snapshot.
    SignInProgress {
        sign_ins: Vec<SignInDto>,
    },
    /// The add-account dialog on screen now, if any.
    AddAccount {
        dialog: Option<Box<AddAccountDto>>,
    },
    /// The Preferences window on screen now, if any.
    Preferences {
        preferences: Option<Box<PreferencesDto>>,
    },
    /// The address book's part of the screen now.
    Contacts {
        contacts: Box<ContactsDto>,
    },
    /// The rules' part of the screen now.
    Rules {
        rules: Box<RulesDto>,
    },
    /// The keys that run actions changed (a key set on the Keyboard tab).
    Actions {
        actions: Vec<ActionDto>,
    },
    /// The keyboard shortcuts dialog on screen now, if any.
    Shortcuts {
        dialog: Option<ShortcutsDialogDto>,
    },
    /// The About dialog on screen now, if any.
    About {
        dialog: Option<AboutDialogDto>,
    },
    /// The account switcher on screen now; `None` once the pane is stacked.
    AccountPicker {
        picker: Option<AccountPickerDto>,
    },
    /// The folder pane's headings, hidden accounts and divider now.
    FolderPane {
        pane: FolderPaneDto,
    },
    /// The message window for `id` changed; `None` when it left and the
    /// window closes.
    MessageWindow {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        id: MessageId,
        window: Option<Box<MessageWindowDto>>,
    },
    /// The main window's "Message Source" dialog on screen now, if any.
    SourceViewer {
        viewer: Option<Box<SourceViewerDto>>,
    },
    /// Something the extension `extension` sent its web module on purpose.
    /// Only that extension's module sees it.
    Extension {
        extension: String,
        #[cfg_attr(feature = "ts", ts(type = "unknown"))]
        payload: Box<serde_json::Value>,
    },
    /// The app refused a request from the page of the extension `extension`
    /// (over the size cap, or turned down by its rules). Only that
    /// extension's page hears it, and it quotes nothing of the request.
    ExtensionRefused {
        extension: String,
        reason: ExtensionRefusalReason,
    },
    /// Where the document `id` of the extension `extension` is served now.
    /// The address changes with the document's bytes, so a frame shows the
    /// latest one. Only that extension's frames use it.
    ExtensionDocument {
        extension: String,
        id: String,
        url: String,
    },
    /// The extensions' sidebar rows now.
    ExtensionRows {
        rows: Vec<ExtensionRowDto>,
    },
    /// The extensions' spaces on the rail, and the one on screen, now.
    Spaces {
        spaces: Box<SpacesDto>,
    },
}

#[cfg(test)]
mod size_tests {
    use std::mem::size_of;

    use super::{PatchKind, Snapshot};

    /// A snapshot is held by value in several places (the desktop's screen
    /// fixture, every `snapshot()` call), and a debug-build deserialiser keeps
    /// a frame per field. Box a new big dialog instead of raising these.
    #[test]
    fn the_snapshot_and_a_patch_stay_small() {
        assert!(
            size_of::<Snapshot>() <= 3_600,
            "Snapshot is {}",
            size_of::<Snapshot>()
        );
        assert!(
            size_of::<PatchKind>() <= 400,
            "PatchKind is {}",
            size_of::<PatchKind>()
        );
    }
}
