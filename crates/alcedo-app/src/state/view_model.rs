//! Turning [`AppState`] into the DTOs the front end draws. Read-only.

use std::collections::HashMap;

use alcedo_core::{
    Account, AccountId, Address, Envelope, Folder, FolderId, MessageId, MessageListMode,
    SpecialUse, avatar_from_label, folder_display_name, participant_summary, sanitize_accent_color,
    sanitize_avatar_text,
};
use alcedo_i18n::{ntr, tr};
use chrono::{DateTime, TimeZone, Utc};

use super::desktop::attachments_open;
use super::reader::{OpenReader, ReaderSlot};
use super::reader_extras;
use super::selecting::action_context;
use super::{AppState, Outcome};
use crate::actions::{header_dto, selection_bar_dto};
use crate::contract::{
    AccountChipDto, AccountDto, AddressDto, AuthNoticeDto, DateDto, FocusDto, FolderKind,
    FolderNodeDto, FolderTreeDto, ListMeta, PatchKind, PersonalFoldersDto, ReaderDto, RowDto,
    SelectionDto, StatusDto, UnreadDto, ViewKey,
};
use crate::date_label::label_kind;
use crate::folder_bar::{FolderTreeEntry, build_grouped_folder_tree, order_accounts};
use crate::size_label::format_message_size;
use crate::status_text::{
    FolderStats, SelectionInfo, StatusFolder, everything_title, format_folder, format_last_sync,
    format_selection_info, format_stats, format_sync_activity_tooltip, format_sync_status,
    multi_placeholder_title, sync_is_busy,
};

/// See [`AppState::row_names`].
pub(super) struct RowNames<'a> {
    folders: HashMap<FolderId, &'a Folder>,
    accounts: HashMap<AccountId, RowAccount<'a>>,
}

/// The chip is built once per account: naming its photo hashes the whole image.
struct RowAccount<'a> {
    account: &'a Account,
    chip: AccountChipDto,
}

pub(super) fn date_dto<Tz: TimeZone>(date: DateTime<Utc>, now: &DateTime<Tz>) -> DateDto {
    let zone = now.timezone();
    let kind = label_kind(date.with_timezone(&zone).date_naive(), now.date_naive());
    DateDto {
        utc_ms: date.timestamp_millis(),
        kind: kind.into(),
    }
}

fn address_dtos(addresses: &[Address]) -> Vec<AddressDto> {
    addresses
        .iter()
        .map(|address| AddressDto {
            display: address.display_name(),
            email: address.email.clone(),
        })
        .collect()
}

fn folder_node_dto(entry: FolderTreeEntry) -> FolderNodeDto {
    FolderNodeDto {
        id: entry.folder.id,
        name: folder_display_name(&entry.folder),
        kind: FolderKind::from(&entry.folder.special),
        path: entry.folder.imap_name,
        depth: entry.depth,
        unread: entry.folder.unread,
        hidden_unread: entry.hidden_unread,
        has_children: entry.has_children,
        expanded: entry.is_expanded,
        selectable: entry.folder.selectable,
    }
}

/// Names a conversation's first row lists, as in GNOME.
const ROW_PARTICIPANTS: usize = 3;

impl AppState {
    /// Accounts in the user's saved order, then the rest in engine order
    /// (GNOME's `order_accounts`).
    pub(super) fn ordered_accounts(&self) -> Vec<&alcedo_core::Account> {
        order_accounts(&self.accounts, &self.settings.account_order)
    }

    pub(super) fn account_dtos(&self) -> Vec<AccountDto> {
        self.ordered_accounts()
            .into_iter()
            .map(|account| {
                let chip = self.account_chip_dto(account);
                AccountDto {
                    id: account.id,
                    label: account.label().to_string(),
                    email: account.email.clone(),
                    accent: chip.accent,
                    avatar_text: chip.text,
                    photo_url: chip.photo_url,
                }
            })
            .collect()
    }

    /// An account's chip as it is saved: its photo, else its letters on its
    /// colour.
    pub(super) fn account_chip_dto(&self, account: &Account) -> AccountChipDto {
        AccountChipDto {
            text: chip_text(account),
            accent: account.accent_color.clone(),
            photo_url: self.photo_url(account.id, &account.avatar_image, false),
        }
    }

