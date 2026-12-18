//! The Preferences window (GNOME's `adw::PreferencesDialog`): its tabs, the
//! rows of each ([`crate::preferences_rows`]), the Accounts tab's list of
//! accounts and "Add Account", and the account page pushed over it
//! ([`super::account_page`]), the Snippets group of the Composing tab
//! ([`super::snippets_prefs`]), the Keyboard tab ([`super::keyboard`]) and
//! the search over every tab ([`crate::preferences_search`]).
//!
//! - The window opens on the tab it last showed (GNOME builds its dialog
//!   once, so it keeps its page), General the first time; "Account
//!   Settings…" and the sign-in banner open it on Accounts.
//! - A row's change is checked as `SetSetting` is; a refused one is said in
//!   the window's toast, and a comma list that changed says "{setting}
//!   saved", as GNOME's `save_strv_csv` does.
//!
//! - One window at a time, numbered; "Preferences" again leaves it as it is.
//! - Leaving a changed account page (back, Escape, the close button) asks
//!   GNOME's "Save changes to …?" first: Cancel stays, Discard leaves, Save
//!   leaves once the engine has saved the account.
//! - Remove Account asks GNOME's "Remove account?" first
//!   ([`super::removing_account`]); one question at a time.
//! - The window has its own toast, as GNOME's dialog does ("Account saved",
//!   Save refusals, a photo that could not be read).
//!
//! - The search field's text finds rows of every tab; a result opens its tab
//!   and the page scrolls to the row ([`RevealDto`]). The text is never
//!   logged.
//!
//! The window is redrawn after every event and intent ([`refresh`]); a patch
//! goes out only when what it shows changed.

use alcedo_core::{AccountId, compose_status::unsaved_account_heading};
use alcedo_i18n::{tr, trf, trm};
use chrono::{DateTime, TimeZone};
use sha2::{Digest, Sha256};

use super::account_page::{self, AccountPage, Leave};
use super::keyboard::{self, Capturing};
use super::snippets_prefs::{self, SnippetDialog};
use super::{AppState, IntentError, Outcome, settings};
use crate::contract::{
    AccountChipDto, AccountRowDto, ConfirmDto, DialogToastDto, ExtensionFocusDto, PatchKind,
    PreferencesAction, PreferencesDto, PreferencesLabels, PreferencesSearchDto, PreferencesTab,
    PreferencesTabDto, PreferencesTarget, RevealDto, SettingChange,
};
use crate::preferences_rows::{self, is_type_list, row_of, row_title};
use crate::preferences_search::{self, SearchItem, bounded_query};

/// The tabs the window shows, in GNOME's page order.
const TABS: [PreferencesTab; 7] = [
    PreferencesTab::General,
    PreferencesTab::Appearance,
    PreferencesTab::Composing,
    PreferencesTab::Privacy,
    PreferencesTab::Accounts,
    PreferencesTab::Contacts,
    PreferencesTab::Keyboard,
];

#[derive(Debug, Default)]
pub(super) struct Preferences {
    /// Number of the last window opened.
    last: u32,
    /// Number of the last account page opened, across windows.
    pub(super) last_page: u32,
    /// Number of the last question asked.
    last_question: u32,
    /// Number of the last snippet editor opened, across windows.
    pub(super) last_snippet_dialog: u32,
    /// Number of the last search result opened.
    last_reveal: u32,
    /// Number of the last extension page opened with a focus.
    last_focus: u32,
    pub(super) window: Option<Window>,
    /// The tab shown, kept while the window is closed; none before the first
    /// opening (General).
    tab: Option<PreferencesTab>,
    /// An extension's page shown in place of `tab`, by its tab id.
    extension_tab: Option<String>,
    /// The window as last sent.
    shown: Option<PreferencesDto>,
}

