//! The Preferences window and the account page inside it: what they show
//! and what the page sends. The window's own actions (other than open,
//! close and the account page) are one [`PreferencesAction`] inside
//! `Intent::Preferences`; tasks 5.5, 5.7 and 5.15 grow it here. No type here holds a
//! password, a token or a photo's bytes: the photo is served by address, and
//! typed passwords cross from the webview to Rust only, inside
//! [`FormSecret`], when Save is pressed.

use alcedo_core::{AccountId, IdentityId, SnippetId};
use serde::{Deserialize, Serialize};

use super::accounts::{AccountFormField, DialogToastDto, FormSecret, SmtpSecurityChoice};
use super::dto::{BodyFormat, ConfirmDto, InlineImageDto};
use super::help::{HelpTopic, ShortcutGroupDto};
use super::pgp::AccountPgpDto;
use super::settings::SettingChange;

/// A tab of the Preferences window, in GNOME's page order. A tab shows only
/// once its task lists it in `PreferencesDto::tabs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PreferencesTab {
    General,
    Appearance,
    Composing,
    Privacy,
    Accounts,
    Contacts,
    Keyboard,
}

/// One action in the Preferences window, other than opening and closing it
/// and the account page (those have intents of their own).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PreferencesAction {
    /// A tab of the tab bar.
    ShowTab { tab: PreferencesTab },
    /// An extension's tab, by its [`ExtensionTabDto::id`].
    ShowExtensionTab { id: String },
    /// A row's control changed its setting. Rust checks it as
    /// `Intent::SetSetting` does, and says in the window why it refused one.
    Set { change: SettingChange },
    /// The search field's text.
    Search { query: String },
    /// A search result: its tab opens at its row. `result` counts the
    /// results shown, from the top.
    OpenSearchResult { result: u32 },
    /// A Keyboard row: the question that takes the next key for `action`.
    CaptureShortcut { action: String },
    /// The key pressed while that question is open, as the browser saw it;
    /// Rust makes the accelerator (Escape cancels, Backspace goes back to
    /// the default).
    CapturedKey { key: KeyPressDto },
    /// The question's Cancel.
    CancelCapture,
    /// "Restore Defaults" on the Keyboard tab: asks first.
    RestoreShortcuts,
    /// The answer to the window's question `question`.
    AnswerQuestion { question: u32, accept: bool },
    /// "Add Snippet" (`None`) or a snippet row: the snippet editor.
    OpenSnippet {
        #[cfg_attr(feature = "ts", ts(type = "string | null"))]
        snippet: Option<SnippetId>,
    },
    /// Save in the snippet editor `dialog`.
    SaveSnippet {
        dialog: u32,
        name: String,
        format: BodyFormat,
        body: String,
    },
    /// The trash button on a snippet's row. GNOME's editor has no Delete.
    DeleteSnippet {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        snippet: SnippetId,
    },
    /// Cancel, Escape or the close button of the snippet editor.
    CloseSnippet { dialog: u32 },
}

/// A key press as the browser reported it (`KeyboardEvent`): the key's
/// value and the modifiers held. Rust decides what it means.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct KeyPressDto {
    /// `KeyboardEvent.key`.
    pub key: String,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// The Super, Windows or Command key.
    pub meta: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PreferencesTabDto {
    pub tab: PreferencesTab,
    pub label: String,
}

