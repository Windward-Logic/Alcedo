//! The screen's state, in Rust: what the front end shows and how engine
//! events and user actions change it.
//!
//! [`AppState`] is pure. It takes a [`SyncEvent`] or an [`Intent`] (plus the
//! time, where it matters) and returns an [`Outcome`]: patches for the front
//! end, commands for the engine and [`Effect`]s for its owner to carry out
//! (store a document, open a link, save settings). It does no I/O and reads no
//! clock, so every rule is tested without a runtime. Its owner (the desktop
//! bridge) keeps it in one task and is the only one to touch it.
//!
//! Extension point: each phase adds `Intent` and `PatchKind` variants and the
//! `SyncEvent` variants it claims; everything else is logged and dropped.
//! From Phase 5 on, the address book ([`contacts`]), message rules
//! ([`rules`]), help and its dialogs ([`help`]) and the Preferences window
//! ([`preferences`]) each own their intents, their part of the snapshot and
//! a `refresh` run after every event and intent.

mod account_page;
mod account_picker;
mod activity;
mod adding_account;
mod appearance;
mod asking;
mod attaching;
mod auth_banner;
mod columns;
mod composer_pgp;
mod composing;
mod contacts;
mod conversations;
mod deleting;
pub mod desktop;
mod drafting;
mod events;
mod extension_documents;
mod extensions;
mod folder_editing;
mod folder_menus;
mod folder_pane;
mod folding;
mod help;
mod identities;
mod intents;
mod invites;
mod keyboard;
mod list;
mod message_actions;
mod message_windows;
mod moving;
mod notices;
mod overlays;
mod palette;
mod pgp_keys;
mod preferences;
mod raw_source;
mod reader;
mod reader_extras;
mod reader_pgp;
mod removals;
mod removing_account;
mod replying;
mod restoring;
mod rules;
mod search;
mod selecting;
mod selection;
mod sending;
mod settings;
mod sign_in;
mod signature_dialog;
mod signing;
mod snippets_prefs;
mod spaces;
mod view_model;

#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

pub use activity::SaveOutcome;
pub use extensions::refusal_listener;
pub use intents::is_website_link;
pub use raw_source::RawBytes;
pub use sign_in::SignInFailure;

use alcedo_core::{
    Account, AccountId, Address, CidInline, Contact, ContactGroup, Envelope, ExtensionListId,
    Folder, FolderId, MessageId, MessageListMode, SpecialUse, SyncEvent, ThreadId, UiCommand,
    should_load_remote_images,
};
use chrono::{DateTime, FixedOffset, Offset, TimeZone, Utc};

use crate::actions::{Overrides, action_dtos};
use crate::appearance::canvas_paint;
use crate::contract::{
    Intent, LastFolder, ListWindow, PatchKind, SettingsDto, Snapshot, UiLanguage, ViewKey,
};
use crate::extension_rules::ExtensionRules;
use crate::mail_document::{DocumentLook, PreparedDocument};
use crate::open_read::{OpenCause, marks_read};
use crate::pending_delete::adjacent_after_removed;
use crate::startup_selection::resolve_startup_selection;
use activity::Activity;
use adding_account::AddingAccount;
use columns::ListSort;
use composing::Composing;
use contacts::ContactsScreen;
use folding::FolderWork;
use help::HelpDialogs;
use list::ViewList;
use notices::Notices;
use overlays::Overlays;
use preferences::Preferences;
use reader::{LoadedBody, OpenReader, ReaderSlot};
use removals::Removals;
use restoring::Restoring;
use rules::Rules;
use search::ActiveSearch;
use selection::Selection;
use sending::Sending;
use sign_in::SignIns;

/// Most rows one `list_window` call returns.
pub const MAX_WINDOW_ROWS: usize = 500;

/// Facts about the host the state needs but cannot work out itself.
#[derive(Clone, Debug)]
pub struct AppConfig {
    /// Origin the mail documents are served from, without a trailing slash
    /// (`alcedo-mail://localhost`, or `http://alcedo-mail.localhost` on Windows).
    pub mail_origin: String,
    /// Running on demo data: the status bar says so, as GNOME's does.
    pub mock: bool,
    /// Whether the store held an account at start; without one the status bar
    /// says "No accounts" until the engine announces one.
    pub had_accounts: bool,
    /// The paid edition is installed, so "Get Pro" is not offered. The public
    /// desktop passes false.
    pub pro_installed: bool,
    /// The running app's version, as About shows it.
    pub version: String,
    /// The third-party licence notice is shipped with the app, so About has
    /// a row for it. False in a development run.
    pub has_third_party_licenses: bool,
    /// This run's key on chip photo addresses (`/avatar/…?k=`).
    pub avatar_key: crate::avatar_key::AvatarKey,
    /// The user's time zone by its IANA name (`Europe/Paris`), as the system
    /// names it: meeting invites show their times in it. `None` shows them in
    /// UTC, as GNOME does when it cannot tell.
    pub time_zone: Option<String>,
    /// The language the engine's text was set up in
    /// ([`crate::ui_language`]); the page shows its own text in it too.
    pub ui_language: UiLanguage,
}