    pub(super) fn folder_tree_dto(&self, account: alcedo_core::AccountId) -> FolderTreeDto {
        let collapsed = self.collapsed_paths(account);
        let grouped = build_grouped_folder_tree(self.account_folders(account), &collapsed);
        let personal = (!grouped.personal.is_empty()).then(|| {
            let expanded = !self.settings.collapsed_personal_folders.contains(&account);
            PersonalFoldersDto {
                label: tr!("Folders"),
                tooltip: if expanded {
                    tr!("Collapse folders")
                } else {
                    tr!("Expand folders")
                },
                expanded,
                unread: grouped.personal_unread,
                nodes: grouped.personal.into_iter().map(folder_node_dto).collect(),
            }
        });
        FolderTreeDto {
            account,
            collapsed: self.settings.collapsed_accounts.contains(&account),
            nodes: grouped.system.into_iter().map(folder_node_dto).collect(),
            personal,
        }
    }

    pub(super) fn folder_tree_dtos(&self) -> Vec<FolderTreeDto> {
        self.ordered_accounts()
            .into_iter()
            .map(|account| self.folder_tree_dto(account.id))
            .collect()
    }

    pub(super) fn unread_dtos(&self) -> Vec<UnreadDto> {
        self.ordered_accounts()
            .into_iter()
            .filter_map(|account| {
                let (inbox, total) = *self.unread.get(&account.id)?;
                Some(UnreadDto {
                    account: account.id,
                    inbox,
                    total,
                })
            })
            .collect()
    }

    pub(super) fn auth_dtos(&self) -> Vec<AuthNoticeDto> {
        self.ordered_accounts()
            .into_iter()
            .filter_map(|account| {
                let message = self.auth_required.get(&account.id)?;
                Some(AuthNoticeDto {
                    account: account.id,
                    account_label: account.label().to_string(),
                    message: message.clone(),
                })
            })
            .collect()
    }

    /// The row of the selected message when there is exactly one.
    pub(super) fn selected_index(&self) -> Option<usize> {
        self.list.position(self.selection.single()?)
    }

    pub(super) fn list_meta(&self) -> ListMeta {
        // One context for the toolbar, the selection bar and (through the same
        // function) the menus and the palette, so a button and its menu item
        // can never disagree. It costs one pass over the selected rows, which
        // the selection bar already needed.
        let context = action_context(self);
        let count = self.selection.len() as u32;
        let focus = self.selection.focus().and_then(|id| {
            Some(FocusDto {
                id,
                index: u32::try_from(self.list.position(id)?).ok()?,
            })
        });
        ListMeta {
            view: self.view,
            version: self.list.version(),
            total: self.list.len() as u32,
            conversations: self.shown_list_mode() == MessageListMode::Conversation,
            selection: SelectionDto {
                count,
                focus,
                placeholder: (count > 1)
                    .then(|| multi_placeholder_title(count))
                    .or_else(|| self.opening_draft_text()),
                bar: (count > 1)
                    .then(|| selection_bar_dto(&context).map(Box::new))
                    .flatten(),
            },
            sort: self.sort_dto(),
            columns: self.column_dtos(),
            search: self.search_dto(),
            header: header_dto(&context),
            extension: super::extensions::list_dto(self),
        }
    }

    fn status_folder(&self) -> StatusFolder {
        let id = match self.view {
            ViewKey::Everything => return StatusFolder::UnifiedInbox,
            ViewKey::Search => {
                return StatusFolder::Search {
                    scope: self.search_scope_label(),
                };
            }
            ViewKey::Folder { id } => id,
            ViewKey::Extension { id } => {
                return super::extensions::status_title(self, id)
                    .map_or(StatusFolder::None, |(title, detail)| {
                        StatusFolder::Extension { title, detail }
                    });
            }
        };
        let Some((account, folder)) = self.folders.iter().find_map(|(account, folders)| {
            Some((*account, folders.iter().find(|folder| folder.id == id)?))
        }) else {
            return StatusFolder::None;
        };
        let account_label = (self.accounts.len() > 1)
            .then(|| self.accounts.iter().find(|a| a.id == account))
            .flatten()
            .map(|a| a.label().to_string());
        StatusFolder::Folder {
            name: folder_display_name(folder),
            account: account_label,
        }
    }