/// The Preferences window, while it is open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PreferencesDto {
    /// Grows with each opening.
    pub id: u32,
    pub labels: PreferencesLabels,
    /// The tabs there are. With one, the window shows no tab bar, as a
    /// libadwaita preferences dialog with one page.
    pub tabs: Vec<PreferencesTabDto>,
    pub tab: PreferencesTab,
    /// The shown tab's groups, top to bottom; empty on Accounts, which has
    /// its own list.
    pub groups: Vec<PreferencesGroupDto>,
    /// The Snippets group, drawn under the Composing tab's groups; none on
    /// the other tabs.
    pub snippets: Option<SnippetsGroupDto>,
    /// The snippet editor, while it is open over the tab.
    pub snippet_dialog: Option<SnippetDialogDto>,
    /// The Accounts tab's list.
    pub accounts: Vec<AccountRowDto>,
    /// The account page, when one is open over the list.
    pub page: Option<AccountSettingsDto>,
    /// "Save changes to …?", asked before leaving a changed account page.
    pub question: Option<ConfirmDto>,
    /// "Remove account?", asked after Remove Account on the account page.
    pub remove_question: Option<ConfirmDto>,
    /// The window's own toast.
    pub toast: Option<DialogToastDto>,
    /// The Keyboard tab, while it is shown.
    pub keyboard: Option<KeyboardTabDto>,
    /// The search, while its field holds text: the results take the place
    /// of the tab and its bar.
    pub search: Option<PreferencesSearchDto>,
    /// The row a search result opened, to scroll to and give the keyboard.
    pub reveal: Option<RevealDto>,
    /// The extensions' pages, after the built-in tabs.
    pub extension_tabs: Vec<ExtensionTabDto>,
    /// The extension page shown in place of `tab`, by its id.
    pub extension_tab: Option<String>,
    /// What the extension asked its page shown to bring forward, when it
    /// opened the page itself; handed to the page's component.
    pub extension_focus: Option<ExtensionFocusDto>,
    /// The extensions' groups on `tab`, after `groups`.
    pub extension_groups: Vec<ExtensionGroupDto>,
}

/// A group an extension adds to a built-in tab. It is the web component the
/// extension `extension` registered as `group`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ExtensionGroupDto {
    /// `<extension>:<group>`, unique in the window.
    pub id: String,
    pub extension: String,
    pub group: String,
}

/// The focus an extension opened its own page with. Opaque to the app: the
/// extension's page reads it. `number` grows with each opening, so the same
/// focus asked for twice is seen twice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ExtensionFocusDto {
    pub number: u32,
    pub focus: String,
}

/// A Preferences tab an extension adds. Its page is the web component the
/// extension `extension` registered as `page`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ExtensionTabDto {
    /// `<extension>:<page>`, unique in the window.
    pub id: String,
    pub extension: String,
    pub page: String,
    pub title: String,
    pub icon: String,
}

/// GNOME's Keyboard page: a row per changeable key, by category.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct KeyboardTabDto {
    pub groups: Vec<ShortcutGroupDto>,
    /// "Restore Defaults".
    pub restore: String,
    /// "Set shortcut", while it waits for a key.
    pub capture: Option<ShortcutCaptureDto>,
    /// "Restore default shortcuts?", asked before every key goes back.
    pub restore_question: Option<ConfirmDto>,
}

/// The question that takes the next key pressed for one command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ShortcutCaptureDto {
    /// The override id of the row it is about.
    pub action: String,
    pub title: String,
    pub body: String,
    pub cancel: String,
    /// "That shortcut is already used by {command}.", after such a key.
    pub conflict: Option<String>,
}

/// The search's results, in tab order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PreferencesSearchDto {
    pub query: String,
    pub results: Vec<SearchResultDto>,
}

/// One result: the row's title, and where it is ("Composing → Messages").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SearchResultDto {
    pub title: String,
    pub path: String,
}

/// A row a search result leads to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PreferencesTarget {
    /// A setting's row (perhaps inside an expander row).
    Row {
        row: PreferencesRowId,
    },
    Account {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        account: AccountId,
    },
    AddAccount,
    /// A Keyboard row, by its override id.
    Shortcut {
        action: String,
    },
    RestoreShortcuts,
    /// A row of the Snippets group (Composing tab).
    Snippet {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        snippet: SnippetId,
    },
    /// The Snippets group's "Add Snippet".
    AddSnippet,
}

/// Scroll to `target`; `number` grows with each result opened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RevealDto {
    pub number: u32,
    pub target: PreferencesTarget,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PreferencesLabels {
    pub title: String,
    pub close: String,
    pub back: String,
    pub accounts: String,
    /// Under "Accounts" while there is none.
    pub accounts_detail: Option<String>,
    pub add_account: String,
    /// The "?" on a group header (tooltip and name).
    pub help: String,
    /// The search button (tooltip and name) and the field's name.
    pub search: String,
    /// libadwaita's page when nothing matches.
    pub no_results: String,
    pub no_results_detail: String,
}

