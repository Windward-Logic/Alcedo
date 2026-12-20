//! New-mail notifications and their buttons (tasks 6.5a and 6.5b), and the
//! ones extensions ask for, by GNOME's rules (`alcedo-ui/src/mail/notify.rs`): one per new unseen Inbox
//! message, none while the main window is attended, never more than the
//! sender's name and the subject (or the code). Each button goes through the
//! app's own paths: open as a click on the row, Mark as read, Delete with its
//! Undo toast, Copy then "Code copied" or the move to Trash.
//!
//! Only message ids and this run's notification numbers are logged, never a
//! sender, subject or code.

use std::collections::{HashMap, HashSet};

use alcedo_core::{
    AccountId, Envelope, EnvelopeListKind, FolderId, MessageId, MessageListMode, SyncEvent,
    UiCommand,
};
use alcedo_i18n::{tr, trf};
use chrono::{DateTime, FixedOffset, TimeZone};

use super::PlatformCall;
use super::window_state::is_attended;
use crate::activity_log::{ActivityOutcome, KIND_MAIL};
use crate::contract::{Intent, SelectMode, ViewKey};
use crate::delete_text::DeleteToast;
use crate::extension_rules::ExtNotification;
use crate::message_list::row::conversation_members_ordered;
use crate::notification_rules::{
    AfterCodeCopied, CodePlace, MailNotificationAction, NotifyVerdict, OpenFacts, OpenStep,
    after_code_copied, notify_verdict, open_step,
};
use crate::notifications::{
    UnreadAttention, classify_unread_attention, notification_body, notification_otp_code,
    notification_title, observe_inbox_batch,
};
use crate::pending_delete::{DeleteSplit, delete_disposition};
use crate::state::asking::{self, Ask};
use crate::state::reader_extras::reactions::ReactionArrived;
use crate::state::{
    AppState, Effect, Outcome, contacts, conversations, deleting, extensions, intents, notices,
};

/// A notification's button, from the fixed set this app offers. The
/// banner itself is `Default`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationAction {
    Default,
    Copy,
    MarkRead,
    Delete,
}

impl NotificationAction {
    const ALL: [Self; 4] = [Self::Default, Self::Copy, Self::MarkRead, Self::Delete];

    /// Its action key on the notification server (decision 12's fixed set).
    pub fn key(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Copy => "copy",
            Self::MarkRead => "mark-read",
            Self::Delete => "delete",
        }
    }

    /// The action of a key the server sent; any other key is none of ours.
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|action| action.key() == key)
    }

    /// Its text on the button; the banner has none.
    pub fn label(self) -> Option<&'static str> {
        self.follow_up().button_label()
    }

    fn follow_up(self) -> MailNotificationAction {
        match self {
            Self::Default => MailNotificationAction::BANNER,
            Self::Copy => MailNotificationAction::CopyCode,
            Self::MarkRead => MailNotificationAction::MarkRead,
            Self::Delete => MailNotificationAction::Delete,
        }
    }
}

impl From<MailNotificationAction> for NotificationAction {
    fn from(action: MailNotificationAction) -> Self {
        match action {
            MailNotificationAction::Open => Self::Default,
            MailNotificationAction::CopyCode => Self::Copy,
            MailNotificationAction::MarkRead => Self::MarkRead,
            MailNotificationAction::Delete => Self::Delete,
        }
    }
}

/// Something the notification server said about a notification this run
/// showed. `notification` is this run's own number for it, never the
/// server's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationEvent {
    Action {
        notification: u32,
        action: NotificationAction,
    },
    Closed {
        notification: u32,
    },
}

/// One notification to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationRequest {
    /// This run's number for it.
    pub notification: u32,
    pub title: String,
    pub body: String,
    /// Its buttons, after the banner's own `Default`.
    pub actions: Vec<NotificationAction>,
    /// The newest one is shown at normal priority, older ones at low.
    pub is_prominent: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotifyCall {
    Show(NotificationRequest),
    Withdraw { notification: u32 },
    WithdrawAll,
}