    /// "3 of 40" for one selected message, "3 selected" for several.
    fn selection_text(&self, total: u32) -> Option<String> {
        let info = match self.selected_index() {
            Some(index) => SelectionInfo::Position {
                index: index as u32 + 1,
                total,
            },
            None => SelectionInfo::Count(self.selection.len() as u32),
        };
        format_selection_info(info)
    }

    pub(super) fn status_dto(&self) -> StatusDto {
        let folder_text = match self.status_folder() {
            StatusFolder::UnifiedInbox => everything_title(),
            other => format_folder(&other),
        };
        // As in GNOME, the status bar counts messages, not rows.
        let total = self.list.message_count() as u32;
        let selection_text = self.selection_text(total);
        let raw_sync = self.raw_sync();
        StatusDto {
            folder_text,
            stats_text: format_stats(FolderStats {
                total,
                unread: self.list.unread(),
                starred: self.list.starred(),
            }),
            selection_text,
            sync_text: format_sync_status(raw_sync),
            sync_busy: sync_is_busy(raw_sync),
            last_sync_text: self.last_sync_text(),
            sync_tip: format_sync_activity_tooltip(
                self.status_account().map(|account| account.email.as_str()),
                raw_sync,
            ),
            network: super::desktop::network::dto(self),
        }
    }

    /// What the status bar's sync part reports: GNOME's own words for demo
    /// data and for a store without accounts, else what the engine last said.
    fn raw_sync(&self) -> Option<&str> {
        if self.config.mock {
            Some("Mock data")
        } else if self.accounts.is_empty() && !self.config.had_accounts {
            Some("No accounts")
        } else {
            self.sync_status.as_deref()
        }
    }

    /// The account whose state the status bar follows: the one the folder on
    /// screen belongs to. With Everything or a search, all of them.
    fn status_account(&self) -> Option<&Account> {
        let ViewKey::Folder { id } = self.view else {
            return None;
        };
        let owner = self.folder(id)?.account_id;
        self.accounts.iter().find(|account| account.id == owner)
    }

    /// Whether a status from `account` is the one the bar shows.
    pub(super) fn status_follows(&self, account: AccountId) -> bool {
        self.status_account().is_none_or(|own| own.id == account)
    }

    fn last_sync_text(&self) -> String {
        match self.last_sync {
            Some(at) => format_last_sync(at, self.utc_now()),
            None => tr!("Never synced"),
        }
    }

    /// The half-minute tick: send the status again when the last-sync words
    /// have moved on.
    pub(super) fn refresh_clock(&mut self, out: &mut Outcome) {
        let text = self.last_sync_text();
        if text != self.last_sync_shown {
            self.last_sync_shown = text;
            out.patch(PatchKind::Status {
                status: self.status_dto(),
            });
        }
    }