/// GNOME's Snippets group on the Composing tab: Add Snippet and one row per
/// snippet, in the order the compose menu lists them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SnippetsGroupDto {
    pub title: String,
    pub description: String,
    /// The group's "?".
    pub help: HelpTopic,
    pub add_label: String,
    /// The trash button's name and tooltip.
    pub delete_label: String,
    pub rows: Vec<SnippetRowDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SnippetRowDto {
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub snippet: SnippetId,
    pub name: String,
    /// The snippet's format, as GNOME's row shows it.
    pub format_label: String,
}

/// GNOME's snippet editor dialog: a new snippet or one being changed. The
/// page keeps what is typed until Save.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SnippetDialogDto {
    /// Grows with each editor opened; the page keeps what is typed per id.
    pub id: u32,
    /// What the fields start with.
    pub name: String,
    pub format: BodyFormat,
    pub body: String,
    /// Why the last Save was refused, shown under the fields.
    pub error: Option<String>,
    pub labels: SnippetDialogLabels,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SnippetDialogLabels {
    /// "New snippet" or "Edit snippet".
    pub title: String,
    pub name: String,
    pub format: String,
    /// The Format row's choices, in GNOME's order.
    pub formats: Vec<SnippetFormatDto>,
    /// The text box's name for screen readers.
    pub body: String,
    pub cancel: String,
    pub save: String,
    pub close: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SnippetFormatDto {
    pub format: BodyFormat,
    pub label: String,
}

/// A row of a Preferences tab other than Accounts (GNOME's rows, notes §4).
/// The page has one control per id, so a new id does not compile there
/// until it is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PreferencesRowId {
    CloseToTray,
    MessageListMode,
    ShowMessagePreview,
    ListDensity,
    MarkTrashRead,
    FolderPaneAccounts,
    ShowVerificationCodes,
    CleanupVerificationCodes,
    MessageRules,
    ActivityLogLimit,
    ColorScheme,
    AccentColor,
    ApplicationFontSize,
    ReaderFontSize,
    EditorFontSize,
    ComposeFormat,
    SendDelay,
    TypicalInlineImages,
    LoadRemoteImages,
    RiskyExtensions,
    RiskyMimeTypes,
    RequestMdn,
    OpenTracking,
    InsertTrackingPixel,
    TrackingPixelUrl,
    OpenContacts,
    CollectOutgoingContacts,
}

/// A group of rows under a title, as libadwaita's preferences group.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PreferencesGroupDto {
    pub title: String,
    /// A line under the title.
    pub description: Option<String>,
    /// The help section the group's "?" opens; no "?" when none.
    pub help: Option<HelpTopic>,
    pub rows: Vec<PreferencesRowDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PreferencesRowDto {
    pub id: PreferencesRowId,
    pub title: String,
    pub subtitle: Option<String>,
    /// Shown when the pointer rests on the row (the list rows' example).
    pub tooltip: Option<String>,
    /// False while the row it depends on is off (GNOME's insensitive row).
    pub enabled: bool,
    pub control: RowControlDto,
}

/// What a row holds, with the value it shows now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RowControlDto {
    /// A switch row.
    Switch { on: bool },
    /// A combo row: the chosen option's label beside the title, the
    /// options in a list.
    Choice {
        selected: u32,
        options: Vec<ChoiceOptionDto>,
    },
    /// Buttons side by side, one pressed (the color scheme).
    Toggles {
        selected: u32,
        options: Vec<ChoiceOptionDto>,
    },
    /// Round colour buttons, one chosen (the accent).
    Swatches {
        selected: u32,
        swatches: Vec<SwatchDto>,
    },
    /// A spin row: `value` from `min` to `max`, − and + step by `step`.
    Number {
        value: u32,
        min: u32,
        max: u32,
        step: u32,
    },
    /// An entry row holding `text`, saved as typed.
    Text { text: String },
    /// A row that opens something else (an arrow at its end).
    Link,
    /// A row that unfolds the rows under it.
    Expander { rows: Vec<PreferencesRowDto> },
}

/// One choice of a combo row or toggle buttons, with the change it makes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ChoiceOptionDto {
    pub label: String,
    pub change: SettingChange,
}