/// What the notification area keeps. Owned by [`AppState`], so by the
/// bridge task alone.
#[derive(Debug, Default)]
pub(in crate::state) struct Notifying {
    /// Inbox messages already listed once (GNOME's `known_inbox_ids`): only
    /// others are new mail.
    known: HashSet<MessageId>,
    /// Inboxes whose whole list has arrived (GNOME's `inbox_notify_ready`).
    /// Until then their mail is only noted, so a start notifies nothing.
    ready: HashSet<FolderId>,
    /// The notifications on show, by this run's number.
    shown: HashMap<u32, Shown>,
    /// The number of each notified message.
    numbers: HashMap<MessageId, u32>,
    /// The notifications on show that extensions asked for, by number. Kept
    /// apart: reading a message or an empty inbox does not take them down.
    from_extensions: HashMap<u32, ExtensionNotice>,
    last_number: u32,
    /// A click that waits for its message to be listed.
    opening: Option<Opening>,
}

/// A notification on show: its message as it was then (for Delete and Copy
/// while the list shows another folder) and the code it offers to copy.
#[derive(Debug)]
struct Shown {
    envelope: Envelope,
    code: Option<String>,
    /// A reaction's notification: only its banner does anything, and it opens
    /// the message that was reacted to.
    is_reaction: bool,
}

/// A notification an extension asked for.
#[derive(Debug)]
struct ExtensionNotice {
    extension: &'static str,
    tag: String,
    /// The message a click opens, with its folder when it was listed then.
    open: Option<(MessageId, Option<FolderId>)>,
}

#[derive(Clone, Copy, Debug)]
struct Opening {
    message: MessageId,
    /// Where to look when Everything does not hold it; `None` when not known.
    folder: Option<FolderId>,
    tried_folder: bool,
    /// A list for the view arrived since the last step.
    list_arrived: bool,
}

pub(super) fn on_event(state: &mut AppState, event: NotificationEvent, out: &mut Outcome) {
    match event {
        NotificationEvent::Action {
            notification,
            action,
        } => act(state, notification, action, &now(state), out),
        // Gone from the screen: nothing of it can be pressed any more.
        NotificationEvent::Closed { notification } => {
            forget_number(state, notification);
            state
                .desktop
                .notifying
                .from_extensions
                .remove(&notification);
        }
    }
}

/// Every engine event, before the screen takes it.
pub(super) fn engine_event(state: &mut AppState, event: &SyncEvent, out: &mut Outcome) {
    note_list_for_opening(state, event);
    match event {
        SyncEvent::EnvelopesReplaced { envelopes, kind } => {
            observe_list(state, envelopes, *kind, out);
            withdraw_seen(state, envelopes, out);
        }
        SyncEvent::ConversationsReplaced {
            conversations,
            kind,
        } if lists_an_inbox(state, *kind) => {
            let envelopes: Vec<Envelope> = conversations
                .iter()
                .flat_map(|conversation| conversation_members_ordered(conversation).to_vec())
                .collect();
            observe_list(state, &envelopes, *kind, out);
            withdraw_seen(state, &envelopes, out);
        }
        SyncEvent::EnvelopesAppended { folder, envelopes } => {
            observe_inbox(state, *folder, envelopes, true, out);
            withdraw_seen(state, envelopes, out);
        }
        SyncEvent::EnvelopeUpdated(envelope) => {
            withdraw_seen(state, std::slice::from_ref(envelope), out);
        }
        SyncEvent::EnvelopeRemoved { id } => {
            let notifying = &mut state.desktop.notifying;
            notifying.known.remove(id);
            if notifying.opening.is_some_and(|open| open.message == *id) {
                notifying.opening = None;
            }
            withdraw(state, *id, out);
        }
        SyncEvent::UnreadCounts { account, inbox, .. } => {
            unread_changed(state, *account, *inbox, out);
        }
        _ => {}
    }
}