#[derive(Debug)]
pub(super) struct Window {
    pub(super) id: u32,
    pub(super) page: Option<AccountPage>,
    /// The question over the page or the Keyboard tab, by its number.
    pub(super) question: Option<(u32, Question)>,
    toast: Option<DialogToastDto>,
    /// The snippet editor over the Composing tab ([`super::snippets_prefs`]).
    pub(super) snippet_dialog: Option<SnippetDialog>,
    /// "Set shortcut", while it waits for a key.
    pub(super) capture: Option<Capturing>,
    /// The search field's text.
    search: String,
    /// The row the last search result opened.
    reveal: Option<RevealDto>,
    /// The focus an extension opened its page with, for that page only.
    extension_focus: Option<ExtensionFocus>,
}

/// What an extension asked its own page to bring forward.
#[derive(Debug)]
struct ExtensionFocus {
    /// The page's tab id, `<extension>:<page>`.
    tab: String,
    number: u32,
    focus: String,
}

/// A question over the account page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Question {
    /// "Save changes to …?", and where the person was going.
    Leave(Leave),
    /// "Remove account?".
    RemoveAccount,
    /// "Restore default shortcuts?".
    RestoreShortcuts,
    /// "Remove OpenPGP key?" ([`super::pgp_keys`]).
    RemovePgpKey,
}

/// "Preferences": open the window, or leave it as it is when open.
pub(super) fn open(state: &mut AppState, out: &mut Outcome) {
    let prefs = &mut state.preferences;
    if prefs.window.is_none() {
        prefs.last = prefs.last.wrapping_add(1);
        tracing::info!(window = prefs.last, "preferences opened");
        prefs.window = Some(Window {
            id: prefs.last,
            page: None,
            question: None,
            toast: None,
            snippet_dialog: None,
            capture: None,
            search: String::new(),
            reveal: None,
            extension_focus: None,
        });
    }
    refresh(state, out);
}

/// The window, on `tab` (GNOME's composer opens Preferences on Composing).
/// An account page that is open keeps the window as it is. An extension's
/// page shown earlier gives way to the tab.
pub(super) fn open_on_tab(state: &mut AppState, tab: PreferencesTab, out: &mut Outcome) {
    open(state, out);
    state.preferences.tab = Some(tab);
    show_extension(state, None);
    refresh(state, out);
}

/// The window, on the extension page `tab` (`<extension>:<page>`, which the
/// caller checked is listed), with `focus` for its component. An account page
/// that is open keeps the window as it is, as for a built-in tab.
pub(super) fn open_on_extension_tab(
    state: &mut AppState,
    tab: String,
    focus: Option<String>,
    out: &mut Outcome,
) {
    open(state, out);
    tracing::debug!(tab = %tab, "preferences: opened at an extension page");
    show_extension(state, Some(tab.clone()));
    let prefs = &mut state.preferences;
    if let (Some(window), Some(focus)) = (prefs.window.as_mut(), focus) {
        prefs.last_focus = prefs.last_focus.wrapping_add(1);
        window.extension_focus = Some(ExtensionFocus {
            tab,
            number: prefs.last_focus,
            focus,
        });
    }
    refresh(state, out);
}

/// Show the extension page `tab` in place of the built-in tab (`None`: the
/// built-in tab). A focus the extension gave goes either way: the person
/// chose the page now.
fn show_extension(state: &mut AppState, tab: Option<String>) {
    state.preferences.extension_tab = tab;
    if let Some(window) = state.preferences.window.as_mut() {
        window.extension_focus = None;
    }
}

/// "Account Settings…" on an account: the window, with the account's page.
pub(super) fn open_account(
    state: &mut AppState,
    account: AccountId,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if !state.accounts.iter().any(|known| known.id == account) {
        return Err(IntentError::UnknownAccount);
    }
    open(state, out);
    state.preferences.tab = Some(PreferencesTab::Accounts);
    let has_page = window(state).is_some_and(|window| window.page.is_some());
    // The window covers the folder pane, so a page is open only when the
    // person came back here some other way; it stays (it may hold changes).
    // The banner, which the window does not cover, uses
    // [`open_account_at_password`].
    if !has_page {
        account_page::open(state, account, out);
    }
    refresh(state, out);
    Ok(())
}