/// Something the state's owner must do; the state itself does no I/O.
#[derive(Clone, Debug)]
pub enum Effect {
    /// Keep this document so the protocol handler can serve it under `key`
    /// (at `/msg/<message>?k=<key>`).
    StoreDocument {
        message: MessageId,
        key: String,
        document: PreparedDocument,
    },
    /// Keep this Markdown preview so the protocol handler can serve it under
    /// `key` (at `/preview/<composer>?k=<key>`), in place of the last one.
    StorePreview {
        composer: u32,
        key: String,
        document: PreparedDocument,
    },
    /// Keep these inline images so `/cid/<sha256>` can serve them.
    StoreInlineImages { images: Vec<CidInline> },
    /// Open an `http` or `https` link in the system browser.
    OpenExternal { url: String },
    /// Write the settings file. Boxed: far larger than the other effects.
    SaveSettings { settings: Box<SettingsDto> },
    /// Put this text on the clipboard.
    CopyText { text: String },
    /// Ask where to save this text and write it there; the answer comes back
    /// as [`AppState::text_file_saved`].
    SaveTextFile { file_name: String, text: String },
    /// Ask where to save a message's source (`file_name` suggested) and
    /// write its bytes there as they came from the server.
    SaveRawSource { file_name: String, bytes: RawBytes },
    /// Show the system's file dialog (pictures only when `images_only`, with
    /// `extensions` as the pictures' types); the answer comes back as
    /// [`AppState::files_picked`].
    PickFiles {
        composer: u32,
        images_only: bool,
        extensions: Vec<String>,
    },
    /// Read these files without blocking the window or the state's owner; the
    /// answer comes back as [`AppState::files_read`]. `inline` says they are
    /// pictures to show in the body.
    ReadFiles {
        composer: u32,
        inline: bool,
        paths: Vec<PathBuf>,
    },
    /// Start the pauses after which the message `composer` is saved: a short
    /// one for the file on this computer, a longer one for the Drafts folder
    /// ([`AppState::autosave_local`], [`AppState::autosave_imap`]). It
    /// replaces the pauses of any earlier call, so each change starts them over.
    AutosaveSoon { composer: u32 },
    /// Keep the message `composer` in the file that brings it back after a
    /// crash. Boxed: it can hold files.
    SaveLocalDraft {
        composer: u32,
        local: Box<crate::compose_draft_store::LocalDraft>,
    },
    /// Remove the file that brings the message `composer` back.
    ClearLocalDraft { composer: u32 },
    /// Hold the message being sent for `seconds`, then call
    /// [`AppState::send_delay_elapsed`] with `send`.
    HoldSend { send: u32, seconds: u32 },
    /// Remove these drafts of an earlier session, restored or discarded.
    ForgetRecoveredDrafts {
        drafts: Vec<crate::compose_draft_store::RecoveredDraft>,
    },
    /// Open the window of the message `composer`, named `title`, or bring
    /// it forward when it is open. Its page shows the composer from the
    /// snapshot and the patches, as the main window's does.
    ShowComposerWindow { composer: u32, title: String },
    /// Close the window of the message `composer`, which has left it.
    CloseComposerWindow { composer: u32 },
    /// Open the window of the mail `message`, named `title`, or bring it
    /// forward when it is open. Its page shows the reader from
    /// `Snapshot::message_windows`.
    ShowMessageWindow { message: MessageId, title: String },
    /// Close the window of the mail `message`, which has left the store or
    /// whose window was closed (nothing is asked first).
    CloseMessageWindow { message: MessageId },
    /// Close the app.
    Quit,
    /// Run the browser sign-in `sign_in` of `email` with `provider`, on a
    /// task of its own; its end comes back as [`AppState::sign_in_finished`].
    /// At most one runs per `place`; places run side by side.
    StartSignIn {
        sign_in: u32,
        place: crate::contract::SignInPlace,
        provider: alcedo_core::OAuthProvider,
        email: String,
    },
    /// Stop the browser sign-in `sign_in`: its flow and local listener go.
    CancelSignIn { sign_in: u32 },
    /// Show the system's file dialog for one picture, the photo of the
    /// account page `page`; the answer comes back as
    /// [`AppState::set_avatar_from_path`].
    PickAvatar { page: u32 },
    /// Read the picture at `path` and crop it as a chip photo
    /// (`crate::avatar_rules`), without blocking; the answer comes back as
    /// [`AppState::avatar_prepared`] with `page` and `pick`.
    PrepareAvatar { page: u32, pick: u32, path: PathBuf },
    /// Show the system's file dialog for an OpenPGP secret key over the
    /// account page `page`, then read the file off this task
    /// ([`crate::key_file::read_key_file`]); the text comes back as
    /// [`AppState::pgp_key_file_read`] with `page` and `pick`, never through
    /// an effect or the webview.
    PickKeyFile { page: u32, pick: u32 },
    /// Show the help window at `place` in `theme`, or move the open one
    /// there and bring it forward.
    OpenHelp {
        place: crate::contract::HelpPlace,
        theme: crate::contract::ThemeName,
    },
    /// The theme changed while help was open: load it again in `theme`, at
    /// the section it shows (`place` when it shows none), without bringing
    /// it forward.
    ReloadHelp {
        place: crate::contract::HelpPlace,
        theme: crate::contract::ThemeName,
    },
    /// Ask the operating system for something (the tray, a notification,
    /// the badge, the main window, an attachment's app or dialog). The
    /// desktop carries it out through its platform seams.
    Platform(desktop::PlatformCall),
    /// Hand `payload` to the host side of the extension `extension` (the
    /// desktop's `HostExtension` of that name), and to no other.
    Extension {
        extension: String,
        payload: serde_json::Value,
    },
}

