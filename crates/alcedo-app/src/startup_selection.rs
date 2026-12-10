//! Which view to open at start from the saved folder, and whether to wait for
//! the folder lists first. Ported from the GNOME app
//! (`alcedo-ui/src/folder_bar.rs`); the desktop app has no account switcher, so
//! only the view is chosen here.

use std::collections::HashMap;

use alcedo_core::{AccountId, Folder};

use crate::contract::{LastFolder, ViewKey};
use crate::folder_bar::find_restore_folder;

/// The view to open now, and the saved folder still being waited for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupSelection {
    pub view: ViewKey,
    pub pending_restore: Option<(AccountId, String)>,
}

/// Restore [`LastFolder`] against the accounts and folders known so far.
///
/// `account_ids` is empty until accounts have arrived, which means "not known
/// yet" rather than "removed". `folders` has an account's entry once that
/// account has sent its folder list.
pub fn resolve_startup_selection(
    last: &LastFolder,
    account_ids: &[AccountId],
    folders: &HashMap<AccountId, Vec<Folder>>,
) -> StartupSelection {
    let open = |view: ViewKey| StartupSelection {
        view,
        pending_restore: None,
    };
    match last {
        LastFolder::Everything => open(ViewKey::Everything),
        // The older form: store ids, which `AppState` checks against the lists.
        LastFolder::Folder { id } => open(ViewKey::Folder { id: *id }),
        LastFolder::Mailbox { account, path } => {
            if let Some(folder) = folders
                .get(account)
                .and_then(|list| find_restore_folder(list, path))
            {
                return open(ViewKey::Folder { id: folder.id });
            }
            let is_account_gone = !account_ids.is_empty() && !account_ids.contains(account);
            if is_account_gone || folders.contains_key(account) {
                return open(ViewKey::Everything);
            }
            StartupSelection {
                view: ViewKey::Everything,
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

    fn resolved(view: ViewKey) -> StartupSelection {
        StartupSelection {
            view,
            pending_restore: None,
        }
    }

    #[test]
    fn a_saved_unified_inbox_reopens_it() {
        assert_eq!(
            resolve_startup_selection(&LastFolder::Everything, &[account()], &HashMap::new()),
            resolved(ViewKey::Everything)
        );
    }

    #[test]
    fn resolve_startup_mailbox_when_folders_loaded() {
        assert_eq!(
            resolve_startup_selection(&mailbox(account(), "INBOX"), &[account()], &inbox_only()),
            resolved(ViewKey::Folder { id: FolderId(7) })
        );
    }

    #[test]
    fn resolve_startup_mailbox_waits_when_folders_empty() {
        assert_eq!(
            resolve_startup_selection(&mailbox(account(), "Sent"), &[], &HashMap::new()),
            StartupSelection {
                view: ViewKey::Everything,
                pending_restore: Some((account(), "Sent".to_string())),
            }
        );
    }

    #[test]
    fn resolve_startup_mailbox_falls_back_when_account_gone() {
        let live = AccountId(Uuid::from_u128(0xbbbb));
        assert_eq!(
            resolve_startup_selection(&mailbox(account(), "INBOX"), &[live], &HashMap::new()),
            resolved(ViewKey::Everything)
        );
    }

    #[test]
    fn resolve_startup_mailbox_falls_back_when_imap_missing() {
        assert_eq!(
            resolve_startup_selection(&mailbox(account(), "Sent"), &[account()], &inbox_only()),
            resolved(ViewKey::Everything)
        );
    }

    #[test]
    fn a_folder_saved_by_id_by_an_older_version_is_still_opened() {
        let last = LastFolder::Folder { id: FolderId(7) };
        assert_eq!(
            resolve_startup_selection(&last, &[], &HashMap::new()),
            resolved(ViewKey::Folder { id: FolderId(7) })
        );
    }
}
