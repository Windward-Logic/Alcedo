//! How user actions from the front end change the screen and what they ask
//! of the engine. Each intent is checked against what the screen shows.

use alcedo_core::{
    AccountId, Folder, FolderId, MessageId, UiCommand, folder_is_mutable, normalize_sender_email,
};
use chrono::{DateTime, TimeZone};

use super::asking::Ask;
use super::selecting::{FlagChange, action_context, change_flags, select};
use super::{AppState, Effect, IntentError, Outcome};
use super::{
    account_page, account_picker, activity, adding_account, appearance, asking, attaching,
    auth_banner, columns, composing, contacts, conversations, deleting, desktop, extensions,
    folder_editing, folder_menus, folder_pane, folding, help, identities, moving, notices,
    overlays, palette, preferences, removing_account, replying, rules, search, sending, settings,
    sign_in, signature_dialog, signing, spaces,
};
use super::{message_actions, pgp_keys};
use crate::actions::{self, GET_PRO_URL};
use crate::contract::{
    FolderPath, Intent, MessageListMode, PatchKind, PickerMode, PreferencesTab, SettingChange,
    ViewKey,
};
use crate::link_check::link_key;
use crate::move_rules::SpecialMove;
use crate::reader_body::mailto_address;
use composing::{Place, WindowTitle};
use replying::Reply;

