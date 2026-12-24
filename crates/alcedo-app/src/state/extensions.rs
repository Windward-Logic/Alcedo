//! The extensions' part of the screen: their sidebar rows and sections, their
//! views, their menu items and Preferences pages, and the routing of their
//! payloads.
//!
//! - A payload goes only to the extension it names: an engine event to that
//!   extension's rules, a page request to them, and what the rules ask for
//!   to that extension's engine side, page or host side.
//! - Nothing reaches the page unless the rules put it in `ExtOutcome::web`.
//! - A page request is refused when no extension has its name or when it
//!   weighs more than [`EXTENSION_PAYLOAD_MAX`]. Logs carry names, never
//!   payloads.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use alcedo_core::{
    AccountId, ComposeDraft, Envelope, ExtensionListId, ExtensionMessage, ListUnsubscribe,
    MessageId, SpecialUse, UiCommand,
};
use alcedo_i18n::tr;

use super::composing;
use super::desktop::{self, notifying, window_state};
use super::reader::ReaderSlot;
use super::{
    AppState, Effect, IntentError, Outcome, activity, asking, contacts, drafting,
    extension_documents, intents, invites, notices, preferences, sending, spaces,
};
use crate::actions::{Overrides, action_dtos};
use crate::contract::{
    ActionScope, ComposerToolDto, ExtensionGroupDto, ExtensionListDto, ExtensionRefusalReason,
    ExtensionRowDto, ExtensionSectionDto, ExtensionTabDto, HeaderToggleDto, Intent, KeyDto,
    MenuAnchor, MenuDto, MenuItemDto, MenuSectionDto, MenuSectionStyle, MenuTarget, PatchKind,
    PreferencesTab, ViewKey,
};
use crate::extension_rules::{
    ComposerFacts, DateTimeAnswer, DateTimeSummary, EXTENSION_PAYLOAD_MAX, ExtActionSpec,
    ExtOutcome, ExtensionPageTarget, ExtensionRules, InviteFacts, PAGE_FOCUS_MAX_LEN,
    SECTION_TITLE_MAX_CHARS, SelectedMessage, SentFacts, SpaceSpec, ViewLeave,
};
use crate::extension_views::MailViewSpec;
use crate::folder_bar::extension_sections;
use crate::folder_menu::FOLDER_SYNC;
use crate::shortcuts::same_key;
use chrono::NaiveDateTime;

/// Prefix of an extension's menu actions: `ext:<extension>:<action>`.
const ACTION_PREFIX: &str = "ext:";

/// The main menu's "Help" item, which an extension's help items follow.
const HELP_ACTION: &str = "app.help";

/// The most of an unknown extension name an error keeps.
const NAME_SHOWN_CHARS: usize = 64;

/// The extensions' rules, in the order the app gave them, the sidebar rows as
/// last sent and what they were last told of the reader. Owned by
/// [`AppState`] alone.
#[derive(Default)]
pub(super) struct Extensions {
    rules: Vec<Box<dyn ExtensionRules + Send>>,
    shown_rows: Vec<ExtensionRowDto>,
    /// The extension view and main reader message of the last
    /// `reader_message_changed`.
    told_reader: (Option<ExtensionListId>, Option<MessageId>),
    /// The own addresses of the last `own_addresses_changed`; `None` before
    /// the first.
    told_addresses: Option<Vec<String>>,
    /// The network state of the last `network_changed`; `None` before the
    /// first.
    told_online: Option<bool>,
    /// The composer tools whose keys were already logged as taken, so a
    /// composer drawn again logs nothing more. Only for logging: what is
    /// drawn never reads it.
    taken_logged: Mutex<HashSet<(String, Taken)>>,
}

impl Extensions {
    /// # Panics
    /// If two extensions share a name, or a name holds `:`. Names route
    /// payloads and are cut out of `<extension>:<id>` action ids, so a build
    /// with such a set must not start.
    pub(super) fn new(rules: Vec<Box<dyn ExtensionRules + Send>>) -> Self {
        let mut names = HashSet::new();
        for name in rules.iter().map(|rules| rules.name()) {
            assert!(!name.contains(':'), "extension name {name:?} holds ':'");
            assert!(names.insert(name), "two extensions are named {name:?}");
        }
        let mut extensions = Self {
            rules,
            shown_rows: Vec::new(),
            told_reader: (None, None),
            told_addresses: None,
            told_online: None,
            taken_logged: Mutex::default(),
        };
        // What the first snapshot holds is not news to send.
        extensions.shown_rows = extensions.rows();
        extensions
    }

    fn named(&self, name: &str) -> Option<&(dyn ExtensionRules + Send)> {
        self.rules
            .iter()
            .find(|rules| rules.name() == name)
            .map(AsRef::as_ref)
    }

    fn named_mut(&mut self, name: &str) -> Option<&mut Box<dyn ExtensionRules + Send>> {
        self.rules.iter_mut().find(|rules| rules.name() == name)
    }

    /// Every extension's views, each with its extension's name.
    fn views(&self) -> Vec<(&'static str, MailViewSpec)> {
        self.rules
            .iter()
            .flat_map(|rules| {
                let name = rules.name();
                rules.mail_views().into_iter().map(move |spec| (name, spec))
            })
            .collect()
    }

    /// The extension that shows the view `id`, and the view.
    fn view(&self, id: ExtensionListId) -> Option<(&'static str, MailViewSpec)> {
        self.views().into_iter().find(|(_, spec)| spec.id == id)
    }

    /// The sidebar rows: the views without a section, then each section's,
    /// as GNOME's folder bar orders them.
    fn rows(&self) -> Vec<ExtensionRowDto> {
        let views = self.views();
        let names: HashMap<ExtensionListId, &'static str> =
            views.iter().map(|(name, spec)| (spec.id, *name)).collect();
        let specs: Vec<MailViewSpec> = views.into_iter().map(|(_, spec)| spec).collect();
        let row = |spec: &MailViewSpec| ExtensionRowDto {
            id: spec.id,
            extension: names.get(&spec.id).copied().unwrap_or_default().to_string(),
            title: spec.title.clone(),
            icon: spec.icon_name.to_string(),
            tooltip: spec.tooltip.clone(),
            unread: spec.unread,
            section: spec.section.as_ref().map(|section| ExtensionSectionDto {
                title: section.title.clone(),
                collapsed: section.collapsed,
            }),
            reorderable: spec.reorderable,
        };
        let mut rows: Vec<ExtensionRowDto> = specs
            .iter()
            .filter(|spec| spec.section.is_none())
            .map(row)
            .collect();
        for (_, grouped) in extension_sections(&specs) {
            rows.extend(grouped.into_iter().map(row));
        }
        rows
    }
}

