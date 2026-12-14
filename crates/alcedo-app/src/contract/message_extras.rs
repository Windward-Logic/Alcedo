//! What a message shows besides its body (Phase 7): the OpenPGP banner, the
//! meeting invite, the verification code, reactions, Unsubscribe and the
//! "Message Options" menu; the raw-source viewer; and the message windows.
//!
//! Every message has its own set, keyed by its id (the main reader's and each
//! message window's alike). The page draws what these say and sends
//! [`MessageAction`]s; no rule is in TypeScript. Nothing here carries a key,
//! the message's source bytes or the HTML of a reaction's original: the
//! source and the original are served on the mail origin and named by
//! address only.

use alcedo_core::MessageId;
use serde::{Deserialize, Serialize};

use super::dto::{ActionIcon, ConfirmDto, ReaderDto, ReplyMode};
use super::pgp::PgpBannerDto;

/// Everything the reader shows for one message beyond the headers, the body
/// and the attachments. Boxed in [`ReaderDto`](super::ReaderDto): it is large
/// and most messages have none of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ReaderExtrasDto {
    /// The OpenPGP status, or an Autocrypt offer.
    pub pgp: Option<PgpBannerDto>,
    pub invite: Option<InviteBannerDto>,
    pub code: Option<CodeBoxDto>,
    pub reactions: ReactionsDto,
    pub unsubscribe: UnsubscribeDto,
    /// The ⋮ "Message Options" menu's items, as Rust lists them.
    pub options: Vec<ReaderOptionDto>,
}

/// What a message's own buttons and menus send, with the message's id in
/// [`Intent::Message`](super::Intent).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MessageAction {
    /// The header's Unsubscribe button: the question is asked first.
    Unsubscribe,
    /// The code box's Copy.
    CopyCode,
    /// A reaction: one emoji from the picker or the "More reactions…" field.
    /// Rust checks it is a single emoji and may refuse (an encrypted mail).
    React {
        emoji: String,
    },
    /// Accept, Tentative or Decline on the invite banner.
    InviteReply {
        status: InviteStatus,
    },
    /// "Change" after a reply went: Accept, Tentative and Decline show again.
    ChangeInviteReply,
    AddToCalendar,
    /// ⋮ → View Source: the dialog opens over the window that asked.
    ViewSource,
    /// The viewer's "Save to File…".
    SaveSource,
    CloseSource,
    /// Enter or a double click on a row: the message in a window of its own.
    OpenWindow,
    CloseWindow,
    /// A message window's toolbar: a new message, in a window of its own.
    Compose,
    /// A message window's Reply, Reply All or Reply to List, in a window of
    /// its own (the main window may be closed).
    Reply {
        mode: ReplyMode,
    },
    /// A message window's Forward, in a window of its own.
    Forward,
    /// The Autocrypt banner's "Use key".
    AcceptAutocrypt,
    /// The signature banner's "Show details".
    ShowPgpDetails,
    ClosePgpDetails,
}

/// Which reply an invite gets (`alcedo_core::ParticipationStatus` without the
/// states a person cannot choose).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum InviteStatus {
    Accepted,
    Tentative,
    Declined,
}

/// The meeting-invite banner (GNOME `meeting_invite.rs`). Every word is plain
/// text; the invite's description is not shown (GNOME shows none).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct InviteBannerDto {
    /// The first event's summary ("Calendar invitation" while the file loads
    /// or when it cannot be read).
    pub title: String,
    /// When, in the viewer's zone ("Loading calendar file…" while it loads;
    /// empty when the file cannot be read).
    pub when: String,
    pub location: Option<String>,
    /// A cancelled meeting (GNOME strikes it through).
    pub is_cancelled: bool,
    /// Accept, Tentative and Decline, when the banner offers them now.
    pub buttons: Vec<InviteButtonDto>,
    /// A reply is being sent: the buttons wait.
    pub is_busy: bool,
    /// The line and "Change" that replace the buttons once a reply went.
    pub answered: Option<InviteAnsweredDto>,
    /// "Add to Calendar", when the banner shows it: never beside the reply
    /// buttons (GNOME).
    pub add_to_calendar: Option<InviteAddDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct InviteButtonDto {
    pub status: InviteStatus,
    pub label: String,
    pub tooltip: String,
    /// The reply the person sent last (shown after "Change").
    pub is_current: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct InviteAnsweredDto {
    /// "You accepted · reply sent".
    pub text: String,
    pub change_label: String,
    pub change_tooltip: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct InviteAddDto {
    pub label: String,
    pub tooltip: String,
    /// Off while the file loads or when it cannot be read.
    pub is_enabled: bool,
}

/// The verification-code box.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CodeBoxDto {
    /// The code as shown (`format_code_display`).
    pub text: String,
    pub copy_label: String,
}

/// The reaction chips under the header, the react button, and (for a mail
/// that is itself a reaction) the line and the original it points at.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ReactionsDto {
    pub chips: Vec<ReactionChipDto>,
    /// `None` when there is nothing to react to.
    pub button: Option<ReactButtonDto>,
    /// A reaction mail's own line ("Alex reacted 👍").
    pub line: Option<String>,
    pub original: Option<ReactionOriginalDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ReactionChipDto {
    pub emoji: String,
    pub count: u32,
    /// Who reacted, in the user's language.
    pub tooltip: String,
    pub is_mine: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ReactButtonDto {
    pub label: String,
    /// Off with the reason in `tooltip` (an encrypted message, a reaction).
    pub is_enabled: bool,
    pub tooltip: Option<String>,
    /// The picker's emoji (GNOME's six).
    pub emoji: Vec<String>,
    /// "More reactions…".
    pub more_label: String,
}

/// The message a reaction points at. Its HTML goes through the mail
/// sanitiser like any body and is served at `doc_url`; the page never holds
/// it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ReactionOriginalDto {
    pub subject: String,
    /// `None` while it loads.
    pub doc_url: Option<String>,
}

/// The header's Unsubscribe button.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct UnsubscribeDto {
    pub state: UnsubscribeState,
    pub label: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum UnsubscribeState {
    /// The message offers no way: no button.
    #[default]
    Unavailable,
    Available,
    /// "Unsubscribing…".
    Running,
    /// "Unsubscribed".
    Done,
}

/// One item of the ⋮ menu.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ReaderOptionDto {
    pub label: String,
    pub is_enabled: bool,
    pub action: MessageAction,
}

/// The "Message Source" dialog (GNOME `source_viewer.rs`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SourceViewerDto {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub message: MessageId,
    pub title: String,
    pub close_label: String,
    pub save_label: String,
    /// The `/raw/` address on the mail origin, framed without scripts;
    /// `None` while the source loads.
    pub frame_url: Option<String>,
    pub can_save: bool,
}

/// A message in a window of its own: the same reader, with its own question,
/// source dialog and toasts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MessageWindowDto {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub id: MessageId,
    pub reader: Option<ReaderDto>,
    pub source_viewer: Option<Box<SourceViewerDto>>,
    /// The question over this window; the main window's are in
    /// [`Snapshot::confirm`](super::Snapshot).
    pub confirm: Option<ConfirmDto>,
    /// GNOME's message window header: Compose, Reply, Reply All, Reply to
    /// List (only for a mailing list) and Forward. Rust words them and says
    /// which can be pressed.
    pub toolbar: Vec<MessageButtonDto>,
}

/// One button of a message window's toolbar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MessageButtonDto {
    /// Sent back in `Intent::Message` with the window's message.
    pub action: MessageAction,
    pub label: String,
    pub icon: ActionIcon,
    pub enabled: bool,
}