/// The sign-in banner's "Fix …" for the password account `account`: the
/// window, with that account's page, its password asking for the keyboard
/// (GNOME's `focus_open_account_password`). Another account's page open
/// beside the banner goes first, asking "Save changes to …?" when it holds
/// changes (GNOME's window is modal, so it never meets this).
pub(super) fn open_account_at_password(
    state: &mut AppState,
    account: AccountId,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if !state.accounts.iter().any(|known| known.id == account) {
        return Err(IntentError::UnknownAccount);
    }
    open(state, out);
    state.preferences.tab = Some(PreferencesTab::Accounts);
    let open_page = window(state)
        .and_then(|window| window.page.as_ref())
        .map(|page| page.account);
    match open_page {
        Some(other) if other != account => {
            tracing::info!(account = ?account, "sign-in banner: leaving another account's page first");
            leave(state, Leave::FixPassword(account), out);
        }
        Some(_) => account_page::focus_password(state, account),
        None => {
            account_page::open(state, account, out);
            account_page::focus_password(state, account);
        }
    }
    refresh(state, out);
    Ok(())
}

/// An account clicked in the list of the window `id`.
pub(super) fn show_account(
    state: &mut AppState,
    id: u32,
    account: AccountId,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let window = window_mut(state, id)?;
    if window.page.is_some() {
        return Ok(());
    }
    if !state.accounts.iter().any(|known| known.id == account) {
        return Err(IntentError::UnknownAccount);
    }
    account_page::open(state, account, out);
    refresh(state, out);
    Ok(())
}

/// An action in the window `id` other than the account page's.
pub(super) fn act<Tz: TimeZone>(
    state: &mut AppState,
    id: u32,
    action: PreferencesAction,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    window_mut(state, id)?;
    match action {
        PreferencesAction::OpenSnippet { snippet } => {
            return snippets_prefs::open(state, id, snippet, out);
        }
        PreferencesAction::SaveSnippet {
            dialog,
            name,
            format,
            body,
        } => return snippets_prefs::save(state, id, dialog, name, format, body, out),
        PreferencesAction::DeleteSnippet { snippet } => {
            return snippets_prefs::delete(state, id, snippet, out);
        }
        PreferencesAction::CloseSnippet { dialog } => {
            return snippets_prefs::close(state, id, dialog, out);
        }
        PreferencesAction::ShowTab { tab } => return show_tab(state, tab, out),
        PreferencesAction::ShowExtensionTab { id } => {
            return show_extension_tab(state, id, out);
        }
        PreferencesAction::Set { change } => return set(state, change, now, out),
        PreferencesAction::Search { query } => search(state, &query),
        PreferencesAction::OpenSearchResult { result } => open_result(state, result),
        PreferencesAction::CaptureShortcut { action } => keyboard::open_capture(state, &action)?,
        PreferencesAction::CapturedKey { key } => keyboard::captured(state, &key, out),
        PreferencesAction::CancelCapture => keyboard::close_capture(state),
        PreferencesAction::RestoreShortcuts => keyboard::ask_restore(state),
        PreferencesAction::AnswerQuestion { question, accept } => {
            keyboard::answer_restore(state, question, accept, out);
        }
    }
    refresh(state, out);
    Ok(())
}

/// The search field's text (at most `MAX_QUERY_CHARS`). The field is in the
/// header, which an account page covers.
fn search(state: &mut AppState, query: &str) {
    let Some(window) = state.preferences.window.as_mut() else {
        return;
    };
    if window.page.is_some() {
        return;
    }
    window.search = bounded_query(query);
}