/// The sidebar rows now.
pub(super) fn rows(state: &AppState) -> Vec<ExtensionRowDto> {
    state.extensions.rows()
}

/// Every extension's spaces, in rail order, each with its extension's name.
/// A second space with the same id in one extension is left out, with a log
/// line, so an action names one space only. O(spaces²), a handful.
pub(super) fn space_specs(state: &AppState) -> Vec<(&'static str, SpaceSpec)> {
    let mut specs: Vec<(&'static str, SpaceSpec)> = Vec::new();
    for rules in &state.extensions.rules {
        let name = rules.name();
        for spec in rules.spaces() {
            if specs
                .iter()
                .any(|(owner, seen)| *owner == name && seen.id == spec.id)
            {
                tracing::debug!(extension = name, "a second space with the same id left out");
                continue;
            }
            specs.push((name, spec));
        }
    }
    specs
}

/// Call a space hook of the extension `name` and carry out its answer in the
/// main window. A space or a view it asks for is let go, so the hooks cannot
/// call each other.
pub(super) fn tell_space(
    state: &mut AppState,
    name: &str,
    out: &mut Outcome,
    hook: impl FnOnce(&mut Box<dyn ExtensionRules + Send>) -> ExtOutcome,
) {
    call_from(state, name, notices::Place::Main, out, |rules| ExtOutcome {
        show_space: None,
        show_view: None,
        ..hook(rules)
    });
}

/// What a hook asked for, carried out for the extension `name`; its toasts
/// and questions show in the window `origin`, where the hook was called from.
/// A view the hook names that the extension does not show is let go.
#[expect(clippy::too_many_lines)]
fn apply(
    state: &mut AppState,
    name: &'static str,
    outcome: ExtOutcome,
    origin: notices::Place,
    out: &mut Outcome,
) {
    let ExtOutcome {
        commands,
        engine,
        web,
        host,
        show_view,
        toast,
        views_changed: changed,
        focus_search,
        notify,
        open_draft: draft,
        undo_toast,
        toast_button,
        activity,
        ask_date_time,
        send_composer,
        set_composer_body,
        open_preferences,
        show_space,
        documents,
        open_invite_file,
        open_extension_page: extension_page,
    } = outcome;
    out.commands.extend(commands);
    out.commands.extend(engine.into_iter().map(|payload| {
        UiCommand::Extension(ExtensionMessage {
            extension: name.to_string(),
            payload,
        })
    }));
    // Before the web payloads, which may name a document's address.
    extension_documents::keep_all(state, name, documents, out);
    for payload in web {
        out.patch(PatchKind::Extension {
            extension: name.to_string(),
            payload: Box::new(payload),
        });
    }
    out.effects
        .extend(host.into_iter().map(|payload| Effect::Extension {
            extension: name.to_string(),
            payload,
        }));
    if changed {
        views_changed(state, out);
    }
    notices::say_extension(state, name, toast, undo_toast, toast_button, origin, out);
    activity::record_extension_rows(state, name, activity);
    if let Some(notification) = notify {
        notifying::extension_notice(state, name, notification, out);
    }
    if let Some(id) = show_view {
        match state.extensions.view(id) {
            Some((owner, _)) if owner == name => {
                intents::switch_view(state, ViewKey::Extension { id }, out);
                spaces::hide(state);
            }
            _ => tracing::warn!(extension = name, "extension asked to show a view it lacks"),
        }
    }
    if let Some(id) = show_space {
        spaces::show_for_extension(state, name, &id, out);
    }
    if let Some(draft) = draft {
        open_draft(state, draft, out);
    }
    // Before a send, so a message sent with it goes with the new body.
    if let Some(change) = set_composer_body {
        composing::set_body_from_extension(state, name, change, out);
    }
    if let Some(tab) = open_preferences {
        // As Manage Snippets does: the asking window may be a pop-out.
        preferences::open_on_tab(state, tab, out);
        window_state::present(state, out);
    }
    if let Some(target) = extension_page {
        open_extension_page(state, name, target, out);
    }
    if let Some(file) = open_invite_file {
        invites::open_for_extension(state, name, file, out);
    }
    if let Some(question) = ask_date_time {
        asking::ask_date_time(state, name, question, origin, out);
    }
    if let Some(send) = send_composer {
        sending::send_for_extension(state, name, send, out);
    }
    // Last, so the field of the view just shown takes the keyboard.
    if focus_search {
        out.patch(PatchKind::FocusSearch { select_all: false });
    }
    // Not every caller redraws the screen after a hook (a host reply does
    // not), and a hook may have shown or taken away a space.
    spaces::settle(state, out);
}

/// `draft` in the main window's composer, as GNOME shows an extension's: what
/// was being written there goes to Drafts first. The extension may have given
/// up its own copy, so the message is written down at once, and one whose
/// account is gone moves to another rather than being dropped.
fn open_draft(state: &mut AppState, mut draft: ComposeDraft, out: &mut Outcome) {
    if !state
        .accounts
        .iter()
        .any(|account| account.id == draft.account_id)
    {
        let Some(account) = state.account_on_screen() else {
            tracing::warn!("an extension's draft has no account to open in");
            return;
        };
        draft.account_id = account;
        draft.identity_id = None;
        draft.custom_from = None;
    }
    window_state::present(state, out);
    contacts::mail_shown(state);
    drafting::make_room(state, out);
    let Some(id) = composing::open_from_draft(state, draft, composing::Place::Inline, out) else {
        tracing::warn!("an extension's draft could not be opened");
        return;
    };
    out.append(state.autosave_local(id));
    out.effects.push(Effect::AutosaveSoon { composer: id });
}

/// The rows, the list's title and toggle, and the status bar, drawn again.
/// The view on screen is left for "Everything" when no extension shows it
/// any more. The spaces on the rail follow when the outcome is settled.
fn views_changed(state: &mut AppState, out: &mut Outcome) {
    let rows = state.extensions.rows();
    if rows != state.extensions.shown_rows {
        state.extensions.shown_rows = rows.clone();
        out.patch(PatchKind::ExtensionRows { rows });
    }
    let ViewKey::Extension { id } = state.view else {
        // The save menu of the search on screen is the extensions' too.
        if state.search.is_some() {
            out.patch(PatchKind::ListChanged {
                list: state.list_meta(),
            });
        }
        return;
    };
    if state.extensions.view(id).is_none() {
        tracing::info!("the extension view on screen is gone; showing every inbox");
        intents::switch_view(state, ViewKey::Everything, out);
        return;
    }
    out.patch(PatchKind::ListChanged {
        list: state.list_meta(),
    });
    out.patch(PatchKind::Status {
        status: state.status_dto(),
    });
}

/// An engine event for the extension it names; one for no extension is
/// dropped.
pub(super) fn engine_event(state: &mut AppState, message: ExtensionMessage, out: &mut Outcome) {
    let ExtensionMessage { extension, payload } = message;
    let Some(rules) = state.extensions.named_mut(&extension) else {
        tracing::debug!(extension = %shown_name(&extension), "event for no extension dropped");
        return;
    };
    let name = rules.name();
    let outcome = rules.on_event(&payload);
    apply(state, name, outcome, notices::Place::Main, out);
}

/// A request from an extension's page.
pub(super) fn web_intent(
    state: &mut AppState,
    extension: &str,
    payload: serde_json::Value,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let Some(rules) = state.extensions.named_mut(extension) else {
        let name = shown_name(extension);
        tracing::warn!(extension = %name, "request for no extension refused");
        return Err(IntentError::UnknownExtension { name });
    };
    let name = rules.name();
    if !within_cap(&payload) {
        tracing::warn!(
            extension = name,
            "extension request over the size cap refused"
        );
        return Err(IntentError::ExtensionPayloadTooLarge);
    }
    let outcome = rules.on_web_intent(payload)?;
    apply(state, name, outcome, notices::Place::Main, out);
    Ok(())
}

/// The extension whose page sent `intent`, which is told when the app
/// refuses it ([`AppState::extension_request_refused`]): a page request, or a
/// composer tool's run. A name longer than any extension's is not kept.
pub fn refusal_listener(intent: &Intent) -> Option<String> {
    let name = match intent {
        Intent::Extension { extension, .. } => extension.as_str(),
        Intent::RunComposerTool { tool, .. } => tool
            .strip_prefix(ACTION_PREFIX)
            .and_then(|rest| rest.split_once(':'))
            .map(|(extension, _)| extension)?,
        _ => return None,
    };
    (name.chars().count() <= NAME_SHOWN_CHARS).then(|| name.to_string())
}

/// What a page is told of the refusal `err`, if it is one a page can act on.
fn refusal_reason(err: &IntentError) -> Option<ExtensionRefusalReason> {
    match err {
        IntentError::ExtensionPayloadTooLarge => Some(ExtensionRefusalReason::TooLarge),
        IntentError::ExtensionRefused(_) => Some(ExtensionRefusalReason::Unreadable),
        _ => None,
    }
}

/// At most [`EXTENSION_PAYLOAD_MAX`] bytes, as JSON.
fn within_cap(payload: &serde_json::Value) -> bool {
    serde_json::to_vec(payload).is_ok_and(|bytes| bytes.len() <= EXTENSION_PAYLOAD_MAX)
}

/// An unknown name as an error and a log may show it: cut short.
fn shown_name(name: &str) -> String {
    name.chars().take(NAME_SHOWN_CHARS).collect()
}

/// The toggle in the header of the extension view `id`, which must be on
/// screen.
pub(super) fn header_toggled(
    state: &mut AppState,
    id: ExtensionListId,
    active: bool,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if state.view != (ViewKey::Extension { id }) {
        return Err(IntentError::UnknownExtensionView);
    }
    let (name, _) = state
        .extensions
        .view(id)
        .ok_or(IntentError::UnknownExtensionView)?;
    let Some(rules) = state.extensions.named_mut(name) else {
        return Err(IntentError::UnknownExtensionView);
    };
    let outcome = rules.header_toggled(id, active);
    apply(state, name, outcome, notices::Place::Main, out);
    Ok(())
}

/// A click on the header of the sidebar section titled `title`.
pub(super) fn section_toggled(
    state: &mut AppState,
    title: &str,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if title.chars().count() > SECTION_TITLE_MAX_CHARS {
        tracing::warn!("over-long sidebar section title refused");
        return Err(IntentError::SectionTitleTooLong);
    }
    tell_all(state, out, |rules| rules.section_toggled(title));
    Ok(())
}

/// Mail or contacts changed.
pub(super) fn mail_changed(state: &mut AppState, out: &mut Outcome) {
    tell_all(state, out, |rules| rules.mail_changed());
}

fn tell_all(
    state: &mut AppState,
    out: &mut Outcome,
    mut hook: impl FnMut(&mut Box<dyn ExtensionRules + Send>) -> ExtOutcome,
) {
    for index in 0..state.extensions.rules.len() {
        let rules = &mut state.extensions.rules[index];
        let name = rules.name();
        let outcome = hook(rules);
        apply(state, name, outcome, notices::Place::Main, out);
    }
}

/// The address book is new or changed.
pub(super) fn contacts_changed(state: &mut AppState, out: &mut Outcome) {
    if state.extensions.rules.is_empty() {
        return;
    }
    let contacts = state.contacts.clone();
    tell_all(state, out, |rules| rules.contacts_changed(&contacts));
}

/// Tell the rules when the main reader's message, or the extension view it is
/// read in, is not what they were last told. Called after every change to the
/// screen, so no way of opening or closing a message can miss it. As with a
/// view's own hooks, a view asked for here is let go.
pub(super) fn reader_changed(state: &mut AppState, out: &mut Outcome) {
    if state.extensions.rules.is_empty() {
        return;
    }
    let view = match state.view {
        ViewKey::Extension { id } => Some(id),
        _ => None,
    };
    let shown = state.envelope_of(ReaderSlot::Main);
    let now = (view, shown.map(|envelope| envelope.id));
    if now == state.extensions.told_reader {
        return;
    }
    let message = shown.cloned();
    state.extensions.told_reader = now;
    tell_all(state, out, |rules| ExtOutcome {
        show_view: None,
        ..rules.reader_message_changed(view, message.as_ref())
    });
}

/// Tell the rules what they were not told yet of the person's own addresses
/// and of the network: once on the first settle after start-up, then only on
/// a change. Called after every change to the screen, so no way an account,
/// a From address or the network changes can miss it.
pub(super) fn settle_facts(state: &mut AppState, out: &mut Outcome) {
    if state.extensions.rules.is_empty() {
        return;
    }
    let addresses = own_addresses(state);
    if state.extensions.told_addresses.as_ref() != Some(&addresses) {
        tracing::debug!(count = addresses.len(), "own addresses told to extensions");
        state.extensions.told_addresses = Some(addresses.clone());
        tell_all(state, out, |rules| rules.own_addresses_changed(&addresses));
    }
    let online = desktop::network_is_up(state);
    if state.extensions.told_online != Some(online) {
        tracing::debug!(online, "network state told to extensions");
        state.extensions.told_online = Some(online);
        tell_all(state, out, |rules| rules.network_changed(online));
    }
}

/// Every account's address and every From address, trimmed, lower-cased,
/// sorted and each once (GNOME's `collect_own_emails` keeps the case of the
/// first; the rules compare without it).
fn own_addresses(state: &AppState) -> Vec<String> {
    let accounts = state.accounts.iter().map(|account| account.email.as_str());
    let identities = state.accounts.iter().flat_map(|account| {
        composing::own_addresses(state, account.id)
            .0
            .iter()
            .map(|identity| identity.email.as_str())
    });
    let mut addresses: Vec<String> = accounts
        .chain(identities)
        .map(|email| email.trim().to_lowercase())
        .filter(|email| !email.is_empty())
        .collect();
    addresses.sort_unstable();
    addresses.dedup();
    addresses
}

/// Offer `invite` to each extension in order; true when one took it, and
/// its answer was carried out.
pub(super) fn add_invite_to_calendar(
    state: &mut AppState,
    invite: &InviteFacts,
    out: &mut Outcome,
) -> bool {
    for index in 0..state.extensions.rules.len() {
        let rules = &mut state.extensions.rules[index];
        let name = rules.name();
        if let Some(outcome) = rules.add_invite_to_calendar(invite) {
            tracing::info!(
                extension = name,
                message = invite.message.0,
                "an extension took an invitation"
            );
            apply(state, name, outcome, notices::Place::Main, out);
            return true;
        }
    }
    false
}

/// Preferences at the page `target.page` of the extension `name`, with its
/// focus. A page it does not list, or a focus over the cap, is let go with a
/// log line that carries neither.
fn open_extension_page(
    state: &mut AppState,
    name: &str,
    target: ExtensionPageTarget,
    out: &mut Outcome,
) {
    let ExtensionPageTarget { page, focus } = target;
    let tab = format!("{name}:{page}");
    if !state
        .extension_tab_dtos()
        .iter()
        .any(|known| known.id == tab)
    {
        tracing::warn!(extension = name, "extension asked to open a page it lacks");
        return;
    }
    let focus = focus.filter(|focus| {
        let fits = focus.len() <= PAGE_FOCUS_MAX_LEN;
        if !fits {
            tracing::warn!(
                extension = name,
                "an extension page's focus over the cap let go"
            );
        }
        fits
    });
    // As `open_preferences`: the asking window may be a pop-out.
    preferences::open_on_extension_tab(state, tab, focus, out);
    window_state::present(state, out);
}

/// Whether any extension wants the sender of a reply approved.
pub(super) fn approves_on_reply(
    state: &AppState,
    from: &str,
    list_unsubscribe: &ListUnsubscribe,
) -> bool {
    state
        .extensions
        .rules
        .iter()
        .any(|rules| rules.approve_contact_on_reply(from, Some(list_unsubscribe), &state.contacts))
}

/// Whether no extension holds back the notification of `envelope`.
pub(super) fn allows_notification(state: &AppState, envelope: &Envelope) -> bool {
    state
        .extensions
        .rules
        .iter()
        .all(|rules| rules.allow_notification(envelope, &state.contacts))
}

/// The row `dragged` dropped on the row `target`: told to their extension,
/// when one extension shows both and both can be moved.
pub(super) fn views_reordered(
    state: &mut AppState,
    dragged: ExtensionListId,
    target: ExtensionListId,
    out: &mut Outcome,
) {
    let (Some((name, spec)), Some((owner, target_spec))) = (
        state.extensions.view(dragged),
        state.extensions.view(target),
    ) else {
        tracing::debug!("reorder of an extension view that is gone ignored");
        return;
    };
    if name != owner || !spec.reorderable || !target_spec.reorderable {
        tracing::debug!(extension = name, "extension rows cannot be reordered so");
        return;
    }
    let Some(rules) = state.extensions.named_mut(name) else {
        return;
    };
    let outcome = rules.views_reordered(dragged, target);
    apply(state, name, outcome, notices::Place::Main, out);
}

/// The query that fills the view `id`, when a saved search does.
pub(super) fn search_query(state: &AppState, id: ExtensionListId) -> Option<String> {
    state.extensions.view(id)?.1.search_query
}

/// Whether the view `id` behaves like the unified inbox.
pub(super) fn is_inbox_like(state: &AppState, id: ExtensionListId) -> bool {
    state
        .extensions
        .view(id)
        .is_some_and(|(_, spec)| spec.inbox_like)
}

/// The menu of the row of view `id`: its extension's items, after Sync when
/// the view is inbox-like. `None` when there is nothing to offer.
pub(super) fn view_menu_dto(state: &AppState, id: ExtensionListId) -> Option<MenuDto> {
    let (name, spec) = state.extensions.view(id)?;
    let sync = spec.inbox_like.then(|| MenuItemDto {
        action: FOLDER_SYNC.to_string(),
        label: tr!("Sync"),
        enabled: !state.accounts.is_empty(),
        checked: None,
        shortcut: None,
        submenu: None,
    });
    let own: Vec<MenuItemDto> = state
        .extensions
        .named(name)?
        .view_menu(id)
        .into_iter()
        .map(|spec| item(name, &spec, true))
        .collect();
    let sections: Vec<MenuSectionDto> = [sync.into_iter().collect(), own]
        .into_iter()
        .filter(|items: &Vec<MenuItemDto>| !items.is_empty())
        .map(list_section)
        .collect();
    (!sections.is_empty()).then_some(MenuDto {
        anchor: MenuAnchor::Pointer,
        sections,
        back_label: tr!("Back"),
    })
}

/// The save menu of the search on screen.
pub(super) fn save_items(state: &AppState) -> Vec<MenuItemDto> {
    let Some(search) = state.search_save_context() else {
        return Vec::new();
    };
    state
        .extensions
        .rules
        .iter()
        .flat_map(|rules| {
            let name = rules.name();
            rules
                .search_save_actions(&search)
                .into_iter()
                .map(move |spec| item(name, &spec, true))
        })
        .collect()
}

fn list_section(items: Vec<MenuItemDto>) -> MenuSectionDto {
    MenuSectionDto {
        title: None,
        style: MenuSectionStyle::List,
        items,
    }
}

/// Whether some extension shows the view `id`.
pub(super) fn has_view(state: &AppState, id: ExtensionListId) -> bool {
    state.extensions.view(id).is_some()
}

/// The view on screen changed from `left` to `entered` (the same view again
/// counts as entered, not left): the extensions of either are told. A view
/// a hook asks for on entering or leaving is let go, so the two can never
/// call each other.
pub(super) fn view_switched(
    state: &mut AppState,
    left: ViewKey,
    entered: ViewKey,
    out: &mut Outcome,
) {
    if let ViewKey::Extension { id } = left
        && left != entered
    {
        let leave = if entered == ViewKey::Search {
            ViewLeave::Search
        } else {
            ViewLeave::OtherList
        };
        call_on_view(state, id, out, |rules| rules.view_left(id, leave));
    }
    if let ViewKey::Extension { id } = entered {
        call_on_view(state, id, out, |rules| rules.view_opened(id));
    }
}

fn call_on_view(
    state: &mut AppState,
    id: ExtensionListId,
    out: &mut Outcome,
    hook: impl FnOnce(&mut Box<dyn ExtensionRules + Send>) -> ExtOutcome,
) {
    let Some((name, _)) = state.extensions.view(id) else {
        return;
    };
    let Some(rules) = state.extensions.named_mut(name) else {
        return;
    };
    let outcome = ExtOutcome {
        show_view: None,
        ..hook(rules)
    };
    apply(state, name, outcome, notices::Place::Main, out);
}

/// The title, empty text and toggle of the extension view on screen.
pub(super) fn list_dto(state: &AppState) -> Option<Box<ExtensionListDto>> {
    let ViewKey::Extension { id } = state.view else {
        return None;
    };
    let (_, spec) = state.extensions.view(id)?;
    Some(Box::new(ExtensionListDto {
        title: spec.title,
        loading: spec.loading,
        empty_title: spec.empty_title.to_string(),
        empty_description: spec.empty_description.map(str::to_string),
        header_toggle: spec.header_toggle.map(|toggle| HeaderToggleDto {
            active: toggle.active,
            busy: toggle.busy,
            tooltip: toggle.tooltip,
        }),
    }))
}

/// The status bar's name and detail of the extension view `id`.
pub(super) fn status_title(state: &AppState, id: ExtensionListId) -> Option<(String, String)> {
    let (_, spec) = state.extensions.view(id)?;
    Some((spec.title, spec.status_detail))
}

/// The row menu's extension items, for the selection now.
fn message_items(state: &AppState) -> Vec<MenuItemDto> {
    let one = state.selection.len() == 1;
    let view = shown_view(state);
    let selected = selected_messages(state);
    state
        .extensions
        .rules
        .iter()
        .flat_map(|rules| {
            let name = rules.name();
            let selected = &selected;
            rules.message_actions().into_iter().map(move |spec| {
                let enabled = (!spec.needs_one_message || one)
                    && rules.message_action_enabled(&spec.id, view, selected);
                item(name, &spec, enabled)
            })
        })
        .collect()
}

/// The extension view on screen, if one is.
fn shown_view(state: &AppState) -> Option<ExtensionListId> {
    match state.view {
        ViewKey::Extension { id } => Some(id),
        _ => None,
    }
}

/// The selected messages as the rules are told of them.
fn selected_messages(state: &AppState) -> Vec<SelectedMessage> {
    // Built once: a large selection must not search the folders for each row.
    let roles: HashMap<_, _> = state
        .folders
        .values()
        .flatten()
        .filter(|folder| folder.special != SpecialUse::Other)
        .map(|folder| (folder.id, &folder.special))
        .collect();
    state
        .selected_rows()
        .iter()
        .map(|envelope| SelectedMessage {
            id: envelope.id,
            folder_role: roles.get(&envelope.folder_id).copied().cloned(),
            thread_id: envelope.thread_id,
            has_message_id: false,
        })
        .collect()
}

/// The row menu with the extensions' items as a last section, when there
/// are any.
pub(super) fn with_message_items(state: &AppState, mut menu: MenuDto) -> MenuDto {
    let items = message_items(state);
    if !items.is_empty() {
        menu.sections.push(list_section(items));
    }
    menu
}

/// The address popover's extension buttons.
pub(super) fn address_items(state: &AppState) -> Vec<MenuItemDto> {
    state
        .extensions
        .rules
        .iter()
        .flat_map(|rules| {
            let name = rules.name();
            rules
                .address_actions()
                .into_iter()
                .map(move |spec| item(name, &spec, true))
        })
        .collect()
}

/// The main menu with the extensions' help items right after "Help", in the
/// order the extensions were given. With none, the menu is as it was.
pub(super) fn with_help_items(state: &AppState, mut menu: MenuDto) -> MenuDto {
    let items: Vec<MenuItemDto> = state
        .extensions
        .rules
        .iter()
        .flat_map(|rules| {
            let name = rules.name();
            rules
                .help_actions()
                .into_iter()
                .map(move |spec| item(name, &spec, true))
        })
        .collect();
    if items.is_empty() {
        return menu;
    }
    let after_help = menu
        .sections
        .iter()
        .enumerate()
        .find_map(|(section, each)| {
            let at = each
                .items
                .iter()
                .position(|item| item.action == HELP_ACTION)?;
            Some((section, at + 1))
        });
    match after_help {
        Some((section, at)) => {
            menu.sections[section].items.splice(at..at, items);
        }
        // Without a Help item the menu has no place to follow; end it.
        None => menu.sections.push(list_section(items)),
    }
    menu
}

/// Run `ext:<extension>:<id>` as a help item of the main menu. `false` when
/// no extension offers it now, so the caller may try it as another action.
pub(super) fn run_help_action(state: &mut AppState, action: &str, out: &mut Outcome) -> bool {
    let Some((extension, id)) = action
        .strip_prefix(ACTION_PREFIX)
        .and_then(|rest| rest.split_once(':'))
    else {
        return false;
    };
    let Some(rules) = state
        .extensions
        .named_mut(extension)
        .filter(|rules| rules.help_actions().iter().any(|spec| spec.id == id))
    else {
        return false;
    };
    let name = rules.name();
    tracing::info!(extension = name, action = id, "extension help action");
    let outcome = rules.run_help_action(id);
    apply(state, name, outcome, notices::Place::Main, out);
    true
}

fn item(extension: &str, spec: &ExtActionSpec, enabled: bool) -> MenuItemDto {
    MenuItemDto {
        action: format!("{ACTION_PREFIX}{extension}:{}", spec.id),
        label: spec.label.clone(),
        enabled,
        checked: None,
        shortcut: None,
        submenu: None,
    }
}

/// Whether `action` names an extension's action (`ext:…`), which
/// [`run_action`] runs instead of the action table.
pub(super) fn is_extension_action(action: &str) -> bool {
    action.starts_with(ACTION_PREFIX)
}

/// Run `ext:<extension>:<action>`: a view action of the row whose menu is
/// open (`menu`), a message action on the selected messages, an address action
/// on the open popover's address, or a save action on the search on screen. An
/// action no extension offers, or one not offered now, is `UnknownAction`.
pub(super) fn run_action(
    state: &mut AppState,
    action: &str,
    menu: Option<MenuTarget>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let (extension, id) = action
        .strip_prefix(ACTION_PREFIX)
        .and_then(|rest| rest.split_once(':'))
        .ok_or(IntentError::UnknownAction)?;
    let row = match menu {
        Some(MenuTarget::View {
            view: ViewKey::Extension { id },
        }) => state
            .extensions
            .view(id)
            .filter(|(owner, _)| *owner == extension)
            .map(|_| id),
        _ => None,
    };
    let selected = selected_messages(state);
    let view = shown_view(state);
    let account = open_message_account(state);
    let popover_email = contacts::popover_email(state).ok();
    let search = state.search_save_context();
    let Some(rules) = state.extensions.named_mut(extension) else {
        return Err(IntentError::UnknownAction);
    };
    let name = rules.name();
    let offered = |specs: Vec<ExtActionSpec>| specs.into_iter().find(|spec| spec.id == id);
    let outcome = if let Some(view) = row.filter(|view| offered(rules.view_menu(*view)).is_some()) {
        tracing::info!(extension = name, action = id, "extension view action");
        rules.run_view_action(id, view)
    } else if let Some(spec) = offered(rules.message_actions()) {
        if (spec.needs_one_message && selected.len() != 1)
            || !rules.message_action_enabled(id, view, &selected)
        {
            return Err(IntentError::UnknownAction);
        }
        tracing::info!(extension = name, action = id, "extension message action");
        rules.run_message_action_with(id, &selected)
    } else if offered(rules.address_actions()).is_some() {
        let email = popover_email.ok_or(IntentError::NoSenderAddress)?;
        tracing::info!(extension = name, action = id, "extension address action");
        let outcome = rules.run_address_action(id, account, &email);
        contacts::close_sender(state);
        outcome
    } else if let Some(search) =
        search.filter(|search| offered(rules.search_save_actions(search)).is_some())
    {
        tracing::info!(
            extension = name,
            action = id,
            "extension search save action"
        );
        rules.run_search_save_action(id, &search)
    } else {
        return Err(IntentError::UnknownAction);
    };
    apply(state, name, outcome, notices::Place::Main, out);
    Ok(())
}

/// Ask the owner of the view on screen about something done to its rows.
/// `None` when no extension view is on screen or its owner leaves it to the
/// app.
fn ask_owner(
    state: &mut AppState,
    out: &mut Outcome,
    hook: impl FnOnce(&mut Box<dyn ExtensionRules + Send>, &MailViewSpec) -> Option<ExtOutcome>,
) -> Option<()> {
    let (name, spec) = state.extensions.view(shown_view(state)?)?;
    let outcome = hook(state.extensions.named_mut(name)?, &spec)?;
    apply(state, name, outcome, notices::Place::Main, out);
    Some(())
}

/// Whether Delete in the view on screen belongs to its extension. GNOME then
/// offers no permanent delete there.
pub(super) fn handles_delete(state: &AppState) -> bool {
    shown_view(state)
        .and_then(|id| state.extensions.view(id))
        .is_some_and(|(_, spec)| spec.handles_delete)
}

/// Delete on `ids` in the view on screen: true when its extension dealt with
/// it, so the app must not delete.
pub(super) fn delete_in_view(state: &mut AppState, ids: &[MessageId], out: &mut Outcome) -> bool {
    !ids.is_empty()
        && ask_owner(state, out, |rules, spec| {
            spec.handles_delete
                .then(|| rules.delete_in_view(spec.id, ids))
                .flatten()
        })
        .is_some()
}

/// Enter or a double click on the row `id`: true when the extension of the
/// view on screen dealt with it.
pub(super) fn activate_in_view(state: &mut AppState, id: MessageId, out: &mut Outcome) -> bool {
    state.list.find(id).is_some()
        && ask_owner(state, out, |rules, spec| {
            rules.activate_in_view(spec.id, id)
        })
        .is_some()
}

/// The first button an extension offers for the toast saying `sent` went out.
pub(super) fn sent_toast_action(
    state: &AppState,
    sent: &SentFacts,
) -> Option<notices::ToastAction> {
    state.extensions.rules.iter().find_map(|rules| {
        let spec = rules.sent_toast_action(sent)?;
        Some(notices::ToastAction::ExtensionSent {
            extension: rules.name(),
            action: spec.id,
            label: spec.label,
            sent: sent.clone(),
        })
    })
}

/// The sent toast's button was pressed in the window `origin`.
pub(super) fn run_sent_toast_action(
    state: &mut AppState,
    extension: &'static str,
    action: &str,
    sent: &SentFacts,
    origin: notices::Place,
    out: &mut Outcome,
) {
    call_from(state, extension, origin, out, |rules| {
        rules.run_sent_toast_action(action, sent)
    });
}

/// Undo on an extension's toast in the window `origin`.
pub(super) fn undo(
    state: &mut AppState,
    extension: &'static str,
    payload: serde_json::Value,
    origin: notices::Place,
    out: &mut Outcome,
) {
    call_from(state, extension, origin, out, |rules| rules.undo(payload));
}

/// The button of an extension's own on its toast was pressed in the window
/// `origin`: the payload goes back to that extension only.
pub(super) fn toast_button_pressed(
    state: &mut AppState,
    extension: &'static str,
    payload: serde_json::Value,
    origin: notices::Place,
    out: &mut Outcome,
) {
    call_from(state, extension, origin, out, |rules| {
        rules.toast_button_pressed(payload)
    });
}

/// The answer to the date and time question `extension` asked in `origin`.
pub(super) fn answered(
    state: &mut AppState,
    extension: &'static str,
    token: serde_json::Value,
    answer: DateTimeAnswer,
    origin: notices::Place,
    out: &mut Outcome,
) {
    call_from(state, extension, origin, out, |rules| {
        rules.answered(token, answer)
    });
}

/// What `extension` says about the time `chosen` in its question.
pub(super) fn describe_date_time(
    state: &mut AppState,
    extension: &str,
    token: &serde_json::Value,
    chosen: NaiveDateTime,
) -> Option<DateTimeSummary> {
    state
        .extensions
        .named_mut(extension)?
        .describe_date_time(token, chosen)
}

/// Call a hook of the extension `name` for something done in `origin`.
fn call_from(
    state: &mut AppState,
    name: &str,
    origin: notices::Place,
    out: &mut Outcome,
    hook: impl FnOnce(&mut Box<dyn ExtensionRules + Send>) -> ExtOutcome,
) {
    let Some(rules) = state.extensions.named_mut(name) else {
        return;
    };
    let name = rules.name();
    let outcome = hook(rules);
    apply(state, name, outcome, origin, out);
}

/// The Send menu's items: every extension's, in order. Empty, and the Send
/// button has no menu, while none offers one.
pub(super) fn send_menu_items(state: &AppState) -> Vec<MenuItemDto> {
    state
        .extensions
        .rules
        .iter()
        .flat_map(|rules| {
            let name = rules.name();
            rules
                .send_menu()
                .into_iter()
                .map(move |spec| item(name, &spec, true))
        })
        .collect()
}

/// Letters the composer itself runs with Ctrl+Shift, as GNOME's does: H (the
/// HTML source), P (the preview), V (paste as plain text) and Z (redo).
const COMPOSER_LETTERS: [char; 4] = ['h', 'p', 'v', 'z'];

/// Why a tool's keys were not given to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Taken {
    NotALetter,
    ByAnEarlierTool,
    ByTheComposer,
    /// By a shortcut that works everywhere, even while typing: the person's
    /// own, or the app's.
    ByTheApp,
}

