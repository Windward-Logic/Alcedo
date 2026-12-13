//! The contract between the app and the web front end: small, screen-shaped
//! types that are safe to show the webview. Engine types (`UiCommand`,
//! `SyncEvent`) never cross it.
//!
//! With feature `ts`, `ALCEDO_EXPORT_BINDINGS=1 cargo test -p alcedo-app
//! --features ts export_bindings` writes the TypeScript types to
//! `desktop/src/bindings/`; without the variable the same test fails when the
//! files there differ from a fresh export.

mod accounts;
mod dto;
mod messages;
mod preferences;
mod settings;

pub use accounts::{
    AccountForm, AccountFormChange, AccountFormField, AddAccountDto, AddAccountLabels,
    DialogToastDto, FormSecret, MailProviderChoice, ProviderOptionDto, SecurityOptionDto,
    SmtpSecurityChoice,
};
pub use dto::{
    AccountDto, ActionDto, ActionIcon, ActionScope, ActivityDto, ActivityFilterDto,
    ActivityPlaceholderDto, AddressDto, AttachmentChipDto, AttachmentDto, AuthBannerButtonDto,
    AuthBannerDto, AuthNoticeDto, BodyFormat, ColumnDto, ComposerAccountDto, ComposerChange,
    ComposerDto, ComposerFocus, ConfirmDto, DateDto, DateFieldDto, DateKind, DetailDto,
    EditorRowDto, FilterChange, FocusDto, FolderEditorDto, FolderKind, FolderNodeDto,
    FolderPickerDto, FolderTreeDto, HeaderButtonDto, HeaderDto, InlineImageDto, KeyDto,
    LabelPartDto, ListMeta, ListWindow, LogCategory, LogEntryDto, LogOutcome, MenuAnchor, MenuDto,
    MenuItemDto, MenuSectionDto, MenuSectionStyle, MenuTarget, PaletteDto, PaletteRowDto,
    PickerRowDto, ReaderDto, RecipientDto, RecipientField, RecipientFieldDto,
    RecipientPickerItemDto, RecipientPickerPageDto, RecipientPickerTab, RecipientSuggestionDto,
    RecipientSuggestionKind, ReplyMode, RowDto, SearchDto, SearchFilter, SearchScope,
    SearchSuggestionDto, SelectionBarDto, SelectionDto, SelectionToggleDto, SignInDto,
    SignInProvider, SignInStateDto, SnippetDto, SortDto, StatusDto, SuggestionKind, ToastDto,
    ToggleState, UnreadDto, ViewKey,
};
pub use messages::{
    ColumnChange, Intent, Patch, PatchKind, PickerMode, SelectMode, Snapshot, Target, ThemePaintDto,
};
pub use preferences::{
    AccountChipDto, AccountPasswords, AccountRowDto, AccountSettingsChange, AccountSettingsDto,
    AccountSettingsLabels, FromAddressChange, FromAddressDto, IdentityDialogDto,
    IdentityDialogLabels, LeaveAnswer, PreferencesDto, PreferencesLabels, PreferencesTab,
    PreferencesTabDto, RemoveAnswer, SettingsSecurityOptionDto, SignatureDialogDto,
    SignatureDialogLabels,
};
pub use settings::{
    AccentColor, ColorScheme, FolderPaneAccounts, FolderPath, LastFolder, MessageListMode,
    ReadingPane, SETTINGS_VERSION, SettingChange, SettingsDto, SortColumn, SortOrder,
    first_run_list_mode,
};

#[cfg(all(test, feature = "ts"))]
mod bindings;