/// As GNOME's `apply_unread`: an account's first count is no news, and
/// unread at zero takes every notification down. Runs before the count is
/// kept, so `state.unread` still holds the one before.
fn unread_changed(state: &mut AppState, account: AccountId, inbox: u32, out: &mut Outcome) {
    let previous = state
        .unread
        .contains_key(&account)
        .then(|| inbox_unread(state));
    let others = inbox_unread(state)
        .saturating_sub(state.unread.get(&account).map_or(0, |(inbox, _)| *inbox));
    let current = others.saturating_add(inbox);
    if classify_unread_attention(previous, current, is_attended(state)) == UnreadAttention::Clear {
        withdraw_new_mail(state, out);
    }
}

/// After the screen took an engine event: a waiting click looks for its
/// message in the list that arrived. Before the other areas refresh, so what
/// it shows reaches the screen with this event.
pub(super) fn engine_event_done<Tz: TimeZone>(
    state: &mut AppState,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) {
    let Some(opening) = state.desktop.notifying.opening.as_mut() else {
        return;
    };
    if !std::mem::take(&mut opening.list_arrived) {
        return;
    }
    take_open_step(state, &now.fixed_offset(), out);
}

/// After every event and intent: a message the app marked read loses its
/// notification (GNOME's `mark_message_seen`).
pub(super) fn refresh(state: &mut AppState, out: &mut Outcome) {
    withdraw_read(state, out);
}

/// Take every notification down (6.3's Quit).
pub(in crate::state) fn withdraw_all(state: &mut AppState, out: &mut Outcome) {
    let notifying = &mut state.desktop.notifying;
    if notifying.shown.is_empty() && notifying.from_extensions.is_empty() {
        return;
    }
    notifying.shown.clear();
    notifying.numbers.clear();
    notifying.from_extensions.clear();
    out.effects.push(Effect::Platform(PlatformCall::Notify(
        NotifyCall::WithdrawAll,
    )));
}

/// Unread reached zero: the new-mail notifications go, an extension's stay.
fn withdraw_new_mail(state: &mut AppState, out: &mut Outcome) {
    if state.desktop.notifying.from_extensions.is_empty() {
        return withdraw_all(state, out);
    }
    let mut shown: Vec<MessageId> = state.desktop.notifying.numbers.keys().copied().collect();
    shown.sort_unstable_by_key(|message| message.0);
    for message in shown {
        withdraw(state, message, out);
    }
}

/// A notification the extension `extension` asked for: written to the
/// activity log, and shown unless the person is at the main window and the
/// notification does not ask to be shown there too. What holds back new mail
/// does not apply to it. It takes the place of the one on show with the same
/// tag.
pub(in crate::state) fn extension_notice(
    state: &mut AppState,
    extension: &'static str,
    notification: ExtNotification,
    out: &mut Outcome,
) {
    let ExtNotification {
        title,
        body,
        open_message,
        tag,
        shown_while_attended,
    } = notification;
    state.record_activity_detail(
        KIND_MAIL,
        ActivityOutcome::Info,
        title.clone(),
        body.clone(),
        "",
        String::new(),
    );
    if is_attended(state) && !shown_while_attended {
        return;
    }
    let replaced = state
        .desktop
        .notifying
        .from_extensions
        .iter()
        .find(|(_, notice)| notice.extension == extension && notice.tag == tag)
        .map(|(number, _)| *number);
    if let Some(number) = replaced {
        state.desktop.notifying.from_extensions.remove(&number);
        withdraw_number(number, out);
    }
    let open = open_message.map(|message| {
        let folder = state.list.find(message).map(|envelope| envelope.folder_id);
        (message, folder)
    });
    let number = next_number(state);
    tracing::debug!(notification = number, extension, "extension notification");
    state.desktop.notifying.from_extensions.insert(
        number,
        ExtensionNotice {
            extension,
            tag,
            open,
        },
    );
    show_request(
        NotificationRequest {
            notification: number,
            title,
            body,
            actions: Vec::new(),
            is_prominent: true,
        },
        out,
    );
}