/// The toolbar buttons every composer shows: each extension's, in order, with
/// the keys each may have. A Window or List shortcut on the same keys does not
/// take them: in the composer the tool comes first, outside it the shortcut
/// still runs. O(tools × app-wide shortcuts), both a handful.
fn composer_tools(state: &AppState) -> Vec<(ComposerToolDto, Option<Taken>)> {
    let app_wide: Vec<KeyDto> = action_dtos(&Overrides::saved(
        &state.settings.keyboard_shortcut_overrides,
    ))
    .into_iter()
    .filter(|action| action.scope == ActionScope::App)
    .flat_map(|action| action.keys)
    .collect();
    let mut given: Vec<char> = Vec::new();
    state
        .extensions
        .rules
        .iter()
        .flat_map(|rules| {
            let name = rules.name();
            rules
                .composer_tools()
                .into_iter()
                .map(move |spec| (name, spec))
        })
        .map(|(name, spec)| {
            let (shortcut, taken) = match spec.shortcut.map(|letter| letter.to_ascii_lowercase()) {
                None => (None, None),
                Some(letter) => match tool_keys(letter, &given, &app_wide) {
                    Ok(keys) => {
                        given.push(letter);
                        (Some(keys), None)
                    }
                    Err(taken) => (None, Some(taken)),
                },
            };
            let tool = ComposerToolDto {
                tool: format!("{ACTION_PREFIX}{name}:{}", spec.id),
                label: spec.label,
                icon: spec.icon,
                shortcut,
            };
            (tool, taken)
        })
        .collect()
}