/// What one event or intent caused, in the order it should happen.
#[derive(Debug, Default)]
pub struct Outcome {
    pub commands: Vec<UiCommand>,
    pub patches: Vec<PatchKind>,
    pub effects: Vec<Effect>,
}

impl Outcome {
    fn patch(&mut self, patch: PatchKind) {
        self.patches.push(patch);
    }

    /// Add what `later` caused after what is here.
    fn append(&mut self, later: Outcome) {
        self.commands.extend(later.commands);
        self.patches.extend(later.patches);
        self.effects.extend(later.effects);
    }
}

/// Why an intent was refused. The front end only sends what it was shown, so
/// these mean a stale screen or a bug, not a user mistake.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum IntentError {
    #[error("no such folder")]
    UnknownFolder,
    #[error("no such account")]
    UnknownAccount,
    #[error("message is not in the list on screen")]
    UnknownMessage,
    #[error("the open message has no such attachment")]
    UnknownAttachment,
    #[error("links with scheme {scheme:?} are not opened")]
    LinkSchemeRefused { scheme: String },
    #[error("not a valid link")]
    InvalidLink,
    #[error("no sender address of the open message given")]
    NoSenderAddress,
    #[error("no such action")]
    UnknownAction,
    #[error("not a date")]
    InvalidDate,
    #[error("this folder does not allow that")]
    FolderNotAllowed,
    #[error("that column cannot be changed like that")]
    ColumnNotAllowed,
    #[error("the search is too long")]
    QueryTooLong,
    #[error("no such composer")]
    UnknownComposer,
    #[error("no such contact group")]
    UnknownGroup,
    #[error("no such snippet")]
    UnknownSnippet,
    #[error("that snippet editor is not open")]
    NoSnippetDialog,
    #[error("this account does not sign in in the browser")]
    NotBrowserSignIn,
    #[error("that add-account dialog is not open")]
    NoAddAccountDialog,
    #[error("that preferences window is not open")]
    NoPreferencesWindow,
    #[error("that account page is not open")]
    NoAccountPage,
    #[error("that From address dialog is not open")]
    NoIdentityDialog,
    #[error("that account has no such From address")]
    UnknownIdentity,
    #[error("that signature dialog is not open")]
    NoSignatureDialog,
    #[error("that passphrase dialog is not open")]
    NoPassphraseDialog,
    #[error("setting {key} is out of range")]
    SettingOutOfRange { key: &'static str },
    #[error("setting {key} is not a value it may take")]
    SettingNotValid { key: &'static str },
    /// The screen that sends this is not built yet (Phase 5 builds them one
    /// task at a time); nothing on screen can send it.
    #[error("{what} is not built yet")]
    NotYet { what: &'static str },
    #[error("the Contacts pane is not open")]
    NoContactsPane,
    #[error("that rules dialog or rule editor is not open")]
    NoRulesDialog,
    #[error("no such contact")]
    UnknownContact,
    #[error("no such rule")]
    UnknownRule,
    /// Holds the name only (cut to a few dozen characters), never the
    /// payload, so a log of the error shows no more.
    #[error("no extension named {name:?}")]
    UnknownExtension { name: String },
    #[error("the extension request is larger than allowed")]
    ExtensionPayloadTooLarge,
    #[error("the extension refused the request: {0}")]
    ExtensionRefused(#[from] crate::extension_rules::ExtensionRefusal),
    #[error("no such extension view")]
    UnknownExtensionView,
    #[error("no such extension page")]
    UnknownExtensionTab,
    #[error("the sidebar section title is too long")]
    SectionTitleTooLong,
    /// Holds the action cut short, never more.
    #[error("no space {id:?}")]
    UnknownSpace { id: String },
}

pub struct AppState {
    config: AppConfig,
    settings: SettingsDto,
    /// In the order the engine announced them.
    accounts: Vec<Account>,
    folders: HashMap<AccountId, Vec<Folder>>,
    /// The address book and the people written to, for the search field and
    /// the recipient fields.
    contacts: Vec<Contact>,
    groups: Vec<ContactGroup>,
    sent_recipients: Vec<Address>,
    /// `(inbox, total)` unread per account, from the engine.
    unread: HashMap<AccountId, (u32, u32)>,
    view: ViewKey,
    list: ViewList,
    sort: ListSort,
    selection: Selection,
    /// Conversations opened this session, in conversation mode.
    expanded: HashSet<ThreadId>,
    reader: Option<OpenReader>,
    /// The messages open in a window of their own, each with its own body and
    /// per-message state, keyed like the main reader by the message.
    window_readers: HashMap<MessageId, OpenReader>,
    removals: Removals,
    restoring: Restoring,
    overlays: Overlays,
    /// The view whose first list from the engine has not arrived. An empty one
    /// may come before the fetch finishes and proves nothing.
    awaiting_list: Option<ViewKey>,
    /// The shape of the last list an extension sent for its own view: flat or
    /// grouped, whatever the setting (see [`Self::shown_list_mode`]).
    extension_list_mode: Option<(ExtensionListId, MessageListMode)>,
    /// The search was just cleared: the first row of the folder it returns to
    /// is opened without marking it read, as a search's own result is.
    left_search: bool,
    /// Senders whose remote images always load (normalised lower case).
    remote_senders: HashSet<String>,
    /// Messages whose remote images the user loaded this session.
    remote_allowed: HashSet<MessageId>,
    /// The system asks for dark colours (the page's answer; `color-scheme:
    /// system` follows it).
    system_dark: bool,
    sync_status: Option<String>,
    last_sync: Option<DateTime<Utc>>,
    auth_required: HashMap<AccountId, String>,
    auth_banner: auth_banner::ShownBanner,
    /// The folder restored from settings, until the engine shows it exists.
    /// Stored by id, which a later start (a new database, another mock
    /// fixture, a folder deleted elsewhere) may no longer know.
    restoring_folder: Option<FolderId>,
    folder_work: FolderWork,
    /// Set while search results are on screen: `view` is then
    /// [`ViewKey::Search`], or an extension view filled by a saved search.
    search: Option<ActiveSearch>,
    /// See [`crate::contract::SearchDto::text_revision`].
    search_text_revision: u32,
    notices: Notices,
    activity: Activity,
    composing: Composing,
    sending: Sending,
    /// The first and the latest time the state was handed, and the user's
    /// offset then. The state reads no clock: these are what it was told.
    started_at: Option<DateTime<Utc>>,
    latest_at: Option<DateTime<Utc>>,
    zone: FixedOffset,
    /// Accounts whose network failure has been toasted since their last good
    /// sync, so one outage shows once.
    network_error_toasted: HashSet<Option<AccountId>>,
    /// The last-sync caption as last sent, to resend it only when it changes.
    last_sync_shown: String,
    sign_ins: SignIns,
    adding_account: AddingAccount,
    preferences: Preferences,
    /// The Contacts pane and its dialogs (the address book itself is
    /// `contacts` and `groups`).
    contacts_screen: ContactsScreen,
    rules: Rules,
    help: HelpDialogs,
    /// The account switcher as last sent.
    shown_picker: account_picker::ShownPicker,
    folder_pane: folder_pane::FolderPane,
    /// The desktop's tray, badge, notifications, launch, attachments,
    /// network and main window (Phase 6).
    desktop: desktop::Desktop,
    /// Phase 7's areas: each keeps its own part, by message where it is per
    /// message, and reads it once its task builds it.
    #[allow(dead_code, reason = "task 7.3 reads it")]
    pgp_keys: pgp_keys::PgpKeys,
    #[allow(dead_code, reason = "task 7.5 reads it")]
    reader_pgp: reader_pgp::ReaderPgp,
    raw_source: raw_source::RawSource,
    invites: invites::Invites,
    #[allow(dead_code, reason = "task 7.6 reads it")]
    extras: reader_extras::ReaderExtras,
    /// The extensions' rules, and what of theirs the screen last showed.
    extensions: extensions::Extensions,
    /// The documents the extensions show in frames, served by the desktop.
    extension_documents: extension_documents::ExtensionDocuments,
    spaces: spaces::Spaces,
}

impl AppState {
    #[expect(clippy::too_many_lines)]
    pub fn new(config: AppConfig, mut settings: SettingsDto) -> Self {
        // No account or folder is known yet, so a folder saved by account and
        // path is waited for, and its account is the chosen one.
        let last = settings.last_folder.clone();
        let last = last.unwrap_or(LastFolder::Everything);
        let start = resolve_startup_selection(&last, settings.last_account, &[], &HashMap::new());
        settings.last_account = start.account;
        let mut state = Self {
            view: start.view,
            restoring_folder: match start.view {
                ViewKey::Folder { id } => Some(id),
                ViewKey::Everything | ViewKey::Search | ViewKey::Extension { .. } => None,
            },
            folder_work: FolderWork::restoring(start.pending_restore),
            config,
            sort: ListSort::saved(&settings),
            settings,
            accounts: Vec::new(),
            folders: HashMap::new(),
            contacts: Vec::new(),
            groups: Vec::new(),
            sent_recipients: Vec::new(),
            unread: HashMap::new(),
            list: ViewList::default(),
            selection: Selection::default(),
            expanded: HashSet::new(),
            reader: None,
            window_readers: HashMap::new(),
            removals: Removals::default(),
            restoring: Restoring::default(),
            overlays: Overlays::default(),
            awaiting_list: None,
            extension_list_mode: None,
            left_search: false,
            remote_senders: HashSet::new(),
            remote_allowed: HashSet::new(),
            system_dark: false,
            sync_status: None,
            last_sync: None,
            auth_required: HashMap::new(),
            auth_banner: auth_banner::ShownBanner::default(),
            search: None,
            search_text_revision: 0,
            notices: Notices::default(),
            activity: Activity::default(),
            composing: Composing::default(),
            sending: Sending::default(),
            started_at: None,
            latest_at: None,
            zone: Utc.fix(),
            network_error_toasted: HashSet::new(),
            last_sync_shown: String::new(),
            sign_ins: SignIns::default(),
            adding_account: AddingAccount::default(),
            preferences: Preferences::default(),
            contacts_screen: ContactsScreen::default(),
            rules: Rules::default(),
            help: HelpDialogs::default(),
            shown_picker: account_picker::ShownPicker::default(),
            folder_pane: folder_pane::FolderPane::default(),
            desktop: desktop::Desktop::default(),
            pgp_keys: pgp_keys::PgpKeys::default(),
            reader_pgp: reader_pgp::ReaderPgp::default(),
            raw_source: raw_source::RawSource::default(),
            invites: invites::Invites::default(),
            extras: reader_extras::ReaderExtras::default(),
            extensions: extensions::Extensions::default(),
            extension_documents: extension_documents::ExtensionDocuments::default(),
            spaces: spaces::Spaces::default(),
        };
        // What the first snapshot holds is not news to send.
        state.shown_picker.0 = state.account_picker_dto();
        state.folder_pane.shown = Some(state.folder_pane_dto());
        state
    }

    /// The state with the app's extension rules, before anything is shown.
    pub fn with_extension_rules(mut self, rules: Vec<Box<dyn ExtensionRules + Send>>) -> Self {
        self.extensions = extensions::Extensions::new(rules);
        spaces::mark_sent(&mut self);
        self
    }

    pub fn settings(&self) -> &SettingsDto {
        &self.settings
    }

    /// Ask the engine for the list of the view restored from settings. Folder
    /// ids are not checked here: folders may not have arrived yet.
    pub fn start(&mut self) -> Outcome {
        let mut out = Outcome::default();
        self.awaiting_list = Some(self.view);
        out.commands.extend(self.select_command(self.view));
        out
    }

    pub fn snapshot<Tz: TimeZone>(&self, seq: u64, now: &DateTime<Tz>) -> Snapshot {
        Snapshot {
            seq,
            accounts: self.account_dtos(),
            folder_trees: self.folder_tree_dtos(),
            extension_rows: extensions::rows(self),
            unread: self.unread_dtos(),
            view: self.view,
            list: self.list_meta(),
            reader: self.reader_dto(now),
            status: self.status_dto(),
            auth_required: self.auth_dtos(),
            auth_banner: self.auth_banner_dto(),
            settings: Box::new(self.settings.clone()),
            appearance: Box::new(appearance::appearance(self)),
            ui_language: self.config.ui_language,
            toasts: self.toasts(),
            confirm: self.confirm_dto(),
            picker: self.picker_dto(),
            menu: self.menu_dto(),
            folder_editor: self.folder_editor_dto(),
            palette: self.palette_dto(),
            activity: self.activity_dto(),
            composer: self.composer_dto(),
            windows: self.window_dtos(),
            actions: action_dtos(&Overrides::saved(
                &self.settings.keyboard_shortcut_overrides,
            )),
            sign_ins: self.sign_ins_dto(),
            add_account: self.add_account_dto().map(Box::new),
            preferences: self.preferences_dto().map(Box::new),
            contacts: self.contacts_dto(),
            rules: Box::new(self.rules_dto()),
            shortcuts: self.shortcuts_dto(),
            about: self.about_dto(),
            account_picker: self.account_picker_dto(),
            folder_pane: self.folder_pane_dto(),
            message_windows: self.message_window_dtos(now),
            source_viewer: raw_source::dto(self),
            spaces: Box::new(self.spaces_dto()),
        }
    }

    /// Rows `start..start + len` of `view` (at most [`MAX_WINDOW_ROWS`]). A
    /// window for a view no longer on screen comes back empty, with the
    /// current view, so the front end can tell it is stale.
    pub fn list_window<Tz: TimeZone>(
        &self,
        view: ViewKey,
        start: u32,
        len: u32,
        now: &DateTime<Tz>,
    ) -> ListWindow {
        let rows = if view == self.view {
            let names = self.row_names();
            self.list
                .window(start as usize, (len as usize).min(MAX_WINDOW_ROWS))
                .iter()
                .map(|envelope| self.row_dto(envelope, &names, now))
                .collect()
        } else {
            Vec::new()
        };
        ListWindow {
            view: self.view,
            version: self.list.version(),
            total: self.list.len() as u32,
            start,
            rows,
        }
    }

    pub fn apply_event<Tz: TimeZone>(&mut self, event: SyncEvent, now: &DateTime<Tz>) -> Outcome {
        self.take_time(now);
        let mut out = events::apply(self, event, now);
        self.refresh_areas(&mut out);
        out
    }

    pub fn apply_intent<Tz: TimeZone>(
        &mut self,
        intent: Intent,
        now: &DateTime<Tz>,
    ) -> Result<Outcome, IntentError> {
        self.take_time(now);
        let mut out = intents::apply(self, intent, now)?;
        self.refresh_areas(&mut out);
        Ok(out)
    }

    /// Something the operating system told the desktop app: a tray click, a
    /// notification button, a second launch, the network, the main window.
    pub fn platform_event<Tz: TimeZone>(
        &mut self,
        event: desktop::PlatformEvent,
        now: &DateTime<Tz>,
    ) -> Outcome {
        self.take_time(now);
        let mut out = Outcome::default();
        desktop::platform_event(self, event, &mut out);
        self.refresh_areas(&mut out);
        out
    }

    /// Redraw what depends on many things (the banner, Preferences, the
    /// Phase 5 areas), sending a patch only for what changed; then the log.
    fn refresh_areas(&mut self, out: &mut Outcome) {
        // First: what its hooks ask for is drawn by the refreshes below.
        sending::settle_handovers(self, out);
        extensions::reader_changed(self, out);
        extensions::settle_facts(self, out);
        spaces::settle(self, out);
        auth_banner::refresh(self, out);
        preferences::refresh(self, out);
        pgp_keys::settle(self);
        contacts::refresh(self, out);
        rules::refresh(self, out);
        help::refresh(self, out);
        account_picker::refresh(self, out);
        folder_pane::refresh(self, out);
        desktop::refresh(self, out);
        activity::flush(self, out);
    }

    /// Remember when this call happened and in which time zone, for what the
    /// state writes down (the log's times, the last sync's age).
    fn take_time<Tz: TimeZone>(&mut self, now: &DateTime<Tz>) {
        let at = now.to_utc();
        self.started_at.get_or_insert(at);
        self.latest_at = Some(at);
        self.zone = now.offset().fix();
    }

    fn utc_now(&self) -> DateTime<Utc> {
        self.latest_at.unwrap_or_default()
    }

    /// The setting: how the engine is asked for lists.
    fn list_mode(&self) -> MessageListMode {
        self.settings.message_list_mode.into()
    }

    /// How the list on screen is arranged. The setting, except in an
    /// extension's own list, which keeps the shape the extension sent (as
    /// GNOME): a flat list stays one row per message in conversation mode.
    fn shown_list_mode(&self) -> MessageListMode {
        match (self.view, self.extension_list_mode) {
            (ViewKey::Extension { id }, Some((list, mode)))
                if id == list && self.search.is_none() =>
            {
                mode
            }
            _ => self.list_mode(),
        }
    }

    /// The engine command that lists `view`; none for a view the extension
    /// fills itself.
    fn select_command(&self, view: ViewKey) -> Option<UiCommand> {
        let mode = self.list_mode();
        Some(match view {
            ViewKey::Everything => UiCommand::SelectUnifiedInbox { mode },
            ViewKey::Folder { id } => UiCommand::SelectFolder {
                folder: id,
                mode,
                sync: true,
            },
            ViewKey::Search => self.search_command(),
            // Only a view filled by a saved search has a search to run.
            ViewKey::Extension { .. } => {
                return self.search.as_ref().map(|_| self.search_command());
            }
        })
    }

    /// Ask for the view's list again from the store, without a server sync.
    fn reselect_command(&self) -> Option<UiCommand> {
        Some(match self.select_command(self.view)? {
            UiCommand::SelectFolder { folder, mode, .. } => UiCommand::SelectFolder {
                folder,
                mode,
                sync: false,
            },
            command => command,
        })
    }

    /// Whether the view lists the messages of this folder. A search may hold
    /// any of them, so a message Undo brings back returns to the results.
    fn view_covers(&self, folder: FolderId) -> bool {
        if self.search.is_some() {
            return true;
        }
        match self.view {
            ViewKey::Everything => self.is_inbox(folder),
            ViewKey::Folder { id } => id == folder,
            ViewKey::Search => true,
            // The extension chooses its list's messages.
            ViewKey::Extension { .. } => false,
        }
    }

    fn folder(&self, id: FolderId) -> Option<&Folder> {
        self.folders
            .values()
            .flatten()
            .find(|folder| folder.id == id)
    }

    fn account_folders(&self, account: AccountId) -> &[Folder] {
        self.folders.get(&account).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Server paths of the account's folded folders.
    fn collapsed_paths(&self, account: AccountId) -> HashSet<String> {
        self.settings
            .collapsed_folders
            .iter()
            .filter(|folder| folder.account == account)
            .map(|folder| folder.path.clone())
            .collect()
    }

    /// Every account's inbox that can be opened.
    fn inbox_folders(&self) -> impl Iterator<Item = &Folder> {
        self.folders
            .values()
            .flatten()
            .filter(|folder| folder.selectable && folder.special == SpecialUse::Inbox)
    }

    /// The account of the folder on screen, else the first one.
    fn account_on_screen(&self) -> Option<AccountId> {
        match self.view {
            ViewKey::Folder { id } => self.folder(id).map(|folder| folder.account_id),
            ViewKey::Everything | ViewKey::Search | ViewKey::Extension { .. } => None,
        }
        .or_else(|| self.ordered_accounts().first().map(|account| account.id))
    }

    fn is_inbox(&self, id: FolderId) -> bool {
        self.folder(id)
            .is_some_and(|folder| folder.special == SpecialUse::Inbox)
    }

    /// The look of a Markdown preview: the reader's colours at the editor's
    /// text size, as GNOME's preview.
    fn preview_look(&self) -> DocumentLook {
        DocumentLook {
            font_px: i32::from(self.settings.editor_font_size),
            ..self.look()
        }
    }

    fn look(&self) -> DocumentLook {
        DocumentLook {
            paint: canvas_paint(&self.settings, self.system_dark),
            density: self.settings.list_density,
            font_px: i32::from(self.settings.reader_font_size),
        }
    }

    fn allows_remote_images(&self, envelope: &Envelope, body: Option<&LoadedBody>) -> bool {
        should_load_remote_images(
            self.settings.load_remote_images,
            self.remote_allowed.contains(&envelope.id)
                || body.is_some_and(|body| body.engine_allows_remote),
            &envelope.from,
            &self.remote_senders,
        )
    }

    /// Show `id` in the reader: ask the engine for its body, warm up the next
    /// row's body, and mark it read unless `cause` says not to (the GNOME app
    /// does the same on open).
    fn open_message<Tz: TimeZone>(
        &mut self,
        id: MessageId,
        cause: OpenCause,
        now: &DateTime<Tz>,
        out: &mut Outcome,
    ) {
        if self.list.find(id).is_none() {
            return;
        }
        // A draft is written in the composer, not read; only a pick opens it.
        if drafting::is_draft_row(self, id) {
            if self.reader.take().is_some() {
                out.patch(PatchKind::Reader { reader: None });
            }
            if matches!(cause, OpenCause::Picked) {
                drafting::open_chosen(self, id, out);
            }
            out.patch(PatchKind::ListChanged {
                list: self.list_meta(),
            });
            return;
        }
        // A mail opened behind the composer has not been seen.
        let marks = marks_read(cause) && !self.composing.is_shown();
        self.reader = Some(OpenReader {
            unpicked: !marks,
            ..OpenReader::new(id)
        });
        out.commands.push(UiCommand::OpenMessage(id));
        if let Some(next) = self.list.neighbour_of(id) {
            out.commands.push(UiCommand::PrefetchMessage(next));
        }
        if marks {
            self.mark_seen(id, out);
        }
        out.patch(PatchKind::ListChanged {
            list: self.list_meta(),
        });
        out.patch(PatchKind::Reader {
            reader: self.reader_dto(now),
        });
        out.patch(PatchKind::Status {
            status: self.status_dto(),
        });
    }

    /// Mark an unread listed message read. False when there was none to mark.
    fn mark_seen(&mut self, id: MessageId, out: &mut Outcome) -> bool {
        if self.list.find(id).is_none_or(|envelope| envelope.seen) {
            return false;
        }
        self.list.edit(id, |envelope| envelope.seen = true);
        out.commands.push(UiCommand::SetFlag {
            id,
            seen: Some(true),
            flagged: None,
        });
        true
    }

    /// The user chose rows. If that is the message search showed by itself and
    /// it was open already, only now is it read.
    fn pick_open_message<Tz: TimeZone>(
        &mut self,
        chosen: &[MessageId],
        now: &DateTime<Tz>,
        out: &mut Outcome,
    ) {
        let single = self.selection.single();
        let Some(reader) = self.reader.as_mut().filter(|reader| {
            reader.unpicked && single == Some(reader.id) && chosen.contains(&reader.id)
        }) else {
            return;
        };
        reader.unpicked = false;
        let id = reader.id;
        if self.mark_seen(id, out) {
            out.patch(PatchKind::Reader {
                reader: self.reader_dto(now),
            });
        }
    }

    /// Bring the reader in line with the selection, as the GNOME window does:
    /// one selected row is opened (and marked read), several show a
    /// placeholder and none leaves it empty.
    fn show_selection<Tz: TimeZone>(&mut self, now: &DateTime<Tz>, out: &mut Outcome) {
        match self.selection.single() {
            Some(id) if self.open_id() != Some(id) => {
                return self.open_message(id, OpenCause::Picked, now, out);
            }
            Some(_) => {}
            // A reply folded into its conversation stays in the reader.
            None if self.is_open_folded() => {}
            None => {
                if self.reader.take().is_some() {
                    out.patch(PatchKind::Reader { reader: None });
                }
            }
        }
        out.patch(PatchKind::ListChanged {
            list: self.list_meta(),
        });
        out.patch(PatchKind::Status {
            status: self.status_dto(),
        });
    }

    /// Take rows out of the list at once and move to the neighbouring row, as
    /// a delete or a move does.
    fn drop_rows<Tz: TimeZone>(
        &mut self,
        ids: &HashSet<MessageId>,
        now: &DateTime<Tz>,
        out: &mut Outcome,
    ) {
        let rows: Vec<MessageId> = self.list.ids().collect();
        let next = adjacent_after_removed(&rows, ids);
        self.restoring
            .release(&ids.iter().copied().collect::<Vec<_>>());
        message_windows::messages_left(self, ids, out);
        self.list.retain(|envelope| !ids.contains(&envelope.id));
        self.drop_unlisted_selection();
        if self.selection.is_empty()
            && let Some(next) = next
        {
            self.selection.replace(&[next]);
        }
        self.list.touch();
        self.show_selection(now, out);
    }

    /// After the rows changed: drop selected rows that left the list, select
    /// the first row when nothing is selected (as GNOME does), and tell the
    /// front end.
    fn settle_list<Tz: TimeZone>(&mut self, now: &DateTime<Tz>, out: &mut Outcome) {
        self.drop_unlisted_selection();
        if self.selection.is_empty()
            && !self.is_open_folded()
            // The saved folder is still to come; opening a mail here would
            // mark it read in a view the user did not leave.
            && !self.folder_work.is_restore_pending()
            && let Some(first) = self.list.get(0).map(|envelope| envelope.id)
        {
            self.selection.replace(&[first]);
            if self.open_id() != Some(first) {
                let left_search = std::mem::take(&mut self.left_search);
                let of_search = self.search.is_some() || left_search;
                let cause = OpenCause::FirstRow { of_search };
                return self.open_message(first, cause, now, out);
            }
        }
        self.show_selection(now, out);
    }

    /// Forget selected rows that are no longer in the list.
    fn drop_unlisted_selection(&mut self) {
        let list = &self.list;
        self.selection
            .retain_listed(|id| list.position(id).is_some());
    }

    /// The message in the reader.
    fn open_id(&self) -> Option<MessageId> {
        self.reader.as_ref().map(|reader| reader.id)
    }

    fn is_open_folded(&self) -> bool {
        self.open_id().is_some_and(|id| self.list.is_folded(id))
    }

    /// The selected messages, in list order.
    fn selected_rows(&self) -> Vec<&Envelope> {
        let mut rows: Vec<usize> = self
            .selection
            .ids()
            .iter()
            .filter_map(|id| self.list.position(*id))
            .collect();
        rows.sort_unstable();
        rows.into_iter()
            .filter_map(|row| self.list.get(row))
            .collect()
    }

    /// The reader showing `id`: the main one, else the one in a window of
    /// its own. Every per-message rule goes through here (or
    /// [`Self::reader_of_mut`]), never through "the open reader".
    fn reader_of(&self, id: MessageId) -> Option<&OpenReader> {
        self.reader
            .as_ref()
            .filter(|reader| reader.id == id)
            .or_else(|| self.window_readers.get(&id))
    }

    fn reader_of_mut(&mut self, id: MessageId) -> Option<&mut OpenReader> {
        let Self {
            reader,
            window_readers,
            ..
        } = self;
        reader
            .as_mut()
            .filter(|reader| reader.id == id)
            .or_else(|| window_readers.get_mut(&id))
    }

    /// Every reader showing `id`, the main one first (the same message can be
    /// in the main window and in a window of its own).
    fn readers_of_mut(&mut self, id: MessageId) -> impl Iterator<Item = &mut OpenReader> {
        self.reader
            .as_mut()
            .filter(|reader| reader.id == id)
            .into_iter()
            .chain(self.window_readers.get_mut(&id))
    }

    /// Make new documents for the open messages (the main reader's and each
    /// window's) if remote images or the look changed, and tell the front end
    /// their new addresses.
    fn refresh_document<Tz: TimeZone>(&mut self, now: &DateTime<Tz>, out: &mut Outcome) {
        let mut windows: Vec<MessageId> = self.window_readers.keys().copied().collect();
        windows.sort_by_key(|id| id.0);
        let slots: Vec<ReaderSlot> = self
            .reader
            .iter()
            .map(|_| ReaderSlot::Main)
            .chain(windows.into_iter().map(ReaderSlot::Window))
            .collect();
        let mut stored = HashSet::new();
        for slot in slots {
            self.refresh_slot_document(slot, &mut stored, now, out);
        }
    }

    fn refresh_slot_document<Tz: TimeZone>(
        &mut self,
        slot: ReaderSlot,
        stored: &mut HashSet<(MessageId, String)>,
        now: &DateTime<Tz>,
        out: &mut Outcome,
    ) {
        let Some(id) = self.slot_id(slot) else {
            return;
        };
        let Some(envelope) = self.envelope_of(slot) else {
            return;
        };
        let body = self
            .slot_reader(slot)
            .and_then(|reader| reader.body.as_ref());
        let allow_remote = self.allows_remote_images(envelope, body);
        let look = self.look();
        let origin = self.config.mail_origin.clone();
        let Some(reader) = self.slot_reader_mut(slot) else {
            return;
        };
        let Some(new) = reader.refresh_document(allow_remote, &look, &origin) else {
            return;
        };
        // The same message in two places shares one document.
        if stored.insert((id, new.key.clone())) {
            out.effects.push(Effect::StoreDocument {
                message: id,
                key: new.key,
                document: new.document,
            });
        }
        self.patch_slot(slot, now, out);
    }
}
