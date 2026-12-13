//! Which view to open at start from the saved folder, which account is the
//! chosen one, and whether to wait for the folder lists first. Ported from
//! the GNOME app (`alcedo-ui/src/folder_bar.rs`), which calls
//! [`startup_account`] for its account switcher.

use std::collections::HashMap;

use alcedo_core::{AccountId, Folder};

use crate::contract::{LastFolder, ViewKey};
use crate::folder_bar::find_restore_folder;

/// The view to open now, the chosen account (GNOME's switcher account) and
/// the saved folder still being waited for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupSelection {
    pub view: ViewKey,
    pub account: Option<AccountId>,
    pub pending_restore: Option<(AccountId, String)>,
}

/// The chosen account when the saved view spans accounts: the one saved in
/// `last-account` while it is known (or while no account is known yet),
/// else the first.
pub fn startup_account(
    last_account: Option<AccountId>,
    account_ids: &[AccountId],
) -> Option<AccountId> {
    last_account
        .filter(|id| account_ids.is_empty() || account_ids.contains(id))
        .or_else(|| account_ids.first().copied())
}

/// Restore [`LastFolder`] and `last-account` against the accounts and
/// folders known so far. A saved mailbox's account wins over `last-account`.
///
/// `account_ids` is empty until accounts have arrived, which means "not known
/// yet" rather than "removed". `folders` has an account's entry once that
/// account has sent its folder list.
pub fn resolve_startup_selection(
    last: &LastFolder,
    last_account: Option<AccountId>,
    account_ids: &[AccountId],
    folders: &HashMap<AccountId, Vec<Folder>>,
) -> StartupSelection {
    let spanning = |view: ViewKey| StartupSelection {
        view,
        account: startup_account(last_account, account_ids),
        pending_restore: None,
    };
    let of_mailbox = |view: ViewKey, account: Option<AccountId>| StartupSelection {
        view,
        account,
        pending_restore: None,
    };
    match last {
        LastFolder::Everything => spanning(ViewKey::Everything),
        // The older form: store ids, which `AppState` checks against the lists.
        LastFolder::Folder { id } => spanning(ViewKey::Folder { id: *id }),
        LastFolder::Mailbox { account, path } => {
            if let Some(folder) = folders
                .get(account)
                .and_then(|list| find_restore_folder(list, path))
            {
                return of_mailbox(ViewKey::Folder { id: folder.id }, Some(*account));
            }
            let is_account_gone = !account_ids.is_empty() && !account_ids.contains(account);
            if is_account_gone {
                return of_mailbox(ViewKey::Everything, account_ids.first().copied());
            }
            if folders.contains_key(account) {
                return of_mailbox(ViewKey::Everything, Some(*account));
            }
            StartupSelection {
                view: ViewKey::Everything,
                account: Some(*account),
                pending_restore: Some((*account, path.clone())),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcedo_core::{FolderId, SpecialUse};
    use uuid::Uuid;

    fn account() -> AccountId {
        AccountId(Uuid::from_u128(0xaaaa))
    }

    fn inbox_only() -> HashMap<AccountId, Vec<Folder>> {
        let inbox = Folder {
            id: FolderId(7),
            account_id: account(),
            imap_name: "INBOX".to_string(),
            delimiter: "/".to_string(),
            special: SpecialUse::Inbox,
            selectable: true,
            uidvalidity: None,
            uidnext: None,
            highest_modseq: None,
            unread: 0,
            total: 0,
        };
        HashMap::from([(account(), vec![inbox])])
    }

    fn mailbox(account: AccountId, path: &str) -> LastFolder {
        LastFolder::Mailbox {
            account,
            path: path.to_string(),
        }
    }

    fn resolved(view: ViewKey, account: Option<AccountId>) -> StartupSelection {
        StartupSelection {
            view,
            account,
            pending_restore: None,
        }
    }

    fn other() -> AccountId {
        AccountId(Uuid::from_u128(0xbbbb))
    }

    #[test]
    fn a_saved_unified_inbox_reopens_it() {
        assert_eq!(
            resolve_startup_selection(&LastFolder::Everything, None, &[account()], &HashMap::new()),
            resolved(ViewKey::Everything, Some(account()))
        );
    }

    #[test]
    fn resolve_startup_mailbox_when_folders_loaded() {
        assert_eq!(
            resolve_startup_selection(
                &mailbox(account(), "INBOX"),
                Some(other()),
                &[account(), other()],
                &inbox_only()
            ),
            resolved(ViewKey::Folder { id: FolderId(7) }, Some(account()))
        );
    }

    #[test]
    fn resolve_startup_mailbox_waits_when_folders_empty() {
        assert_eq!(
            resolve_startup_selection(&mailbox(account(), "Sent"), None, &[], &HashMap::new()),
            StartupSelection {
                view: ViewKey::Everything,
                account: Some(account()),
                pending_restore: Some((account(), "Sent".to_string())),
            }
        );
    }

    #[test]
    fn resolve_startup_mailbox_falls_back_when_account_gone() {
        let live = other();
        assert_eq!(
            resolve_startup_selection(
                &mailbox(account(), "INBOX"),
                Some(account()),
                &[live],
                &HashMap::new()
            ),
            resolved(ViewKey::Everything, Some(live))
        );
    }

    #[test]
    fn resolve_startup_mailbox_falls_back_when_imap_missing() {
        assert_eq!(
            resolve_startup_selection(
                &mailbox(account(), "Sent"),
                None,
                &[account()],
                &inbox_only()
            ),
            resolved(ViewKey::Everything, Some(account()))
        );
    }

    #[test]
    fn a_folder_saved_by_id_by_an_older_version_is_still_opened() {
        let last = LastFolder::Folder { id: FolderId(7) };
        assert_eq!(
            resolve_startup_selection(&last, None, &[], &HashMap::new()),
            resolved(ViewKey::Folder { id: FolderId(7) }, None)
        );
    }

    #[test]
    fn a_view_across_accounts_keeps_the_last_account() {
        let resolved = resolve_startup_selection(
            &LastFolder::Everything,
            Some(other()),
            &[account(), other()],
            &HashMap::new(),
        );
        assert_eq!(resolved.account, Some(other()));
    }

    #[test]
    fn the_last_account_is_trusted_before_accounts_arrive() {
        let resolved =
            resolve_startup_selection(&LastFolder::Everything, Some(other()), &[], &HashMap::new());
        assert_eq!(resolved.account, Some(other()));
    }

    #[test]
    fn a_removed_last_account_gives_the_first() {
        let resolved = resolve_startup_selection(
            &LastFolder::Everything,
            Some(other()),
            &[account()],
            &HashMap::new(),
        );
        assert_eq!(resolved.account, Some(account()));
    }

    #[test]
    fn no_accounts_and_no_last_account_choose_none() {
        assert_eq!(startup_account(None, &[]), None);
    }
}