/// Ctrl+Shift+`letter`, unless those keys are not free for a tool.
fn tool_keys(letter: char, given: &[char], app_wide: &[KeyDto]) -> Result<KeyDto, Taken> {
    if !letter.is_ascii_lowercase() {
        return Err(Taken::NotALetter);
    }
    if given.contains(&letter) {
        return Err(Taken::ByAnEarlierTool);
    }
    if COMPOSER_LETTERS.contains(&letter) {
        return Err(Taken::ByTheComposer);
    }
    let keys = KeyDto {
        key: letter.to_string(),
        ctrl: true,
        shift: true,
        alt: false,
    };
    if app_wide.iter().any(|other| same_key(other, &keys)) {
        return Err(Taken::ByTheApp);
    }
    Ok(keys)
}

/// The composer's toolbar buttons from extensions; empty while none offers
/// any. Keys a tool could not have are logged once each, not on every draw.
pub(super) fn composer_tool_dtos(state: &AppState) -> Vec<ComposerToolDto> {
    composer_tools(state)
        .into_iter()
        .map(|(tool, taken)| {
            if let Some(taken) = taken {
                note_taken(state, &tool.tool, taken);
            }
            tool
        })
        .collect()
}

fn note_taken(state: &AppState, tool: &str, taken: Taken) {
    let Ok(mut logged) = state.extensions.taken_logged.lock() else {
        return;
    };
    if logged.insert((tool.to_string(), taken)) {
        tracing::warn!(tool, ?taken, "a composer tool's shortcut is ignored");
    }
}