/// A whole list from the engine. The unified inbox's may leave out older
/// mail, so it never makes an inbox ready; an inbox's own list does.
fn observe_list(
    state: &mut AppState,
    envelopes: &[Envelope],
    kind: EnvelopeListKind,
    out: &mut Outcome,
) {
    match kind {
        EnvelopeListKind::UnifiedInbox => {
            let mut by_folder: HashMap<FolderId, Vec<Envelope>> = HashMap::new();
            for envelope in envelopes {
                by_folder
                    .entry(envelope.folder_id)
                    .or_default()
                    .push(envelope.clone());
            }
            // In folder order, so two inboxes' mail always shows the same way.
            let mut by_folder: Vec<_> = by_folder.into_iter().collect();
            by_folder.sort_unstable_by_key(|(folder, _)| folder.0);
            for (folder, envelopes) in by_folder {
                observe_inbox(state, folder, &envelopes, false, out);
            }
        }
        EnvelopeListKind::Folder(folder) => observe_inbox(state, folder, envelopes, true, out),
        _ => {}
    }
}

/// Whether a list of `kind` holds inbox mail (Everything, or an inbox).
fn lists_an_inbox(state: &AppState, kind: EnvelopeListKind) -> bool {
    match kind {
        EnvelopeListKind::UnifiedInbox => true,
        EnvelopeListKind::Folder(folder) => state.is_inbox(folder),
        _ => false,
    }
}

/// GNOME's `observe_inbox_envelopes`: the new unseen mail of an inbox, oldest
/// first, each notified unless the window is attended; only the newest is
/// prominent and only it offers its code.
fn observe_inbox(
    state: &mut AppState,
    folder: FolderId,
    envelopes: &[Envelope],
    complete_folder: bool,
    out: &mut Outcome,
) {
    if !state.is_inbox(folder) {
        return;
    }
    let notifying = &mut state.desktop.notifying;
    let new_unseen = observe_inbox_batch(
        &mut notifying.known,
        &mut notifying.ready,
        folder,
        envelopes,
        complete_folder,
    );
    if new_unseen.is_empty() || is_attended(state) {
        return;
    }
    let newest = new_unseen.last().map(|envelope| envelope.id);
    for envelope in new_unseen {
        // A reaction notifies in its own words, when its mark arrives.
        if state.extras.reactions.is_reaction(envelope.id) {
            tracing::debug!(message = envelope.id.0, "no notification: a reaction");
            continue;
        }
        let is_prominent = Some(envelope.id) == newest;
        let code = if is_prominent && state.settings.show_verification_codes {
            notification_otp_code(&envelope.display_subject(), &envelope.snippet)
        } else {
            None
        };
        if !may_notify(state, envelope, code.as_deref()) {
            continue;
        }
        show(state, envelope.clone(), code, is_prominent, out);
    }
}

/// GNOME's `should_notify`: a code always, a blocked sender's mail never,
/// else unless an extension holds it back.
fn may_notify(state: &AppState, envelope: &Envelope, code: Option<&str>) -> bool {
    let held_by = match notify_verdict(envelope, code, &state.contacts) {
        NotifyVerdict::Always => return true,
        NotifyVerdict::Never => "blocked sender",
        NotifyVerdict::UnlessHeldBack if extensions::allows_notification(state, envelope) => {
            return true;
        }
        NotifyVerdict::UnlessHeldBack => "held back by an extension",
    };
    tracing::debug!(message = envelope.id.0, held_by, "no notification");
    false
}