#[expect(clippy::too_many_lines)]
pub(super) fn apply<Tz: TimeZone>(
    state: &mut AppState,
    intent: Intent,
    now: &DateTime<Tz>,
) -> Result<Outcome, IntentError> {
    let mut out = Outcome::default();
    let shows_mail = contacts::shows_mail(&intent);
    match intent {
        Intent::ComposeNew { to } => composing::compose(state, to.as_deref(), &mut out),
        Intent::Reply { id, mode } => {
            replying::start(
                state,
                id,
                Reply::To(mode.into()),
                Place::Inline,
                now,
                &mut out,
            )?;
        }
        Intent::Forward { id } => {
            replying::start(state, id, Reply::Forward, Place::Inline, now, &mut out)?;
        }
        Intent::ReplyInWindow { id, mode } => {
            let place = Place::Window(WindowTitle::Reply);
            replying::start(state, id, Reply::To(mode.into()), place, now, &mut out)?;
        }
        Intent::ForwardInWindow { id } => {
            let place = Place::Window(WindowTitle::Forward);
            replying::start(state, id, Reply::Forward, place, now, &mut out)?;
        }
        Intent::ComposerEdit { id, change } => composing::edit(state, id, change, &mut out)?,
        Intent::ComposerBody { id, body, format } => {
            composing::set_body(state, id, body, format, &mut out)?;
        }
        Intent::ComposerFormat { id, format, body } => {
            composing::choose_format(state, id, format.into(), body, &mut out)?;
        }
        Intent::ComposerHtmlSource { id, html } => {
            composing::set_html_source(state, id, &html, &mut out)?;
        }
        Intent::ComposerPreview { id, shown } => {
            composing::show_preview(state, id, shown, &mut out)?;
        }
        Intent::AttachFiles { id } => {
            out.effects
                .push(attaching::ask_for_files(state, id, false)?);
        }
        Intent::InsertImages { id } => {
            out.effects.push(attaching::ask_for_files(state, id, true)?);
        }
        Intent::AttachPaths {
            id,
            paths,
            over_body,
        } => attaching::attach_dropped(state, id, paths, over_body, &mut out)?,
        Intent::RemoveAttachment { id, attachment } => {
            attaching::remove(state, id, attachment, &mut out)?;
        }
        Intent::PastedImageTooLarge { id } => attaching::paste_too_large(state, id, &mut out)?,
        Intent::RecipientCommit { id, field } => {
            composing::commit_recipients(state, id, field, &mut out)?;
        }
        Intent::RecipientAdd { id, field, text } => {
            composing::add_recipients_from_text(state, id, field, &text, &mut out)?;
        }
        Intent::RecipientAddGroup { id, field, group } => {
            composing::add_group(state, id, field, group, &mut out)?;
        }
        Intent::RecipientRemove { id, field, text } => {
            composing::remove_recipient(state, id, field, &text, &mut out)?;
        }
        Intent::RecipientEdit { id, field, text } => {
            composing::edit_recipient(state, id, field, &text, &mut out)?;
        }
        Intent::ComposerSignature { id, include } => {
            signing::set_included(state, id, include, &mut out)?;
        }
        Intent::InsertSnippet { id, snippet } => {
            signing::insert_snippet(state, id, snippet, &mut out)?;
        }
        Intent::Discard { id } => composing::discard(state, id, &mut out)?,
        Intent::PopOut { id } => composing::pop_out(state, id, &mut out)?,
        Intent::Send { id } => sending::send(state, id, &mut out)?,
        Intent::RunSendAction { id, action } => {
            extensions::run_send_action(state, id, &action, &mut out)?;
        }
        Intent::RunComposerTool { id, tool, payload } => {
            extensions::run_composer_tool(state, id, &tool, payload, &mut out)?;
        }
        Intent::SelectView { view } => {
            known_view(state, view)?;
            let left = state.view;
            switch_view(state, view, &mut out);
            composing::view_chosen(state, left, &mut out);
            // An extension's view is not reopened at the next start.
            if !matches!(view, ViewKey::Extension { .. }) {
                state.settings.last_folder = Some(state.last_folder_for(view));
                settings::save(state, &mut out);
            }
        }
        Intent::Extension { extension, payload } => {
            extensions::web_intent(state, &extension, payload, &mut out)?;
        }
        Intent::ExtensionHeaderToggle { id, active } => {
            extensions::header_toggled(state, id, active, &mut out)?;
        }
        Intent::ExtensionSectionToggled { title } => {
            extensions::section_toggled(state, &title, &mut out)?;
        }
        Intent::ExtensionViewsReordered { dragged, target } => {
            extensions::views_reordered(state, dragged, target, &mut out);
        }
        Intent::Search {
            query,
            scope,
            filter,
        } => search::submit(state, &query, scope, filter, &mut out)?,
        Intent::FocusSearch { view } => {
            if let Some(view) = view {
                let chosen = apply(state, Intent::SelectView { view }, now)?;
                out.append(chosen);
            }
            out.patch(PatchKind::FocusSearch { select_all: true });
        }
        Intent::Select { ids, mode } => {
            listed(state, &ids)?;
            composing::leave(state, &mut out);
            select(state, &ids, mode)?;
            state.list.touch();
            state.pick_open_message(&ids, now, &mut out);
            state.show_selection(now, &mut out);
        }
        Intent::SelectAll => {
            composing::leave(state, &mut out);
            state.selection.select_all(state.list.ids());
            state.list.touch();
            state.show_selection(now, &mut out);
        }
        Intent::SetSeen { target, seen } => {
            change_flags(state, target, FlagChange::Seen(seen), now, &mut out)?;
        }
        Intent::SetFlagged { target, flagged } => {
            change_flags(state, target, FlagChange::Flagged(flagged), now, &mut out)?;
        }
        // As in GNOME, Delete over the composer is about the message written.
        Intent::Delete => match state.composing.shown_id() {
            Some(id) => composing::discard(state, id, &mut out)?,
            None => deleting::delete_selection(state, now, &mut out),
        },
        Intent::DeletePermanently => deleting::ask_to_expunge_selection(state, &mut out),
        Intent::Undo => deleting::undo(state, now, &mut out),
        Intent::UndoToast { id } => {
            if !notices::press_undo(state, id, &mut out) {
                sending::undo_toast(state, id, now, &mut out);
            }
        }
        Intent::ToastAction { id } => {
            if let Some(view) = notices::press_action(state, id, &mut out) {
                let chosen = apply(state, Intent::SelectView { view }, now)?;
                out.append(chosen);
            }
        }
        Intent::AnswerDateTime { id, choice } => {
            asking::answer_date_time(state, id, &choice, &mut out)?;
        }
        Intent::DescribeDateTime { id, date, time } => {
            asking::describe_date_time(state, id, &date, &time, &mut out);
        }
        Intent::AnswerConfirm {
            id,
            accept,
            date,
            other,
        } => {
            asking::answer(state, id, accept, other, date.as_deref(), now, &mut out)?;
        }
        Intent::DismissToast { id } => deleting::dismiss_toast(state, id, &mut out),
        Intent::OpenActivityLog => activity::open(state, &mut out),
        Intent::CloseActivityLog => activity::close(state, &mut out),
        Intent::ClearActivityLog => activity::ask_to_clear(state, &mut out),
        Intent::SetActivityFilter { kind, on } => {
            activity::set_filter(state, kind, on, &mut out);
        }
        Intent::CopyActivityLog => activity::copy(state, &mut out),
        Intent::SaveActivityLog => activity::save(state, &mut out),
        Intent::RefreshClock => state.refresh_clock(&mut out),
        Intent::RunAction { id } if extensions::is_extension_action(&id) => {
            // Read before the menu closes: it says which row is meant, and
            // whether the item is one of the main menu's help items.
            let row = state.overlays.folder_menu_target();
            let from_main_menu = state.overlays.is_main_menu_open();
            overlays::close_menu(state, &mut out);
            palette::close_any(state, &mut out);
            if !(from_main_menu && extensions::run_help_action(state, &id, &mut out)) {
                extensions::run_action(state, &id, row, &mut out)?;
            }
        }
        Intent::RunAction { id } if spaces::is_space_action(&id) => {
            let space = spaces::named_by_action(state, &id)?;
            overlays::close_menu(state, &mut out);
            palette::close_any(state, &mut out);
            spaces::show(state, space, &mut out);
        }
        Intent::RunAction { id } => {
            // Read before anything closes: the menu says which folder is
            // meant, and an open palette or main menu that its keys close it.
            let context = action_context(state);
            let intent = actions::resolve(&id, &context).ok_or(IntentError::UnknownAction)?;
            overlays::close_menu(state, &mut out);
            palette::close_any(state, &mut out);
            if let Some(intent) = intent {
                let ran = apply(state, intent, now)?;
                out.append(ran);
            }
        }
        Intent::Archive => moving::special_move(state, SpecialMove::Archive, now, &mut out),
        Intent::MarkJunk { junk } => {
            let movement = if junk {
                SpecialMove::Junk
            } else {
                SpecialMove::NotJunk
            };
            moving::special_move(state, movement, now, &mut out);
        }
        Intent::MoveTo { folder } => {
            let ids = selected_ids(state);
            moving::move_to_folder(state, &ids, folder, now, &mut out)?;
        }
        Intent::CopyTo { folder } => {
            let ids = selected_ids(state);
            moving::copy_to_folder(state, &ids, folder, &mut out)?;
        }
        Intent::DropOnFolder { folder, id, copy } => {
            moving::drop_on_folder(state, folder, id, copy, now, &mut out)?;
        }
        Intent::OpenFolderPicker { mode } => match mode {
            PickerMode::Move | PickerMode::Copy => overlays::open_picker(state, mode, &mut out),
            PickerMode::RunRules | PickerMode::RuleFolder { .. } => {
                rules::open_picker(state, mode, &mut out)?;
            }
        },
        Intent::FilterPicker { id, query } => {
            overlays::filter_picker(state, id, query, &mut out)?;
        }
        Intent::TogglePickerFolder { id, path } => {
            overlays::toggle_picker_folder(state, id, path, &mut out);
        }
        Intent::AnswerPicker { id, folder } => {
            overlays::answer_picker(state, id, folder, now, &mut out)?;
        }
        Intent::OpenRowMenu { id } => {
            // A menu on a row not selected yet selects it, to read it.
            listed(state, &[id])?;
            if !state.selection.contains(id) {
                composing::leave(state, &mut out);
            }
            overlays::open_row_menu(state, id, now, &mut out)?;
        }
        Intent::OpenFolderMenu { target } => folder_menus::open(state, target, &mut out)?,
        Intent::CloseMenu => overlays::close_menu(state, &mut out),
        Intent::OpenMainMenu => overlays::open_main_menu(state, &mut out),
        Intent::OpenReplyMenu => overlays::open_reply_menu(state, &mut out),
        Intent::OpenForwardMenu => overlays::open_forward_menu(state, &mut out),
        Intent::OpenPalette => palette::open(state, &mut out),
        Intent::FilterPalette { id, query } => palette::filter(state, id, query, &mut out)?,
        Intent::ClosePalette { id } => palette::close(state, id, &mut out),
        Intent::SetSetting { change } => settings::set(state, change, now, &mut out)?,
        Intent::InsertSearchOperator { token } => {
            search::insert_operator(state, &token, &mut out)?;
        }
        Intent::GetPro => out.effects.push(Effect::OpenExternal {
            url: GET_PRO_URL.to_string(),
        }),
        Intent::Quit => super::desktop::tray::quit(state, &mut out),
        Intent::SignIn {
            provider,
            email,
            name,
        } => sign_in::start(state, provider, &email, &name, &mut out),
        Intent::SignInAgain { account } => account_page::sign_in_again(state, account, &mut out)?,
        Intent::ReconnectAccount => auth_banner::press(state, &mut out)?,
        Intent::CancelSignIn { place } => sign_in::cancel(state, place, &mut out),
        Intent::OpenAddAccount => adding_account::open(state, &mut out),
        Intent::EditAddAccount { id, change } => {
            adding_account::edit(state, id, change, &mut out)?;
        }
        Intent::AddAccount { id, form } => adding_account::submit(state, id, form, &mut out)?,
        Intent::CloseAddAccount { id } => adding_account::close(state, id, &mut out),
        Intent::OpenPreferences => preferences::open(state, &mut out),
        Intent::ManageSnippets => {
            preferences::open_on_tab(state, PreferencesTab::Composing, &mut out);
            desktop::window_state::present(state, &mut out);
        }
        Intent::ClosePreferences { id } => preferences::close(state, id, &mut out)?,
        Intent::OpenAccountSettings { account } => {
            preferences::open_account(state, account, &mut out)?;
        }
        Intent::ShowAccountPage { id, account } => {
            preferences::show_account(state, id, account, &mut out)?;
        }
        Intent::LeaveAccountPage { page } => account_page::leave(state, page, &mut out)?,
        Intent::EditAccountSettings { page, change } => {
            account_page::edit(state, page, change, &mut out)?;
        }
        Intent::SaveAccountSettings { page, passwords } => {
            account_page::save(state, page, &passwords, &mut out)?;
        }
        Intent::AnswerLeaveAccountPage {
            page,
            answer,
            passwords,
        } => account_page::answer(state, page, answer, &passwords, &mut out)?,
        Intent::AskRemoveAccount { page } => removing_account::ask(state, page, &mut out)?,
        Intent::AnswerRemoveAccount { page, answer } => {
            removing_account::answer(state, page, answer, &mut out)?;
        }
        Intent::PickAvatar { page } => account_page::pick_photo(state, page, &mut out)?,
        Intent::EditFromAddresses { page, change } => identities::edit(state, page, change)?,
        Intent::OpenIdentityDialog { page, identity } => {
            identities::open(state, page, identity)?;
        }
        Intent::SaveIdentity {
            page,
            dialog,
            name,
            email,
        } => identities::save(state, page, dialog, &name, &email, &mut out)?,
        Intent::CloseIdentityDialog { page } => identities::close(state, page)?,
        Intent::DeleteIdentity { page, identity } => {
            identities::delete(state, page, identity, &mut out)?;
        }
        Intent::OpenSignatureDialog { page } => signature_dialog::open(state, page, &mut out)?,
        Intent::TypeSignature { dialog, html } => signature_dialog::typed(state, dialog, &html)?,
        Intent::LeaveSignatureSource { dialog, html } => {
            signature_dialog::source_left(state, dialog, &html)?;
        }
        Intent::InsertSignatureImage { dialog } => {
            signature_dialog::insert_image(state, dialog, &mut out)?;
        }
        Intent::SaveSignature { dialog, html } => {
            signature_dialog::save(state, dialog, &html, &mut out)?;
        }
        Intent::CloseSignatureDialog { dialog } => signature_dialog::close(state, dialog)?,
        Intent::Preferences { id, action } => {
            preferences::act(state, id, action, now, &mut out)?;
        }
        Intent::Contacts { action } => contacts::act(state, action, now, &mut out)?,
        Intent::Rules { action } => rules::act(state, action, now, &mut out)?,
        Intent::OpenHelp { topic } => help::open_help(state, topic, &mut out),
        Intent::OpenHelpSection { section } => help::open_help_section(state, &section, &mut out),
        Intent::OpenShortcuts => help::open_shortcuts(state),
        Intent::CloseShortcuts => help::close_shortcuts(state),
        Intent::OpenAbout => help::open_about(state),
        Intent::CloseAbout => help::close_about(state),
        Intent::ChooseAccount { account } => {
            account_picker::choose(state, account, &mut out)?;
        }
        Intent::ReorderAccount { account, before } => {
            folder_pane::reorder(state, account, before, &mut out)?;
        }
        Intent::SetAccountHidden { account, hidden } => {
            folder_pane::set_hidden(state, account, hidden, &mut out)?;
        }
        Intent::ToggleHiddenAccounts => folder_pane::toggle_hidden_area(state),
        Intent::TogglePersonalFolders { account } => {
            folder_pane::toggle_personal_folders(state, account, &mut out)?;
        }
        Intent::SetFolderPaneWidth { width } => folder_pane::set_width(state, width, &mut out),
        Intent::Attachment { action } => desktop::attachment_intent(state, action, &mut out)?,
        Intent::Pgp { page, action } => pgp_keys::act(state, page, action, &mut out)?,
        Intent::Message { id, action } => {
            message_actions::act(state, id, action, now, &mut out)?;
        }
        Intent::OpenColumnMenu => overlays::open_column_menu(state, &mut out),
        Intent::OpenViewOptions => overlays::open_view_options(state, &mut out),
        Intent::ToggleThread { id } => {
            conversations::toggle_thread(state, id, now, &mut out)?;
        }
        Intent::SetConversationMode { enabled } => {
            let mode = if enabled {
                MessageListMode::Conversation
            } else {
                MessageListMode::Flat
            };
            settings::set(state, SettingChange::MessageListMode(mode), now, &mut out)?;
        }
        Intent::SortBy { column } => columns::sort_by(state, column, &mut out)?,
        Intent::SetColumns { change } => columns::change(state, change, &mut out)?,
        Intent::NewFolder { account, parent } => {
            folder_editing::open_create(state, account, parent, &mut out)?;
        }
        Intent::RenameFolder { folder } => folder_editing::open_edit(state, folder, &mut out)?,
        Intent::ToggleEditorFolder { id, path } => {
            folder_editing::toggle(state, id, path, &mut out);
        }
        Intent::AnswerFolderEditor { id, name, parent } => {
            folder_editing::answer(state, id, name, parent, &mut out)?;
        }
        Intent::DeleteFolder { folder } => {
            require_folder(state, folder, folder_is_mutable)?;
            asking::ask(state, Ask::DeleteFolder(folder), &mut out);
        }
        Intent::EmptyFolder { folder } => {
            require_folder(state, folder, |folder| folder.selectable)?;
            asking::ask(state, Ask::EmptyFolder(folder), &mut out);
        }
        Intent::DeleteFolderBefore { folder } => {
            let today = now.date_naive();
            require_folder(state, folder, |folder| folder.selectable)?;
            asking::ask(state, Ask::DeleteBefore { folder, today }, &mut out);
        }
        Intent::MarkViewRead { view } => {
            known_view(state, view)?;
            folding::mark_read(state, view, now, &mut out);
        }
        Intent::SyncView { view } => {
            known_view(state, view)?;
            folding::sync_view(state, view, &mut out);
        }
        Intent::LoadRemoteImages { id } => {
            state.list.find(id).ok_or(IntentError::UnknownMessage)?;
            state.remote_allowed.insert(id);
            out.commands.push(UiCommand::LoadRemoteImages(id));
            // The engine only remembers the choice and sends nothing back, so
            // the document is made again here from the body already held.
            state.refresh_document(now, &mut out);
        }
        Intent::AlwaysLoadFrom { emails } => {
            // Only the open message's own senders: the choice is saved in the
            // mail store for good, so no other address may slip in.
            let senders = open_message_senders(state);
            let emails: Vec<String> = emails
                .iter()
                .filter_map(|email| normalize_sender_email(email))
                .filter(|email| senders.contains(email))
                .collect();
            if emails.is_empty() {
                return Err(IntentError::NoSenderAddress);
            }
            // Shown at once; the engine's `RemoteImageSendersChanged` confirms.
            state.remote_senders.extend(emails.iter().cloned());
            out.commands.push(UiCommand::SetSenderRemoteImages {
                emails,
                allow: true,
            });
            state.refresh_document(now, &mut out);
        }
        Intent::OpenLink { url } => open_link(state, &url, &mut out)?,
        Intent::SetTheme { system_dark } => {
            appearance::set_system_dark(state, system_dark, now, &mut out);
        }
        Intent::ToggleFolder { account, path } => {
            let known = state
                .folders
                .get(&account)
                .is_some_and(|folders| folders.iter().any(|f| f.imap_name == path));
            if !known {
                return Err(IntentError::UnknownFolder);
            }
            toggle(
                &mut state.settings.collapsed_folders,
                FolderPath { account, path },
            );
            out.patch(PatchKind::FolderTree {
                tree: state.folder_tree_dto(account),
            });
            settings::save(state, &mut out);
        }
        Intent::ToggleAccount { account } => {
            known_account(state, account)?;
            toggle(&mut state.settings.collapsed_accounts, account);
            out.patch(PatchKind::FolderTree {
                tree: state.folder_tree_dto(account),
            });
            settings::save(state, &mut out);
        }
    }
    if shows_mail {
        contacts::mail_shown(state);
    }
    Ok(out)
}