/// Whether any extension adds a button to the composer.
pub(super) fn offers_composer_tools(state: &AppState) -> bool {
    state
        .extensions
        .rules
        .iter()
        .any(|rules| !rules.composer_tools().is_empty())
}

/// The composer tool `ext:<extension>:<tool>` of the message `id`, with the
/// page's `payload`. Refused when the composer is gone, the payload is over
/// the cap, or the extension does not offer that tool now.
pub(super) fn run_composer_tool(
    state: &mut AppState,
    id: u32,
    tool: &str,
    payload: Option<serde_json::Value>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let composer = composing::known(state, id)?;
    let facts = ComposerFacts {
        composer: id,
        account: composer.account,
        format: composer.format,
        body: composer.body.clone(),
    };
    let (extension, tool) = tool
        .strip_prefix(ACTION_PREFIX)
        .and_then(|rest| rest.split_once(':'))
        .ok_or(IntentError::UnknownAction)?;
    let origin = composer_origin(state, id);
    let rules = state
        .extensions
        .named_mut(extension)
        .filter(|rules| rules.composer_tools().iter().any(|spec| spec.id == tool))
        .ok_or(IntentError::UnknownAction)?;
    let name = rules.name();
    if payload.as_ref().is_some_and(|payload| !within_cap(payload)) {
        tracing::warn!(
            extension = name,
            tool,
            "composer tool payload over the size cap refused"
        );
        return Err(IntentError::ExtensionPayloadTooLarge);
    }
    tracing::info!(extension = name, tool, composer = id, "composer tool");
    let outcome = rules.run_composer_tool(tool, &facts, payload);
    apply(state, name, outcome, origin, out);
    Ok(())
}