fn show(
    state: &mut AppState,
    envelope: Envelope,
    code: Option<String>,
    is_prominent: bool,
    out: &mut Outcome,
) {
    let title = notification_title(&envelope);
    let body = notification_body(&envelope, code.as_deref());
    let actions = MailNotificationAction::buttons(code.is_some())
        .iter()
        .map(|&button| button.into())
        .collect();
    push(
        state,
        Shown {
            envelope,
            code,
            is_reaction: false,
        },
        (title, body, actions),
        is_prominent,
        out,
    );
}

/// Put one notification on show for `shown`.
fn push(
    state: &mut AppState,
    shown: Shown,
    (title, body, actions): (String, String, Vec<NotificationAction>),
    is_prominent: bool,
    out: &mut Outcome,
) {
    let notification = next_number(state);
    let notifying = &mut state.desktop.notifying;
    let request = NotificationRequest {
        notification,
        title,
        body,
        actions,
        is_prominent,
    };
    tracing::debug!(
        notification,
        message = shown.envelope.id.0,
        "new mail to notify"
    );
    notifying.numbers.insert(shown.envelope.id, notification);
    notifying.shown.insert(notification, shown);
    show_request(request, out);
}

fn next_number(state: &mut AppState) -> u32 {
    let notifying = &mut state.desktop.notifying;
    notifying.last_number = notifying.last_number.wrapping_add(1);
    notifying.last_number
}

fn show_request(request: NotificationRequest, out: &mut Outcome) {
    out.effects
        .push(Effect::Platform(PlatformCall::Notify(NotifyCall::Show(
            request,
        ))));
}

/// GNOME's reaction notification: "{name} reacted {emoji}" with the subject
/// of what was reacted to, only while the window is not attended. Its banner
/// opens that message when the list holds it, else the reaction mail itself
/// (which the inbox lists, as the engine only asks for a notification for an
/// unread inbox mail).
pub(in crate::state) fn reaction_arrived(
    state: &mut AppState,
    arrived: &ReactionArrived,
    out: &mut Outcome,
) {
    if !arrived.notify || is_attended(state) {
        return;
    }
    let opened = arrived
        .target
        .and_then(|target| state.list.find(target))
        .or_else(|| state.list.find(arrived.reaction))
        .cloned();
    let Some(envelope) = opened else {
        tracing::debug!(
            message = arrived.reaction.0,
            "no notification: nothing to open"
        );
        return;
    };
    let title = trf!(
        "{name} reacted {emoji}",
        name = arrived.from_name,
        emoji = arrived.emoji
    );
    push(
        state,
        Shown {
            envelope,
            code: None,
            is_reaction: true,
        },
        (title, arrived.subject.clone(), Vec::new()),
        true,
        out,
    );
}

/// Take down the notification of `message`, if it has one.
pub(in crate::state) fn withdraw_message(
    state: &mut AppState,
    message: MessageId,
    out: &mut Outcome,
) {
    withdraw(state, message, out);
}

/// A button or the banner of a notification this run showed. Anything else
/// (an old number, one already gone) does nothing.
fn act(
    state: &mut AppState,
    notification: u32,
    action: NotificationAction,
    now: &Now,
    out: &mut Outcome,
) {
    if state
        .desktop
        .notifying
        .from_extensions
        .contains_key(&notification)
    {
        // It offers no buttons: only its banner does anything.
        if action == NotificationAction::Default {
            open_from_extension(state, notification, now, out);
        }
        return;
    }
    let Some((message, is_reaction)) = state
        .desktop
        .notifying
        .shown
        .get(&notification)
        .map(|shown| (shown.envelope.id, shown.is_reaction))
    else {
        tracing::debug!(notification, "notification button: not one on show");
        return;
    };
    // A reaction offers no buttons: Delete or Mark as read on it would act on
    // the message it points at.
    if is_reaction && action != NotificationAction::Default {
        return;
    }
    tracing::info!(
        notification,
        message = message.0,
        action = action.key(),
        "notification button"
    );
    match action.follow_up() {
        MailNotificationAction::Open => open(state, notification, now, out),
        MailNotificationAction::CopyCode => copy_code(state, notification, out),
        MailNotificationAction::MarkRead => {
            let Some(shown) = take_for_follow_up(state, notification, out) else {
                return;
            };
            mark_read_anywhere(state, &shown.envelope, now, out);
        }
        MailNotificationAction::Delete => {
            let Some(shown) = take_for_follow_up(state, notification, out) else {
                return;
            };
            mark_read_anywhere(state, &shown.envelope, now, out);
            delete(state, &shown.envelope, DeleteToast::Default, now, out);
        }
    }
}