/// A search result: its tab, scrolled to its row; the search ends, as
/// libadwaita leaves search mode. A number the results no longer have (the
/// text changed meanwhile) is let go.
fn open_result(state: &mut AppState, result: u32) {
    let items = state.search_items();
    let Some(window) = state.preferences.window.as_ref() else {
        return;
    };
    let found = preferences_search::search(&items, &window.search);
    let Some(item) = usize::try_from(result)
        .ok()
        .and_then(|at| found.get(at).copied())
    else {
        tracing::debug!(result, "preferences: a search result no longer shown");
        return;
    };
    let (tab, target) = (item.tab, item.target.clone());
    tracing::debug!(tab = ?tab, "preferences: a search result opened");
    let prefs = &mut state.preferences;
    prefs.last_reveal = prefs.last_reveal.wrapping_add(1);
    prefs.tab = Some(tab);
    if let Some(window) = prefs.window.as_mut() {
        window.search.clear();
        window.reveal = Some(RevealDto {
            number: prefs.last_reveal,
            target,
        });
    }
}

/// A tab of the tab bar. The bar is hidden while an account page is open
/// (libadwaita's subpage covers it), so a press then changes nothing.
fn show_tab(
    state: &mut AppState,
    tab: PreferencesTab,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if window(state).is_some_and(|window| window.page.is_some()) {
        return Ok(());
    }
    tracing::debug!(tab = ?tab, "preferences: tab shown");
    state.preferences.tab = Some(tab);
    show_extension(state, None);
    refresh(state, out);
    Ok(())
}

/// An extension's tab; only one an extension lists now.
fn show_extension_tab(
    state: &mut AppState,
    id: String,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if !state.extension_tab_dtos().iter().any(|tab| tab.id == id) {
        return Err(IntentError::UnknownExtensionTab);
    }
    if window(state).is_some_and(|window| window.page.is_some()) {
        return Ok(());
    }
    tracing::debug!(tab = %id, "preferences: extension tab shown");
    show_extension(state, Some(id));
    refresh(state, out);
    Ok(())
}

/// A row's change: checked and kept as `SetSetting` does. A refusal is said
/// in the window and is not an error of the page; a comma list that changed
/// says "{setting} saved".
fn set<Tz: TimeZone>(
    state: &mut AppState,
    change: SettingChange,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let row = row_of(&change);
    let before = state.settings.clone();
    match settings::set(state, change, now, out) {
        Ok(()) => {
            if let Some(row) = row.filter(|row| is_type_list(*row))
                && state.settings != before
            {
                // TRANSLATORS: toast; {setting} is the name of a preference.
                toast(state, trf!("{setting} saved", setting = row_title(row)));
            }
        }
        Err(
            refused @ (IntentError::SettingOutOfRange { .. } | IntentError::SettingNotValid { .. }),
        ) => {
            tracing::info!(row = ?row, "preferences: a change was refused");
            let setting = row.map(row_title).unwrap_or_default();
            toast(
                state,
                match refused {
                    IntentError::SettingOutOfRange { .. } => {
                        trf!(
                            "{setting} was not saved: the value is out of range",
                            setting = setting
                        )
                    }
                    _ => trf!(
                        "{setting} was not saved: the text is too long or has characters that are not allowed",
                        setting = setting
                    ),
                },
            );
        }
        Err(other) => return Err(other),
    }
    refresh(state, out);
    Ok(())
}

/// The close button, or Escape on the list.
pub(super) fn close(state: &mut AppState, id: u32, out: &mut Outcome) -> Result<(), IntentError> {
    window_mut(state, id)?;
    leave(state, Leave::Close, out);
    refresh(state, out);
    Ok(())
}

/// Back or close: a changed page asks first; otherwise go.
pub(super) fn leave(state: &mut AppState, leave: Leave, out: &mut Outcome) {
    let Some(window) = state.preferences.window.as_ref() else {
        return;
    };
    if window.question.is_some() {
        return;
    }
    if account_page::is_changed(state) {
        ask(state, Question::Leave(leave));
        return;
    }
    go(state, leave, out);
}

