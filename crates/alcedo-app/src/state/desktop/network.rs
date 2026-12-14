//! The network state (task 6.8): the status bar's icon, whether the network
//! counts as up for the sync-error toast, and the "my command" mark of
//! Phase 5 review finding 9.
//!
//! **The mark.** The toast rule (`should_toast_sync_failure`) hides network
//! failures in the first 30 seconds, while offline, and after one toast per
//! outage: right for background sync, wrong for the answer to something the
//! person just asked for (a rule save that failed is then lost without a
//! word). The engine does not say which error answers which command (shared
//! with GNOME and Pro, so it stays as it is). Instead, each command of the
//! kinds below marks its account for [`SYNC_NETWORK_TOAST_GRACE`]; the
//! first engine error for that account inside the mark always toasts and
//! uses the mark up. An unrelated error in the same half minute may show
//! too: better than a lost save shown as nothing. Desktop only; GNOME keeps
//! its filter as it is.

use std::collections::HashMap;

use alcedo_core::{AccountId, SYNC_NETWORK_TOAST_GRACE, UiCommand};
use chrono::{DateTime, Utc};

use crate::contract::{NetworkDto, NetworkStateDto, PatchKind};
use crate::state::{AppState, Outcome};

pub use crate::network::NetworkLevel;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkEvent {
    /// The system's network state, at start and on each change.
    Changed { level: NetworkLevel },
}

/// What the network area keeps.
#[derive(Debug, Default)]
pub(in crate::state) struct Network {
    /// As the system last said; `None` until it says.
    level: Option<NetworkLevel>,
    /// When the person last sent a marked command, per account (`None`: the
    /// address book, whose errors name no account). At most one entry per
    /// account.
    marks: HashMap<Option<AccountId>, DateTime<Utc>>,
}

pub(super) fn on_event(state: &mut AppState, event: NetworkEvent, out: &mut Outcome) {
    let NetworkEvent::Changed { level } = event;
    if state.desktop.network.level == Some(level) {
        return;
    }
    tracing::info!(?level, "network state");
    state.desktop.network.level = Some(level);
    out.patch(PatchKind::Status {
        status: state.status_dto(),
    });
}

/// Unknown counts as up, as before the monitor; only Offline is down
/// (GIO's `is_network_available`, which GNOME's filter reads).
pub(super) fn is_up(state: &AppState) -> bool {
    state
        .desktop
        .network
        .level
        .is_none_or(NetworkLevel::is_available)
}

/// The status bar's icon and caption; none while the state is unknown.
pub(in crate::state) fn dto(state: &AppState) -> Option<NetworkDto> {
    let level = state.desktop.network.level?;
    Some(NetworkDto {
        state: state_dto(level),
        caption: level.caption().to_string(),
    })
}

fn state_dto(level: NetworkLevel) -> NetworkStateDto {
    match level {
        NetworkLevel::Online => NetworkStateDto::Online,
        NetworkLevel::Limited => NetworkStateDto::Limited,
        NetworkLevel::Portal => NetworkStateDto::Portal,
        NetworkLevel::Local => NetworkStateDto::Local,
        NetworkLevel::Offline => NetworkStateDto::Offline,
    }
}

/// After every event and intent: the marked commands going out now mark
/// their accounts. Each kind is sent only for the person's own action (a
/// save, a folder edit, a rule run), never by sync.
pub(super) fn refresh(state: &mut AppState, out: &Outcome) {
    let marked: Vec<Option<AccountId>> = out
        .commands
        .iter()
        .filter_map(|command| marked_account(state, command))
        .collect();
    if marked.is_empty() {
        return;
    }
    let now = state.utc_now();
    for account in marked {
        tracing::debug!(
            ?account,
            "a command of the person's own; its error will show"
        );
        state.desktop.network.marks.insert(account, now);
    }
}

/// The account a command of the person's own speaks for, as the engine
/// will name it in an error; `None` for a command that is not marked.
/// "Sync now" is not marked: it is the sync the filter is for.
fn marked_account(state: &AppState, command: &UiCommand) -> Option<Option<AccountId>> {
    let folder_account = |id| state.folder(id).map(|folder| Some(folder.account_id));
    match command {
        UiCommand::UpsertMessageRule(rule) => Some(Some(rule.account_id)),
        UiCommand::ReorderMessageRules { account, .. }
        | UiCommand::RunMessageRules { account, .. }
        | UiCommand::AdoptServerRules(account)
        | UiCommand::CreateFolder { account, .. }
        | UiCommand::UpdateAccount { id: account, .. } => Some(Some(*account)),
        UiCommand::RenameFolder { id, .. }
        | UiCommand::DeleteFolder(id)
        | UiCommand::EmptyFolder(id) => folder_account(*id),
        UiCommand::PgpGenerate { account, .. }
        | UiCommand::PgpImport { account, .. }
        | UiCommand::PgpExportPublic { account }
        | UiCommand::PgpSetSignOutgoing { account, .. }
        | UiCommand::PgpDeleteKey { account }
        | UiCommand::PgpAcceptPeer { account, .. } => Some(Some(*account)),
        UiCommand::UpsertIdentity(identity) => Some(Some(identity.account_id)),
        UiCommand::UpsertSignature(signature) => Some(Some(signature.account_id)),
        UiCommand::UpsertContact(_)
        | UiCommand::DeleteContacts(_)
        | UiCommand::UpsertGroup(_)
        | UiCommand::DeleteGroup(_) => Some(None),
        _ => None,
    }
}

/// Whether an engine error for `account` answers a command the person sent
/// within the grace period. Uses the mark up either way: only the first
/// error after a command is its answer.
pub(super) fn take_command_mark(state: &mut AppState, account: Option<AccountId>) -> bool {
    let Some(sent_at) = state.desktop.network.marks.remove(&account) else {
        return false;
    };
    let age = (state.utc_now() - sent_at).to_std().unwrap_or_default();
    let answers = age < SYNC_NETWORK_TOAST_GRACE;
    tracing::debug!(
        ?account,
        answers,
        "an engine error after a command of the person's own"
    );
    answers
}