/// One accent colour button.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SwatchDto {
    /// The colour's name, for screen readers.
    pub label: String,
    pub tooltip: String,
    /// `#rrggbb`.
    pub color: String,
    /// The system accent: marked with a gear, as GNOME draws it.
    pub is_default: bool,
    pub change: SettingChange,
}

/// An account chip: letters on a colour, or a photo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AccountChipDto {
    pub text: String,
    /// CSS colour behind the letters.
    pub accent: String,
    /// Where the photo is served, when there is one. A new photo gets a new
    /// address.
    pub photo_url: Option<String>,
}

/// One account in the Accounts tab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AccountRowDto {
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub account: AccountId,
    pub title: String,
    /// The address, or "Sign-in required".
    pub subtitle: String,
    pub needs_sign_in: bool,
    pub chip: AccountChipDto,
}

/// The account page (GNOME's account subpage).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AccountSettingsDto {
    /// Grows with each page opened; the page keeps what is typed per id.
    pub id: u32,
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub account: AccountId,
    /// Grows each time Rust writes over a row the page holds as typed (the
    /// chip cut down, the SMTP port following its security). The typed text
    /// gives way to the values below then; passwords stay.
    pub revision: u32,
    /// Grows each time the page goes back to the saved account (after Save,
    /// or a new sign-in). Everything typed gives way then, the passwords
    /// back to the placeholder.
    pub resets: u32,
    /// The account's saved name, the page's title.
    pub title: String,
    pub labels: AccountSettingsLabels,
    pub hero_name: String,
    pub hero_email: String,
    pub hero_chip: AccountChipDto,
    pub display_name: String,
    pub email: String,
    pub sender_name: String,
    pub chip: String,
    /// `#rrggbb`.
    pub accent: String,
    pub has_photo: bool,
    pub sign_in_method: String,
    /// Google or Microsoft: "Sign in again" instead of the password rows.
    pub is_browser_sign_in: bool,
    /// The provider's servers cannot be changed for a browser sign-in.
    pub hosts_editable: bool,
    pub imap_host: String,
    pub imap_port: u32,
    pub smtp_host: String,
    pub smtp_port: u32,
    pub smtp_security: SmtpSecurityChoice,
    pub split_credentials: bool,
    pub username: String,
    pub smtp_username: String,
    /// Whether the page told Rust a password field was changed.
    pub password_changed: bool,
    pub smtp_password_changed: bool,
    /// "Sign in again" is waiting for the browser.
    pub signing_in: bool,
    /// Grows each time the password should take the keyboard (the sign-in
    /// banner's button for a password account).
    pub sign_in_focus: u32,
    pub can_save: bool,
    /// The row the last Save refusal marked.
    pub error_field: Option<AccountFormField>,
    /// The Signature row's words: the signature's first line, or "None".
    pub signature: String,
    /// "Send from the saved address itself".
    pub same_domain_sender: bool,
    /// The catch-all domains as typed (comma separated).
    pub catch_all: String,
    /// The account's extra From addresses, in the engine's order.
    pub from_addresses: Vec<FromAddressDto>,
    /// The "From address" dialog, while it is open over the page.
    pub identity_dialog: Option<IdentityDialogDto>,
    /// The signature dialog, while it is open over the page.
    pub signature_dialog: Option<SignatureDialogDto>,
    /// The OpenPGP group; boxed as it holds a dozen labels.
    pub pgp: Option<Box<AccountPgpDto>>,
}

/// One of the account's extra From addresses.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FromAddressDto {
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub identity: IdentityId,
    pub email: String,
    /// The name sent with it; may be empty.
    pub name: String,
    /// "From address {email}", the row's name for screen readers.
    pub label: String,
}

/// GNOME's "From address" dialog: a new address (Add) or one the account
/// has (Save).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct IdentityDialogDto {
    /// Grows with each dialog opened; the page keeps what is typed per id.
    pub id: u32,
    pub is_edit: bool,
    /// What the fields start with.
    pub name: String,
    pub email: String,
    pub labels: IdentityDialogLabels,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct IdentityDialogLabels {
    pub title: String,
    pub name: String,
    pub email: String,
    pub cancel: String,
    /// "Add", or "Save" for an address the account has.
    pub accept: String,
    pub close: String,
}