/// The banner: show the main window and the mail, then open the message by
/// GNOME's steps ([`open_step`]). The notification stays until it is open.
fn open(state: &mut AppState, notification: u32, now: &Now, out: &mut Outcome) {
    let Some(envelope) = state
        .desktop
        .notifying
        .shown
        .get(&notification)
        .map(|shown| &shown.envelope)
    else {
        return;
    };
    let (message, folder) = (envelope.id, envelope.folder_id);
    open_message(state, message, Some(folder), now, out);
}

/// The banner of an extension's notification: it goes, the main window shows,
/// and its message opens when it names one. One whose folder is not known is
/// found only when the list or Everything holds it.
fn open_from_extension(state: &mut AppState, notification: u32, now: &Now, out: &mut Outcome) {
    let Some(notice) = state
        .desktop
        .notifying
        .from_extensions
        .remove(&notification)
    else {
        return;
    };
    withdraw_number(notification, out);
    match notice.open {
        Some((message, folder)) => open_message(state, message, folder, now, out),
        None => super::window_state::present(state, out),
    }
}

fn open_message(
    state: &mut AppState,
    message: MessageId,
    folder: Option<FolderId>,
    now: &Now,
    out: &mut Outcome,
) {
    let opening = Opening {
        message,
        folder,
        tried_folder: folder.is_none(),
        list_arrived: false,
    };
    super::window_state::present(state, out);
    contacts::mail_shown(state);
    state.desktop.notifying.opening = Some(opening);
    take_open_step(state, now, out);
}

fn take_open_step(state: &mut AppState, now: &Now, out: &mut Outcome) {
    let Some(opening) = state.desktop.notifying.opening else {
        return;
    };
    let step = open_step(OpenFacts {
        is_listed: state.list.find(opening.message).is_some(),
        shows_everything: state.view == ViewKey::Everything,
        is_list_settled: state.awaiting_list.is_none() && state.list.len() > 0,
        tried_folder: opening.tried_folder,
    });
    tracing::debug!(
        message = opening.message.0,
        ?step,
        "opening a notified message"
    );
    match step {
        OpenStep::Open => open_now(state, opening.message, now, out),
        OpenStep::ShowEverything => show_view(state, ViewKey::Everything, now, out),
        OpenStep::ShowFolder => {
            if let Some(opening) = state.desktop.notifying.opening.as_mut() {
                opening.tried_folder = true;
            }
            // Without a folder it counts as tried already.
            if let Some(id) = opening.folder {
                show_view(state, ViewKey::Folder { id }, now, out);
            }
        }
        OpenStep::Wait => {}
        OpenStep::GiveUp => state.desktop.notifying.opening = None,
    }
}

/// As a click on its row: the composer is left, the row selected, the
/// message opened and marked read. A reply folded into its conversation is
/// shown by opening the conversation first.
fn open_now(state: &mut AppState, message: MessageId, now: &Now, out: &mut Outcome) {
    state.desktop.notifying.opening = None;
    if state.list.position(message).is_none()
        && let Some(thread) = state.list.find(message).map(|envelope| envelope.thread_id)
    {
        state.expanded.insert(thread);
        state.list.set_expanded(thread, true);
    }
    let select = Intent::Select {
        ids: vec![message],
        mode: SelectMode::Replace,
    };
    match intents::apply(state, select, now) {
        Ok(chosen) => out.append(chosen),
        Err(error) => tracing::debug!(%error, "the notified message could not be opened"),
    }
    withdraw(state, message, out);
}