/// Show another view: empty list until the engine answers, nothing open.
pub(super) fn switch_view(state: &mut AppState, view: ViewKey, out: &mut Outcome) {
    let left = state.view;
    overlays::close_menu(state, out);
    let left_trash = state.is_trash_view();
    state.left_search = false;
    state.view = view;
    state.search = None;
    search::show_saved_query(state, view);
    state.restoring_folder = None;
    state.folder_work.end_restore();
    state.list.clear();
    columns::view_switched(state, left_trash);
    state.selection.clear();
    state.reader = None;
    state.restoring.clear();
    state.awaiting_list = Some(view);
    out.commands.extend(state.select_command(view));
    out.patch(PatchKind::ListChanged {
        list: state.list_meta(),
    });
    out.patch(PatchKind::Reader { reader: None });
    out.patch(PatchKind::Status {
        status: state.status_dto(),
    });
    extensions::view_switched(state, left, view, out);
}

/// Refuse rows the list does not hold before anything changes: a refused intent
/// sends no patch, so the screen would not learn that the composer was left.
fn listed(state: &AppState, ids: &[MessageId]) -> Result<(), IntentError> {
    if ids.iter().all(|id| state.list.position(*id).is_some()) {
        Ok(())
    } else {
        Err(IntentError::UnknownMessage)
    }
}