/// Put `question` over the page, unless one is there. Returns whether it
/// was asked.
pub(super) fn ask(state: &mut AppState, question: Question) -> bool {
    let prefs = &mut state.preferences;
    let Some(window) = prefs.window.as_mut() else {
        return false;
    };
    if window.question.is_some() {
        return false;
    }
    prefs.last_question = prefs.last_question.wrapping_add(1);
    window.question = Some((prefs.last_question, question));
    true
}

/// Leave the page, or close the window, without asking; for the banner's
/// "Fix …", open that account's page at its password.
pub(super) fn go(state: &mut AppState, leave: Leave, out: &mut Outcome) {
    account_page::close(state, out);
    match leave {
        Leave::Back => {}
        Leave::Close => {
            tracing::info!("preferences closed");
            state.preferences.window = None;
        }
        Leave::FixPassword(account) => {
            account_page::open(state, account, out);
            account_page::focus_password(state, account);
        }
    }
}

/// Put away "Save changes to …?", giving where the person was going.
pub(super) fn take_leave_question(state: &mut AppState) -> Option<Leave> {
    let window = state.preferences.window.as_mut()?;
    match window.question {
        Some((_, Question::Leave(leave))) => {
            window.question = None;
            Some(leave)
        }
        _ => None,
    }
}

/// Put away the question `id` when it is a `kind` question. Returns whether
/// it was.
pub(super) fn take_question(state: &mut AppState, id: u32, kind: Question) -> bool {
    let Some(window) = state.preferences.window.as_mut() else {
        return false;
    };
    if window.question != Some((id, kind)) {
        return false;
    }
    window.question = None;
    true
}

/// Put away "Remove account?". Returns whether it was asked.
pub(super) fn take_remove_question(state: &mut AppState) -> bool {
    let Some(window) = state.preferences.window.as_mut() else {
        return false;
    };
    if !matches!(window.question, Some((_, Question::RemoveAccount))) {
        return false;
    }
    window.question = None;
    true
}

/// Say `text` in the window's toast; a new toast even with the same words.
pub(super) fn toast(state: &mut AppState, text: String) {
    let Some(window) = state.preferences.window.as_mut() else {
        return;
    };
    let number = window.toast.as_ref().map_or(1, |shown| shown.number + 1);
    window.toast = Some(DialogToastDto { number, text });
}

pub(super) fn is_open(state: &AppState) -> bool {
    state.preferences.window.is_some()
}

/// GNOME's page titles.
fn tab_label(tab: PreferencesTab) -> String {
    match tab {
        PreferencesTab::General => tr!("General"),
        PreferencesTab::Appearance => tr!("Appearance"),
        PreferencesTab::Composing => tr!("Composing"),
        PreferencesTab::Privacy => tr!("Privacy"),
        PreferencesTab::Accounts => tr!("Accounts"),
        PreferencesTab::Contacts => tr!("Contacts"),
        PreferencesTab::Keyboard => tr!("Keyboard"),
    }
}

fn window(state: &AppState) -> Option<&Window> {
    state.preferences.window.as_ref()
}

pub(super) fn window_mut(state: &mut AppState, id: u32) -> Result<&mut Window, IntentError> {
    state
        .preferences
        .window
        .as_mut()
        .filter(|window| window.id == id)
        .ok_or(IntentError::NoPreferencesWindow)
}

/// Bring the window up to date with the accounts and send it if it changed.
pub(super) fn refresh(state: &mut AppState, out: &mut Outcome) {
    account_page::settle(state, out);
    let dto = state.preferences_dto();
    if state.preferences.shown == dto {
        return;
    }
    state.preferences.shown = dto.clone();
    out.patch(PatchKind::Preferences {
        preferences: dto.map(Box::new),
    });
}