fn show_view(state: &mut AppState, view: ViewKey, now: &Now, out: &mut Outcome) {
    match intents::apply(state, Intent::SelectView { view }, now) {
        Ok(shown) => out.append(shown),
        Err(error) => {
            tracing::debug!(%error, "no view to look for the notified message in");
            state.desktop.notifying.opening = None;
        }
    }
}

/// Copy: the code to the clipboard, the notification down, then "Code
/// copied" or, with "Delete verification codes after copying", the message
/// to Trash with Undo.
fn copy_code(state: &mut AppState, notification: u32, out: &mut Outcome) {
    let Some(Shown { envelope, code, .. }) = forget_number(state, notification) else {
        return;
    };
    withdraw_number(notification, out);
    let Some(code) = code else {
        return;
    };
    out.effects.push(Effect::CopyText { text: code });
    code_copied(state, &envelope, out);
}

/// The code of `envelope` was put on the clipboard (by a notification's Copy
/// or the reader's code box): "Code copied", or with "Delete verification
/// codes after copying", the message to Trash with Undo.
pub(in crate::state) fn code_copied(state: &mut AppState, envelope: &Envelope, out: &mut Outcome) {
    let now = now(state);
    let place = CodePlace {
        is_in_trash: state.is_trash(envelope.folder_id),
        account_has_trash: state.has_trash(envelope.account_id),
    };
    let is_being_deleted = state.removals.pending.contains_key(&envelope.id);
    let cleanup_on = state.settings.cleanup_verification_codes;
    match after_code_copied(cleanup_on, is_being_deleted, Some(place)) {
        AfterCodeCopied::Nothing => {}
        AfterCodeCopied::SayCopied => {
            notices::say_for_message(state, envelope.id, tr!("Code copied"), out);
        }
        AfterCodeCopied::MoveToTrash => {
            delete(
                state,
                envelope,
                DeleteToast::AfterVerificationCopy,
                &now,
                out,
            );
        }
    }
}

/// Mark as read and Delete: the notification goes, and so does a click
/// still waiting to open the same message.
fn take_for_follow_up(state: &mut AppState, notification: u32, out: &mut Outcome) -> Option<Shown> {
    let shown = forget_number(state, notification)?;
    withdraw_number(notification, out);
    let notifying = &mut state.desktop.notifying;
    if notifying
        .opening
        .is_some_and(|open| open.message == shown.envelope.id)
    {
        notifying.opening = None;
    }
    Some(shown)
}

/// Mark the message read, on screen when listed; else the engine alone.
fn mark_read_anywhere(state: &mut AppState, envelope: &Envelope, now: &Now, out: &mut Outcome) {
    let id = envelope.id;
    if state.list.find(id).is_none() {
        out.commands.push(UiCommand::SetFlag {
            id,
            seen: Some(true),
            flagged: None,
        });
        return;
    }
    if !state.mark_seen(id, out) {
        return;
    }
    out.patch(crate::contract::PatchKind::ListChanged {
        list: state.list_meta(),
    });
    out.patch(crate::contract::PatchKind::Status {
        status: state.status_dto(),
    });
    if state.open_id() == Some(id) {
        let reader = state.reader_dto(now);
        out.patch(crate::contract::PatchKind::Reader { reader });
    }
}

/// The app's delete for one message, listed or not: to Trash with Undo, or
/// asked about first when it can only be erased.
fn delete(
    state: &mut AppState,
    envelope: &Envelope,
    toast: DeleteToast,
    now: &Now,
    out: &mut Outcome,
) {
    let disposition = delete_disposition(
        state.is_trash(envelope.folder_id),
        state.has_trash(envelope.account_id),
    );
    let split = DeleteSplit::new([(envelope.id, disposition)]);
    if split.needs_question() {
        // The question needs the window, which may be behind others.
        super::window_state::present(state, out);
        asking::ask(state, Ask::Delete(split), out);
        return;
    }
    deleting::remove_known(
        state,
        split,
        std::slice::from_ref(envelope),
        toast,
        now,
        out,
    );
}