fn known_view(state: &AppState, view: ViewKey) -> Result<(), IntentError> {
    match view {
        ViewKey::Folder { id } if state.folder(id).is_none() => Err(IntentError::UnknownFolder),
        // Entered by searching only; there is nothing to sync or mark.
        ViewKey::Search => Err(IntentError::FolderNotAllowed),
        ViewKey::Extension { id } if !extensions::has_view(state, id) => {
            Err(IntentError::UnknownExtensionView)
        }
        ViewKey::Folder { .. } | ViewKey::Everything | ViewKey::Extension { .. } => Ok(()),
    }
}

/// Refuse an operation the folder does not allow, before anything is asked.
fn require_folder(
    state: &AppState,
    folder: FolderId,
    allows: fn(&Folder) -> bool,
) -> Result<(), IntentError> {
    let folder = state.folder(folder).ok_or(IntentError::UnknownFolder)?;
    if !allows(folder) {
        return Err(IntentError::FolderNotAllowed);
    }
    Ok(())
}

fn selected_ids(state: &AppState) -> Vec<MessageId> {
    state.selected_rows().iter().map(|e| e.id).collect()
}

/// Normalised From addresses of the message in the reader.
fn open_message_senders(state: &AppState) -> Vec<String> {
    state
        .reader
        .as_ref()
        .and_then(|reader| state.list.find(reader.id))
        .map(|envelope| {
            envelope
                .from
                .iter()
                .filter_map(|address| normalize_sender_email(&address.email))
                .collect()
        })
        .unwrap_or_default()
}

