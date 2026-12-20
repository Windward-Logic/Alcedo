//! The contract between the app and the web front end: small, screen-shaped
//! types that are safe to show the webview. Engine types (`UiCommand`,
//! `SyncEvent`) never cross it.
//!
//! With feature `ts`, `ALCEDO_EXPORT_BINDINGS=1 cargo test -p alcedo-app
//! --features ts export_bindings` writes the TypeScript types to
//! `desktop/src/bindings/`; without the variable the same test fails when the
//! files there differ from a fresh export.

mod accounts;
mod appearance;
mod attachments;
mod contacts;
mod dto;
mod folder_pane;
mod help;
mod message_extras;
mod messages;
mod pgp;
mod preferences;
mod rules;
mod settings;
mod spaces;

pub use accounts::{
    AccountForm, AccountFormChange, AccountFormField, AddAccountDto, AddAccountLabels,
    DialogToastDto, FormSecret, MailProviderChoice, ProviderOptionDto, SecurityOptionDto,
    SmtpSecurityChoice,
};
pub use appearance::{AccentPaintDto, AppearanceDto, ThemeName, UiLanguage};
pub use dto::{
    AccountDto, ActionDto, ActionIcon, ActionScope, ActivityDto, ActivityFilterDto,
    ActivityPlaceholderDto, AddressDto, AttachmentChipDto, AuthBannerButtonDto, AuthBannerDto,
    AuthNoticeDto, BodyFormat, ColumnDto, ComposerAccountDto, ComposerChange, ComposerDto,
    ComposerFocus, ComposerToolDto, ComposerToolIcon, ConfirmDto, DateDto, DateFieldDto, DateKind,
    DateTimeChoice, DateTimeSummaryDto, DetailDto, EditorRowDto, ExtensionListDto,
    ExtensionRefusalReason, ExtensionRowDto, ExtensionSectionDto, FilterChange, FocusDto,
    FolderEditorDto, FolderKind, FolderNodeDto, FolderPickerDto, FolderTreeDto, HeaderButtonDto,
    HeaderDto, HeaderToggleDto, InlineImageDto, KeyDto, LabelPartDto, ListMeta, ListWindow,
    LogCategory, LogEntryDto, LogOutcome, MenuAnchor, MenuDto, MenuItemDto, MenuSectionDto,
    MenuSectionStyle, MenuTarget, MessageActionsDto, NetworkDto, NetworkStateDto, PaletteDto,
    PaletteRowDto, PickerRowDto, ReaderDto, RecipientDto, RecipientField, RecipientFieldDto,
    RecipientPickerItemDto, RecipientPickerPageDto, RecipientPickerTab, RecipientSuggestionDto,
    RecipientSuggestionKind, ReplyMode, RowDto, SearchDto, SearchFilter, SearchScope,
    SearchSuggestionDto, SelectionBarDto, SelectionDto, SelectionToggleDto, SignInDto, SignInPlace,
    SignInProvider, SignInStateDto, SnippetDto, SortDto, StatusDto, SuggestionKind, TimeChipDto,
    TimeFieldDto, ToastDto, ToggleState, UnreadDto, ViewKey,
};
pub use messages::{
    ColumnChange, Intent, Patch, PatchKind, PickerMode, SelectMode, Snapshot, Target,
};
pub use settings::{
    AccentColor, ColorScheme, FolderPaneAccounts, FolderPath, LastFolder, MessageListMode,
    ReadingPane, SETTINGS_VERSION, SettingChange, SettingsDto, SortColumn, SortOrder,
    first_run_list_mode,
};

// Each Phase 5 and Phase 6 area's file exports everything it holds, so a
// task that adds a type there needs no line here.
pub use attachments::*;
pub use contacts::*;
pub use folder_pane::*;
pub use help::*;
pub use message_extras::*;
pub use pgp::*;
pub use preferences::*;
pub use rules::*;
pub use spaces::*;

#[cfg(all(test, feature = "ts"))]
mod bindings;