/// GNOME's signature dialog: the shared HTML editor and the plain-text
/// preview. The HTML here is always cleaned by Rust.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SignatureDialogDto {
    /// Taken from the messages' numbers, so its editor page is no message's.
    pub id: u32,
    /// The HTML editor's page on the mail origin.
    pub editor_url: String,
    /// Grows each time Rust gives the editor new HTML to load (the dialog
    /// opened, the HTML source left).
    pub revision: u32,
    /// The signature for the editor, pictures shown by address.
    pub html: String,
    /// The signature as a plain-text mail carries it.
    pub preview: String,
    /// Grows each time Rust has pictures for the editor to put in at its caret.
    pub inline_request: u32,
    pub inline_images: Vec<InlineImageDto>,
    /// The most bytes of a picture pasted into the editor. Rust checks it
    /// again; the page only keeps a bigger one off the wire.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub max_pasted_image_bytes: u64,
    pub toast: Option<DialogToastDto>,
    pub labels: SignatureDialogLabels,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SignatureDialogLabels {
    pub title: String,
    pub cancel: String,
    pub save: String,
    pub close: String,
    pub plain_text_mail: String,
    pub preview: String,
}

/// One change in the From addresses group, sent as it happens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "field", rename_all = "snake_case")]
pub enum FromAddressChange {
    SameDomainSender { on: bool },
    CatchAllDomains { value: String },
}

/// The page's words, in the user's language.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AccountSettingsLabels {
    pub identity: String,
    pub identity_detail: String,
    pub display_name: String,
    pub email: String,
    pub sender_name: String,
    pub chip: String,
    pub background: String,
    pub background_detail: String,
    pub chip_color: String,
    pub custom_color: String,
    pub photo: String,
    /// "None" or "Cropped to a circle".
    pub photo_detail: String,
    pub remove_photo: String,
    pub sign_in_method: String,
    pub incoming: String,
    pub imap_host: String,
    pub imap_port: String,
    pub outgoing: String,
    pub smtp_host: String,
    pub smtp_port: String,
    pub smtp_security: String,
    pub smtp_security_detail: String,
    pub securities: Vec<SettingsSecurityOptionDto>,
    pub authentication: String,
    pub authentication_detail: Option<String>,
    pub split: String,
    pub split_detail: String,
    pub username: String,
    pub password: String,
    pub smtp_username: String,
    pub smtp_password: String,
    pub show_password: String,
    /// What a password row shows for the saved password.
    pub password_mask: String,
    pub sign_in_again: String,
    pub sign_in_again_detail: String,
    pub save: String,
    pub signature: String,
    pub edit: String,
    pub from_addresses: String,
    pub from_addresses_detail: String,
    pub same_domain_sender: String,
    pub same_domain_sender_detail: String,
    pub catch_all: String,
    pub catch_all_tooltip: String,
    pub add_address: String,
    pub delete: String,
    /// The page's last row, in its own group after Save.
    pub remove_account: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SettingsSecurityOptionDto {
    pub security: SmtpSecurityChoice,
    pub label: String,
}

/// One edit on the account page, sent as it happens. Passwords are not sent
/// here, only whether their field now differs from the placeholder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "field", rename_all = "snake_case")]
pub enum AccountSettingsChange {
    DisplayName { value: String },
    Email { value: String },
    SenderName { value: String },
    Chip { value: String },
    Accent { color: String },
    ClearPhoto,
    ImapHost { value: String },
    ImapPort { port: u32 },
    SmtpHost { value: String },
    SmtpPort { port: u32 },
    SmtpSecurity { security: SmtpSecurityChoice },
    SplitCredentials { on: bool },
    Username { value: String },
    SmtpUsername { value: String },
    PasswordChanged { changed: bool },
    SmtpPasswordChanged { changed: bool },
}

/// The passwords typed on the page, sent with Save. A field left at the
/// placeholder is `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AccountPasswords {
    #[serde(skip_serializing)]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub password: Option<FormSecret>,
    #[serde(skip_serializing)]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub smtp_password: Option<FormSecret>,
}

/// The answer to "Save changes to …?".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum LeaveAnswer {
    Cancel,
    Discard,
    Save,
}

/// The answer to "Remove account?".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RemoveAnswer {
    Cancel,
    Remove,
}