/// A link clicked in the open mail. One whose text names another address is
/// asked about first, with the real address shown.
///
/// The webview says only which address was clicked, not in which frame. While
/// an extension's space is on screen the mail is hidden, so the click is in
/// the space's document frame: its links are never looked up in the mail's
/// table (a document link would borrow the question of a mail link with the
/// same address), and only the scheme rules below apply. The extension that
/// made the document must vet its links itself. Outside a space this is as it
/// was.
fn open_link(state: &mut AppState, url: &str, out: &mut Outcome) -> Result<(), IntentError> {
    let link = parse_link(url)?;
    let key = url::Url::parse(link.url()).map(|url| link_key(&url));
    let named = state
        .reader
        .as_ref()
        .filter(|_| !spaces::is_shown(state))
        .zip(key.ok())
        .and_then(|(reader, key)| reader.named_by_link(&key))
        .map(str::to_string);
    match named {
        Some(named) => {
            let url = link.url().to_string();
            asking::ask(state, Ask::OpenLink { url, named }, out);
        }
        None => carry_out_link(state, link, out),
    }
    Ok(())
}

/// A link that leaves the app.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Link {
    /// Opened in the system's browser.
    Web(String),
    /// Starts a message.
    Mail(String),
}

impl Link {
    fn url(&self) -> &str {
        match self {
            Self::Web(url) | Self::Mail(url) => url,
        }
    }
}