/// The window a hook about the composer `id` is called from: its own, while
/// it has one, else the main window.
pub(super) fn composer_origin(state: &AppState, id: u32) -> notices::Place {
    if state.composing.is_window(id) {
        notices::Place::Composer(id)
    } else {
        notices::Place::Main
    }
}

/// The Send menu item `ext:<extension>:<action>` chosen in the composer `id`.
/// One no extension offers now is `UnknownAction`.
pub(super) fn run_send_action(
    state: &mut AppState,
    id: u32,
    action: &str,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    composing::known(state, id)?;
    let (extension, action) = action
        .strip_prefix(ACTION_PREFIX)
        .and_then(|rest| rest.split_once(':'))
        .ok_or(IntentError::UnknownAction)?;
    let origin = composer_origin(state, id);
    let rules = state
        .extensions
        .named_mut(extension)
        .filter(|rules| rules.send_menu().iter().any(|spec| spec.id == action))
        .ok_or(IntentError::UnknownAction)?;
    let name = rules.name();
    tracing::info!(extension = name, action, "extension send menu action");
    let outcome = rules.run_send_action(action, id);
    apply(state, name, outcome, origin, out);
    Ok(())
}

/// The message of `extension`'s [`ComposerSend`](crate::extension_rules::ComposerSend)
/// is its own now. Its composer is closed, so what the rules ask shows in the
/// main window.
pub(super) fn send_with_draft(
    state: &mut AppState,
    extension: &'static str,
    payload: serde_json::Value,
    draft: ComposeDraft,
    out: &mut Outcome,
) {
    call_from(state, extension, notices::Place::Main, out, |rules| {
        without_send(rules.send_with_draft(payload, draft))
    });
}