impl AppState {
    pub(super) fn preferences_dto(&self) -> Option<PreferencesDto> {
        let window = self.preferences.window.as_ref()?;
        let tab = if window.page.is_some() {
            PreferencesTab::Accounts
        } else {
            self.preferences.tab.unwrap_or(PreferencesTab::General)
        };
        let accounts: Vec<AccountRowDto> = self
            .ordered_accounts()
            .into_iter()
            .map(|account| {
                let needs_sign_in = self.auth_required.contains_key(&account.id);
                AccountRowDto {
                    account: account.id,
                    title: account.label().to_string(),
                    subtitle: if needs_sign_in {
                        tr!("Sign-in required")
                    } else {
                        account.email.clone()
                    },
                    needs_sign_in,
                    chip: AccountChipDto {
                        text: super::view_model::chip_text(account),
                        accent: account.accent_color.clone(),
                        photo_url: self.photo_url(account.id, &account.avatar_image, false),
                    },
                }
            })
            .collect();
        let extension_tabs = self.extension_tab_dtos();
        let extension_tab =
            self.preferences.extension_tab.clone().filter(|id| {
                window.page.is_none() && extension_tabs.iter().any(|tab| &tab.id == id)
            });
        Some(PreferencesDto {
            id: window.id,
            labels: PreferencesLabels {
                title: tr!("Preferences"),
                close: tr!("Close"),
                back: tr!("Back"),
                accounts: tr!("Accounts"),
                accounts_detail: accounts
                    .is_empty()
                    .then(|| tr!("Add an email account to send and receive mail.")),
                add_account: tr!("Add Account"),
                help: tr!("Help"),
                search: tr!("Search"),
                no_results: tr!("No Results Found"),
                no_results_detail: tr!("Try a different search"),
            },
            tabs: TABS
                .iter()
                .map(|&tab| PreferencesTabDto {
                    tab,
                    label: tab_label(tab),
                })
                .collect(),
            tab,
            groups: preferences_rows::groups(tab, &self.settings),
            snippets: if window.page.is_none() {
                self.snippets_group_dto(tab)
            } else {
                None
            },
            snippet_dialog: window
                .snippet_dialog
                .as_ref()
                .map(|open| self.snippet_dialog_dto(open)),
            accounts,
            page: window
                .page
                .as_ref()
                .and_then(|page| self.account_settings_dto(page)),
            question: match window.question {
                Some((id, Question::Leave(_))) => self.leave_question(id),
                _ => None,
            },
            remove_question: match window.question {
                Some((id, Question::RemoveAccount)) => self.remove_question(id),
                _ => None,
            },
            toast: window.toast.clone(),
            keyboard: (tab == PreferencesTab::Keyboard).then(|| {
                let restore = match window.question {
                    Some((id, Question::RestoreShortcuts)) => Some(id),
                    _ => None,
                };
                self.keyboard_tab_dto(window.capture.as_ref(), restore)
            }),
            search: (!window.search.is_empty()).then(|| {
                let items = self.search_items();
                PreferencesSearchDto {
                    query: window.search.clone(),
                    results: preferences_search::search(&items, &window.search)
                        .into_iter()
                        .map(SearchItem::result)
                        .collect(),
                }
            }),
            reveal: window.reveal.clone(),
            extension_tab: extension_tab.clone(),
            extension_focus: window
                .extension_focus
                .as_ref()
                .filter(|focus| extension_tab.as_ref() == Some(&focus.tab))
                .map(|focus| ExtensionFocusDto {
                    number: focus.number,
                    focus: focus.focus.clone(),
                }),
            extension_tabs,
            extension_groups: self.extension_group_dtos(tab),
        })
    }

