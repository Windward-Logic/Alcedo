//! What crosses the IPC channel: user actions in, snapshots and patches out.

use alcedo_core::{AccountId, MessageId};
use serde::{Deserialize, Serialize};

use super::dto::{
    AccountDto, AuthNoticeDto, FolderTreeDto, ListMeta, ReaderDto, StatusDto, UnreadDto, ViewKey,
};
use super::settings::SettingsDto;

/// A user action from the web front end. Grows per phase.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type")]
pub enum Intent {
    SelectView {
        view: ViewKey,
    },
    OpenMessage {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        id: MessageId,
    },
    /// Open the message `step` rows below (positive) or above (negative) the
    /// open one; the arrow keys.
    OpenAdjacent {
        step: i32,
    },
    SetSeen {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        id: MessageId,
        seen: bool,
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
    SetTheme {
        paint: ThemePaintDto,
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
}

/// Colours the front end computed from its theme, for the mail canvas.
/// Checked as `#rrggbb` before use: they end up inside CSS.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ThemePaintDto {
    pub dark: bool,
    pub canvas: String,
    pub text: String,
    pub link: String,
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
    pub unread: Vec<UnreadDto>,
    pub view: ViewKey,
    pub list: ListMeta,
    pub reader: Option<ReaderDto>,
    pub status: StatusDto,
    pub auth_required: Vec<AuthNoticeDto>,
    pub settings: SettingsDto,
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
    Error {
        message: String,
    },
    AuthRequired {
        notices: Vec<AuthNoticeDto>,
    },
}