/// The message of `extension`'s send will not be handed over; `origin` is the
/// composer's window while it is open.
pub(super) fn send_cancelled(
    state: &mut AppState,
    extension: &'static str,
    payload: serde_json::Value,
    origin: notices::Place,
    out: &mut Outcome,
) {
    call_from(state, extension, origin, out, |rules| {
        without_send(rules.send_cancelled(payload))
    });
}

/// `outcome` without a send of a composer, which the end of one cannot start.
fn without_send(outcome: ExtOutcome) -> ExtOutcome {
    if outcome.send_composer.is_some() {
        tracing::warn!("an extension asked to send from the end of a send; let go");
    }
    ExtOutcome {
        send_composer: None,
        ..outcome
    }
}

/// The account of the message open in the reader, when it is listed.
fn open_message_account(state: &AppState) -> Option<AccountId> {
    let reader = state.reader.as_ref()?;
    state
        .list
        .find(reader.id)
        .map(|envelope| envelope.account_id)
}

impl AppState {
    /// The extensions' Preferences tabs, in order.
    pub(super) fn extension_tab_dtos(&self) -> Vec<ExtensionTabDto> {
        self.extensions
            .rules
            .iter()
            .flat_map(|rules| {
                let name = rules.name();
                rules
                    .preferences_pages()
                    .into_iter()
                    .map(move |page| ExtensionTabDto {
                        id: format!("{name}:{}", page.id),
                        extension: name.to_string(),
                        page: page.id,
                        title: page.title,
                        icon: page.icon,
                    })
            })
            .collect()
    }