    /// Every row the search can find, tab by tab, as each tab shows it.
    fn search_items(&self) -> Vec<SearchItem> {
        let mut items = Vec::new();
        for tab in TABS {
            let tab_label = tab_label(tab);
            let mut add = |group: &str, title: &str, subtitle: Option<&str>, target| {
                items.push(SearchItem {
                    tab,
                    tab_label: tab_label.clone(),
                    group: group.to_string(),
                    title: title.to_string(),
                    subtitle: subtitle.map(str::to_string),
                    target,
                });
            };
            match tab {
                PreferencesTab::Accounts => {
                    let group = tr!("Accounts");
                    for account in self.ordered_accounts() {
                        let subtitle = if self.auth_required.contains_key(&account.id) {
                            tr!("Sign-in required")
                        } else {
                            account.email.clone()
                        };
                        add(
                            &group,
                            account.label(),
                            Some(&subtitle),
                            PreferencesTarget::Account {
                                account: account.id,
                            },
                        );
                    }
                    add("", &tr!("Add Account"), None, PreferencesTarget::AddAccount);
                }
                PreferencesTab::Keyboard => {
                    let keys = self.keyboard_tab_dto(None, None);
                    for group in &keys.groups {
                        for row in &group.rows {
                            add(
                                &group.title,
                                &row.title,
                                row.subtitle.as_deref(),
                                PreferencesTarget::Shortcut {
                                    action: row.action.clone(),
                                },
                            );
                        }
                    }
                    add("", &keys.restore, None, PreferencesTarget::RestoreShortcuts);
                }
                _ => {
                    // A group's own rows, as libadwaita searches them: not the
                    // rows an expander row unfolds.
                    for group in preferences_rows::groups(tab, &self.settings) {
                        for row in &group.rows {
                            add(
                                &group.title,
                                &row.title,
                                row.subtitle.as_deref(),
                                PreferencesTarget::Row { row: row.id },
                            );
                        }
                    }
                    if let Some(snippets) = self.snippets_group_dto(tab) {
                        for row in &snippets.rows {
                            add(
                                &snippets.title,
                                &row.name,
                                Some(&row.format_label),
                                PreferencesTarget::Snippet {
                                    snippet: row.snippet,
                                },
                            );
                        }
                        add(
                            &snippets.title,
                            &snippets.add_label,
                            None,
                            PreferencesTarget::AddSnippet,
                        );
                    }
                }
            }
        }
        items
    }

    fn leave_question(&self, id: u32) -> Option<ConfirmDto> {
        let page = self.preferences.window.as_ref()?.page.as_ref()?;
        let account = self.accounts.iter().find(|a| a.id == page.account)?;
        Some(ConfirmDto {
            id,
            title: unsaved_account_heading(&page.form.question_name(account)),
            body: trm!(alcedo_core::compose_status::UNSAVED_ACCOUNT_BODY).to_string(),
            accept_label: tr!("Save"),
            cancel_label: tr!("Cancel"),
            other_label: Some(tr!("Discard")),
            date: None,
            detail: None,
            is_destructive: false,
        })
    }

    /// Where a photo is served: an account's saved one, or (`pending`) the
    /// one on its open page. The address names the bytes, so the picture is
    /// fetched again only when it changed, and carries the run's key, without
    /// which nothing is served (review finding 6).
    pub(super) fn photo_url(
        &self,
        account: AccountId,
        photo: &[u8],
        pending: bool,
    ) -> Option<String> {
        if photo.is_empty() {
            return None;
        }
        let digest = Sha256::digest(photo);
        let version: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
        let which = if pending { "/pending" } else { "" };
        Some(format!(
            "{}/avatar/{}{which}?v={version}&k={}",
            self.config.mail_origin,
            account.0,
            self.config.avatar_key.as_str()
        ))
    }

    /// The key every photo address carries; the protocol serves none
    /// without it.
    pub fn avatar_key(&self) -> &crate::avatar_key::AvatarKey {
        &self.config.avatar_key
    }

    /// The photo the address `/avatar/<account>` (or, `pending`, the open
    /// page's `/avatar/<account>/pending`) serves, if there is one.
    pub fn avatar_image(&self, account: AccountId, pending: bool) -> Option<&[u8]> {
        let photo = if pending {
            let page = self.preferences.window.as_ref()?.page.as_ref()?;
            (page.account == account).then(|| page.form.photo())?
        } else {
            self.accounts
                .iter()
                .find(|known| known.id == account)
                .map(|known| known.avatar_image.as_slice())?
        };
        (!photo.is_empty()).then_some(photo)
    }
}