/// A link that may open now. A `mailto:` link starts a message to its
/// address, as in GNOME (the address only: not its subject or body), and
/// brings the mail forward as Compose does, so the message is on screen even
/// when the link was in a space's document; a web link is left to the host.
pub(super) fn carry_out_link(state: &mut AppState, link: Link, out: &mut Outcome) {
    match link {
        Link::Web(url) => out.effects.push(Effect::OpenExternal { url }),
        Link::Mail(url) => {
            contacts::mail_shown(state);
            composing::compose(state, mailto_address(&url).as_deref(), out);
        }
    }
}

/// Whether a link opens in the system's browser: what a link's menu offers
/// to open as a website.
pub fn is_website_link(url: &str) -> bool {
    matches!(parse_link(url), Ok(Link::Web(_)))
}

/// Only web and mail links leave the app; everything else is refused.
pub(super) fn parse_link(url: &str) -> Result<Link, IntentError> {
    let parsed = url::Url::parse(url).map_err(|_| IntentError::InvalidLink)?;
    match parsed.scheme() {
        "http" | "https" => Ok(Link::Web(parsed.to_string())),
        "mailto" => Ok(Link::Mail(parsed.to_string())),
        other => Err(IntentError::LinkSchemeRefused {
            scheme: other.to_string(),
        }),
    }
}

fn known_account(state: &AppState, account: AccountId) -> Result<(), IntentError> {
    state
        .accounts
        .iter()
        .any(|a| a.id == account)
        .then_some(())
        .ok_or(IntentError::UnknownAccount)
}

fn toggle<T: PartialEq>(items: &mut Vec<T>, item: T) {
    match items.iter().position(|existing| *existing == item) {
        Some(index) => {
            items.remove(index);
        }
        None => items.push(item),
    }
}