    /// Folder and account names by id, looked up once for a window of rows.
    pub(super) fn row_names(&self) -> RowNames<'_> {
        RowNames {
            folders: self
                .folders
                .values()
                .flatten()
                .map(|folder| (folder.id, folder))
                .collect(),
            accounts: self
                .accounts
                .iter()
                .map(|account| {
                    let chip = self.account_chip_dto(account);
                    (account.id, RowAccount { account, chip })
                })
                .collect(),
        }
    }

    pub(super) fn row_dto<Tz: TimeZone>(
        &self,
        envelope: &Envelope,
        names: &RowNames,
        now: &DateTime<Tz>,
    ) -> RowDto {
        let folder = names.folders.get(&envelope.folder_id);
        let account = names.accounts.get(&envelope.account_id);
        let mut row = RowDto {
            folder_label: folder.map_or_else(|| tr!("Unknown"), |f| folder_display_name(f)),
            folder_kind: FolderKind::from(folder.map_or(&SpecialUse::Other, |f| &f.special)),
            account_label: account
                .map_or_else(|| tr!("Unknown"), |a| a.account.label().to_string()),
            account_chip: account.map_or_else(
                || AccountChipDto {
                    text: "?".to_string(),
                    accent: sanitize_accent_color(&envelope.account_accent),
                    photo_url: None,
                },
                |a| a.chip.clone(),
            ),
            deleted: envelope.deleted_at.map(|at| date_dto(at, now)),
            id: envelope.id,
            sender: envelope
                .from
                .first()
                .map(Address::display_name)
                .unwrap_or_else(|| tr!("Unknown")),
            subject: envelope.display_subject(),
            preview: if self.settings.show_message_preview {
                envelope.display_snippet()
            } else {
                String::new()
            },
            date: date_dto(envelope.date, now),
            size_label: format_message_size(envelope.size_bytes),
            seen: envelope.seen,
            flagged: envelope.flagged,
            has_attachments: envelope.has_attachments,
            selected: self.selection.contains(envelope.id),
            thread_count: 1,
            indent: 0,
            expanded: None,
            unread_count: u32::from(!envelope.seen),
            unread_label: None,
        };
        self.add_thread_to_row(&mut row, envelope, now);
        row
    }

    /// In conversation mode: indent a reply, and make the first row speak for
    /// the whole conversation, as GNOME's collapsed row does.
    fn add_thread_to_row<Tz: TimeZone>(
        &self,
        row: &mut RowDto,
        envelope: &Envelope,
        now: &DateTime<Tz>,
    ) {
        let Some(thread) = self.list.thread(envelope.thread_id) else {
            return;
        };
        if thread.root != envelope.id {
            row.indent = 1;
            return;
        }
        row.sender = participant_summary(&thread.participants, ROW_PARTICIPANTS);
        row.date = date_dto(thread.latest_date, now);
        row.size_label = format_message_size(thread.latest_size);
        row.seen = thread.unread_count == 0;
        row.flagged = thread.any_flagged;
        row.has_attachments = thread.any_attachments;
        row.thread_count = thread.members.len() as u32;
        row.expanded = Some(self.expanded.contains(&envelope.thread_id));
        row.unread_count = thread.unread_count;
        row.unread_label = (thread.unread_count > 1)
            .then(|| ntr!("{n} unread", "{n} unread", thread.unread_count));
    }

    /// The main window's reader.
    pub(super) fn reader_dto<Tz: TimeZone>(&self, now: &DateTime<Tz>) -> Option<ReaderDto> {
        let reader = self.reader.as_ref()?;
        self.reader_dto_in(ReaderSlot::Main, reader, now)
    }

    /// What the reader showing message `id` (the main one, else the one in
    /// its own window) shows.
    pub(super) fn reader_dto_for<Tz: TimeZone>(
        &self,
        id: MessageId,
        now: &DateTime<Tz>,
    ) -> Option<ReaderDto> {
        let (slot, reader) = match self.reader.as_ref().filter(|reader| reader.id == id) {
            Some(reader) => (ReaderSlot::Main, reader),
            None => (ReaderSlot::Window(id), self.window_readers.get(&id)?),
        };
        self.reader_dto_in(slot, reader, now)
    }

    fn reader_dto_in<Tz: TimeZone>(
        &self,
        slot: ReaderSlot,
        reader: &OpenReader,
        now: &DateTime<Tz>,
    ) -> Option<ReaderDto> {
        let envelope = self.envelope_of(slot)?;
        let body = reader.body.as_ref();
        let allow_remote = self.allows_remote_images(envelope, body);
        Some(ReaderDto {
            id: envelope.id,
            subject: envelope.display_subject(),
            from: address_dtos(&envelope.from),
            to: address_dtos(&envelope.to),
            cc: address_dtos(&envelope.cc),
            date: date_dto(envelope.date, now),
            seen: envelope.seen,
            flagged: envelope.flagged,
            doc_url: body
                .and_then(|body| body.document.as_ref())
                .map(|doc| doc.url.clone()),
            has_blocked_remote_images: body
                .is_some_and(|body| body.has_remote_images && !allow_remote),
            attachments: attachments_open::attachment_dtos(self, reader),
            attachments_pending: body.is_some_and(|body| body.attachments_pending),
            save_all: attachments_open::save_all_dto(self, reader),
            extras: Box::new(reader_extras::extras_dto(self, envelope.id)),
        })
    }
}

/// The account chip: the user's own two letters, else initials of the label
/// (as the GNOME app draws it).
pub(super) fn chip_text(account: &Account) -> String {
    let custom = sanitize_avatar_text(&account.avatar_text);
    if custom.is_empty() {
        avatar_from_label(account.label())
    } else {
        custom
    }
}