/// Messages read in another app (the engine lists them seen) lose their
/// notification too. GNOME keeps those until unread reaches zero.
fn withdraw_seen(state: &mut AppState, envelopes: &[Envelope], out: &mut Outcome) {
    let numbers = &state.desktop.notifying.numbers;
    if numbers.is_empty() {
        return;
    }
    let read: Vec<MessageId> = envelopes
        .iter()
        .filter(|envelope| envelope.seen && numbers.contains_key(&envelope.id))
        .map(|envelope| envelope.id)
        .collect();
    for id in read {
        withdraw(state, id, out);
    }
}

/// Messages this outcome marks read lose their notification.
fn withdraw_read(state: &mut AppState, out: &mut Outcome) {
    let numbers = &state.desktop.notifying.numbers;
    if numbers.is_empty() {
        return;
    }
    let read: Vec<MessageId> = out
        .commands
        .iter()
        .flat_map(|command| match command {
            UiCommand::SetFlag {
                id,
                seen: Some(true),
                ..
            } => std::slice::from_ref(id),
            UiCommand::SetFlags {
                ids,
                seen: Some(true),
                ..
            } => ids.as_slice(),
            _ => &[],
        })
        .filter(|id| numbers.contains_key(id))
        .copied()
        .collect();
    for id in read {
        withdraw(state, id, out);
    }
}

/// Note that the view's list was replaced or merged, as
/// `conversations::list_replaced` (through `accepts_list`) and
/// `folder_appended` take them; a conversation-mode append only asks for the
/// list again, so it is not one.
fn note_list_for_opening(state: &mut AppState, event: &SyncEvent) {
    if state.desktop.notifying.opening.is_none() {
        return;
    }
    let lists_the_view = match event {
        SyncEvent::EnvelopesReplaced { kind, .. } => {
            conversations::accepts_list(state, *kind, MessageListMode::Flat)
        }
        SyncEvent::ConversationsReplaced { kind, .. } => {
            conversations::accepts_list(state, *kind, MessageListMode::Conversation)
        }
        SyncEvent::EnvelopesAppended { folder, .. } => {
            state.list_mode() == MessageListMode::Flat
                && state.search.is_none()
                && state.view_covers(*folder)
        }
        _ => false,
    };
    if lists_the_view && let Some(opening) = state.desktop.notifying.opening.as_mut() {
        opening.list_arrived = true;
    }
}

/// Take the message's notification down, if it has one.
fn withdraw(state: &mut AppState, message: MessageId, out: &mut Outcome) {
    let Some(notification) = state.desktop.notifying.numbers.get(&message).copied() else {
        return;
    };
    forget_number(state, notification);
    withdraw_number(notification, out);
}

fn withdraw_number(notification: u32, out: &mut Outcome) {
    out.effects.push(Effect::Platform(PlatformCall::Notify(
        NotifyCall::Withdraw { notification },
    )));
}

fn forget_number(state: &mut AppState, notification: u32) -> Option<Shown> {
    let notifying = &mut state.desktop.notifying;
    let shown = notifying.shown.remove(&notification)?;
    notifying.numbers.remove(&shown.envelope.id);
    Some(shown)
}

/// Unread across every account's inbox, as the GNOME badge counts it.
fn inbox_unread(state: &AppState) -> u32 {
    state
        .unread
        .values()
        .map(|(inbox, _)| *inbox)
        .fold(0, u32::saturating_add)
}

/// The time of the call being handled, in the user's zone.
type Now = DateTime<FixedOffset>;

/// A platform event brings no time of its own: the one `platform_event` was
/// handed, which the state keeps (it reads no clock).
fn now(state: &AppState) -> Now {
    state.utc_now().with_timezone(&state.zone)
}