    /// The extensions' groups on the built-in tab `tab`, in order.
    pub(super) fn extension_group_dtos(&self, tab: PreferencesTab) -> Vec<ExtensionGroupDto> {
        self.extensions
            .rules
            .iter()
            .flat_map(|rules| {
                let name = rules.name();
                rules
                    .preferences_groups()
                    .into_iter()
                    .filter(move |group| group.tab == tab)
                    .map(move |group| ExtensionGroupDto {
                        id: format!("{name}:{}", group.id),
                        extension: name.to_string(),
                        group: group.id,
                    })
            })
            .collect()
    }

    pub(super) fn extension_address_items(&self) -> Vec<MenuItemDto> {
        address_items(self)
    }
}

impl AppState {
    /// What the host side of `extension` told its rules. One for an
    /// extension with no rules is dropped, with its name logged (never the
    /// payload).
    pub fn extension_host_replied(
        &mut self,
        extension: &str,
        payload: serde_json::Value,
    ) -> Outcome {
        let mut out = Outcome::default();
        let Some(rules) = self.extensions.named_mut(extension) else {
            tracing::warn!(
                extension = %shown_name(extension),
                "host reply for no extension dropped"
            );
            return out;
        };
        let name = rules.name();
        let outcome = rules.host_replied(payload);
        apply(self, name, outcome, notices::Place::Main, &mut out);
        // No settle follows a host reply: show a row it wrote in an open log.
        activity::flush(self, &mut out);
        out
    }

    /// Tell the page of `extension` that the app refused its request with
    /// `err`, as one fixed reason that quotes nothing of the request. Nothing
    /// for any other error, or for a name no extension has. The bridge calls
    /// it when `apply_intent` refused a request [`refusal_listener`] named,
    /// since a refused intent's own outcome is dropped.
    pub fn extension_request_refused(&self, extension: &str, err: &IntentError) -> Outcome {
        let mut out = Outcome::default();
        let (Some(reason), Some(rules)) = (refusal_reason(err), self.extensions.named(extension))
        else {
            return out;
        };
        let extension = rules.name();
        tracing::info!(
            extension,
            ?reason,
            "extension page told its request was refused"
        );
        out.patch(PatchKind::ExtensionRefused {
            extension: extension.to_string(),
            reason,
        });
        out
    }

    /// A toast a host extension asked for.
    pub fn extension_toast(&mut self, text: String) -> Outcome {
        let mut out = Outcome::default();
        notices::say(self, text, &mut out);
        out
    }
}
